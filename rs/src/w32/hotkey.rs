//! 全局中止热键：`RegisterHotKey` + 线程消息队列。
//!
//! 相比 `GetAsyncKeyState` 轮询，注册热键多买到一件事：**这个键被系统吞掉**，
//! 不会渗进前台聊天窗口（轮询时 F10/Esc 照样会传给微信，可能触发它自己的快捷键）。
//!
//! 代价也很具体，所以保留轮询做回落：
//! - F12 永远留给调试器，`RegisterHotKey` 直接返回 1409（本机实测）→ 回落轮询；
//! - 键被别的程序占用时同样 1409 → 回落轮询；
//! - 注册成功期间该组合被本进程独占，退出时必须 `UnregisterHotKey`。
//!
//! 与 `--hotkey` 的对应关系保持不变：用户选什么键还是什么键，只是"能不能吞掉"不同。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use super::ffi;

/// 进程内唯一的热键 id。
const HOTKEY_ID: i32 = 0xB0B1;

pub struct HotkeyRegistration {
    hit: Arc<AtomicBool>,
    thread_id: u32,
    joined: bool,
}

impl HotkeyRegistration {
    /// 注册失败时返回 `Err(GetLastError())`，调用方据此决定是否回落轮询。
    pub fn register(vk: u16) -> Result<Self, u32> {
        let (tx, rx) = mpsc::channel::<Result<u32, u32>>();
        let hit = Arc::new(AtomicBool::new(false));
        let hit_in_thread = Arc::clone(&hit);

        std::thread::spawn(move || {
            unsafe {
                let tid = ffi::GetCurrentThreadId();
                let ok = ffi::RegisterHotKey(
                    std::ptr::null_mut(),
                    HOTKEY_ID,
                    ffi::MOD_NOREPEAT,
                    vk as u32,
                );
                if ok == 0 {
                    let _ = tx.send(Err(ffi::GetLastError()));
                    return;
                }
                let _ = tx.send(Ok(tid));

                // 只有 WM_HOTKEY 会进这条队列；没有它 RegisterHotKey 也不会投递。
                let mut msg: ffi::MSG = std::mem::zeroed();
                loop {
                    let r = ffi::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                    if r == 0 || r == -1 {
                        break;
                    }
                    if msg.message == ffi::WM_HOTKEY && msg.wParam as i32 == HOTKEY_ID {
                        hit_in_thread.store(true, Ordering::SeqCst);
                    }
                }
                ffi::UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID);
            }
        });

        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(thread_id)) => Ok(Self {
                hit,
                thread_id,
                joined: false,
            }),
            Ok(Err(code)) => Err(code),
            // 线程 2 秒还没回话：当失败处理，调用方回落轮询。
            Err(_) => Err(0),
        }
    }

    pub fn hit(&self) -> bool {
        self.hit.load(Ordering::SeqCst)
    }

    /// 消息线程 id。只有测试需要（用来伪造 `WM_HOTKEY`）。
    #[allow(dead_code)]
    pub fn thread_id(&self) -> u32 {
        self.thread_id
    }
}

impl Drop for HotkeyRegistration {
    fn drop(&mut self) {
        if self.joined {
            return;
        }
        self.joined = true;
        // WM_QUIT 让消息循环退出，线程自己 UnregisterHotKey。
        unsafe {
            ffi::PostThreadMessageW(self.thread_id, ffi::WM_QUIT, 0, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真正走一遍 RegisterHotKey + 消息循环：用 PostThreadMessage 伪造 WM_HOTKEY，
    /// 不依赖真的按键（跑测试时不会抢用户的键盘）。
    ///
    /// 用 Pause（0x13）而不是 F12：F12 被系统留给调试器，注册必然 1409。
    #[test]
    fn registers_and_receives_hotkey() {
        let reg = match HotkeyRegistration::register(0x13) {
            Ok(r) => r,
            // 这台机器上 Pause 已被占用：不是代码问题，跳过而不是误报红。
            Err(code) => {
                eprintln!("跳过：Pause 注册失败，错误码 {code}");
                return;
            }
        };
        unsafe {
            ffi::PostThreadMessageW(reg.thread_id(), ffi::WM_HOTKEY, HOTKEY_ID as usize, 0);
        }
        for _ in 0..50 {
            if reg.hit() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("消息线程没把 WM_HOTKEY 变成中止信号");
    }

    /// F12 应当注册失败（系统保留给调试器），这正是"回落轮询"要覆盖的路径。
    #[test]
    fn f12_is_reserved() {
        assert_eq!(
            HotkeyRegistration::register(0x7B).err(),
            Some(ffi::ERROR_HOTKEY_ALREADY_REGISTERED),
            "F12 居然注册成功了，说明系统保留行为变了，回落轮询的分支要重新评估"
        );
    }
}
