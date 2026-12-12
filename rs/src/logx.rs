//! 极简日志：一次运行一个文件，同时可选打到 stderr。不引 log/env_logger。
//!
//! v3.4：文件改为**首次写入时才创建**（以前每个跑过 `--self-test` 或空跑的进程
//! 都会留下一个空文件），并在启动时清掉 7 天前的旧日志。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

struct Logger {
    path: PathBuf,
    file: Mutex<Option<File>>,
    verbose: bool,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

fn logger() -> Option<&'static Logger> {
    LOGGER.get()
}

/// 建立 logs/send_YYYYmmdd_HHMMSS.log 的路径（不立即创建文件），返回该路径。
pub fn init(cfg: &crate::config::Config, verbose: bool) -> PathBuf {
    let dir = crate::config::log_dir();
    let _ = std::fs::create_dir_all(&dir);
    prune(&dir, 7);
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let path = dir.join(format!("send_{stamp}.log"));
    let _ = LOGGER.set(Logger {
        path: path.clone(),
        file: Mutex::new(None),
        verbose,
    });
    // 配置里 verbose 没存，命令行 -v 才是权威
    let _ = cfg;
    path
}

/// 清掉 `keep_days` 天前的 send_*.log；失败静默（日志清理不该影响发送）。
fn prune(dir: &Path, keep_days: u64) {
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(keep_days * 24 * 3600))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("send_") || !name.ends_with(".log") {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .map(|t| t < cutoff)
            .unwrap_or(false);
        if old {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn write(level: &str, msg: &str) {
    let line = format!("{} {:<7} {}\n", chrono::Local::now().format("%H:%M:%S"), level, msg);
    if let Some(l) = logger() {
        if let Ok(mut guard) = l.file.lock() {
            if guard.is_none() {
                // 第一次真正写日志时才落盘：空跑不再留下空文件。
                *guard = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&l.path)
                    .ok();
            }
            if let Some(f) = guard.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }
    // 默认只写日志文件，-v 才同时打到 stderr。
    // 多打一行 stderr 会让 --dry-run 的快照对不上。
    if logger().map(|l| l.verbose).unwrap_or(false) {
        eprint!("  [{level}] {msg}\n");
    }
}

pub fn info(msg: &str) {
    write("INFO", msg);
}

pub fn warn(msg: &str) {
    write("WARNING", msg);
}

pub fn error(msg: &str) {
    write("ERROR", msg);
}

pub fn debug(msg: &str) {
    if logger().map(|l| l.verbose).unwrap_or(false) {
        write("DEBUG", msg);
    }
}
