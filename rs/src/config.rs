//! 配置：JSON 往返 + 校验。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::logx;
use crate::text;
use crate::timewin;
use crate::w32;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    // 内容与条数
    pub content: String,
    pub count: u32,
    pub split_lines: bool,
    pub pool: String,
    pub weights: String,
    pub vary: String,
    pub seed: u64,

    // 节奏
    pub delay: f64,
    pub settle: f64,
    pub jitter: f64,
    pub countdown: f64,
    pub press_key: String,

    // 安全护栏
    pub target: String,
    pub target_wait: f64,
    pub title_contains: String,
    pub title_exclude: String,
    pub lock_window: bool,
    pub strict_window: bool,
    pub verify_first: bool,
    pub restore_clipboard: bool,
    pub clear_input: bool,
    pub max_per_hour: u32,
    pub max_per_day: u32,
    pub max_per_chat_hour: u32,
    /// 短窗模型：120 秒内最多 6 次写动作，第 7 次进 30–75 秒冷却。
    pub short_window: bool,
    /// 节奏档位：natural（默认）/ calm / fast / off，只影响限流形状，不改间隔。
    pub preset: String,
    pub backoff_on_fail: f64,
    pub window: String,
    pub outside_window: String,

    // 运行方式
    pub hotkey: String,
    pub batch_gap: f64,
    pub search_hotkey: String,
    pub search_wait: f64,
    pub open_wait: f64,
    /// 联系人列表路径：面板上填了它就按批量跑，也写回配置（下次打开还记得）。
    pub batch: String,

    // 只对本次运行有意义，不写回配置文件
    #[serde(skip)]
    pub dry_run: bool,
    #[serde(skip)]
    pub skip_confirm: bool,
    #[serde(skip)]
    pub save_config: bool,
    #[serde(skip)]
    pub allow_multi: bool,
    #[serde(skip)]
    pub preview: usize,
    #[serde(skip)]
    pub per_contact: u32,
    #[serde(skip)]
    pub resume: bool,
    #[serde(skip)]
    pub state: String,
    #[serde(skip)]
    pub skip_title_check: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            content: String::new(),
            count: 10,
            split_lines: false,
            pool: String::new(),
            weights: String::new(),
            vary: "none".to_string(),
            seed: 0,
            delay: 3.0,
            settle: 0.3,
            jitter: 1.0,
            countdown: 5.0,
            press_key: "enter".to_string(),
            target: String::new(),
            target_wait: 15.0,
            title_contains: String::new(),
            title_exclude: String::new(),
            lock_window: false,
            strict_window: false,
            verify_first: false,
            restore_clipboard: true,
            clear_input: true,
            max_per_hour: 60,
            max_per_day: 200,
            max_per_chat_hour: 30,
            short_window: true,
            preset: "natural".to_string(),
            backoff_on_fail: 30.0,
            window: String::new(),
            outside_window: "skip".to_string(),
            hotkey: "f12".to_string(),
            batch_gap: 8.0,
            search_hotkey: "ctrl+f".to_string(),
            search_wait: 0.9,
            open_wait: 0.8,
            dry_run: false,
            skip_confirm: false,
            save_config: true,
            allow_multi: false,
            preview: 0,
            batch: String::new(),
            per_contact: 0,
            resume: false,
            state: String::new(),
            skip_title_check: false,
        }
    }
}

/// 相对路径（`--pool` / `--batch` / 配置 / 日志）的解析基准：程序所在目录。
///
/// 环境变量 `BOMB_APP_DIR` 可以覆盖它，给集成测试和便携用法（exe 不在数据目录旁）留口子。
pub fn app_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BOMB_APP_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn config_path() -> PathBuf {
    app_dir().join("sender_config.json")
}

pub fn log_dir() -> PathBuf {
    app_dir().join("logs")
}

pub fn load() -> Config {
    let path = config_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return Config::default(),
    };
    match serde_json::from_str::<Config>(&text) {
        Ok(c) => c,
        Err(e) => {
            println!("  ! 配置文件读取失败，忽略：{e}");
            Config::default()
        }
    }
}

pub fn save(cfg: &Config) {
    let path = config_path();
    match serde_json::to_string_pretty(cfg) {
        Ok(s) => {
            if let Err(e) = std::fs::write(&path, s) {
                logx::warn(&format!("配置保存失败：{e}"));
            } else {
                logx::info(&format!("配置已保存到 {}", path.display()));
            }
        }
        Err(e) => logx::warn(&format!("配置序列化失败：{e}")),
    }
}

impl Config {
    /// 返回 Err(消息) 表示参数不可用；会顺手打印若干提示。
    pub fn validate(&mut self) -> Result<(), String> {
        self.press_key = if self.press_key.trim().is_empty() {
            "enter".to_string()
        } else {
            self.press_key.trim().to_lowercase()
        };
        if self.content.trim().is_empty() {
            return Err("发送内容为空。用 -c 指定内容，或 -f 指定文件。".into());
        }
        if self.count < 1 {
            return Err("条数至少为 1。".into());
        }
        if self.delay < 0.0 || self.settle < 0.0 || self.jitter < 0.0 {
            return Err("间隔/等待时间不能为负。".into());
        }
        if !text::VARY_MODES.contains(&self.vary.as_str()) {
            return Err(format!("--vary 只能是 {}", text::VARY_MODES.join("/")));
        }
        if !self.window.is_empty() && timewin::parse_window(&self.window).is_none() {
            return Err(format!(
                "--window {:?} 格式不对，应形如 09:00-18:00",
                self.window
            ));
        }
        if !self.target.is_empty() && w32::target_processes(&self.target).is_empty() {
            return Err(format!("无法解析 --target {:?}", self.target));
        }
        if crate::rate::profile_of(&self.preset).is_none() {
            return Err(format!(
                "--preset 只能是 natural / calm / fast / off（当前 {:?}）",
                self.preset
            ));
        }
        if self.jitter > self.delay && self.delay > 0.0 {
            println!("  ! 抖动幅度大于间隔，部分间隔可能被压到 0。");
        }
        if self.delay < 2.5 {
            println!(
                "  ! 间隔 < 2.5 秒：公开资料里没有支持这个节奏安全的证据，\
                 建议 >= 5 秒并配合 --jitter。"
            );
        }
        if self.title_contains.is_empty() && !self.target.is_empty() && self.batch.is_empty() {
            println!(
                "  · 提示：只校验进程挡不住在微信内部切错聊天窗口；\
                 加 --title-contains 会话名 更稳（微信需把会话拉成独立聊天窗）。"
            );
        }
        Ok(())
    }
}
