//! 执行计划与耗时估算。

use std::path::Path;

use crate::config::Config;
use crate::timewin::{expected_interval, fmt_duration};
use crate::{APP_NAME, VERSION};

pub fn estimate_seconds(cfg: &Config, count: usize) -> f64 {
    let interval = expected_interval(cfg.delay, cfg.jitter);
    let per_msg = cfg.settle + 0.05;
    let n = count as f64;
    (n - 1.0).max(0.0) * interval + n * per_msg
}

pub fn print_plan(cfg: &Config, messages: &[String], log_path: &Path) {
    let total_chars: usize = messages.iter().map(|m| m.chars().count()).sum();
    let est = estimate_seconds(cfg, messages.len());
    let first_line = messages
        .first()
        .map(|m| m.lines().next().unwrap_or("").to_string())
        .unwrap_or_default();
    let head: String = first_line.chars().take(40).collect();

    println!("\n【执行计划】{APP_NAME} v{VERSION}");
    println!("  内容：{head:?}");
    println!("  条数：{}  字符总量：{total_chars}", messages.len());
    let distinct = {
        let mut seen: Vec<&String> = Vec::new();
        for m in messages {
            if !seen.iter().any(|s| *s == m) {
                seen.push(m);
            }
        }
        seen.len()
    };
    if distinct > 1 {
        println!("  不同内容：{distinct} 种");
    }
    let jitter_note = if cfg.jitter != 0.0 {
        format!(" ±{:.2}s", cfg.jitter)
    } else {
        String::new()
    };
    println!(
        "  间隔：{:.2}s{}（期望 {:.2}s）",
        cfg.delay,
        jitter_note,
        expected_interval(cfg.delay, cfg.jitter)
    );
    println!("  预计耗时：约 {}", fmt_duration(est));
    println!("  发送键：{}", crate::w32::describe_chord(&crate::w32::parse_chord(&cfg.press_key)));
    println!("  中止方式：{} / 鼠标左上角 / Ctrl+C", cfg.hotkey.to_uppercase());
    if !cfg.target.is_empty() {
        println!(
            "  目标进程：{}（不匹配则不发，最多等 {:.0}s）",
            cfg.target, cfg.target_wait
        );
    }
    if !cfg.title_contains.is_empty() {
        println!("  标题必须包含：{}", cfg.title_contains);
    }
    if !cfg.title_exclude.is_empty() {
        println!("  标题排除：{}", cfg.title_exclude);
    }
    if !cfg.pool.is_empty() {
        println!("  词库：{}", cfg.pool);
    }
    if cfg.vary != "none" {
        println!("  文本变异：{}", cfg.vary);
    }
    if !cfg.window.is_empty() {
        println!("  允许时段：{}（时段外 {}）", cfg.window, cfg.outside_window);
    }
    let mut limits: Vec<String> = Vec::new();
    if cfg.max_per_hour > 0 {
        limits.push(format!("{}/时", cfg.max_per_hour));
    }
    if cfg.max_per_day > 0 {
        limits.push(format!("{}/天", cfg.max_per_day));
    }
    if cfg.max_per_chat_hour > 0 {
        limits.push(format!("{}/时/会话", cfg.max_per_chat_hour));
    }
    println!(
        "  速率护栏：{}",
        if limits.is_empty() {
            "已关闭".to_string()
        } else {
            limits.join("、")
        }
    );
    println!(
        "  剪贴板：{}",
        if cfg.restore_clipboard { "结束后恢复" } else { "不恢复" }
    );
    println!("  日志：{}", log_path.display());
}
