//! 托盘图标：关闭面板后留在通知区，双击恢复，右键菜单退出。
//!
//! 只用 `Shell_NotifyIconW` + 系统弹出菜单，不引 shell 封装。
//! 若 explorer 未运行或加入失败，调用方要退回"关闭即退出"，否则窗口藏起来就找不回来了。

use super::super::w32::ffi::{wide, HWND, POINT};
use super::ffi_gui as g;

pub const WM_TRAY: u32 = g::WM_APP + 6;
pub const IDM_SHOW: usize = 9001;
pub const IDM_STOP: usize = 9002;
pub const IDM_EXIT: usize = 9003;
const UID: u32 = 1;

fn tip() -> [u16; 128] {
    let mut buf = [0u16; 128];
    let text = wide(&format!("{} v{}", crate::APP_NAME, crate::VERSION));
    for (i, ch) in text.iter().take(127).enumerate() {
        buf[i] = *ch;
    }
    buf
}

fn icon(hwnd: HWND) -> g::HICON {
    // 用窗口自己的小图标，和任务栏一致
    let inst = unsafe { g::GetModuleHandleW(std::ptr::null()) };
    let cx = unsafe { g::GetSystemMetrics(g::SM_CXSMICON) };
    let cy = unsafe { g::GetSystemMetrics(g::SM_CYSMICON) };
    let h = unsafe {
        g::LoadImageW(
            inst,
            g::make_int_resource(1),
            g::IMAGE_ICON,
            cx,
            cy,
            g::LR_SHARED,
        )
    };
    let _ = hwnd;
    h as g::HICON
}

/// 加图标；返回 false 表示通知区不可用。
pub fn add(hwnd: HWND) -> bool {
    let mut data = g::NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<g::NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: UID,
        uFlags: g::NIF_MESSAGE | g::NIF_ICON | g::NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon(hwnd),
        szTip: tip(),
        ..Default::default()
    };
    let ok = unsafe { g::Shell_NotifyIconW(g::NIM_ADD, &mut data) } != 0;
    if ok {
        let mut ver = data;
        ver.uTimeoutOrVersion = g::NOTIFYICON_VERSION_4;
        unsafe { g::Shell_NotifyIconW(g::NIM_SETVERSION, &mut ver) };
    }
    ok
}

pub fn remove(hwnd: HWND) {
    let mut data = g::NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<g::NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: UID,
        ..Default::default()
    };
    unsafe { g::Shell_NotifyIconW(g::NIM_DELETE, &mut data) };
}

/// 右键菜单。返回用户选中的命令 id（0 = 没选）。
pub fn menu(hwnd: HWND) -> usize {
    unsafe {
        let hmenu = g::CreatePopupMenu();
        if hmenu.is_null() {
            return 0;
        }
        let show = wide("显示面板");
        let stop = wide("停止发送");
        let exit = wide("退出");
        g::AppendMenuW(hmenu, g::MF_STRING, IDM_SHOW, show.as_ptr());
        g::AppendMenuW(hmenu, g::MF_STRING, IDM_STOP, stop.as_ptr());
        g::AppendMenuW(hmenu, g::MF_STRING, IDM_EXIT, exit.as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        g::GetCursorPos(&mut pt);
        // 菜单要能正常收起：先把自己设成前台窗口，选完再发一个空消息
        g::SetForegroundWindow(hwnd);
        let cmd = g::TrackPopupMenu(
            hmenu,
            g::TPM_RETURNCMD | g::TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        g::DestroyMenu(hmenu);
        g::PostMessageW(hwnd, 0 /* WM_NULL */, 0, 0);
        cmd as usize
    }
}
