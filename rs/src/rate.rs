//! 速率护栏：滚动 1 小时 / 24 小时 / 单会话 1 小时。触线自停。

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

pub struct RateGovernor {
    per_hour: usize,
    per_day: usize,
    per_chat_hour: usize,
    all: VecDeque<Instant>,
    chats: HashMap<String, VecDeque<Instant>>,
}

impl RateGovernor {
    pub fn new(per_hour: u32, per_day: u32, per_chat_hour: u32) -> Self {
        Self {
            per_hour: per_hour as usize,
            per_day: per_day as usize,
            per_chat_hour: per_chat_hour as usize,
            all: VecDeque::new(),
            chats: HashMap::new(),
        }
    }

    fn trim(bucket: &mut VecDeque<Instant>, span: Duration, now: Instant) {
        while let Some(front) = bucket.front() {
            if now.duration_since(*front) > span {
                bucket.pop_front();
            } else {
                break;
            }
        }
    }

    /// None = 可以发；Some(原因) = 该停。
    pub fn check(&mut self, chat_key: &str) -> Option<String> {
        let now = Instant::now();
        Self::trim(&mut self.all, Duration::from_secs(86400), now);
        if self.per_day > 0 && self.all.len() >= self.per_day {
            return Some(format!("已达滚动 24 小时上限 {} 条", self.per_day));
        }
        let hour = self
            .all
            .iter()
            .filter(|t| now.duration_since(**t) <= Duration::from_secs(3600))
            .count();
        if self.per_hour > 0 && hour >= self.per_hour {
            return Some(format!("已达滚动 1 小时上限 {} 条", self.per_hour));
        }
        if self.per_chat_hour > 0 && !chat_key.is_empty() {
            let bucket = self.chats.entry(chat_key.to_string()).or_default();
            Self::trim(bucket, Duration::from_secs(3600), now);
            if bucket.len() >= self.per_chat_hour {
                return Some(format!(
                    "会话「{chat_key}」已达滚动 1 小时上限 {} 条",
                    self.per_chat_hour
                ));
            }
        }
        None
    }

    pub fn record(&mut self, chat_key: &str) {
        let now = Instant::now();
        self.all.push_back(now);
        if !chat_key.is_empty() {
            self.chats.entry(chat_key.to_string()).or_default().push_back(now);
        }
    }

    pub fn stats(&mut self) -> String {
        let now = Instant::now();
        Self::trim(&mut self.all, Duration::from_secs(86400), now);
        let hour = self
            .all
            .iter()
            .filter(|t| now.duration_since(**t) <= Duration::from_secs(3600))
            .count();
        format!("本机滚动计数：1 小时 {} 条 / 24 小时 {} 条", hour, self.all.len())
    }
}
