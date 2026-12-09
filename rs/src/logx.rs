//! 极简日志：一次运行一个文件，同时可选打到 stderr。不引 log/env_logger。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

struct Logger {
    file: Mutex<Option<File>>,
    verbose: bool,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

fn logger() -> Option<&'static Logger> {
    LOGGER.get()
}

/// 建立 logs/send_YYYYmmdd_HHMMSS.log，返回路径。
pub fn init(cfg: &crate::config::Config, verbose: bool) -> PathBuf {
    let dir = crate::config::log_dir();
    let _ = std::fs::create_dir_all(&dir);
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let path = dir.join(format!("send_{stamp}.log"));
    let file = OpenOptions::new().create(true).append(true).open(&path).ok();
    let _ = LOGGER.set(Logger {
        file: Mutex::new(file),
        verbose,
    });
    // 配置里 verbose 没存，命令行 -v 才是权威
    let _ = cfg;
    path
}

fn write(level: &str, msg: &str) {
    let line = format!("{} {:<7} {}\n", chrono::Local::now().format("%H:%M:%S"), level, msg);
    if let Some(l) = logger() {
        if let Ok(mut guard) = l.file.lock() {
            if let Some(f) = guard.as_mut() {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }
    // 与 Python 版一致：默认只写日志文件，-v 才同时打到 stderr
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
