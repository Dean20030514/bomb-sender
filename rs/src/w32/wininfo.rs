//! 前台窗口识别：进程名、窗口类名、标题匹配、主窗口判定。

use std::collections::HashSet;
use std::path::Path;

use super::ffi::*;

pub fn get_foreground_window() -> (String, u32) {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return (String::new(), 0);
        }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let title = if n > 0 { from_wide(&buf) } else { String::new() };
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (title, pid)
    }
}

pub fn window_class() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n > 0 { from_wide(&buf) } else { String::new() }
    }
}

pub fn process_name(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let mut name = String::new();
        if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size) != 0 {
            let full = from_wide(&buf);
            name = Path::new(&full)
                .file_name()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
        }
        CloseHandle(handle);
        name
    }
}

fn aliases() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("wechat", &["weixin.exe", "wechat.exe"]),
        ("微信", &["weixin.exe", "wechat.exe"]),
        ("weixin", &["weixin.exe", "wechat.exe"]),
        ("qq", &["qq.exe", "qqnt.exe", "qqsclauncher.exe"]),
        ("qqnt", &["qq.exe", "qqnt.exe", "qqsclauncher.exe"]),
    ]
}

/// 逗号分隔时逐个 token 展开别名；空集合表示不约束。
pub fn target_processes(spec: &str) -> HashSet<String> {
    let mut out: HashSet<String> = HashSet::new();
    if spec.trim().is_empty() {
        return out;
    }
    for raw in spec.split(',') {
        let token = raw.trim().to_lowercase();
        if token.is_empty() {
            continue;
        }
        let mut hit = false;
        for (alias, procs) in aliases() {
            if token == alias {
                for p in procs {
                    out.insert((*p).to_string());
                }
                hit = true;
                break;
            }
        }
        if !hit {
            out.insert(token);
        }
    }
    out
}

pub fn foreground_matches(processes: &HashSet<String>) -> bool {
    if processes.is_empty() {
        return true;
    }
    let (_title, pid) = get_foreground_window();
    let name = process_name(pid);
    !name.is_empty() && processes.contains(&name)
}

pub fn split_patterns(spec: &str) -> Vec<String> {
    spec.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// 任一模式命中即算匹配；'re:' 前缀走正则，其余按不区分大小写的子串。
pub fn title_matches(title: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return true;
    }
    let low = title.to_lowercase();
    for pat in patterns {
        if pat.is_empty() {
            continue;
        }
        if let Some(expr) = pat.strip_prefix("re:").or_else(|| pat.strip_prefix("re:")) {
            let expr = expr.to_string();
            if let Ok(re) = regex::RegexBuilder::new(&expr).case_insensitive(true).build() {
                if re.is_match(title) {
                    return true;
                }
            } else {
                crate::logx::warn(&format!("正则无效，忽略该模式：{pat:?}"));
            }
        } else if low.contains(&pat.to_lowercase()) {
            return true;
        }
    }
    false
}

/// 命中任一排除模式即视为不安全窗口。
pub fn title_excluded(title: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let low = title.to_lowercase();
    for pat in patterns {
        if pat.is_empty() {
            continue;
        }
        if let Some(expr) = pat.strip_prefix("re:") {
            if let Ok(re) = regex::RegexBuilder::new(expr).case_insensitive(true).build() {
                if re.is_match(title) {
                    return true;
                }
            }
        } else if low.contains(&pat.to_lowercase()) {
            return true;
        }
    }
    false
}

/// 微信/QQ 主窗口标题里不含会话名，在这种窗口上发等于盲发。
pub fn is_main_window(title: &str, class: &str) -> bool {
    let low = title.trim().to_lowercase();
    let compact = low.replace(' ', "");
    const MAIN: [&str; 6] = ["微信", "wechat", "weixin", "qq", "腾讯qq", "qqnt"];
    if MAIN.contains(&low.as_str()) || MAIN.contains(&compact.as_str()) {
        return true;
    }
    let cls = class.to_lowercase();
    cls == "wechatmainwindow" || cls == "mmui::mainwindow"
}
