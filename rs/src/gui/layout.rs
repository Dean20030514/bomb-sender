//! 面板布局：DPI 缩放、系统字体、控件创建、折叠与窗口尺寸。
//!
//! 从 `gui/mod.rs` 拆出来（v3.4）。子模块可以访问父模块的私有项，
//! 所以这里用 `use super::*` 拿到 `ui()`、`hwnd_of()`、`g` 等。

use super::*;

// ---------- 布局 ----------

pub(super) struct Lay {
    pub(super) dpi: i32,
}

impl Lay {
    pub(super) fn s(&self, v: i32) -> i32 {
        (v as f64 * self.dpi as f64 / 96.0).round() as i32
    }
}

fn mul_div(n: i32, num: i32, den: i32) -> i32 {
    if den == 0 {
        return n;
    }
    ((n as i64 * num as i64 + (den as i64 / 2)) / den as i64) as i32
}

fn set_face(lf: &mut g::LOGFONTW, face: &str) {
    let mut i = 0usize;
    for ch in face.encode_utf16() {
        if i >= lf.lfFaceName.len() - 1 {
            break;
        }
        lf.lfFaceName[i] = ch;
        i += 1;
    }
    lf.lfFaceName[i] = 0;
}

/// 取系统消息字体；失败时回落到系统 96dpi 度量再按当前 dpi 缩放。
fn system_logfont(dpi: i32) -> g::LOGFONTW {
    let mut ncm = g::NONCLIENTMETRICSW::default();
    ncm.cbSize = std::mem::size_of::<g::NONCLIENTMETRICSW>() as u32;
    let ok = unsafe {
        g::SystemParametersInfoForDpi(
            g::SPI_GETNONCLIENTMETRICS,
            ncm.cbSize,
            &mut ncm as *mut _ as *mut c_void,
            0,
            dpi as u32,
        )
    };
    if ok != 0 {
        return ncm.lfMessageFont;
    }
    let mut m = g::NONCLIENTMETRICSW::default();
    m.cbSize = std::mem::size_of::<g::NONCLIENTMETRICSW>() as u32;
    let ok2 = unsafe {
        g::SystemParametersInfoW(
            g::SPI_GETNONCLIENTMETRICS,
            m.cbSize,
            &mut m as *mut _ as *mut c_void,
            0,
        )
    };
    if ok2 != 0 {
        let mut lf = m.lfMessageFont;
        lf.lfHeight = mul_div(lf.lfHeight, dpi, 96);
        lf.lfWidth = mul_div(lf.lfWidth, dpi, 96);
        return lf;
    }
    let mut lf = g::LOGFONTW::default();
    lf.lfHeight = -mul_div(12, dpi, 96);
    lf.lfWeight = g::FW_NORMAL;
    lf.lfCharSet = g::DEFAULT_CHARSET as u8;
    lf.lfQuality = g::CLEARTYPE_QUALITY as u8;
    set_face(&mut lf, "Microsoft YaHei UI");
    lf
}

pub(super) fn make_fonts(dpi: i32) -> (g::HFONT, g::HFONT, g::HFONT) {
    let base = system_logfont(dpi);
    let normal = unsafe { g::CreateFontIndirectW(&base) };
    let mut bold_lf = base;
    bold_lf.lfWeight = 700;
    let bold = unsafe { g::CreateFontIndirectW(&bold_lf) };
    let mut mono_lf = base;
    mono_lf.lfPitchAndFamily = 0x31; // FF_MODERN | FIXED_PITCH
    set_face(&mut mono_lf, "Consolas");
    let mono = unsafe { g::CreateFontIndirectW(&mono_lf) };
    (normal, bold, mono)
}

pub(super) fn create_controls(parent: HWND, fonts: (g::HFONT, g::HFONT, g::HFONT), lay: &Lay) {
    let normal = fonts.0;
    let bold = fonts.1;
    let mono = fonts.2;
    // 控件句柄表用 RefCell 装：几个小闭包（mk/edit/label）都要往里塞，
    // 用 &mut 捕获会互相借用到编译不过。
    let map: std::cell::RefCell<HashMap<i32, isize>> = std::cell::RefCell::new(HashMap::new());
    let inst = unsafe { g::GetModuleHandleW(std::ptr::null()) };
    let explorer = crate::w32::ffi::wide("Explorer");

    let mk = |class: &str,
              text: &str,
              style: u32,
              ex: u32,
              x: i32,
              y: i32,
              w: i32,
              h: i32,
              id: i32,
              font: g::HFONT|
     -> HWND {
        let cls = crate::w32::ffi::wide(class);
        let txt = crate::w32::ffi::wide(text);
        let hwnd = unsafe {
            g::CreateWindowExW(
                ex,
                cls.as_ptr(),
                txt.as_ptr(),
                g::WS_CHILD | g::WS_VISIBLE | style,
                lay.s(x),
                lay.s(y),
                lay.s(w),
                lay.s(h),
                parent,
                id as g::HMENU,
                inst,
                std::ptr::null_mut(),
            )
        };
        unsafe { g::SendMessageW(hwnd, g::WM_SETFONT, font as usize, 1) };
        map.borrow_mut().insert(id, hwnd as isize);
        hwnd
    };

    // 编辑框统一：有焦点框、有内边距、走 Explorer 主题（否则是 3D 凹槽）
    let edit_style = g::WS_BORDER | g::WS_TABSTOP | 0x0080 /* ES_AUTOHSCROLL */;
    let edit = |text: &str, x: i32, y: i32, w: i32, h: i32, id: i32| -> HWND {
        let h = mk("EDIT", text, edit_style, 0, x, y, w, h, id, normal);
        unsafe {
            let pad = lay.s(5) as isize;
            g::SendMessageW(
                h,
                g::EM_SETMARGINS,
                (g::EC_LEFTMARGIN | g::EC_RIGHTMARGIN) as usize,
                (pad << 16) | pad,
            );
            g::SetWindowTheme(h, explorer.as_ptr(), std::ptr::null());
        }
        h
    };
    let label = |text: &str, x: i32, y: i32, w: i32, h: i32| {
        mk("STATIC", text, g::SS_LEFT | g::SS_NOPREFIX, 0, x, y, w, h, 0, normal);
    };

    // 目标
    mk(
        "BUTTON",
        "目标",
        g::BS_GROUPBOX,
        0,
        12,
        8,
        616,
        58,
        0,
        normal,
    );
    label("客户端", 22, 26, 44, 20);
    edit("", 68, 24, 120, 24, ID_TARGET);
    label("会话名", 200, 26, 48, 20);
    edit("", 250, 24, 170, 24, ID_TITLE);
    mk(
        "BUTTON",
        "取当前会话",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        426,
        24,
        96,
        24,
        ID_PICK,
        normal,
    );
    label("留空=不校验会话", 528, 26, 96, 20);

    // 内容
    mk("BUTTON", "内容", g::BS_GROUPBOX, 0, 12, 72, 616, 96, 0, normal);
    let content = mk(
        "EDIT",
        "",
        g::WS_BORDER
            | g::WS_TABSTOP
            | g::WS_VSCROLL
            | g::ES_MULTILINE
            | g::ES_AUTOVSCROLL
            | 0x1000, // ES_WANTRETURN：回车换行，不被 IsDialogMessage 吃掉
        0,
        22,
        88,
        596,
        72,
        ID_CONTENT,
        normal,
    );
    unsafe {
        g::SendMessageW(content, g::EM_SETLIMITTEXT, 0x7FFF_FFFE, 0);
        g::SetWindowTheme(content, explorer.as_ptr(), std::ptr::null());
    }

    // 节奏
    mk("BUTTON", "节奏", g::BS_GROUPBOX, 0, 12, 174, 616, 70, 0, normal);
    label("条数", 22, 192, 32, 20);
    edit("", 58, 190, 56, 24, ID_COUNT);
    label("间隔秒", 126, 192, 48, 20);
    edit("", 176, 190, 56, 24, ID_DELAY);
    label("抖动秒", 244, 192, 48, 20);
    edit("", 294, 190, 56, 24, ID_JITTER);
    label("倒计时", 362, 192, 48, 20);
    edit("", 412, 190, 56, 24, ID_COUNTDOWN);
    label("发送键", 22, 218, 48, 20);
    edit("", 74, 216, 90, 24, ID_KEY);
    label("变异", 176, 218, 32, 20);
    edit("", 212, 216, 70, 24, ID_VARY);
    label("none / space / zwj / both", 292, 218, 220, 20);

    // 护栏
    mk("BUTTON", "护栏", g::BS_GROUPBOX, 0, 12, 250, 616, 70, 0, normal);
    mk(
        "BUTTON",
        "按行拆分",
        g::BS_AUTOCHECKBOX | g::WS_TABSTOP,
        0,
        22,
        264,
        96,
        22,
        ID_SPLIT,
        normal,
    );
    mk(
        "BUTTON",
        "结束恢复剪贴板",
        g::BS_AUTOCHECKBOX | g::WS_TABSTOP,
        0,
        126,
        264,
        130,
        22,
        ID_RESTORE,
        normal,
    );
    mk(
        "BUTTON",
        "首条后暂停确认",
        g::BS_AUTOCHECKBOX | g::WS_TABSTOP,
        0,
        266,
        264,
        140,
        22,
        ID_VERIFY,
        normal,
    );
    mk(
        "BUTTON",
        "深色",
        g::BS_AUTOCHECKBOX | g::WS_TABSTOP,
        0,
        420,
        264,
        70,
        22,
        ID_DARK,
        normal,
    );
    mk(
        "STATIC",
        "限流：读取中…",
        g::SS_LEFT | g::SS_NOPREFIX,
        0,
        146,
        294,
        470,
        20,
        ID_LIMITS,
        normal,
    );
    label("档位", 22, 294, 32, 20);
    edit("", 58, 292, 80, 24, ID_PRESET);

    // 批量（可折叠：默认收起，展开时窗口自动长高）
    mk(
        "BUTTON",
        "批量（可选）",
        g::BS_GROUPBOX,
        0,
        12,
        326,
        616,
        126,
        ID_BATCH_BOX,
        normal,
    );
    mk(
        "BUTTON",
        "批量 ▾",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        562,
        330,
        62,
        18,
        ID_BATCH_TOGGLE,
        normal,
    );
    mk(
        "STATIC",
        "联系人列表",
        g::SS_LEFT | g::SS_NOPREFIX,
        0,
        22,
        342,
        72,
        20,
        ID_BATCH_HINT,
        normal,
    );
    edit("", 98, 340, 290, 24, ID_SOURCE);
    mk(
        "BUTTON",
        "载入",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        396,
        338,
        64,
        26,
        ID_LOAD,
        normal,
    );
    mk(
        "BUTTON",
        "重试失败",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        468,
        338,
        88,
        26,
        ID_RETRY,
        normal,
    );
    // 「留空=单发」不再单独占一行提示：空列表就是单发，展开状态下按钮已说明。

    let lv = mk(
        "SysListView32",
        "",
        g::LVS_REPORT | g::LVS_SINGLESEL | g::LVS_SHOWSELALWAYS | g::WS_TABSTOP,
        g::WS_EX_CLIENTEDGE,
        22,
        372,
        596,
        72,
        ID_LIST,
        normal,
    );
    unsafe {
        g::SendMessageW(
            lv,
            g::LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            (g::LVS_EX_FULLROWSELECT | g::LVS_EX_DOUBLEBUFFER) as isize,
        );
        g::SetWindowTheme(lv, explorer.as_ptr(), std::ptr::null());
    }
    let cols: [(&str, i32, i32); 3] = [("姓名", 300, 0), ("状态", 150, 1), ("条数", 90, 2)];
    for (title, cx, sub) in cols {
        let mut w = crate::w32::ffi::wide(title);
        let mut col = g::LVCOLUMNW {
            mask: g::LVCF_FMT | g::LVCF_WIDTH | g::LVCF_TEXT | g::LVCF_SUBITEM,
            fmt: 0,
            cx: lay.s(cx),
            pszText: w.as_mut_ptr(),
            cchTextMax: 0,
            iSubItem: sub,
            ..Default::default()
        };
        unsafe {
            g::SendMessageW(lv, g::LVM_INSERTCOLUMNW, sub as usize, &mut col as *mut _ as isize);
        }
    }

    // 动作区
    let start = mk(
        "BUTTON",
        "开始",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        22,
        460,
        108,
        34,
        ID_START,
        bold,
    );
    let _ = start;
    let stop = mk(
        "BUTTON",
        "停止",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        140,
        460,
        100,
        34,
        ID_STOP,
        normal,
    );
    unsafe { g::EnableWindow(stop, 0) };
    mk(
        "BUTTON",
        "预览",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        250,
        460,
        90,
        34,
        ID_PREVIEW,
        normal,
    );
    mk(
        "BUTTON",
        "试发一条",
        g::BS_PUSHBUTTON | g::WS_TABSTOP,
        0,
        352,
        460,
        92,
        34,
        ID_TRY,
        normal,
    );
    mk(
        "STATIC",
        "中止：F12 / 鼠标甩左上角",
        g::SS_LEFT | g::SS_NOPREFIX,
        0,
        452,
        462,
        172,
        20,
        ID_ABORT_HINT,
        normal,
    );

    mk(
        "msctls_progress32",
        "",
        g::PBS_SMOOTH,
        0,
        22,
        502,
        596,
        16,
        ID_PROGRESS,
        normal,
    );
    mk(
        "STATIC",
        "待机",
        g::SS_LEFT | g::SS_NOPREFIX,
        0,
        22,
        524,
        300,
        20,
        ID_STATUS,
        normal,
    );
    mk(
        "STATIC",
        "前台：—",
        g::SS_LEFT | g::SS_NOPREFIX,
        0,
        326,
        524,
        292,
        20,
        ID_FRONT,
        normal,
    );
    let log = mk(
        "EDIT",
        "",
        g::WS_BORDER
            | g::WS_VSCROLL
            | g::ES_MULTILINE
            | g::ES_AUTOVSCROLL
            | g::ES_READONLY
            | 0x1000,
        0,
        22,
        548,
        596,
        76,
        ID_LOG,
        mono,
    );
    unsafe {
        g::SetWindowTheme(log, explorer.as_ptr(), std::ptr::null());
    }
    mk(
        "STATIC",
        "面板上的参数会写回 sender_config.json；日志、配置都在 exe 同目录。",
        g::SS_LEFT | g::SS_NOPREFIX,
        0,
        22,
        628,
        596,
        20,
        ID_HINT,
        normal,
    );

    if let Ok(mut guard) = ui().lock() {
        guard.ctl.extend(map.into_inner());
    }
}

// ---------- 折叠布局 ----------

pub(super) const CLIENT_W: i32 = 640;
pub(super) const CLIENT_H: i32 = 652;
pub(super) const BATCH_H_OPEN: i32 = 126;
pub(super) const BATCH_H_CLOSED: i32 = 26;
pub(super) const WINDOW_STYLE: u32 = g::WS_CAPTION | g::WS_SYSMENU | g::WS_MINIMIZEBOX;

struct Slot {
    id: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// 批量区下面的控件：收起时整体上移 100（= 126 - 26）。
const LOWER: [Slot; 10] = [
    Slot { id: ID_START, x: 22, y: 460, w: 108, h: 34 },
    Slot { id: ID_STOP, x: 140, y: 460, w: 100, h: 34 },
    Slot { id: ID_PREVIEW, x: 250, y: 460, w: 90, h: 34 },
    Slot { id: ID_TRY, x: 352, y: 460, w: 92, h: 34 },
    Slot { id: ID_ABORT_HINT, x: 452, y: 462, w: 172, h: 20 },
    Slot { id: ID_PROGRESS, x: 22, y: 502, w: 596, h: 16 },
    Slot { id: ID_STATUS, x: 22, y: 524, w: 300, h: 20 },
    Slot { id: ID_FRONT, x: 326, y: 524, w: 292, h: 20 },
    Slot { id: ID_LOG, x: 22, y: 548, w: 596, h: 76 },
    Slot { id: ID_HINT, x: 22, y: 628, w: 596, h: 20 },
];

/// 按 `batch_open` 摆放下半个面板并同步窗口高度（左上角不动）。
pub(super) fn apply_layout() {
    let (open, dpi) = {
        let u = ui().lock().unwrap();
        (u.batch_open, u.dpi)
    };
    let lay = Lay { dpi };
    let dy = if open { 0 } else { -(BATCH_H_OPEN - BATCH_H_CLOSED) };
    unsafe {
        let box_h = if open { BATCH_H_OPEN } else { BATCH_H_CLOSED };
        g::SetWindowPos(
            hwnd_of(ID_BATCH_BOX),
            std::ptr::null_mut(),
            0,
            0,
            lay.s(616),
            lay.s(box_h),
            g::SWP_NOMOVE | g::SWP_NOZORDER | g::SWP_NOACTIVATE,
        );
        for id in [ID_SOURCE, ID_LOAD, ID_RETRY, ID_LIST, ID_BATCH_HINT] {
            g::ShowWindow(hwnd_of(id), if open { g::SW_SHOW } else { g::SW_HIDE });
        }
        let caption = crate::w32::ffi::wide(if open { "收起" } else { "批量" });
        g::SetWindowTextW(hwnd_of(ID_BATCH_TOGGLE), caption.as_ptr());

        for s in LOWER {
            let h = hwnd_of(s.id);
            if h.is_null() {
                continue;
            }
            g::MoveWindow(h, lay.s(s.x), lay.s(s.y + dy), lay.s(s.w), lay.s(s.h), 1);
        }

        let mut wr: crate::w32::ffi::RECT = std::mem::zeroed();
        g::GetWindowRect(main_hwnd(), &mut wr);
        let mut rc = crate::w32::ffi::RECT {
            left: 0,
            top: 0,
            right: lay.s(CLIENT_W),
            bottom: lay.s(CLIENT_H + dy),
        };
        g::AdjustWindowRectEx(&mut rc, WINDOW_STYLE, 0, 0);
        g::SetWindowPos(
            main_hwnd(),
            std::ptr::null_mut(),
            wr.left,
            wr.top,
            rc.right - rc.left,
            rc.bottom - rc.top,
            g::SWP_NOZORDER | g::SWP_NOACTIVATE,
        );
    }
}

pub(super) fn toggle_batch() {
    {
        let mut u = ui().lock().unwrap();
        u.batch_open = !u.batch_open;
    }
    apply_layout();
    save_ui_state();
    refresh_limits();
}

pub(super) fn set_dark(on: bool) {
    {
        let mut u = ui().lock().unwrap();
        u.dark = on;
        u.dark_manual = true;
    }
    theme::set_app_mode(on);
    theme::apply(main_hwnd(), on);
    save_ui_state();
}
