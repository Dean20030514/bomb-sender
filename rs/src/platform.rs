//! 发送核心依赖的平台操作：窗口查询、剪贴板、键盘注入、可中断等待。
//!
//! 抽成 trait 的唯一目的是可测：v3.2 删除 Python 版时，`send_one` 的等待/中止/
//! 失败分支失去了"假后端"用例，只剩自检间接覆盖。这里让测试注入 `FakePlatform`，
//! 不碰真实键鼠也能跑完整分支。

use crate::w32::{self, AbortWatcher};

pub trait Platform: Send {
    fn foreground(&self) -> (String, u32);
    fn window_class(&self) -> String;
    fn process_name(&self, pid: u32) -> String;
    fn focus_owner_pid(&self) -> u32;
    fn integrity(&self, pid: u32) -> Option<u32>;
    fn self_integrity(&self) -> Option<u32>;

    fn clipboard_set(&self, text: &str) -> bool;
    fn clipboard_get(&self) -> String;
    fn clipboard_seq(&self) -> u32;

    fn paste(&self) -> Result<(), String>;
    fn type_text(&self, text: &str) -> Result<(), String>;
    fn chord(&self, keys: &[String]) -> Result<(), String>;
    fn press(&self, key: &str) -> Result<(), String>;
    fn release_modifiers(&self);

    fn sleep_ms(&self, ms: u64);
    fn sleep_interruptible(&self, seconds: f64, watcher: &mut AbortWatcher) -> bool;
    fn failsafe(&self) -> bool;
}

/// 真实实现：全部转给 `w32`。
pub struct RealPlatform;

impl Platform for RealPlatform {
    fn foreground(&self) -> (String, u32) {
        w32::get_foreground_window()
    }
    fn window_class(&self) -> String {
        w32::window_class()
    }
    fn process_name(&self, pid: u32) -> String {
        w32::process_name(pid)
    }
    fn focus_owner_pid(&self) -> u32 {
        w32::focus_owner_pid()
    }
    fn integrity(&self, pid: u32) -> Option<u32> {
        w32::integrity_level(pid)
    }
    fn self_integrity(&self) -> Option<u32> {
        w32::self_integrity()
    }

    fn clipboard_set(&self, text: &str) -> bool {
        w32::clip::set(text)
    }
    fn clipboard_get(&self) -> String {
        w32::clip::get()
    }
    fn clipboard_seq(&self) -> u32 {
        w32::clipboard_seq()
    }

    fn paste(&self) -> Result<(), String> {
        w32::paste()
    }
    fn type_text(&self, text: &str) -> Result<(), String> {
        w32::type_text(text)
    }
    fn chord(&self, keys: &[String]) -> Result<(), String> {
        w32::chord(keys)
    }
    fn press(&self, key: &str) -> Result<(), String> {
        w32::press(key)
    }
    fn release_modifiers(&self) {
        w32::release_modifiers()
    }

    fn sleep_ms(&self, ms: u64) {
        w32::sleep_ms(ms)
    }
    fn sleep_interruptible(&self, seconds: f64, watcher: &mut AbortWatcher) -> bool {
        w32::sleep_interruptible(seconds, watcher)
    }
    fn failsafe(&self) -> bool {
        w32::failsafe()
    }
}
