//! 原生 Win32 面板：把"目标 → 内容 → 节奏 → 开始/停止 → 进度 → 日志"搬到 Rust 版。
//!
//! 为什么手写而不是 egui/slint：这个程序的卖点是"1.5 MB 单 exe 拖到别的机器就能跑"。
//! egui 最小 2.5 MB 起、slint 2.6 MB 起，还要带 winit/字体；系统自带控件几乎不增加体积。
//! 代价是布局要手算、控件消息要自己接——都在 `ffi_gui.rs` + 本文件里。
//!
//! 线程模型：UI 线程只跑消息循环，发送在工作线程里跑；工作线程通过
//! `PostMessageW`（`WM_APP+n`）把进度、日志、批量事件送回 UI 线程，
//! 绝不在工作线程里摸控件。
//!
//! 外观（规划候选 8）：manifest 把 comctl32 拉到 v6（否则按钮/进度条是 Win95 样子），
//! 字体取 `SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS)` 的系统消息字体，
//! 控件按 DPI 缩放，分组框把信息分层。

mod ffi_gui;
mod layout;
mod theme;
mod tray;
mod uistate;

use layout::{
    apply_layout, create_controls, make_fonts, set_dark, toggle_batch, Lay, BATCH_H_CLOSED,
    BATCH_H_OPEN, CLIENT_H, CLIENT_W, WINDOW_STYLE,
};

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::batch;
use crate::config::Config;
use crate::rate;
use crate::sender::Sender;
use crate::text;
use crate::w32;
use crate::w32::ffi::from_wide;
use crate::w32::ffi::HWND;

use ffi_gui as g;

// 控件 id
const ID_TARGET: i32 = 101;
const ID_TITLE: i32 = 102;
const ID_CONTENT: i32 = 103;
const ID_COUNT: i32 = 104;
const ID_DELAY: i32 = 105;
const ID_JITTER: i32 = 106;
const ID_COUNTDOWN: i32 = 107;
const ID_KEY: i32 = 108;
const ID_VARY: i32 = 109;
const ID_SPLIT: i32 = 110;
const ID_RESTORE: i32 = 111;
const ID_VERIFY: i32 = 112;
const ID_LIMITS: i32 = 113;
const ID_SOURCE: i32 = 114;
const ID_LOAD: i32 = 115;
const ID_RETRY: i32 = 116;
const ID_LIST: i32 = 117;
const ID_PRESET: i32 = 118;
const ID_BATCH_TOGGLE: i32 = 119;
const ID_START: i32 = 120;
const ID_STOP: i32 = 121;
const ID_PREVIEW: i32 = 122;
const ID_PROGRESS: i32 = 130;
const ID_STATUS: i32 = 131;
const ID_LOG: i32 = 132;
const ID_HINT: i32 = 133;
const ID_BATCH_BOX: i32 = 140;
const ID_BATCH_HINT: i32 = 141;
const ID_ABORT_HINT: i32 = 142;
const ID_DARK: i32 = 143;
const ID_PICK: i32 = 144;
const ID_TRY: i32 = 145;
const ID_FRONT: i32 = 146;

const WM_PROGRESS: u32 = g::WM_APP + 1;
const WM_LOG: u32 = g::WM_APP + 2;
const WM_DONE: u32 = g::WM_APP + 3;
const WM_BATCH: u32 = g::WM_APP + 4;
const WM_TICK: u32 = g::WM_APP + 5;
const TIMER_LIMITS: usize = 1;
const TIMER_FRONT: usize = 2;

struct Ui {
    ctl: HashMap<i32, isize>,
    stop: Arc<AtomicBool>,
    log: Arc<Mutex<String>>,
    log_shown: usize,
    events: Arc<Mutex<Vec<batch::Event>>>,
    names: Vec<String>,
    running: bool,
    close_pending: bool,
    dpi: i32,
    fonts: Vec<isize>,
    governor: Option<rate::RateGovernor>,
    /// 状态行右侧缓存：只有前台/焦点变了才重设文本，避免闪烁。
    front: String,
    dark: bool,
    dark_manual: bool,
    batch_open: bool,
    tray_ok: bool,
}

static UI: OnceLock<Mutex<Ui>> = OnceLock::new();
static MAIN: OnceLock<isize> = OnceLock::new();

fn main_hwnd() -> HWND {
    MAIN.get().map(|v| *v as HWND).unwrap_or(std::ptr::null_mut())
}

fn ui() -> &'static Mutex<Ui> {
    UI.get().expect("UI 状态未初始化")
}

fn hwnd_of(id: i32) -> HWND {
    ui().lock()
        .unwrap()
        .ctl
        .get(&id)
        .map(|v| *v as HWND)
        .unwrap_or(std::ptr::null_mut())
}

// ---------- 控件读写 ----------

fn get_text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    unsafe {
        let n = g::GetWindowTextLengthW(hwnd);
        if n <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (n + 1) as usize];
        let got = g::GetWindowTextW(hwnd, buf.as_mut_ptr(), n + 1);
        if got <= 0 {
            return String::new();
        }
        from_wide(&buf)
    }
}

fn set_text(hwnd: HWND, text: &str) {
    if hwnd.is_null() {
        return;
    }
    let w = crate::w32::ffi::wide(text);
    unsafe {
        g::SetWindowTextW(hwnd, w.as_ptr());
    }
}

fn checked(hwnd: HWND) -> bool {
    unsafe { g::SendMessageW(hwnd, 0x00F0 /* BM_GETCHECK */, 0, 0) == 1 }
}

fn log_push(log: &Arc<Mutex<String>>, line: &str) {
    if let Ok(mut s) = log.lock() {
        s.push_str(line);
        // EDIT 控件只认 CRLF：单个 \n 会被并成一行
        s.push_str("\r\n");
    }
}

/// 把日志缓冲区里新增的部分追加到只读日志框。
fn flush_log() {
    let (text, from) = {
        let guard = ui().lock().unwrap();
        let buf = guard.log.lock().map(|s| s.clone()).unwrap_or_default();
        (buf, guard.log_shown)
    };
    let hwnd = hwnd_of(ID_LOG);
    if hwnd.is_null() || text.len() <= from {
        return;
    }
    let fresh = &text[from..];
    unsafe {
        let len = g::SendMessageW(hwnd, g::WM_GETTEXTLENGTH, 0, 0);
        g::SendMessageW(hwnd, g::EM_SETSEL, len as usize, len as isize);
        let w = crate::w32::ffi::wide(fresh);
        g::SendMessageW(hwnd, g::EM_REPLACESEL, 0, w.as_ptr() as isize);
    }
    if let Ok(mut guard) = ui().lock() {
        guard.log_shown = text.len();
    }
}

fn set_status(text: &str) {
    set_text(hwnd_of(ID_STATUS), text);
}

fn set_progress(done: usize, total: usize) {
    let hwnd = hwnd_of(ID_PROGRESS);
    if hwnd.is_null() {
        return;
    }
    unsafe {
        g::SendMessageW(hwnd, g::PBM_SETPOS, done * 100 / total.max(1), 0);
    }
}

fn dark() -> bool {
    ui().lock().map(|u| u.dark).unwrap_or(false)
}

/// 前台/焦点实时状态：为什么不发，一眼能看到原因。
fn refresh_front() {
    if hwnd_of(ID_FRONT).is_null() {
        return;
    }
    let (title, pid) = w32::get_foreground_window();
    let text = if title.is_empty() && pid == 0 {
        "前台：—（桌面或锁屏）".to_string()
    } else {
        let fg = w32::process_name(pid);
        let focus_pid = w32::focus_owner_pid();
        let focus = if focus_pid == 0 || focus_pid == pid {
            "一致".to_string()
        } else {
            let name = w32::process_name(focus_pid);
            format!("{} ⚠", short_name(&name))
        };
        format!(
            "前台：{}（{}）｜焦点：{focus}",
            short_title(&title),
            short_name(&fg)
        )
    };
    if ui().lock().map(|u| u.front == text).unwrap_or(false) {
        return;
    }
    set_text(hwnd_of(ID_FRONT), &text);
    if let Ok(mut u) = ui().lock() {
        u.front = text;
    }
}

fn short_title(s: &str) -> String {
    let s = s.trim();
    let mut out: String = s.chars().take(10).collect();
    if s.chars().count() > 10 {
        out.push('…');
    }
    out
}

fn short_name(s: &str) -> String {
    let s = s.trim().trim_end_matches(".exe").to_lowercase();
    let mut out: String = s.chars().take(12).collect();
    if s.chars().count() > 12 {
        out.push('…');
    }
    if out.is_empty() { "?".into() } else { out }
}

fn save_ui_state() {
    let hwnd = main_hwnd();
    if hwnd.is_null() {
        return;
    }
    let mut r: crate::w32::ffi::RECT = unsafe { std::mem::zeroed() };
    unsafe { g::GetWindowRect(hwnd, &mut r) };
    let (dark, manual, open) = {
        let u = ui().lock().unwrap();
        (u.dark, u.dark_manual, u.batch_open)
    };
    uistate::save(&uistate::UiState {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
        dark,
        dark_manual: manual,
        batch_open: open,
    });
}

fn show_panel() {
    let hwnd = main_hwnd();
    if hwnd.is_null() {
        return;
    }
    reveal(hwnd);
}

fn reveal(hwnd: HWND) {
    unsafe {
        if g::IsIconic(hwnd) != 0 {
            g::ShowWindow(hwnd, g::SW_RESTORE);
        } else {
            g::ShowWindow(hwnd, g::SW_SHOW);
        }
        g::SetForegroundWindow(hwnd);
    }
}

/// 第二次启动时把已有面板叫到前台；没有面板就返回 false。
pub fn focus_existing() -> bool {
    let cls = crate::w32::ffi::wide("BombPanelV3");
    let hwnd = unsafe { g::FindWindowW(cls.as_ptr(), std::ptr::null()) };
    if hwnd.is_null() {
        return false;
    }
    reveal(hwnd);
    true
}

/// 找不到窗口时的兜底提示（不弹控制台）。
pub fn warn_already_running() {
    let text = crate::w32::ffi::wide(
        "轰炸已经在运行（可能在托盘里）。\n请在任务栏或托盘里找到它。",
    );
    let cap = crate::w32::ffi::wide(crate::APP_NAME);
    unsafe {
        g::MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            cap.as_ptr(),
            0x0000_0040, // MB_ICONINFORMATION
        );
    }
}

/// 恢复的窗口位置夹到当前显示器工作区内：拔掉副屏后不能跑到屏幕外。
fn clamp_to_work(x: i32, y: i32, w: i32, _h: i32) -> (i32, i32) {
    unsafe {
        let mon = g::MonitorFromWindow(main_hwnd(), g::MONITOR_DEFAULTTONEAREST);
        let mut mi = g::MONITORINFO {
            cbSize: std::mem::size_of::<g::MONITORINFO>() as u32,
            ..Default::default()
        };
        if mon.is_null() || g::GetMonitorInfoW(mon, &mut mi) == 0 {
            return (x.max(0), y.max(0));
        }
        let work = mi.rcWork;
        let x2 = x.max(work.left - w + 80).min(work.right - 80);
        let y2 = y.max(work.top).min(work.bottom - 40);
        (x2, y2)
    }
}

/// 限流状态行：短窗用量、冷却剩余、小时/24h 配额。
fn refresh_limits() {
    let text = {
        let mut guard = ui().lock().unwrap();
        match guard.governor.as_mut() {
            Some(gov) => {
                let cool = gov.cooldown_remaining();
                let mut s = gov.stats();
                if cool > 0.0 {
                    s.push_str(&format!("　⏸ 冷却还剩 {cool:.0} 秒"));
                }
                s
            }
            None => String::new(),
        }
    };
    if !text.is_empty() {
        set_text(hwnd_of(ID_LIMITS), &text);
    }
}

/// 短窗计数在没有运行时也要能看到：按当前界面的限流参数重建一次。
/// 这里不走 `validate()`——内容框还空着时也会失败，而这一步只需要档位与配额。
fn rebuild_governor() {
    if let Ok(cfg) = read_config_loose() {
        let gov = rate::for_config(&cfg);
        if let Ok(mut guard) = ui().lock() {
            guard.governor = Some(gov);
        }
        refresh_limits();
    }
}

// ---------- 开工 / 停止 ----------

fn read_config() -> Result<Config, String> {
    read_config_inner(true)
}

/// 不校验内容/条数，只把界面上的值读出来（刷新限流状态用）。
fn read_config_loose() -> Result<Config, String> {
    read_config_inner(false)
}

fn read_config_inner(strict: bool) -> Result<Config, String> {
    let mut cfg = crate::config::load();
    cfg.target = get_text(hwnd_of(ID_TARGET)).trim().to_string();
    cfg.title_contains = get_text(hwnd_of(ID_TITLE)).trim().to_string();
    cfg.content = get_text(hwnd_of(ID_CONTENT));
    cfg.press_key = get_text(hwnd_of(ID_KEY)).trim().to_lowercase();
    cfg.vary = get_text(hwnd_of(ID_VARY)).trim().to_lowercase();
    if cfg.vary.is_empty() {
        cfg.vary = "none".into();
    }
    let num = |id: i32, name: &str| -> Result<f64, String> {
        let raw = get_text(hwnd_of(id));
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(0.0);
        }
        raw.parse::<f64>()
            .map_err(|_| format!("{name} 不是数字：{raw:?}"))
    };
    cfg.count = num(ID_COUNT, "条数")?.max(1.0) as u32;
    cfg.delay = num(ID_DELAY, "间隔")?;
    cfg.jitter = num(ID_JITTER, "抖动")?;
    cfg.countdown = num(ID_COUNTDOWN, "倒计时")?;
    cfg.split_lines = checked(hwnd_of(ID_SPLIT));
    cfg.restore_clipboard = checked(hwnd_of(ID_RESTORE));
    cfg.verify_first = checked(hwnd_of(ID_VERIFY));
    let preset = get_text(hwnd_of(ID_PRESET)).trim().to_lowercase();
    if !preset.is_empty() {
        cfg.preset = preset;
    }
    cfg.skip_confirm = true; // 面板上点"开始"就是确认
    if strict {
        cfg.validate()?;
    }
    Ok(cfg)
}

fn batch_source() -> String {
    get_text(hwnd_of(ID_SOURCE)).trim().to_string()
}

/// 面板上的「开始」与「试发一条」共用一条启动路径。
fn on_start() {
    start_run(false);
}

fn on_try() {
    start_run(true);
}

/// 从当前前台窗口取会话名：只认独立聊天窗（`mmui::ChatSingleWindow`）。
/// 主窗口标题不含会话名，填进去会变成"必须匹配『微信』"的假校验。
fn on_pick() {
    let (title, _pid) = w32::get_foreground_window();
    let class = w32::window_class();
    if title.is_empty() {
        set_status("没有前台窗口，先打开要发的会话");
        return;
    }
    if w32::is_main_window(&title, &class) {
        set_status("前台是客户端主窗口（标题不含会话名）；双击会话开独立聊天窗再取");
        return;
    }
    let name = clean_chat_title(&title);
    if name.is_empty() {
        set_status("窗口标题是空的，取不到会话名");
        return;
    }
    set_text(hwnd_of(ID_TITLE), &name);
    set_status(&format!("已填入会话名：{name}"));
}

/// 微信独立聊天窗标题会带提示尾巴（实测「文件传输助手按住鼠标 语音输入文字」）。
fn clean_chat_title(title: &str) -> String {
    let mut s = title.trim();
    for tail in ["按住鼠标", "语音输入文字", "按住说话"] {
        if let Some(i) = s.find(tail) {
            s = &s[..i];
        }
    }
    s.trim().to_string()
}

fn start_run(one_shot: bool) {
    {
        let guard = ui().lock().unwrap();
        if guard.running {
            return;
        }
    }
    let mut cfg = match read_config() {
        Ok(c) => c,
        Err(e) => {
            set_status(&format!("参数不对：{e}"));
            log_push(&ui().lock().unwrap().log, &format!("✗ {e}"));
            flush_log();
            return;
        }
    };
    if one_shot {
        cfg.count = 1;
        cfg.countdown = 0.0;
        cfg.verify_first = false;
    }
    let src = if one_shot { String::new() } else { batch_source() };
    let batch_mode = !src.is_empty();

    cfg.batch = src.clone();
    if batch_mode {
        // 批量靠"搜索 → 打开 → 按人名核对标题"定位会话，全局的会话名过滤会误杀每个人
        cfg.title_contains.clear();
        cfg.resume = true; // 面板批量默认跳过已完成的人
    }
    // 面板里改的值写回配置文件，下次打开还在；试发一条不改配置
    cfg.save_config = !one_shot;
    if !one_shot {
        crate::config::save(&cfg);
    }

    let (stop, log, events) = {
        let mut guard = ui().lock().unwrap();
        guard.running = true;
        guard.log_shown = 0;
        guard.log.lock().unwrap().clear();
        (
            Arc::clone(&guard.stop),
            Arc::clone(&guard.log),
            Arc::clone(&guard.events),
        )
    };
    unsafe {
        let empty = crate::w32::ffi::wide("");
        g::SetWindowTextW(hwnd_of(ID_LOG), empty.as_ptr());
        g::EnableWindow(hwnd_of(ID_START), 0);
        g::EnableWindow(hwnd_of(ID_PREVIEW), 0);
        g::EnableWindow(hwnd_of(ID_TRY), 0);
        g::EnableWindow(hwnd_of(ID_LOAD), 0);
        g::EnableWindow(hwnd_of(ID_RETRY), 0);
        g::EnableWindow(hwnd_of(ID_STOP), 1);
        g::SendMessageW(hwnd_of(ID_PROGRESS), g::PBM_SETPOS, 0, 0);
    }
    stop.store(false, Ordering::SeqCst);
    set_status(if one_shot {
        "试发一条：切到目标聊天窗口，把光标放进输入框"
    } else if batch_mode {
        "批量运行中…（切到客户端，别碰键鼠；F12 中止）"
    } else {
        "运行中…（切到目标聊天窗口，把光标放进输入框）"
    });

    let win_raw = main_hwnd() as isize;
    let log_worker = Arc::clone(&log);
    let ev_worker = Arc::clone(&events);

    let handle = std::thread::spawn(move || {
        let mut watcher = w32::AbortWatcher::new(&cfg.hotkey);
        watcher.set_external_stop(stop);
        let mut governor = rate::for_config(&cfg);

        let note: Arc<dyn Fn(&str) + Send + Sync> = {
            let log_note = Arc::clone(&log_worker);
            let win_note = win_raw;
            Arc::new(move |line: &str| {
                log_push(&log_note, line);
                unsafe { g::PostMessageW(win_note as HWND, WM_LOG, 0, 0) };
            })
        };

        if batch_mode {
            let names = match text::load_contacts(&cfg.batch) {
                Ok(n) => n,
                Err(e) => {
                    log_push(&log_worker, &format!("✗ {e}"));
                    unsafe { g::PostMessageW(win_raw as HWND, WM_DONE, 2, 0) };
                    return;
                }
            };
            if names.is_empty() {
                log_push(&log_worker, "✗ 联系人列表是空的。");
                unsafe { g::PostMessageW(win_raw as HWND, WM_DONE, 2, 0) };
                return;
            }
            let per = if cfg.per_contact > 0 { cfg.per_contact } else { cfg.count };
            log_push(
                &log_worker,
                &format!(
                    "批量：{} 人，每人 {} 条，间隔 {:.1}s ±{:.1}s",
                    names.len(),
                    per,
                    cfg.delay,
                    cfg.jitter
                ),
            );
            unsafe { g::PostMessageW(win_raw as HWND, WM_LOG, 0, 0) };
            let ev_queue = Arc::clone(&ev_worker);
            let outcome = batch::execute(&cfg, &mut watcher, &mut governor, &names, per, |ev| {
                if let Ok(mut q) = ev_queue.lock() {
                    q.push(ev);
                }
                unsafe { g::PostMessageW(win_raw as HWND, WM_BATCH, 0, 0) };
            });
            log_push(
                &log_worker,
                &format!(
                    "批量结束：成功 {} 人，失败 {} 人（共 {} 人）{}",
                    outcome.done,
                    outcome.failed,
                    outcome.total,
                    outcome
                        .stopped
                        .as_ref()
                        .map(|s| format!("（提前结束：{s}）"))
                        .unwrap_or_default()
                ),
            );
            let code = if outcome.failed > 0 { 1usize } else { 0 };
            unsafe { g::PostMessageW(win_raw as HWND, WM_DONE, code, 0) };
            return;
        }

        let pools = text::load_pools(&cfg.pool).unwrap_or_default();
        let messages = text::build_messages(&cfg, cfg.count as usize, &pools, None, "");
        if messages.is_empty() {
            log_push(&log_worker, "✗ 拆分后没有任何有效行。");
            unsafe { g::PostMessageW(win_raw as HWND, WM_DONE, 2, 0) };
            return;
        }
        let mut sender = Sender::new(&cfg, messages, &mut watcher, String::new(), &mut governor);
        sender.set_quiet(true);
        sender.set_note_hook(Arc::clone(&note));
        let hw = win_raw;
        sender.set_progress_hook(Arc::new(move |done, total, failed| unsafe {
            g::PostMessageW(hw as HWND, WM_PROGRESS, done, total as isize);
            let _ = failed;
        }));
        let code = match sender.run(true, None) {
            Ok(()) => 0,
            Err(e) => {
                log_push(&log_worker, &format!("✗ 异常：{e}"));
                1
            }
        };
        for line in sender.summary_lines() {
            log_push(&log_worker, &line);
        }
        unsafe { g::PostMessageW(win_raw as HWND, WM_DONE, code as usize, 0) };
    });
    // 线程 detach：退出时不等它，发送循环自己看 stop 标志
    drop(handle);
}

fn on_stop() {
    let guard = ui().lock().unwrap();
    guard.stop.store(true, Ordering::SeqCst);
    drop(guard);
    set_status("正在停止…（等进行中的这条发完）");
}

fn on_preview() {
    let src = batch_source();
    if !src.is_empty() {
        let mut cfg = match read_config() {
            Ok(c) => c,
            Err(e) => {
                set_status(&format!("参数不对：{e}"));
                return;
            }
        };
        cfg.batch = src;
        match text::load_contacts(&cfg.batch) {
            Ok(names) => {
                fill_list(&names);
                let per = if cfg.per_contact > 0 { cfg.per_contact } else { cfg.count };
                let log = Arc::clone(&ui().lock().unwrap().log);
                log_push(
                    &log,
                    &format!(
                        "预览（批量）：{} 人 × {} 条 = 约 {} 条；已完成的人会跳过",
                        names.len(),
                        per,
                        names.len() * per as usize
                    ),
                );
                for (i, n) in names.iter().take(12).enumerate() {
                    log_push(&log, &format!("  {}. {n}", i + 1));
                }
                if names.len() > 12 {
                    log_push(&log, &format!("  … 还有 {} 人", names.len() - 12));
                }
                flush_log();
                set_status("已预览（没有发送任何内容）");
            }
            Err(e) => {
                set_status(&format!("列表读取失败：{e}"));
            }
        }
        return;
    }

    let cfg = match read_config() {
        Ok(c) => c,
        Err(e) => {
            set_status(&format!("参数不对：{e}"));
            return;
        }
    };
    let pools = text::load_pools(&cfg.pool).unwrap_or_default();
    let messages = text::build_messages(&cfg, cfg.count as usize, &pools, None, "");
    let log = Arc::clone(&ui().lock().unwrap().log);
    log_push(
        &log,
        &format!(
            "预览：共 {} 条，间隔 {:.2}s ±{:.2}s，发送键 {}",
            messages.len(),
            cfg.delay,
            cfg.jitter,
            cfg.press_key
        ),
    );
    for (i, m) in messages.iter().take(8).enumerate() {
        log_push(&log, &format!("  {}. {m}", i + 1));
    }
    if messages.len() > 8 {
        log_push(&log, &format!("  … 还有 {} 条", messages.len() - 8));
    }
    flush_log();
    set_status("已预览（没有发送任何内容）");
}

// ---------- 列表 ----------

fn list_hwnd() -> HWND {
    hwnd_of(ID_LIST)
}

fn lv_insert_row(row: i32, name: &str, status: &str, count: &str) {
    let lv = list_hwnd();
    if lv.is_null() {
        return;
    }
    let mut w0 = crate::w32::ffi::wide(name);
    let mut item = g::LVITEMW {
        mask: g::LVIF_TEXT,
        iItem: row,
        iSubItem: 0,
        pszText: w0.as_mut_ptr(),
        ..Default::default()
    };
    unsafe {
        g::SendMessageW(lv, g::LVM_INSERTITEMW, 0, &mut item as *mut _ as isize);
    }
    lv_set_cell(row, 1, status);
    lv_set_cell(row, 2, count);
}

fn lv_set_cell(row: i32, col: i32, text: &str) {
    let lv = list_hwnd();
    if lv.is_null() {
        return;
    }
    let mut w = crate::w32::ffi::wide(text);
    let mut item = g::LVITEMW {
        mask: g::LVIF_TEXT,
        iItem: row,
        iSubItem: col,
        pszText: w.as_mut_ptr(),
        ..Default::default()
    };
    unsafe {
        g::SendMessageW(lv, g::LVM_SETITEMTEXTW, row as usize, &mut item as *mut _ as isize);
    }
}

fn fill_list(names: &[String]) {
    let lv = list_hwnd();
    if lv.is_null() {
        return;
    }
    unsafe {
        g::SendMessageW(lv, g::LVM_DELETEALLITEMS, 0, 0);
    }
    for (i, n) in names.iter().enumerate() {
        lv_insert_row(i as i32, n, "待发", "");
    }
    if let Ok(mut guard) = ui().lock() {
        guard.names = names.to_vec();
    }
}

fn row_of(name: &str) -> Option<i32> {
    let guard = ui().lock().ok()?;
    guard.names.iter().position(|n| n == name).map(|i| i as i32)
}

fn on_load() {
    let src = batch_source();
    if src.is_empty() {
        set_status("先在「联系人列表」里填文件路径");
        return;
    }
    match text::load_contacts(&src) {
        Ok(names) => {
            let n = names.len();
            fill_list(&names);
            set_status(&format!("已载入 {n} 人"));
        }
        Err(e) => set_status(&format!("载入失败：{e}")),
    }
}

fn on_retry() {
    let src = batch_source();
    if src.is_empty() {
        set_status("先载入联系人列表");
        return;
    }
    let mut cfg = match read_config() {
        Ok(c) => c,
        Err(e) => {
            set_status(&format!("参数不对：{e}"));
            return;
        }
    };
    cfg.batch = src;
    let n = batch::retry_failed(&cfg);
    match text::load_contacts(&cfg.batch) {
        Ok(names) => fill_list(&names),
        Err(_) => {}
    }
    set_status(if n > 0 {
        "已清空失败标记，可以重跑（已成功的仍会跳过）"
    } else {
        "没有失败记录"
    });
}

fn apply_events() {
    let events = {
        let guard = ui().lock().unwrap();
        let mut q = guard.events.lock().unwrap();
        std::mem::take(&mut *q)
    };
    if events.is_empty() {
        return;
    }
    let log = Arc::clone(&ui().lock().unwrap().log);
    for ev in events {
        match ev {
            batch::Event::Start { index, total, name } => {
                if let Some(r) = row_of(&name) {
                    lv_set_cell(r, 1, "发送中…");
                }
                set_status(&format!("[{index}/{total}] {name}"));
                log_push(&log, &format!("[{index}/{total}] → {name}"));
            }
            batch::Event::Opened { name, info } => {
                if let Some(r) = row_of(&name) {
                    lv_set_cell(r, 1, "已打开");
                }
                log_push(&log, &format!("  ✓ 已打开：{info}"));
            }
            batch::Event::Sent { name, sent } => {
                if let Some(r) = row_of(&name) {
                    lv_set_cell(r, 1, "✓ 完成");
                    lv_set_cell(r, 2, &sent.to_string());
                }
                log_push(&log, &format!("  ✓ 发出 {sent} 条"));
            }
            batch::Event::Failed { name, reason } => {
                if let Some(r) = row_of(&name) {
                    lv_set_cell(r, 1, "✗ 失败");
                }
                log_push(&log, &format!("  ✗ {name}：{reason}"));
            }
            batch::Event::Skipped { index, total, name } => {
                if let Some(r) = row_of(&name) {
                    lv_set_cell(r, 1, "跳过");
                }
                log_push(&log, &format!("[{index}/{total}] 跳过（已完成）{name}"));
            }
            batch::Event::Note(msg) | batch::Event::Stop(msg) => log_push(&log, &msg),
        }
    }
    flush_log();
    set_progress(0, 1);
}

// ---------- 窗口过程 ----------

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        g::WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = (wparam >> 16) as u32;
            if code == 0 {
                match id {
                    ID_START => on_start(),
                    ID_TRY => on_try(),
                    ID_STOP => on_stop(),
                    ID_PREVIEW => on_preview(),
                    ID_LOAD => on_load(),
                    ID_RETRY => on_retry(),
                    ID_PICK => on_pick(),
                    ID_DARK => set_dark(checked(hwnd_of(ID_DARK))),
                    ID_BATCH_TOGGLE => toggle_batch(),
                    _ => {}
                }
            } else if matches!(id, ID_SPLIT | ID_RESTORE | ID_VERIFY) {
                // 复选框变化不影响运行，只是下次开始时生效
            }
            0
        }
        g::WM_TIMER => {
            match wparam {
                TIMER_LIMITS => refresh_limits(),
                TIMER_FRONT => refresh_front(),
                _ => {}
            }
            0
        }
        g::WM_CTLCOLORSTATIC | g::WM_CTLCOLOREDIT | g::WM_CTLCOLORBTN => {
            theme::ctl_color(msg, wparam, dark())
        }
        g::WM_ERASEBKGND => theme::erase_background(hwnd, wparam, dark()),
        tray::WM_TRAY => {
            let ev = (lparam as u32) & 0xFFFF;
            match ev {
                g::WM_LBUTTONUP | g::WM_LBUTTONDBLCLK => show_panel(),
                g::WM_RBUTTONUP => match tray::menu(hwnd) {
                    tray::IDM_SHOW => show_panel(),
                    tray::IDM_STOP => on_stop(),
                    tray::IDM_EXIT => {
                        save_ui_state();
                        unsafe { g::DestroyWindow(hwnd) };
                    }
                    _ => {}
                },
                _ => {}
            }
            0
        }
        WM_PROGRESS => {
            let done = wparam;
            let total = lparam as usize;
            set_progress(done, total);
            set_status(&format!("已发送 {done}/{total}"));
            0
        }
        WM_LOG => {
            flush_log();
            0
        }
        WM_BATCH => {
            apply_events();
            0
        }
        WM_TICK => {
            refresh_limits();
            0
        }
        WM_DONE => {
            flush_log();
            let close_now = {
                let mut guard = ui().lock().unwrap();
                guard.running = false;
                let pending = guard.close_pending;
                guard.close_pending = false;
                pending
            };
            unsafe {
                g::EnableWindow(hwnd_of(ID_START), 1);
                g::EnableWindow(hwnd_of(ID_PREVIEW), 1);
                g::EnableWindow(hwnd_of(ID_TRY), 1);
                g::EnableWindow(hwnd_of(ID_LOAD), 1);
                g::EnableWindow(hwnd_of(ID_RETRY), 1);
                g::EnableWindow(hwnd_of(ID_STOP), 0);
                g::KillTimer(hwnd, TIMER_LIMITS);
            }
            let code = wparam;
            set_status(if code == 0 {
                "完成"
            } else {
                "结束（有异常，见日志）"
            });
            if close_now {
                unsafe { g::DestroyWindow(hwnd) };
            }
            0
        }
        g::WM_CLOSE => {
            save_ui_state();
            let (running, tray_ok) = {
                let g = ui().lock().unwrap();
                (g.running, g.tray_ok)
            };
            if running {
                if let Ok(mut guard) = ui().lock() {
                    guard.close_pending = true;
                }
                on_stop();
                return 0; // 等工作线程收尾，DONE 之后再关
            }
            if tray_ok {
                // 关闭 = 收到通知区；真正退出走托盘右键菜单
                unsafe { g::ShowWindow(hwnd, g::SW_HIDE) };
            } else {
                unsafe { g::DestroyWindow(hwnd) };
            }
            0
        }
        g::WM_DESTROY => {
            let fonts = {
                let guard = ui().lock().unwrap();
                guard.fonts.clone()
            };
            for f in fonts {
                unsafe { g::DeleteObject(f as *mut c_void) };
            }
            tray::remove(hwnd);
            unsafe { g::PostQuitMessage(0) };
            0
        }
        _ => unsafe { g::DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 面板模式下把控制台窗口藏起来（双击 exe 时不该先弹黑框）。
pub fn hide_console() {
    unsafe {
        let con = crate::w32::ffi::GetConsoleWindow();
        if !con.is_null() {
            g::ShowWindow(con, g::SW_HIDE);
        }
    }
}

/// 打开面板并跑消息循环，返回进程退出码。
pub fn run(mut cfg: Config) -> i32 {
    unsafe {
        let icc = g::INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<g::INITCOMMONCONTROLSEX>() as u32,
            dwICC: g::ICC_PROGRESS_CLASS | g::ICC_LISTVIEW_CLASSES | 0x4000 /* ICC_WIN95 */ | 0x0000_0040, // ICC_STANDARD_CLASSES
        };
        g::InitCommonControlsEx(&icc);
    }

    UI.set(Mutex::new(Ui {
        ctl: HashMap::new(),
        stop: Arc::new(AtomicBool::new(false)),
        log: Arc::new(Mutex::new(String::new())),
        log_shown: 0,
        events: Arc::new(Mutex::new(Vec::new())),
        names: Vec::new(),
        running: false,
        close_pending: false,
        dpi: 96,
        fonts: Vec::new(),
        governor: None,
        front: String::new(),
        dark: false,
        dark_manual: false,
        batch_open: false,
        tray_ok: false,
    }))
    .ok();

    // 深色模式要在建窗口之前告诉 uxtheme，否则 ListView/表头不跟着变
    let state = uistate::load();
    theme::set_app_mode(state.dark);

    let class = crate::w32::ffi::wide("BombPanelV3");
    let title = crate::w32::ffi::wide(&format!("{} v{}", crate::APP_NAME, crate::VERSION));
    let inst = unsafe { g::GetModuleHandleW(std::ptr::null()) };

    // 图标来自嵌入的 RT_GROUP_ICON #1（build-rs.ps1 → tools/embed-res.ps1）
    let big_icon =
        unsafe { g::LoadImageW(inst, g::make_int_resource(1), g::IMAGE_ICON, 0, 0, g::LR_DEFAULTSIZE | g::LR_SHARED) };
    let small_cx = unsafe { g::GetSystemMetrics(g::SM_CXSMICON) };
    let small_cy = unsafe { g::GetSystemMetrics(g::SM_CYSMICON) };
    let small_icon = unsafe {
        g::LoadImageW(
            inst,
            g::make_int_resource(1),
            g::IMAGE_ICON,
            small_cx,
            small_cy,
            g::LR_SHARED,
        )
    };

    let wc = g::WNDCLASSEXW {
        cbSize: std::mem::size_of::<g::WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: inst,
        hIcon: big_icon,
        hCursor: unsafe { g::LoadCursorW(std::ptr::null_mut(), g::IDC_ARROW) },
        // 注意：系统色要写成 (COLOR_x + 1) 才是合法刷子句柄；这里给真实刷子，
        // 浅/深色切换由 WM_ERASEBKGND 负责。
        hbrBackground: theme::bg(false),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
        hIconSm: small_icon,
    };
    if unsafe { g::RegisterClassExW(&wc) } == 0 {
        println!("面板：窗口类注册失败");
        return 1;
    }

    let style = WINDOW_STYLE;

    let hwnd = unsafe {
        g::CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            140,
            40,
            320,
            240,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        println!("面板：创建窗口失败");
        return 1;
    }

    let dpi = unsafe { g::GetDpiForWindow(hwnd) }.max(96) as i32;
    let lay = Lay { dpi };
    let fonts = make_fonts(dpi);
    if let Ok(mut guard) = ui().lock() {
        guard.dpi = dpi;
        guard.fonts = vec![fonts.0 as isize, fonts.1 as isize, fonts.2 as isize];
    }

    // 尺寸与位置在 create_controls 之后按 ui_state.json 恢复（有默认值兜底）。

    create_controls(hwnd, fonts, &lay);
    MAIN.set(hwnd as isize).ok();

    // ---- 恢复窗口几何与主题 ----
    let client_h = CLIENT_H
        + if state.batch_open {
            0
        } else {
            -(BATCH_H_OPEN - BATCH_H_CLOSED)
        };
    let mut rc = crate::w32::ffi::RECT {
        left: 0,
        top: 0,
        right: lay.s(CLIENT_W),
        bottom: lay.s(client_h),
    };
    unsafe {
        g::AdjustWindowRectEx(&mut rc, style, 0, 0);
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        let (x, y) = clamp_to_work(state.x, state.y, w, h);
        g::SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            w,
            h,
            g::SWP_NOZORDER | g::SWP_NOACTIVATE,
        );
    }
    {
        let mut u = ui().lock().unwrap();
        u.dark = state.dark;
        u.dark_manual = state.dark_manual;
        u.batch_open = state.batch_open;
    }
    theme::apply(hwnd, state.dark);
    unsafe {
        g::SendMessageW(
            hwnd_of(ID_DARK),
            0x00F1,
            if state.dark { 1 } else { 0 },
            0,
        );
    }
    apply_layout();
    let tray_ok = std::env::var_os("BOMB_NO_TRAY").is_none() && tray::add(hwnd);
    if let Ok(mut u) = ui().lock() {
        u.tray_ok = tray_ok;
    }

    // 用配置里的值填面板
    set_text(hwnd_of(ID_TARGET), &cfg.target);
    set_text(hwnd_of(ID_TITLE), &cfg.title_contains);
    set_text(hwnd_of(ID_CONTENT), &cfg.content);
    set_text(hwnd_of(ID_COUNT), &cfg.count.to_string());
    set_text(hwnd_of(ID_DELAY), &format!("{:.1}", cfg.delay));
    set_text(hwnd_of(ID_JITTER), &format!("{:.1}", cfg.jitter));
    set_text(hwnd_of(ID_COUNTDOWN), &format!("{:.0}", cfg.countdown));
    set_text(hwnd_of(ID_KEY), &cfg.press_key);
    set_text(hwnd_of(ID_VARY), &cfg.vary);
    set_text(hwnd_of(ID_SOURCE), &cfg.batch);
    set_text(hwnd_of(ID_PRESET), &cfg.preset);
    unsafe {
        let check = |id: i32, on: bool| {
            if !hwnd_of(id).is_null() {
                g::SendMessageW(hwnd_of(id), 0x00F1, if on { 1 } else { 0 }, 0);
            }
        };
        check(ID_SPLIT, cfg.split_lines);
        check(ID_RESTORE, cfg.restore_clipboard);
        check(ID_VERIFY, cfg.verify_first);
        g::SendMessageW(hwnd_of(ID_PROGRESS), g::PBM_SETRANGE32, 0, 100);
        g::ShowWindow(hwnd, g::SW_SHOW);
        g::UpdateWindow(hwnd);
        g::SetTimer(hwnd, TIMER_LIMITS, 1000, 0);
        g::SetTimer(hwnd, TIMER_FRONT, 500, 0);
    }
    refresh_front();
    cfg.save_config = true;
    rebuild_governor();
    if !cfg.batch.is_empty() {
        on_load();
    }

    // 消息循环：IsDialogMessageW 负责 Tab 切换与回车触发默认按钮
    let mut msg: crate::w32::ffi::MSG = unsafe { std::mem::zeroed() };
    loop {
        let r = unsafe { g::GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if r == 0 || r == -1 {
            break;
        }
        if unsafe { g::IsDialogMessageW(hwnd, &mut msg) } != 0 {
            continue;
        }
        unsafe {
            g::TranslateMessage(&msg);
            g::DispatchMessageW(&msg);
        }
    }
    // 窗口关了但发送还在跑：等它收到 stop 标志自己收尾
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        let running = ui().lock().map(|g| g.running).unwrap_or(false);
        if !running {
            break;
        }
        if let Ok(guard) = ui().lock() {
            guard.stop.store(true, Ordering::SeqCst);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    0
}
