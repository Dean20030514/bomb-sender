//! 面板用的 Win32 声明：窗口类、控件、字体、DPI、ListView。
//!
//! 与 `w32/ffi.rs` 一样手写 `extern "system"`，不引 `windows` crate。
//! 控件全部是系统自带类（EDIT/BUTTON/STATIC/msctls_progress32/SysListView32），
//! 所以体积代价接近零——这也是选原生控件而不是 egui/slint 的原因。
//!
//! 字体不写死字号：`SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS)` 取系统
//! 消息字体，跟随用户的缩放与"更改文本大小"设置（规划候选 8 第 1 步）。

#![allow(non_snake_case, non_camel_case_types)]
// 同 `w32/ffi.rs`：声明按 C API 成组保留，不逐个删未用项。
#![allow(dead_code)]

use std::ffi::c_void;

use super::super::w32::ffi::{HANDLE, HWND, MSG, POINT, RECT};

pub type HINSTANCE = *mut c_void;
pub type HMENU = *mut c_void;
pub type HICON = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HFONT = *mut c_void;
pub type HMODULE = *mut c_void;
pub type HDC = *mut c_void;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;

pub type WNDPROC =
    Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>;

#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: u32,
    pub style: u32,
    pub lpfnWndProc: WNDPROC,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: HICON,
    pub hCursor: HCURSOR,
    pub hbrBackground: HBRUSH,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
    pub hIconSm: HICON,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct INITCOMMONCONTROLSEX {
    pub dwSize: u32,
    pub dwICC: u32,
}

/// GDI 的 LOGFONTW。`lfFaceName` 是 32 个 UTF-16 码元。
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LOGFONTW {
    pub lfHeight: i32,
    pub lfWidth: i32,
    pub lfEscapement: i32,
    pub lfOrientation: i32,
    pub lfWeight: i32,
    pub lfItalic: u8,
    pub lfUnderline: u8,
    pub lfStrikeOut: u8,
    pub lfCharSet: u8,
    pub lfOutPrecision: u8,
    pub lfClipPrecision: u8,
    pub lfQuality: u8,
    pub lfPitchAndFamily: u8,
    pub lfFaceName: [u16; 32],
}

impl Default for LOGFONTW {
    fn default() -> Self {
        // 全 0 是合法的 LOGFONT（系统默认字体、默认字重）
        unsafe { std::mem::zeroed() }
    }
}

/// 系统度量：取的是"消息框字体"，也就是资源管理器/对话框用的那套。
///
/// 字段顺序按 commctrl/winuser.h 原样：`iPaddedBorderWidth` 在**末尾**（Vista+），
/// 整块 504 字节；少了这个字段就是 500 字节 —— 那是 XP 兼容尺寸，只能用 500 传给
/// SystemParametersInfoW 才会成功，所以两头都要照顾到。
#[repr(C)]
pub struct NONCLIENTMETRICSW {
    pub cbSize: u32,
    pub iBorderWidth: i32,
    pub iScrollWidth: i32,
    pub iScrollHeight: i32,
    pub iCaptionWidth: i32,
    pub iCaptionHeight: i32,
    pub lfCaptionFont: LOGFONTW,
    pub iSmCaptionWidth: i32,
    pub iSmCaptionHeight: i32,
    pub lfSmCaptionFont: LOGFONTW,
    pub iMenuWidth: i32,
    pub iMenuHeight: i32,
    pub lfMenuFont: LOGFONTW,
    pub lfStatusFont: LOGFONTW,
    pub lfMessageFont: LOGFONTW,
    pub iPaddedBorderWidth: i32,
}

const _: () = assert!(std::mem::size_of::<LOGFONTW>() == 92);
const _: () = assert!(std::mem::size_of::<NONCLIENTMETRICSW>() == 504);

impl Default for NONCLIENTMETRICSW {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

/// ListView 列（REPORT 模式）。字段顺序必须与 commctrl.h 的 LVCOLUMNW 一致。
#[repr(C)]
pub struct LVCOLUMNW {
    pub mask: u32,
    pub fmt: i32,
    pub cx: i32,
    pub pszText: *mut u16,
    pub cchTextMax: i32,
    pub iSubItem: i32,
    pub iImage: i32,
    pub iOrder: i32,
    pub cxMin: i32,
    pub cxDefault: i32,
    pub cxIdeal: i32,
}

impl Default for LVCOLUMNW {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

/// ListView 项。64 位下 `lParam` 是 8 字节，编译器会在 stateMask 后插 4 字节 padding。
#[repr(C)]
pub struct LVITEMW {
    pub mask: u32,
    pub iItem: i32,
    pub iSubItem: i32,
    pub state: u32,
    pub stateMask: u32,
    pub pszText: *mut u16,
    pub cchTextMax: i32,
    pub iImage: i32,
    pub lParam: isize,
    pub iIndent: i32,
    pub iGroupId: i32,
    pub cColumns: u32,
    pub puColumns: *mut u32,
    pub piColFmt: *mut i32,
    pub iGroup: i32,
}

impl Default for LVITEMW {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub struct NMHDR {
    pub hwndFrom: HWND,
    pub idFrom: usize,
    pub code: u32,
}

/// 托盘图标 GUID 槽位（本程序不用 GUID 识别，但结构里必须留出这块）。
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

pub type HICON_T = *mut c_void;
pub type HMONITOR = *mut c_void;

/// `NOTIFYICONDATAW`（shellapi.h）。cbSize 要给 sizeof，否则老 shell 按 V1 解释。
#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: u32,
    pub hWnd: HWND,
    pub uID: u32,
    pub uFlags: u32,
    pub uCallbackMessage: u32,
    pub hIcon: HICON,
    pub szTip: [u16; 128],
    pub dwState: u32,
    pub dwStateMask: u32,
    pub szInfo: [u16; 256],
    pub uTimeoutOrVersion: u32,
    pub szInfoTitle: [u16; 64],
    pub dwInfoFlags: u32,
    pub guidItem: GUID,
    pub hBalloonIcon: HICON,
}

impl Default for NOTIFYICONDATAW {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct MONITORINFO {
    pub cbSize: u32,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: u32,
}

const _: () = assert!(std::mem::size_of::<NOTIFYICONDATAW>() == 976);
const _: () = assert!(std::mem::size_of::<MONITORINFO>() == 40);

// ---- 托盘 ----
pub const NIM_ADD: u32 = 0;
pub const NIM_MODIFY: u32 = 1;
pub const NIM_DELETE: u32 = 2;
pub const NIM_SETVERSION: u32 = 4;
pub const NIF_MESSAGE: u32 = 1;
pub const NIF_ICON: u32 = 2;
pub const NIF_TIP: u32 = 4;
pub const NOTIFYICON_VERSION_4: u32 = 4; // 新版回调语义：lParam 低字是鼠标消息

pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_LBUTTONDBLCLK: u32 = 0x0203;
pub const WM_RBUTTONUP: u32 = 0x0205;

pub const MF_STRING: u32 = 0x0000;
pub const TPM_RETURNCMD: u32 = 0x0100;
pub const TPM_RIGHTBUTTON: u32 = 0x0002;

pub const MONITOR_DEFAULTTONEAREST: u32 = 2;

/// `DWMWA_USE_IMMERSIVE_DARK_MODE`：Win10 18985 之前是 19，之后是 20，两个都试。
pub const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
pub const DWMWA_USE_IMMERSIVE_DARK_MODE_OLD: u32 = 19;

pub const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
pub const RRF_RT_REG_DWORD: u32 = 0x0000_0010;

// ---- 窗口消息 ----
pub const WM_CREATE: u32 = 0x0001;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASEBKGND: u32 = 0x0014;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_SETFONT: u32 = 0x0030;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_NOTIFY: u32 = 0x004E;
pub const WM_APP: u32 = 0x8000;
pub const WM_GETTEXT: u32 = 0x000D;
pub const WM_GETTEXTLENGTH: u32 = 0x000E;
pub const WM_SETTEXT: u32 = 0x000C;
pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_SETREDRAW: u32 = 0x000B;
pub const WM_CTLCOLORSTATIC: u32 = 0x0138;
pub const WM_CTLCOLOREDIT: u32 = 0x0133;
pub const WM_CTLCOLORBTN: u32 = 0x0135;

// ---- 控件消息 ----
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_REPLACESEL: u32 = 0x00C2;
pub const EM_SETLIMITTEXT: u32 = 0x00C5;
pub const EM_SETMARGINS: u32 = 0x00D3;
pub const PBM_SETRANGE32: u32 = 0x0406;
pub const PBM_SETPOS: u32 = 0x0402;
pub const PBM_SETSTATE: u32 = 0x0410;
pub const PBM_SETBARCOLOR: u32 = 0x0409;
pub const PBM_SETBKCOLOR: u32 = 0x2001;

// ---- ListView ----
pub const LVM_FIRST: u32 = 0x1000;
pub const LVM_SETBKCOLOR: u32 = LVM_FIRST + 1;
pub const LVM_GETHEADER: u32 = LVM_FIRST + 31;
pub const LVM_SETTEXTCOLOR: u32 = LVM_FIRST + 36;
pub const LVM_SETTEXTBKCOLOR: u32 = LVM_FIRST + 38;
pub const LVM_DELETEALLITEMS: u32 = LVM_FIRST + 9;
pub const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = LVM_FIRST + 54;
pub const LVM_INSERTITEMW: u32 = LVM_FIRST + 77;
pub const LVM_INSERTCOLUMNW: u32 = LVM_FIRST + 97;
pub const LVM_SETITEMTEXTW: u32 = LVM_FIRST + 116;
pub const LVM_ENSUREVISIBLE: u32 = LVM_FIRST + 19;
pub const LVM_SETITEMCOUNT: u32 = LVM_FIRST + 47;
pub const LVS_REPORT: u32 = 0x0001;
pub const LVS_SINGLESEL: u32 = 0x0004;
pub const LVS_SHOWSELALWAYS: u32 = 0x0008;
pub const LVS_EX_FULLROWSELECT: u32 = 0x0000_0020;
pub const LVS_EX_DOUBLEBUFFER: u32 = 0x0001_0000;
pub const LVCF_FMT: u32 = 0x0001;
pub const LVCF_WIDTH: u32 = 0x0002;
pub const LVCF_TEXT: u32 = 0x0004;
pub const LVCF_SUBITEM: u32 = 0x0008;
pub const LVIF_TEXT: u32 = 0x0001;
pub const LVIF_PARAM: u32 = 0x0004;
pub const LVSICF_NOINVALIDATEALL: u32 = 0x0001;
pub const LVSICF_NOSCROLL: u32 = 0x0002;
pub const LVIR_BOUNDS: i32 = 0;

// ---- 样式 ----
pub const WS_OVERLAPPED: u32 = 0x0000_0000;
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
pub const ES_LEFT: u32 = 0x0000;
pub const ES_MULTILINE: u32 = 0x0004;
pub const ES_AUTOVSCROLL: u32 = 0x0040;
pub const ES_READONLY: u32 = 0x0800;
pub const BS_PUSHBUTTON: u32 = 0x0000;
pub const BS_DEFPUSHBUTTON: u32 = 0x0001;
pub const BS_AUTOCHECKBOX: u32 = 0x0003;
pub const BS_GROUPBOX: u32 = 0x0007;
pub const SS_LEFT: u32 = 0x0000;
pub const SS_NOPREFIX: u32 = 0x0080;
pub const PBS_SMOOTH: u32 = 0x0001;

pub const SW_HIDE: i32 = 0;
pub const SW_SHOW: i32 = 5;
pub const SW_RESTORE: i32 = 9;

pub const GWLP_USERDATA: i32 = -21;
pub const ICC_PROGRESS_CLASS: u32 = 0x0000_0020;
pub const ICC_LISTVIEW_CLASSES: u32 = 0x0000_0001;

pub const COLOR_WINDOW: i32 = 5;
pub const COLOR_BTNFACE: i32 = 15;
pub const DEFAULT_CHARSET: u32 = 1;
pub const CLEARTYPE_QUALITY: u32 = 5;
pub const FW_NORMAL: i32 = 400;
pub const FW_SEMIBOLD: i32 = 600;
pub const IDC_ARROW: *const u16 = 32512 as *const u16;

pub const EC_LEFTMARGIN: u32 = 0x0001;
pub const EC_RIGHTMARGIN: u32 = 0x0002;

pub const SPI_GETNONCLIENTMETRICS: u32 = 0x0029;
pub const IMAGE_ICON: u32 = 1;
pub const LR_SHARED: u32 = 0x0000_8000;
pub const LR_DEFAULTSIZE: u32 = 0x0000_0040;
pub const SM_CXSMICON: i32 = 49;
pub const SM_CYSMICON: i32 = 50;

/// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`
pub const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: *mut c_void = -4isize as *mut c_void;

/// `MAKEINTRESOURCEW(id)`
pub fn make_int_resource(id: usize) -> *const u16 {
    id as *const u16
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> HMODULE;
    pub fn LoadLibraryW(name: *const u16) -> HMODULE;
    pub fn GetProcAddress(module: HMODULE, name: *const u8) -> *mut c_void;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    pub fn InitCommonControlsEx(picce: *const INITCOMMONCONTROLSEX) -> i32;
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    /// 让系统控件用当前视觉主题绘制；第二个参数给 "Explorer" 就是资源管理器那套。
    pub fn SetWindowTheme(hwnd: HWND, pszSubAppName: *const u16, pszSubIdList: *const u16) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub fn CreateFontW(
        cHeight: i32,
        cWidth: i32,
        cEscapement: i32,
        cOrientation: i32,
        cWeight: i32,
        bItalic: u32,
        bUnderline: u32,
        bStrikeOut: u32,
        iCharSet: u32,
        iOutPrecision: u32,
        iClipPrecision: u32,
        iQuality: u32,
        iPitchAndFamily: u32,
        pszFaceName: *const u16,
    ) -> HFONT;
    pub fn CreateFontIndirectW(lf: *const LOGFONTW) -> HFONT;
    pub fn CreateSolidBrush(color: u32) -> HBRUSH;
    pub fn DeleteObject(ho: HANDLE) -> i32;
    pub fn GetStockObject(index: i32) -> HANDLE;
    pub fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    pub fn SetBkColor(hdc: HDC, color: u32) -> u32;
    pub fn FillRect(hdc: HDC, rect: *const RECT, brush: HBRUSH) -> i32;
    pub fn SetTextColor(hdc: HDC, color: u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub fn RegisterClassExW(wc: *const WNDCLASSEXW) -> u16;
    pub fn FindWindowW(class: *const u16, name: *const u16) -> HWND;
    pub fn CreateWindowExW(
        dwexstyle: u32,
        lpclassname: *const u16,
        lpwindowname: *const u16,
        dwstyle: u32,
        x: i32,
        y: i32,
        nwidth: i32,
        nheight: i32,
        hwndparent: HWND,
        hmenu: HMENU,
        hinstance: HINSTANCE,
        lpparam: *mut c_void,
    ) -> HWND;
    pub fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    pub fn ShowWindow(hwnd: HWND, ncmdshow: i32) -> i32;
    pub fn UpdateWindow(hwnd: HWND) -> i32;
    pub fn DestroyWindow(hwnd: HWND) -> i32;
    pub fn PostQuitMessage(nexitcode: i32);
    pub fn GetMessageW(lpmsg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(lpmsg: *const MSG) -> i32;
    pub fn DispatchMessageW(lpmsg: *const MSG) -> LRESULT;
    pub fn IsDialogMessageW(hdlg: HWND, lpmsg: *mut MSG) -> i32;
    pub fn SendMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    pub fn PostMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> i32;
    pub fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
    pub fn GetWindowTextW(hwnd: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    pub fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
    pub fn SetFocus(hwnd: HWND) -> HWND;
    pub fn MoveWindow(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, repaint: i32) -> i32;
    pub fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: i32, exstyle: u32) -> i32;
    pub fn SetThreadDpiAwarenessContext(ctx: *mut c_void) -> *mut c_void;
    pub fn GetDpiForWindow(hwnd: HWND) -> u32;
    pub fn LoadCursorW(hinstance: HINSTANCE, name: *const u16) -> HCURSOR;
    pub fn LoadIconW(hinstance: HINSTANCE, name: *const u16) -> HICON;
    pub fn LoadImageW(
        hinst: HINSTANCE,
        name: *const u16,
        r#type: u32,
        cx: i32,
        cy: i32,
        fuload: u32,
    ) -> HANDLE;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, utype: u32) -> i32;
    pub fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    pub fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    pub fn SetWindowPos(
        hwnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    pub fn SystemParametersInfoForDpi(
        uiaction: u32,
        uiparam: u32,
        pvparam: *mut c_void,
        fwinini: u32,
        dpi: u32,
    ) -> i32;
    pub fn SystemParametersInfoW(
        uiaction: u32,
        uiparam: u32,
        pvparam: *mut c_void,
        fwinini: u32,
    ) -> i32;
    pub fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: i32) -> i32;
    pub fn SetTimer(hwnd: HWND, id: usize, elapse: u32, proc: usize) -> usize;
    pub fn KillTimer(hwnd: HWND, id: usize) -> i32;
    pub fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub fn IsIconic(hwnd: HWND) -> i32;
    pub fn SetForegroundWindow(hwnd: HWND) -> i32;
    pub fn GetCursorPos(pt: *mut POINT) -> i32;
    pub fn MonitorFromWindow(hwnd: HWND, flags: u32) -> HMONITOR;
    pub fn GetMonitorInfoW(mon: HMONITOR, info: *mut MONITORINFO) -> i32;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn DestroyMenu(menu: HMENU) -> i32;
    pub fn AppendMenuW(menu: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(
        menu: HMENU,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    pub fn Shell_NotifyIconW(message: u32, data: *mut NOTIFYICONDATAW) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    pub fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, value: *const c_void, size: u32) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    pub fn RegGetValueW(
        hkey: isize,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        ty: *mut u32,
        data: *mut c_void,
        cb: *mut u32,
    ) -> i32;
}

pub const SWP_NOZORDER: u32 = 0x0004;
pub const SWP_NOMOVE: u32 = 0x0002;
pub const SWP_NOSIZE: u32 = 0x0001;
pub const SWP_NOACTIVATE: u32 = 0x0010;

// 结构布局是"错了就静默写坏内存"的那类错误，用编译期断言钉住。
// 注意 LVITEMW 是 88 字节而不是 96：`iImage` 之后 `lParam` 只要 8 字节对齐，
// 从 36 pad 到 40，不是 48。
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<LVCOLUMNW>() == 56);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<LVITEMW>() == 88);
const _: () = assert!(std::mem::size_of::<NMHDR>() == 24);
