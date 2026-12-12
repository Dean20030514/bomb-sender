//! Win32 封装总入口：中止监视 + 可中断 sleep + 各子模块。

pub mod clip;
pub mod ffi;
pub mod hotkey;
pub mod input;
pub mod integ;
pub mod single;
pub mod wininfo;

pub use clip::Snapshot;
pub use input::{chord, describe_chord, failsafe, parse_chord, paste, press, release_modifiers,
                type_text};
pub use integ::{integrity_level, self_integrity};
pub use wininfo::{
    clipboard_seq, focus_owner_pid, get_foreground_window, is_main_window, process_name,
    split_patterns, target_processes, title_excluded, title_matches, window_class,
};

/// Windows 虚拟键码表中的中止热键
pub fn hotkey_vk(name: &str) -> u16 {
    match name.trim().to_lowercase().as_str() {
        "f10" => 0x79,
        "esc" => 0x1B,
        "pause" => 0x13,
        _ => 0x7B, // f12
    }
}

pub struct AbortWatcher {
    pub vk: u16,
    pub name: String,
    reason: Option<String>,
    registration: Option<hotkey::HotkeyRegistration>,
    grab_tried: bool,
    /// 没抢到全局热键时的原因，供 UI/日志如实说明。
    pub grab_note: Option<String>,
    /// 面板"停止"按钮这类外部中止源：置位即停。
    external: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

impl AbortWatcher {
    pub fn new(hotkey: &str) -> Self {
        Self {
            vk: hotkey_vk(hotkey),
            name: hotkey.trim().to_uppercase(),
            reason: None,
            registration: None,
            grab_tried: false,
            grab_note: None,
            external: None,
        }
    }

    /// 挂一个外部中止开关（GUI 的"停止"按钮）。
    pub fn set_external_stop(&mut self, flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.external = Some(flag);
    }

    /// 尝试把中止键抢成全局热键（键被系统吞掉，不会渗进聊天窗口）。
    ///
    /// 失败就继续用 `GetAsyncKeyState` 轮询，行为与 v3.0 完全一致——F12 必然失败
    /// 是因为它被系统留给调试器（实测 `GetLastError` = 1409）。
    pub fn try_grab(&mut self) {
        if self.grab_tried {
            return;
        }
        self.grab_tried = true;
        match hotkey::HotkeyRegistration::register(self.vk) {
            Ok(reg) => self.registration = Some(reg),
            Err(code) => {
                let why = if code == ffi::ERROR_HOTKEY_ALREADY_REGISTERED {
                    "已被其它程序占用".to_string()
                } else if code == 0 {
                    "注册线程无响应".to_string()
                } else {
                    format!("注册失败，错误码 {code}")
                };
                self.grab_note = Some(format!(
                    "中止键 {} {why}，改用轮询检测（键会同时传给前台窗口）",
                    self.name
                ));
            }
        }
    }

    /// 是否真的抢到了全局热键。
    pub fn grabbed(&self) -> bool {
        self.registration.is_some()
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    pub fn stop(&mut self, reason: &str) {
        if self.reason.is_none() {
            self.reason = Some(reason.to_string());
        }
    }

    /// 0x8000 = 当前按住；0x0001 = 自上次查询以来的按下边沿（能抓到快速点按）。
    pub fn poll(&mut self) -> bool {
        if self.reason.is_some() {
            return true;
        }
        if let Some(flag) = self.external.as_ref() {
            if flag.load(std::sync::atomic::Ordering::SeqCst) {
                self.stop("点击了停止");
                return true;
            }
        }
        // 抢到热键：键被系统吞掉，只能从消息线程拿到。
        if let Some(reg) = self.registration.as_ref() {
            if reg.hit() {
                let name = self.name.clone();
                self.stop(&format!("按下 {name}"));
                return true;
            }
            return false;
        }
        let state = unsafe { ffi::GetAsyncKeyState(self.vk as i32) } as u16;
        if state & 0x8001 != 0 {
            let name = self.name.clone();
            self.stop(&format!("按下 {name}"));
            return true;
        }
        false
    }
}

/// 可被中止信号打断的 sleep。正常睡完返回 true。
pub fn sleep_interruptible(seconds: f64, watcher: &mut AbortWatcher) -> bool {
    if seconds <= 0.0 {
        return !watcher.poll();
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f64(seconds);
    loop {
        if watcher.poll() {
            return false;
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return true;
        }
        let left = (deadline - now).as_secs_f64();
        std::thread::sleep(std::time::Duration::from_secs_f64(left.min(0.05)));
    }
}

pub fn sleep_ms(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}
