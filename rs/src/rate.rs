//! 速率护栏：短窗突发 + 滚动 1 小时 / 24 小时 / 单会话。触线自停或进冷却。
//!
//! 为什么要有短窗这一层：小时配额挡不住"前 10 分钟打 30 条"，而公开的一手失败样本
//! 恰好是这个形状（`wechatauto-replica` v1.2.3：账号因自动化被强制重新登录后，
//! 默认档改成两次发送 ≥2.5–6 秒、120 秒内第 7 次写动作进 30–75 秒冷却，
//! 依据见 `docs/风控调研.md` 的 B 组）。短窗与小时配额是两种形状，缺一个都漏。
//!
//! 计数默认只活在内存里（单次运行内有效）。允许写盘时（`--no-save` 未开启，
//! 且不是 `--allow-multi`）会把时间戳与冷却截止时间持久化到程序目录下的
//! `usage.json`，这样关掉重开也挡得住"跑三轮"——风控看的是动作的时间分布，
//! 不是进程生命周期。
//!
//! 时间戳一律用 Unix 秒（f64）。不能用 `Instant`：跨进程重启它没有意义。
//! 代价是系统时钟回拨可能让计数虚高或放过几条，这个场景比"重启清零"罕见得多。

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::logx;

/// 存盘里的时间戳上限：只保留最近 24 小时，防止文件无限长。
const MAX_ENTRIES: usize = 2000;

/// 节奏档位：一手项目 `wechatauto-replica` 的 `rhythm.py` 里有三档参数，
/// 这里照抄成预设（`docs/风控调研.md` B 组）。`off` 等于只留小时/24 小时/会话。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    pub span: f64,
    pub max: usize,
    pub cd_min: f64,
    pub cd_max: f64,
}

pub const PROFILE_NATURAL: Profile = Profile {
    span: 120.0,
    max: 6,
    cd_min: 30.0,
    cd_max: 75.0,
};
pub const PROFILE_CALM: Profile = Profile {
    span: 300.0,
    max: 3,
    cd_min: 60.0,
    cd_max: 150.0,
};
pub const PROFILE_FAST: Profile = Profile {
    span: 120.0,
    max: 20,
    cd_min: 4.0,
    cd_max: 9.0,
};
pub const PROFILE_OFF: Profile = Profile {
    span: 0.0,
    max: 0,
    cd_min: 0.0,
    cd_max: 0.0,
};

/// 档位名 → 参数。未知名字返回 None（调用方负责报错）。
pub fn profile_of(name: &str) -> Option<Profile> {
    match name.trim().to_lowercase().as_str() {
        "" | "natural" | "默认" => Some(PROFILE_NATURAL),
        "calm" | "安静" => Some(PROFILE_CALM),
        "fast" | "快" => Some(PROFILE_FAST),
        "off" | "关" => Some(PROFILE_OFF),
        _ => None,
    }
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// 冷却时长：区间内取整秒，用时间做随机源即可（不需要可复现）。
fn pick_cooldown(min: f64, max: f64) -> f64 {
    if max <= min {
        return min.max(0.0);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as f64)
        .unwrap_or(0.0);
    let span = max - min;
    min + (nanos / 1_000_000_000.0 * span).round()
}

/// 护栏判定结果。
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// 可以发。
    Allow,
    /// 短窗突发上限：等 `wait` 秒后可以继续（不是终止）。
    Cool { wait: f64, reason: String },
    /// 配额用尽：本次运行该停了。
    Halt(String),
}

#[derive(Serialize, Deserialize, Default)]
struct UsageFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    all: Vec<f64>,
    #[serde(default)]
    chats: HashMap<String, Vec<f64>>,
    /// 短窗冷却截止时刻（Unix 秒）。跨进程也要生效，否则重开一次就绕过冷却。
    #[serde(default)]
    cooldown_until: f64,
}

/// `usage.json` 的读写。写走"临时文件 + rename"，避免半截文件。
pub struct UsageStore {
    path: PathBuf,
    warned: bool,
}

impl UsageStore {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            warned: false,
        }
    }

    fn load(&self) -> UsageFile {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(_) => return UsageFile::default(),
        };
        match serde_json::from_str::<UsageFile>(&text) {
            Ok(mut f) => {
                f.all.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                f
            }
            Err(e) => {
                logx::warn(&format!("usage.json 解析失败，按空计数处理：{e}"));
                UsageFile::default()
            }
        }
    }

    fn save(
        &mut self,
        all: &VecDeque<f64>,
        chats: &HashMap<String, VecDeque<f64>>,
        cooldown_until: f64,
    ) {
        let file = UsageFile {
            version: 2,
            all: all.iter().copied().collect(),
            chats: chats
                .iter()
                .map(|(k, v)| (k.clone(), v.iter().copied().collect()))
                .collect(),
            cooldown_until,
        };
        let Ok(body) = serde_json::to_string(&file) else {
            self.warn_once("usage.json 序列化失败，本次计数不落盘");
            return;
        };
        let tmp = self.path.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, body) {
            self.warn_once(&format!("usage.json 写入失败：{e}"));
            return;
        }
        // Windows 上 rename 走 MoveFileEx(REPLACE_EXISTING)，同卷替换是原子的。
        // 杀软/索引器偶发占用会报 os error 5，重试两次。
        for attempt in 0..3 {
            match std::fs::rename(&tmp, &self.path) {
                Ok(()) => return,
                Err(e) => {
                    if attempt == 2 {
                        self.warn_once(&format!("usage.json 替换失败：{e}"));
                        let _ = std::fs::remove_file(&tmp);
                    } else {
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    }
                }
            }
        }
    }

    fn warn_once(&mut self, msg: &str) {
        if !self.warned {
            self.warned = true;
            logx::warn(msg);
        }
    }
}

pub struct RateGovernor {
    per_hour: usize,
    per_day: usize,
    per_chat_hour: usize,
    /// 短窗开关：关掉后只剩小时/24 小时/会话三档（`--no-short-window` 或 `--no-limits`）。
    short_window: bool,
    profile: Profile,
    all: VecDeque<f64>,
    chats: HashMap<String, VecDeque<f64>>,
    /// 冷却截止时刻。冷却结束后它同时充当短窗的起点：冷却时窗口被清空，
    /// 这样"冷却完立刻又满 6 条"不会连环触发（一手项目同样是清窗）。
    cooldown_until: f64,
    store: Option<UsageStore>,
}

impl RateGovernor {
    /// 只在本次运行内计数。
    pub fn new(per_hour: u32, per_day: u32, per_chat_hour: u32) -> Self {
        Self {
            per_hour: per_hour as usize,
            per_day: per_day as usize,
            per_chat_hour: per_chat_hour as usize,
            short_window: true,
            profile: PROFILE_NATURAL,
            all: VecDeque::new(),
            chats: HashMap::new(),
            cooldown_until: 0.0,
            store: None,
        }
    }

    /// 换档位（`--preset calm` 之类）。
    pub fn with_profile(mut self, p: Profile) -> Self {
        self.profile = p;
        if p.max == 0 || p.span <= 0.0 {
            self.short_window = false;
            self.cooldown_until = 0.0;
        }
        self
    }

    /// 关掉短窗模型（其余三档照旧）。
    pub fn without_short_window(mut self) -> Self {
        self.short_window = false;
        self.profile = PROFILE_OFF;
        self.cooldown_until = 0.0;
        self
    }

    /// 计数跨运行累加：启动时读回 `path` 里的历史时间戳与冷却截止时间。
    pub fn persistent(
        per_hour: u32,
        per_day: u32,
        per_chat_hour: u32,
        path: impl AsRef<Path>,
    ) -> Self {
        let store = UsageStore::new(path);
        let file = store.load();
        let now = now_secs();
        let mut gov = Self {
            per_hour: per_hour as usize,
            per_day: per_day as usize,
            per_chat_hour: per_chat_hour as usize,
            short_window: true,
            profile: PROFILE_NATURAL,
            all: VecDeque::new(),
            chats: HashMap::new(),
            // 时钟回拨时 cooldown_until 可能远超 now，夹到最长冷却以内。
            cooldown_until: if file.cooldown_until > now {
                file.cooldown_until.min(now + PROFILE_NATURAL.cd_max)
            } else {
                0.0
            },
            store: Some(store),
        };
        for t in file.all {
            if now - t <= 86400.0 && t <= now + 60.0 {
                gov.all.push_back(t);
            }
        }
        for (k, v) in file.chats {
            let bucket = gov.chats.entry(k).or_default();
            for t in v {
                if now - t <= 3600.0 && t <= now + 60.0 {
                    bucket.push_back(t);
                }
            }
        }
        gov
    }

    fn trim(bucket: &mut VecDeque<f64>, span: f64, now: f64) {
        while let Some(front) = bucket.front() {
            if now - *front > span {
                bucket.pop_front();
            } else {
                break;
            }
        }
    }

    fn count_within(&self, span: f64, now: f64) -> usize {
        self.all.iter().filter(|t| now - **t <= span).count()
    }

    /// 冷却剩余秒数（0 = 不在冷却中）。
    pub fn cooldown_remaining(&self) -> f64 {
        (self.cooldown_until - now_secs()).max(0.0)
    }

    /// 可注入时间的判定，测试用。会顺手落下冷却截止时间。
    pub fn check_at(&mut self, chat_key: &str, now: f64) -> Verdict {
        let key = chat_key.to_string();

        if self.cooldown_until > now {
            return Verdict::Cool {
                wait: self.cooldown_until - now,
                reason: format!(
                    "短窗冷却中：还剩 {:.0} 秒",
                    self.cooldown_until - now
                ),
            };
        }

        Self::trim(&mut self.all, 86400.0, now);

        if self.short_window {
            // 冷却结束后的记录才算进新窗口（冷却时窗口被重置）。
            let burst = self
                .all
                .iter()
                .filter(|t| **t >= self.cooldown_until && now - **t <= self.profile.span)
                .count();
            if burst >= self.profile.max {
                let wait = pick_cooldown(self.profile.cd_min, self.profile.cd_max);
                self.cooldown_until = now + wait;
                self.save_now();
                return Verdict::Cool {
                    wait,
                    reason: format!(
                        "短窗突发上限：{:.0} 秒内已发 {burst} 条（上限 {}），冷却 {wait:.0} 秒",
                        self.profile.span, self.profile.max
                    ),
                };
            }
        }

        if self.per_day > 0 && self.all.len() >= self.per_day {
            return Verdict::Halt(format!("已达滚动 24 小时上限 {} 条", self.per_day));
        }
        let hour = self.count_within(3600.0, now);
        if self.per_hour > 0 && hour >= self.per_hour {
            return Verdict::Halt(format!("已达滚动 1 小时上限 {} 条", self.per_hour));
        }
        if self.per_chat_hour > 0 && !key.is_empty() {
            let bucket = self.chats.entry(key).or_default();
            Self::trim(bucket, 3600.0, now);
            if bucket.len() >= self.per_chat_hour {
                return Verdict::Halt(format!(
                    "会话「{chat_key}」已达滚动 1 小时上限 {} 条",
                    self.per_chat_hour
                ));
            }
        }
        Verdict::Allow
    }

    /// None = 可以发；Some(原因) = 该等或该停（不区分两者，给"只要一个结果"的调用方）。
    pub fn check(&mut self, chat_key: &str) -> Option<String> {
        match self.check_at(chat_key, now_secs()) {
            Verdict::Allow => None,
            Verdict::Cool { reason, .. } | Verdict::Halt(reason) => Some(reason),
        }
    }

    /// 区分"该等"与"该停"的判定（发送循环用）。
    pub fn verdict(&mut self, chat_key: &str) -> Verdict {
        self.check_at(chat_key, now_secs())
    }

    fn save_now(&mut self) {
        if let Some(store) = self.store.as_mut() {
            let all = self.all.clone();
            let chats = self.chats.clone();
            store.save(&all, &chats, self.cooldown_until);
        }
    }

    pub fn record(&mut self, chat_key: &str) {
        let now = now_secs();
        self.all.push_back(now);
        if !chat_key.is_empty() {
            self.chats.entry(chat_key.to_string()).or_default().push_back(now);
        }
        while self.all.len() > MAX_ENTRIES {
            self.all.pop_front();
        }
        self.save_now();
    }

    pub fn stats(&mut self) -> String {
        let now = now_secs();
        Self::trim(&mut self.all, 86400.0, now);
        let hour = self.count_within(3600.0, now);
        let burst = if self.short_window {
            format!(
                "{:.0} 秒内 {}/{} 条",
                self.profile.span,
                self.all
                    .iter()
                    .filter(|t| **t >= self.cooldown_until && now - **t <= self.profile.span)
                    .count(),
                self.profile.max
            )
        } else {
            "短窗关闭".to_string()
        };
        let scope = if self.store.is_some() {
            "本机滚动计数（含历史运行）"
        } else {
            "本次运行滚动计数"
        };
        format!("{scope}：{burst}；1 小时 {hour} 条 / 24 小时 {} 条", self.all.len())
    }
}

/// 按配置建护栏：只有"允许写盘 + 单实例"时才跨运行累加。
///
/// `--dry-run` 不落盘（否则黄金对照会被历史计数污染）；`--allow-multi` 并行运行时
/// 各进程会互相覆盖计数文件，退化成内存计数更诚实。
pub fn for_config(cfg: &crate::config::Config) -> RateGovernor {
    let persist = cfg.save_config && !cfg.allow_multi && !cfg.dry_run;
    let gov = if persist {
        let path = crate::config::app_dir().join("usage.json");
        logx::info(&format!("速率计数跨运行累加：{}", path.display()));
        RateGovernor::persistent(
            cfg.max_per_hour,
            cfg.max_per_day,
            cfg.max_per_chat_hour,
            path,
        )
    } else {
        RateGovernor::new(cfg.max_per_hour, cfg.max_per_day, cfg.max_per_chat_hour)
    };
    let gov = match profile_of(&cfg.preset) {
        Some(p) => gov.with_profile(p),
        None => gov, // 名字不认识时按 natural（校验阶段已经拦过一次）
    };
    if cfg.short_window {
        gov
    } else {
        gov.without_short_window()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_hits_hour_limit() {
        let mut g = RateGovernor::new(3, 0, 0);
        for _ in 0..3 {
            assert!(g.check("").is_none());
            g.record("");
        }
        assert!(g.check("").unwrap().contains("1 小时上限 3 条"));
    }

    #[test]
    fn persistent_roundtrip_counts_across_restarts() {
        let dir = std::env::temp_dir().join(format!("bomb-rate-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("usage.json");
        let _ = std::fs::remove_file(&path);

        {
            let mut g = RateGovernor::persistent(3, 0, 0, &path);
            g.record("");
            g.record("");
        }
        // 模拟"关掉重开"：新实例应当看到之前那两条
        let mut g = RateGovernor::persistent(3, 0, 0, &path);
        assert!(g.check("").is_none());
        g.record("");
        assert!(g.check("").unwrap().contains("1 小时上限 3 条"));

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn per_chat_bucket_is_separate() {
        let mut g = RateGovernor::new(100, 0, 1);
        g.record("张三");
        assert!(g.check("张三").is_some());
        assert!(g.check("李四").is_none());
    }

    /// 120 秒内第 7 次写动作进冷却，冷却时长落在 30–75 秒。
    #[test]
    fn short_window_triggers_cooldown() {
        let mut g = RateGovernor::new(1000, 1000, 0);
        let t0 = 1_000_000.0;
        for i in 0..PROFILE_NATURAL.max {
            assert_eq!(g.check_at("", t0 + i as f64), Verdict::Allow);
            g.all.push_back(t0 + i as f64);
        }
        match g.check_at("", t0 + 10.0) {
            Verdict::Cool { wait, reason } => {
                assert!((PROFILE_NATURAL.cd_min..=PROFILE_NATURAL.cd_max).contains(&wait));
                assert!(reason.contains("短窗突发上限"));
            }
            other => panic!("期望进入冷却，得到 {other:?}"),
        }
        // 冷却期内再次判定仍是"等"，不是"停"
        match g.check_at("", t0 + 20.0) {
            Verdict::Cool { .. } => {}
            other => panic!("冷却期内应仍为 Cool，得到 {other:?}"),
        }
        // 冷却结束后恢复
        let done = g.cooldown_until + 1.0;
        assert_eq!(g.check_at("", done), Verdict::Allow);
    }

    #[test]
    fn short_window_can_be_disabled() {
        let mut g = RateGovernor::new(1000, 1000, 0).without_short_window();
        let t0 = 1_000_000.0;
        for i in 0..20 {
            g.all.push_back(t0 + i as f64);
        }
        assert_eq!(g.check_at("", t0 + 30.0), Verdict::Allow);
    }

    #[test]
    fn cooldown_survives_restart() {
        let dir = std::env::temp_dir().join(format!("bomb-rate-cool-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("usage.json");
        let _ = std::fs::remove_file(&path);

        {
            let mut g = RateGovernor::persistent(1000, 1000, 0, &path);
            let now = now_secs();
            for i in 0..PROFILE_NATURAL.max {
                g.all.push_back(now - 60.0 + i as f64);
            }
            match g.check_at("", now) {
                Verdict::Cool { .. } => {}
                other => panic!("期望进入冷却，得到 {other:?}"),
            }
        }
        // 重开一次，冷却必须还记得
        let mut g = RateGovernor::persistent(1000, 1000, 0, &path);
        assert!(g.cooldown_remaining() > 0.0);
        assert!(matches!(g.check_verdict_now(), Verdict::Cool { .. }));

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
impl RateGovernor {
    fn check_verdict_now(&mut self) -> Verdict {
        self.check_at("", now_secs())
    }
}
