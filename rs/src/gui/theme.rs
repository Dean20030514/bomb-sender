//! 浅色/深色主题：背景刷、控件着色、DWM 标题栏、系统偏好读取。
//!
//! 两个必须注意的点：
//! - 窗口类里的 `hbrBackground` 传的是 `COLOR_BTNFACE as HBRUSH`，这是无效句柄
//!   （系统色要写成 `(COLOR_BTNFACE + 1)`），所以窗口背景一直没被擦除，静态控件
//!   却按默认的 `COLOR_BTNFACE` 自绘，于是提示文字看起来像灰底输入框。这里改成
//!   自己处理 `WM_ERASEBKGND` + `WM_CTLCOLORSTATIC`，两者用同一把刷子。
//! - 深色标题栏属性号在 Win10 build 18985 之前是 19、之后是 20，必须两个都试；
//!   只写 20 在老系统上会静默失败。

use std::ffi::c_void;
use std::sync::OnceLock;

use super::super::w32::ffi::{wide, HWND, RECT};
use super::ffi_gui as g;

/// COLORREF 是 0x00BBGGRR。
pub const LIGHT_BG: u32 = 0x00FF_FFFF;
pub const DARK_BG: u32 = 0x0020_2020;
pub const DARK_FIELD: u32 = 0x002B_2B2B;
pub const DARK_FG: u32 = 0x00E8_E8E8;
/// 深色下的进度条：RGB(58,123,201)
const ACCENT: u32 = 0x00C9_7B3A;
/// CLR_DEFAULT：把进度条颜色还原成主题默认
const CLR_DEFAULT: u32 = 0xFF00_0000;
const TRANSPARENT: i32 = 1;

struct Brushes {
    light: g::HBRUSH,
    dark: g::HBRUSH,
    field: g::HBRUSH,
}

// 刷子句柄是进程级 GDI 对象，只在 UI 线程里用；跨线程共享的只是句柄值。
unsafe impl Send for Brushes {}
unsafe impl Sync for Brushes {}

static BRUSHES: OnceLock<Brushes> = OnceLock::new();

fn brushes() -> &'static Brushes {
    BRUSHES.get_or_init(|| unsafe {
        Brushes {
            light: g::CreateSolidBrush(LIGHT_BG),
            dark: g::CreateSolidBrush(DARK_BG),
            field: g::CreateSolidBrush(DARK_FIELD),
        }
    })
}

pub fn bg(dark: bool) -> g::HBRUSH {
    if dark { brushes().dark } else { brushes().light }
}

/// uxtheme 的未公开 `SetPreferredAppMode`（序号 135）：0 默认 / 1 允许深色 / 2 强制深色。
/// 不调它，`DarkMode_Explorer` 主题对 ListView/表头/滚动条不生效。
pub fn set_app_mode(dark: bool) {
    unsafe {
        let Some(proc) = uxtheme_proc(135) else {
            return;
        };
        let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
        f(if dark { 2 } else { 0 });
    }
}

unsafe fn uxtheme_proc(ordinal: usize) -> Option<*mut c_void> {
    unsafe {
        let name = wide("uxtheme.dll");
        let module = g::LoadLibraryW(name.as_ptr());
        if module.is_null() {
            return None;
        }
        let p = g::GetProcAddress(module, ordinal as *const u8);
        if p.is_null() { None } else { Some(p) }
    }
}

/// 未公开 `AllowDarkModeForWindow`（序号 133）：每个控件都要单独放行。
fn allow_dark(hwnd: HWND, dark: bool) {
    unsafe {
        let Some(proc) = uxtheme_proc(133) else {
            return;
        };
        let f: unsafe extern "system" fn(HWND, i32) -> i32 = std::mem::transmute(proc);
        f(hwnd, i32::from(dark));
    }
}

pub fn field(dark: bool) -> g::HBRUSH {
    if dark { brushes().field } else { brushes().light }
}

/// 读 HKCU\...\Themes\Personalize\AppsUseLightTheme：0 = 深色。
/// 键不存在（老系统）时按浅色处理。
pub fn system_dark() -> bool {
    unsafe {
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let value = wide("AppsUseLightTheme");
        let mut data: u32 = 1;
        let mut cb: u32 = 4;
        let mut ty: u32 = 0;
        let rc = g::RegGetValueW(
            g::HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            g::RRF_RT_REG_DWORD,
            &mut ty,
            &mut data as *mut u32 as *mut c_void,
            &mut cb,
        );
        rc == 0 && data == 0
    }
}

/// 换主题后要重画的控件 id（编辑框、列表、按钮、进度条、静态文本）。
const THEMED_IDS: &[i32] = &[
    101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114, 115, 116, 117, 118,
    119, 120, 121, 122, 130, 131, 132, 133, 140, 141, 142, 143, 144, 145, 146,
];

pub fn apply(hwnd: HWND, dark: bool) {
    unsafe {
        let value: i32 = i32::from(dark);
        let mut hr = g::DwmSetWindowAttribute(
            hwnd,
            g::DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const i32 as *const c_void,
            4,
        );
        if hr != 0 {
            hr = g::DwmSetWindowAttribute(
                hwnd,
                g::DWMWA_USE_IMMERSIVE_DARK_MODE_OLD,
                &value as *const i32 as *const c_void,
                4,
            );
        }
        let _ = hr;
        let app = wide(if dark { "DarkMode_Explorer" } else { "Explorer" });
        allow_dark(hwnd, dark);
        g::SetWindowTheme(hwnd, app.as_ptr(), std::ptr::null());
        for id in THEMED_IDS {
            let ctl = super::hwnd_of(*id);
            if !ctl.is_null() {
                allow_dark(ctl, dark);
                g::SetWindowTheme(ctl, app.as_ptr(), std::ptr::null());
                g::InvalidateRect(ctl, std::ptr::null(), 1);
            }
        }
        // 进度条：带视觉样式时 PBM_*COLOR 会被忽略，深色下先摘掉主题再上色
        let pb = super::hwnd_of(130);
        if !pb.is_null() {
            if dark {
                let empty = wide(" ");
                g::SetWindowTheme(pb, empty.as_ptr(), empty.as_ptr());
                g::SendMessageW(pb, g::PBM_SETBKCOLOR, 0, DARK_FIELD as isize);
                g::SendMessageW(pb, g::PBM_SETBARCOLOR, 0, ACCENT as isize);
            } else {
                let explorer = wide("Explorer");
                g::SetWindowTheme(pb, explorer.as_ptr(), std::ptr::null());
                g::SendMessageW(pb, g::PBM_SETBKCOLOR, 0, CLR_DEFAULT as isize);
                g::SendMessageW(pb, g::PBM_SETBARCOLOR, 0, CLR_DEFAULT as isize);
            }
            g::InvalidateRect(pb, std::ptr::null(), 1);
        }
        // ListView：视觉样式下颜色消息不生效，深色时先摘主题再上色
        let lv = super::hwnd_of(117);
        if !lv.is_null() {
            if dark {
                let empty = wide(" ");
                g::SetWindowTheme(lv, empty.as_ptr(), empty.as_ptr());
                g::SendMessageW(lv, g::LVM_SETBKCOLOR, 0, DARK_FIELD as isize);
                g::SendMessageW(lv, g::LVM_SETTEXTBKCOLOR, 0, DARK_FIELD as isize);
                g::SendMessageW(lv, g::LVM_SETTEXTCOLOR, 0, DARK_FG as isize);
            } else {
                let explorer = wide("Explorer");
                g::SetWindowTheme(lv, explorer.as_ptr(), std::ptr::null());
                // 不要用 CLR_DEFAULT：LVM 会把它当成 0xFF000000（黑）
                g::SendMessageW(lv, g::LVM_SETBKCOLOR, 0, LIGHT_BG as isize);
                g::SendMessageW(lv, g::LVM_SETTEXTBKCOLOR, 0, LIGHT_BG as isize);
                g::SendMessageW(lv, g::LVM_SETTEXTCOLOR, 0, 0);
            }
            g::InvalidateRect(lv, std::ptr::null(), 1);
            // 表头是独立的 SysHeader32，颜色跟列表分开设
            let hdr = g::SendMessageW(lv, g::LVM_GETHEADER, 0, 0) as HWND;
            if !hdr.is_null() {
                allow_dark(hdr, dark);
                let head = wide(if dark { "DarkMode_ItemsView" } else { "ItemsView" });
                g::SetWindowTheme(hdr, head.as_ptr(), std::ptr::null());
                g::InvalidateRect(hdr, std::ptr::null(), 1);
            }
        }
        g::InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}

/// 处理 `WM_CTLCOLOREDIT/STATIC/BTN`。返回刷子句柄（同时把 HDC 的配色设好）。
pub fn ctl_color(msg: u32, wparam: usize, dark: bool) -> isize {
    let hdc = wparam as g::HDC;
    unsafe {
        g::SetBkMode(hdc, TRANSPARENT);
        match msg {
            g::WM_CTLCOLOREDIT => {
                if dark {
                    g::SetTextColor(hdc, DARK_FG);
                    g::SetBkColor(hdc, DARK_FIELD);
                    g::SetBkMode(hdc, 2 /* OPAQUE */);
                } else {
                    g::SetTextColor(hdc, 0);
                    g::SetBkColor(hdc, LIGHT_BG);
                    g::SetBkMode(hdc, 2);
                }
                field(dark) as isize
            }
            _ => {
                if dark {
                    g::SetTextColor(hdc, DARK_FG);
                } else {
                    g::SetTextColor(hdc, 0);
                }
                bg(dark) as g::HBRUSH as isize
            }
        }
    }
}

/// 擦背景：返回 1 表示已处理。浅色/深色都用同一把刷子，静态控件才不会显出方块。
pub fn erase_background(hwnd: HWND, wparam: usize, dark: bool) -> isize {
    let hdc = wparam as g::HDC;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        g::GetClientRect(hwnd, &mut rc);
        g::FillRect(hdc, &rc, bg(dark));
    }
    1
}
