//! 最小 Win32 FFI 声明。
//!
//! 只声明这个工具真正用到的 Win32 函数，不引 `windows` crate：
//! 版本间签名漂移大，而这里用不到它的封装。

#![allow(non_snake_case, non_camel_case_types)]
// 这是"与 C API 对齐"的声明表：同一批函数里总有几个当前没用上（比如
// GetClipboardOwner 只在排查剪贴板归属时才需要）。逐个删掉会让下次
// 要用的声明散落回业务代码里，所以这里整体允许未使用。
#![allow(dead_code)]

use std::ffi::c_void;

pub type HWND = *mut c_void;
pub type HANDLE = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KEYBDINPUT {
    pub wVk: u16,
    pub wScan: u16,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MOUSEINPUT {
    pub dx: i32,
    pub dy: i32,
    pub mouseData: u32,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HARDWAREINPUT {
    pub uMsg: u32,
    pub wParamL: u16,
    pub wParamH: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union INPUT_U {
    pub mi: MOUSEINPUT,
    pub ki: KEYBDINPUT,
    pub hi: HARDWAREINPUT,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct INPUT {
    pub r#type: u32,
    pub u: INPUT_U,
}

pub const INPUT_KEYBOARD: u32 = 1;
pub const KEYEVENTF_KEYUP: u32 = 0x0002;
pub const KEYEVENTF_UNICODE: u32 = 0x0004;

pub const CF_TEXT: u32 = 1;
pub const CF_UNICODETEXT: u32 = 13;
pub const GMEM_MOVEABLE: u32 = 0x0002;

pub const VK_CONTROL: u16 = 0x11;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_MENU: u16 = 0x12;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_DELETE: u16 = 0x2E;
pub const VK_V: u16 = 0x56;

pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
pub const TOKEN_QUERY: u32 = 0x0008;
pub const TOKEN_INTEGRITY_LEVEL: i32 = 25;
pub const ERROR_ALREADY_EXISTS: u32 = 183;

// ---- 全局热键 / 消息循环 ----
pub const WM_HOTKEY: u32 = 0x0312;
pub const WM_QUIT: u32 = 0x0012;
/// MOD_NOREPEAT：按住不放不重复触发。
pub const MOD_NOREPEAT: u32 = 0x4000;
pub const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: u32,
    pub wParam: usize,
    pub lParam: isize,
    pub time: u32,
    pub pt: POINT,
    pub lPrivate: u32,
}

/// `GetGUIThreadInfo`：`hwndFocus` 才是真正接收键盘的窗口。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GUITHREADINFO {
    pub cbSize: u32,
    pub flags: u32,
    pub hwndActive: HWND,
    pub hwndFocus: HWND,
    pub hwndCapture: HWND,
    pub hwndMenuOwner: HWND,
    pub hwndMoveSize: HWND,
    pub hwndCaret: HWND,
    pub rcCaret: RECT,
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn SendInput(cinputs: u32, pinputs: *const INPUT, cbsize: i32) -> u32;
    pub fn GetAsyncKeyState(vkey: i32) -> i16;
    pub fn OpenClipboard(hwndnewowner: HWND) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn GetClipboardData(uformat: u32) -> HANDLE;
    pub fn SetClipboardData(uformat: u32, hmem: HANDLE) -> HANDLE;
    pub fn EnumClipboardFormats(format: u32) -> u32;
    pub fn GetClipboardOwner() -> HWND;
    pub fn GetForegroundWindow() -> HWND;
    pub fn GetWindowTextW(hwnd: HWND, lpstring: *mut u16, nmaxcount: i32) -> i32;
    pub fn GetClassNameW(hwnd: HWND, lpclassname: *mut u16, nmaxcount: i32) -> i32;
    pub fn GetWindowThreadProcessId(hwnd: HWND, lpdwprocessid: *mut u32) -> u32;
    pub fn GetCursorPos(lppoint: *mut POINT) -> i32;
    pub fn GetDesktopWindow() -> HWND;
    pub fn RegisterHotKey(hwnd: HWND, id: i32, fsmodifiers: u32, vk: u32) -> i32;
    pub fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
    pub fn GetMessageW(lpmsg: *mut MSG, hwnd: HWND, wmsgfiltermin: u32, wmsgfiltermax: u32) -> i32;
    pub fn PostThreadMessageW(idthread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
    pub fn PostMessageW(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> i32;
    pub fn GetGUIThreadInfo(idthread: u32, pgui: *mut GUITHREADINFO) -> i32;
    pub fn GetClipboardSequenceNumber() -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GlobalAlloc(uflags: u32, dwbytes: usize) -> *mut c_void;
    pub fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
    pub fn GlobalUnlock(hmem: *mut c_void) -> i32;
    pub fn GlobalFree(hmem: *mut c_void) -> *mut c_void;
    pub fn GlobalSize(hmem: *mut c_void) -> usize;
    pub fn GetConsoleWindow() -> HWND;
    pub fn OpenProcess(dwdesiredaccess: u32, binherithandle: i32, dwprocessid: u32) -> HANDLE;
    pub fn QueryFullProcessImageNameW(
        hprocess: HANDLE,
        dwflags: u32,
        lpexename: *mut u16,
        lpdwsize: *mut u32,
    ) -> i32;
    pub fn CloseHandle(hobject: HANDLE) -> i32;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn CreateMutexW(
        lpmutexattributes: *const c_void,
        binitialowner: i32,
        lpname: *const u16,
    ) -> HANDLE;
    pub fn GetLastError() -> u32;
    pub fn GetCurrentThreadId() -> u32;
    pub fn GetModuleHandleW(lpmodulename: *const u16) -> *mut c_void;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    pub fn OpenProcessToken(processhandle: HANDLE, desiredaccess: u32, tokenhandle: *mut HANDLE) -> i32;
    pub fn GetTokenInformation(
        tokenhandle: HANDLE,
        tokeninformationclass: i32,
        tokeninformation: *mut c_void,
        tokeninformationlength: u32,
        returnlength: *mut u32,
    ) -> i32;
}

/// UTF-16 转换（调用方负责保证不含 NUL，或由我们截断）
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 把宽字符串缓冲转成 String
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
