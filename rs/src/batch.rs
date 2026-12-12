//! 批量多目标：搜索 → 打开 → 校验标题 → 发送 → 下一个，state 文件断点续跑。
//!
//! 分两层：
//! - `execute` 只推进度事件，不打印、不读键盘输入 —— 命令行和面板共用这一份。
//! - `run` 是命令行的外壳：打印计划、要 YES 确认、最后打印结果。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::logx;
use crate::rate::{RateGovernor, Verdict};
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

/// 进度事件：面板拿它更新列表，命令行拿它打日志。
pub enum Event {
    Start { index: usize, total: usize, name: String },
    Opened { name: String, info: String },
    Sent { name: String, sent: usize },
    Failed { name: String, reason: String },
    Skipped { index: usize, total: usize, name: String },
    Note(String),
    Stop(String),
}

pub struct Outcome {
    pub done: usize,
    pub failed: usize,
    pub total: usize,
    pub stopped: Option<String>,
    pub state_path: PathBuf,
}

pub fn state_path(cfg: &Config) -> PathBuf {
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
                logx::info(&format!(
                    "续跑：已完成 {} 人，失败 {} 人",
                    s.done.len(),
                    s.failed.len()
                ));
                s
            }
            Err(e) => {
                logx::warn(&format!("state 读取失败，忽略：{e}"));
                State {
                    version: 1,
                    ..Default::default()
                }
            }
        },
        Err(e) => {
            logx::warn(&format!("state 读取失败，忽略：{e}"));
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
                logx::warn(&format!("state 写入失败：{e}"));
            }
        }
        Err(e) => logx::warn(&format!("state 序列化失败：{e}")),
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

/// 跑完一批。`emit` 拿事件（面板用 PostMessage，命令行用来打印）。
/// 返回的 Outcome 里 done/failed 是**累计**人数（含续跑时跳过的人）。
pub fn execute(
    cfg: &Config,
    watcher: &mut AbortWatcher,
    governor: &mut RateGovernor,
    names: &[String],
    per: u32,
    mut emit: impl FnMut(Event),
) -> Outcome {
    let path = state_path(cfg);
    let mut state = load_state(cfg, &path);
    let pools = text::load_pools(&cfg.pool).unwrap_or_default();
    let total_names = names.len();
    let mut stopped: Option<String> = None;

    for (idx, name) in names.iter().enumerate() {
        if watcher.poll() {
            stopped = watcher.reason().map(|s| s.to_string());
            break;
        }
        if state.done.contains_key(name) {
            emit(Event::Skipped {
                index: idx + 1,
                total: total_names,
                name: name.clone(),
            });
            continue;
        }

        // 短窗冷却只等不停；小时 / 24 小时 / 会话配额才结束整批。
        let mut halted = false;
        loop {
            match governor.verdict(name) {
                Verdict::Allow => break,
                Verdict::Cool { wait, reason } => {
                    emit(Event::Note(format!(
                        "[{}/{}] {reason}（等完自动继续）",
                        idx + 1,
                        total_names
                    )));
                    if !w32::sleep_interruptible(wait, watcher) {
                        halted = true;
                        break;
                    }
                }
                Verdict::Halt(block) => {
                    emit(Event::Stop(format!(
                        "[{}/{}] 停止：{block}",
                        idx + 1,
                        total_names
                    )));
                    watcher.stop(&block);
                    stopped = Some(block);
                    halted = true;
                    break;
                }
            }
        }
        if halted {
            break;
        }

        emit(Event::Start {
            index: idx + 1,
            total: total_names,
            name: name.clone(),
        });
        let opened = open_contact(cfg, watcher, name);
        let info = match opened {
            Ok(info) => info,
            Err(e) => {
                emit(Event::Failed {
                    name: name.clone(),
                    reason: format!("打开失败：{e}"),
                });
                logx::warn(&format!("批量：{name} 打开失败 - {e}"));
                state.failed.insert(name.clone(), e);
                save_state(&path, &mut state, cfg);
                continue;
            }
        };
        emit(Event::Opened {
            name: name.clone(),
            info: info.clone(),
        });
        logx::info(&format!("批量：{name} 已打开（标题 {info}）"));

        if watcher.poll() {
            stopped = watcher.reason().map(|s| s.to_string());
            break;
        }
        let messages = text::build_messages(cfg, per as usize, &pools, None, name);
        let (sent, reason) = {
            let mut sender = Sender::new(cfg, messages, watcher, name.clone(), governor);
            let _ = sender.run(false, Some(cfg.countdown));
            (sender.sent, sender.stop_reason())
        };
        if sent > 0 {
            state.done.insert(name.clone(), sent as u32);
            state.failed.remove(name);
            emit(Event::Sent {
                name: name.clone(),
                sent,
            });
        } else {
            let why = reason.clone().unwrap_or_else(|| "未发出任何消息".into());
            state.failed.insert(name.clone(), why.clone());
            emit(Event::Failed {
                name: name.clone(),
                reason: why,
            });
        }
        save_state(&path, &mut state, cfg);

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
            let why = reason.unwrap_or_default();
            emit(Event::Stop(format!("提前结束整批：{why}")));
            stopped = Some(why);
            break;
        }
        if !w32::sleep_interruptible(cfg.batch_gap, watcher) {
            stopped = watcher.reason().map(|s| s.to_string());
            break;
        }
    }

    Outcome {
        done: state.done.len(),
        failed: state.failed.len(),
        total: total_names,
        stopped,
        state_path: path,
    }
}

/// 清掉 state 里的失败标记，返回清掉的人数。已成功的人保留 —— 重跑时仍会跳过。
pub fn retry_failed(cfg: &Config) -> usize {
    let path = state_path(cfg);
    if !path.exists() {
        return 0;
    }
    let mut state = match std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<State>(&t).ok())
    {
        Some(s) => s,
        None => return 0,
    };
    let n = state.failed.len();
    state.failed.clear();
    save_state(&path, &mut state, cfg);
    n
}

/// 命令行入口。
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
        let total = names.len() as f64 * (per as f64 * interval + cfg.batch_gap);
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

    watcher.try_grab();
    if watcher.grabbed() {
        println!("  · 中止键 {} 已注册为全局热键。", watcher.name);
    } else {
        println!("  · 中止键 {} 走轮询检测。", watcher.name);
    }

    let mut governor = crate::rate::for_config(&cfg);
    let outcome = execute(&cfg, watcher, &mut governor, &names, per, |ev| match ev {
        Event::Start { index, total, name } => {
            println!("\n[{index}/{total}] → {name}");
        }
        Event::Opened { info, .. } => println!("  ✓ 已打开：{info}"),
        Event::Sent { sent, .. } => println!("  ✓ 发出 {sent} 条"),
        Event::Failed { name, reason } => println!("  ✗ {name}：{reason}"),
        Event::Skipped { index, total, name } => {
            println!("\n[{index}/{total}] 跳过（已完成）{name}")
        }
        Event::Note(msg) | Event::Stop(msg) => println!("{msg}"),
    });

    println!("\n【批量结果】");
    println!("  成功：{} 人", outcome.done);
    if outcome.failed > 0 {
        println!("  失败：{} 人", outcome.failed);
    }
    if let Some(why) = &outcome.stopped {
        println!("  提前结束：{why}");
    }
    println!("  状态文件：{}", outcome.state_path.display());
    println!("  重新跑时加 --resume 会跳过已完成的人。");
    if cfg.save_config {
        crate::config::save(&cfg);
    }
    println!("\n日志已写入：{}", log_path.display());
    0
}
