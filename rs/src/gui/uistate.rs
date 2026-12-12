//! 面板的界面状态：窗口位置/大小、深色开关、批量区展开状态。
//!
//! 和 `sender_config.json` 分开存：这些不是发送参数，清配置时不该一起丢，
//! 也不该被 `--no-save` 影响。

use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct UiState {
    pub x: i32,
    pub y: i32,
    /// 0 表示"用默认尺寸"。
    pub w: i32,
    pub h: i32,
    pub dark: bool,
    /// 用户手动改过深色开关（否则每次启动跟随系统）。
    pub dark_manual: bool,
    pub batch_open: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            x: 140,
            y: 40,
            w: 0,
            h: 0,
            dark: super::theme::system_dark(),
            dark_manual: false,
            batch_open: false,
        }
    }
}

pub fn path() -> PathBuf {
    crate::config::app_dir().join("ui_state.json")
}

pub fn load() -> UiState {
    let raw = std::fs::read_to_string(path()).ok();
    match raw.and_then(|s| serde_json::from_str::<UiState>(&s).ok()) {
        Some(mut st) => {
            // 没手动改过就继续跟随系统，避免系统换主题后面板还停在旧配色
            if !st.dark_manual {
                st.dark = super::theme::system_dark();
            }
            st
        }
        None => UiState::default(),
    }
}

pub fn save(st: &UiState) {
    let path = path();
    let Ok(text) = serde_json::to_string_pretty(st) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if let Ok(mut f) = std::fs::File::create(&tmp) {
        if f.write_all(text.as_bytes()).is_ok() {
            let _ = f.flush();
        }
    }
    // 同卷 rename 是原子的；杀软/索引器瞬时占用会失败，忽略即可
    let _ = std::fs::rename(&tmp, &path);
}
