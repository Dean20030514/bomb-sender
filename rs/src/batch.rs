//! 批量多目标：搜索 → 打开 → 校验标题 → 发送 → 下一个，state 文件断点续跑。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::logx;
use crate::rate::RateGovernor;
use crate::sender::Sender;
use crate::text;
use crate::w32::{self, AbortWatcher};

#[derive(Serialize, Deserialize, Default)]
struct State {
    version: u32,
    batch: String,
    updated: String,
    done: HashMap<String, u32>,
    failed: HashMap<String, String>,
}

fn state_path(cfg: &Config) -> PathBuf {
    if !cfg.state.is_empty() {
        let p = PathBuf::from(&cfg.state);
        return if p.is_absolute() {
            p
        } else {
            crate::config::app_dir().join(p)
        };
    }
    let stem = Path::new(&cfg.batch)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "batch".to_string());
    crate::config::app_dir().join(format!("batch_state_{stem}.json"))
}

fn load_state(cfg: &Config, path: &Path) -> State {
    if !cfg.resume || !path.exists() {
        return State {
            version: 1,
            ..Default::default()
        };
    }
    match std::fs::read_to_string(path) {
        Ok(t) => match serde_json::from_str::<State>(&t) {
            Ok(s) => {
                println!(
                    "  续跑：已完成 {} 人，失败 {} 人",
                    s.done.len(),
                    s.failed.len()
                );
                s
            }
            Err(e) => {
                println!("  ! state 读取失败，忽略：{e}");
                State {
                    version: 1,
                    ..Default::default()
                }
            }
        },
        Err(e) => {
            println!("  ! state 读取失败，忽略：{e}");
            State {
                version: 1,
                ..Default::default()
            }
        }
    }
}

fn save_state(path: &Path, state: &mut State, cfg: &Config) {
    state.version = 1;
    state.batch = cfg.batch.clone();
    state.updated = chrono::Local::now().to_rfc3339();
    match serde_json::to_string_pretty(state) {
        Ok(s) => {
            if let Err(e) = std::fs::write(path, s) {
                println!("  ! state 写入失败：{e}");
            }
        }
        Err(e) => println!("  ! state 序列化失败：{e}"),
    }
}

fn clear_search(cfg: &Config) {
    let _ = w32::chord(&w32::parse_chord(&cfg.search_hotkey));
    w32::sleep_ms(250);
    let _ = w32::chord(&w32::parse_chord("ctrl+a"));
    w32::sleep_ms(50);
    let _ = w32::press("delete");
    w32::sleep_ms(50);
    w32::release_modifiers();
}

/// 搜索并打开会话。成功返回窗口标题，失败返回原因。
fn open_contact(
    cfg: &Config,
    watcher: &mut AbortWatcher,
    name: &str,
) -> Result<String, String> {
    clear_search(cfg);
    if w32::clip::set(name) {
        let _ = w32::paste();
    } else {
        let _ = w32::type_text(name);
    }
    if !w32::sleep_interruptible(cfg.search_wait, watcher) {
        return Err("等待搜索结果时被中止".into());
    }
    let _ = w32::press("enter");
    if !w32::sleep_interruptible(cfg.open_wait, watcher) {
        return Err("等待会话打开时被中止".into());
    }

    if cfg.skip_title_check {
        return Ok("跳过标题校验".into());
    }
    let pattern = vec![name.to_string()];
    let (title, _pid) = w32::get_foreground_window();
    if w32::title_matches(&title, &pattern) {
        return Ok(title);
    }
    // 可能还停在搜索面板：按 Esc 收起后再看一次
    let _ = w32::press("esc");
    w32::sleep_ms(250);
    let (title2, _pid2) = w32::get_foreground_window();
    if w32::title_matches(&title2, &pattern) {
        return Ok(title2);
    }
    Err(format!("窗口标题 {title2:?} 与「{name}」不符"))
}

pub fn run(cfg: Config, watcher: &mut AbortWatcher, log_path: &Path) -> i32 {
    let names = match text::load_contacts(&cfg.batch) {
        Ok(n) => n,
        Err(e) => {
            println!("错误：{e}");
            return 2;
        }
    };
    if names.is_empty() {
        println!("联系人列表是空的。");
        return 0;
    }
    let per = if cfg.per_contact > 0 {
        cfg.per_contact
    } else {
        cfg.count
    };

    if cfg.target.is_empty() {
        println!(
            "  ! 批量模式没有设置 --target：一旦切错窗口会发到别处。\
             强烈建议加 --target wechat 或 qq。"
        );
    }

    println!("\n【批量模式】{} v{}", crate::APP_NAME, crate::VERSION);
    println!("  联系人：{}", cfg.batch);
    println!("  目标进程：{}", if cfg.target.is_empty() { "不限" } else { &cfg.target });
    println!(
        "  每人条数：{per}  间隔 {:.2}s ±{:.2}s",
        cfg.delay, cfg.jitter
    );
    println!(
        "  标题校验：{}",
        if cfg.skip_title_check { "关闭（危险）" } else { "开启" }
    );
    println!("  日志：{}", log_path.display());

    if cfg.dry_run {
        println!(
            "\n[dry-run] 将依次处理 {} 人，共约 {} 条：",
            names.len(),
            names.len() * per as usize
        );
        for (i, n) in names.iter().take(20).enumerate() {
            println!("  {}. {n}", i + 1);
        }
        if names.len() > 20 {
            println!("  … 还有 {} 人", names.len() - 20);
        }
        let interval = crate::timewin::expected_interval(cfg.delay, cfg.jitter);
        let total = names.len() as f64
            * (per as f64 * interval + cfg.batch_gap);
        println!("  预计耗时：约 {}", crate::timewin::fmt_duration(total));
        return 0;
    }

    if !cfg.skip_confirm {
        print!("\n确认开始批量发送？输入 YES 继续: ");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).is_err() {
            return 2;
        }
        if line.trim().to_uppercase() != "YES" {
            println!("已取消。");
            return 0;
        }
    }

    let path = state_path(&cfg);
    let mut state = load_state(&cfg, &path);
    let mut governor =
        RateGovernor::new(cfg.max_per_hour, cfg.max_per_day, cfg.max_per_chat_hour);
    let pools = text::load_pools(&cfg.pool).unwrap_or_default();

    let total_names = names.len();
    for (idx, name) in names.clone().into_iter().enumerate() {
        if watcher.poll() {
            break;
        }
        if state.done.contains_key(&name) {
            println!("\n[{}/{}] 跳过（已完成）{name}", idx + 1, total_names);
            continue;
        }
        if let Some(block) = governor.check(&name) {
            println!("\n[{}/{}] 停止：{block}", idx + 1, total_names);
            watcher.stop(&block);
            break;
        }

        println!("\n[{}/{}] → {name}", idx + 1, total_names);
        let opened = open_contact(&cfg, watcher, &name);
        let info = match opened {
            Ok(info) => info,
            Err(e) => {
                println!("  ✗ {e}，跳过这个人");
                logx::warn(&format!("批量：{name} 打开失败 - {e}"));
                state.failed.insert(name.clone(), e);
                save_state(&path, &mut state, &cfg);
                continue;
            }
        };
        println!("  ✓ 已打开：{info}");
        logx::info(&format!("批量：{name} 已打开（标题 {info}）"));

        if watcher.poll() {
            break;
        }
        let messages = text::build_messages(&cfg, per as usize, &pools, None, &name);
        let (sent, reason) = {
            let mut sender = Sender::new(&cfg, messages, watcher, name.clone(), &mut governor);
            let _ = sender.run(false, Some(cfg.countdown));
            (sender.sent, sender.stop_reason())
        };
        if sent > 0 {
            state.done.insert(name.clone(), sent as u32);
            state.failed.remove(&name);
        } else {
            state
                .failed
                .insert(name.clone(), reason.clone().unwrap_or_else(|| "未发出任何消息".into()));
        }
        save_state(&path, &mut state, &cfg);

        let fatal = reason
            .as_deref()
            .map(|r| {
                r.contains("切换")
                    || r.contains("目标进程")
                    || r.contains("标题不匹配")
                    || r.contains("速率护栏")
                    || r.contains("按下")
                    || r.contains("FailSafe")
            })
            .unwrap_or(false);
        if fatal {
            println!("  提前结束整批：{}", reason.unwrap_or_default());
            break;
        }
        if !w32::sleep_interruptible(cfg.batch_gap, watcher) {
            break;
        }
    }

    println!("\n【批量结果】");
    println!("  成功：{} 人", state.done.len());
    if !state.failed.is_empty() {
        println!("  失败：{} 人", state.failed.len());
        for (name, reason) in state.failed.iter().take(10) {
            println!("    - {name}：{reason}");
        }
    }
    println!("  状态文件：{}", path.display());
    println!("  重新跑时加 --resume 会跳过已完成的人。");
    if cfg.save_config {
        crate::config::save(&cfg);
    }
    println!("\n日志已写入：{}", log_path.display());
    0
}
