//! 时间与节奏相关：时长格式化、发送时段窗口、间隔期望、粘贴提交等待。

use chrono::{DateTime, Local};

use crate::w32::AbortWatcher;

pub fn clamp_f64(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// 秒 -> mm:ss / h:mm:ss
pub fn fmt_duration(seconds: f64) -> String {
    let total = if seconds.is_finite() {
        seconds.max(0.0).round() as u64
    } else {
        0
    };
    let (h, rem) = (total / 3600, total % 3600);
    let (m, s) = (rem / 60, rem % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// '09:00-18:00' -> (540, 1080)（分钟）。支持跨零点 22:00-06:00。
pub fn parse_window(spec: &str) -> Option<(u32, u32)> {
    let s = spec.trim();
    let (a, b) = s.split_once('-')?;
    let parse = |t: &str| -> Option<u32> {
        let t = t.trim();
        let (h, m) = t.split_once(':')?;
        let h: u32 = h.trim().parse().ok()?;
        let m: u32 = m.trim().parse().ok()?;
        if h >= 24 || m >= 60 {
            return None;
        }
        Some(h * 60 + m)
    };
    Some((parse(a)?, parse(b)?))
}

pub fn in_window(now: &DateTime<Local>, span: Option<(u32, u32)>) -> bool {
    use chrono::Timelike;
    let (start, end) = match span {
        None => return true,
        Some(v) => v,
    };
    let minute = now.hour() * 60 + now.minute();
    if start == end {
        return true;
    }
    if start < end {
        start <= minute && minute < end
    } else {
        minute >= start || minute < end // 跨零点
    }
}

/// delay ± jitter 均匀分布下 max(间隔, 0) 的期望值。
pub fn expected_interval(delay: f64, jitter: f64) -> f64 {
    let delay = delay.max(0.0);
    let jitter = jitter.max(0.0);
    if jitter <= 0.0 || jitter <= delay {
        return delay;
    }
    (jitter + delay) * (jitter + delay) / (4.0 * jitter)
}

pub const PASTE_COMMIT_PER_CHAR: f64 = 0.012;
pub const PASTE_COMMIT_FLOOR: f64 = 0.06;
pub const PASTE_COMMIT_CEIL: f64 = 0.4;

/// 粘贴后等目标真正吃下这段文本的时间（按字符数增长，有上下限）。
pub fn paste_commit_delay(text: &str) -> f64 {
    paste_commit_delay_bounded(text, PASTE_COMMIT_FLOOR, PASTE_COMMIT_CEIL)
}

pub fn paste_commit_delay_bounded(text: &str, floor: f64, ceil: f64) -> f64 {
    let estimate = text.chars().count() as f64 * PASTE_COMMIT_PER_CHAR;
    clamp_f64(estimate.max(floor), floor, ceil)
}

/// 时段外按配置处理。返回 false 表示本次不该发。
pub fn wait_for_window(cfg: &crate::config::Config, watcher: &mut AbortWatcher) -> bool {
    let span = parse_window(&cfg.window);
    if span.is_none() || in_window(&Local::now(), span) {
        return true;
    }
    match cfg.outside_window.as_str() {
        "send" => {
            println!("  ! 当前不在允许时段 {}，按 --outside-window send 照发。", cfg.window);
            true
        }
        "wait" => {
            println!("当前不在允许时段 {}，等待时段开启（Ctrl+C 可中断）…", cfg.window);
            while !in_window(&Local::now(), span) {
                if watcher.poll() {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
            true
        }
        _ => {
            println!("当前不在允许时段 {}，已跳过本次运行。", cfg.window);
            false
        }
    }
}
