//! Win32 封装总入口：中止监视 + 可中断 sleep + 各子模块。

pub mod clip;
pub mod ffi;
pub mod input;
pub mod integ;
pub mod single;
pub mod wininfo;

pub use clip::Snapshot;
pub use input::{chord, describe_chord, failsafe, parse_chord, paste, press, release_modifiers,
                type_text};
pub use integ::{integrity_level, self_integrity};
pub use wininfo::{
    get_foreground_window, is_main_window, process_name, split_patterns,
    target_processes, title_excluded, title_matches, window_class,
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
}

impl AbortWatcher {
    pub fn new(hotkey: &str) -> Self {
        Self {
            vk: hotkey_vk(hotkey),
            name: hotkey.trim().to_uppercase(),
            reason: None,
        }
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
        let state = unsafe { ffi::GetAsyncKeyState(self.vk as i32) } as u16;
        if state & 0x8001 != 0 {
            self.stop(&format!("按下 {}", self.name));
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
