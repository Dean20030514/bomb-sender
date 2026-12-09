//! 剪贴板读写与快照/恢复。
//!
//! 踩过的坑（与 Python 版一致）：OpenClipboard(NULL) 之后 EmptyClipboard 会把 owner
//! 置空，按文档这会让随后的 SetClipboardData 直接失败。所以必须给一个真实 HWND。

use super::ffi::*;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub ok: bool,
    pub text: Option<String>,
    pub formats: Vec<u32>,
    pub has_nontext: bool,
}

fn owner_hwnd() -> HWND {
    let h = unsafe { GetConsoleWindow() };
    if h.is_null() {
        unsafe { GetDesktopWindow() } // 面板模式没有控制台，退回桌面窗口
    } else {
        h
    }
}

fn open() -> bool {
    let owner = owner_hwnd();
    for _ in 0..10 {
        if unsafe { OpenClipboard(owner) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

pub fn set(text: &str) -> bool {
    if !open() {
        return false;
    }
    let mut ok = false;
    unsafe {
        EmptyClipboard();
        let mut data: Vec<u16> = text.encode_utf16().collect();
        data.push(0);
        let bytes = data.len() * 2;
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !handle.is_null() {
            let ptr = GlobalLock(handle);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, ptr as *mut u8, bytes);
                GlobalUnlock(handle);
                if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
                    GlobalFree(handle);
                } else {
                    ok = true; // 成功后句柄归系统所有，不能 Free
                }
            } else {
                GlobalFree(handle);
            }
        }
        CloseClipboard();
    }
    ok
}

pub fn get() -> String {
    if !open() {
        return String::new();
    }
    let mut out = String::new();
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle);
            if !ptr.is_null() {
                let size = GlobalSize(handle) / 2;
                if size > 0 {
                    let slice = std::slice::from_raw_parts(ptr as *const u16, size);
                    out = from_wide(slice);
                }
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
    }
    out
}

pub fn snapshot() -> Snapshot {
    let mut snap = Snapshot::default();
    if !open() {
        return snap;
    }
    unsafe {
        snap.ok = true;
        let mut fmt = 0u32;
        while snap.formats.len() < 64 {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            snap.formats.push(fmt);
        }
        snap.has_nontext = snap
            .formats
            .iter()
            .any(|f| *f != CF_TEXT && *f != CF_UNICODETEXT);
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle);
            if !ptr.is_null() {
                let size = GlobalSize(handle) / 2;
                if size > 0 {
                    let slice = std::slice::from_raw_parts(ptr as *const u16, size);
                    snap.text = Some(from_wide(slice));
                }
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
    }
    snap
}

/// 只有文本能还原；图片/文件等格式如实报告不保。
pub fn restore(snap: &Snapshot) -> bool {
    if !snap.ok {
        return false;
    }
    match &snap.text {
        Some(t) => set(t),
        None => false,
    }
}

pub fn owner_is_us() -> bool {
    unsafe { GetClipboardOwner() == owner_hwnd() }
}
