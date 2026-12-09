//! 发送核心：窗口校验 → 清空输入框 → 粘贴 → 等待提交 → 发送键。

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use crate::config::Config;
use crate::logx;
use crate::rate::RateGovernor;
use crate::timewin::{fmt_duration, paste_commit_delay};
use crate::w32::{self, AbortWatcher, Snapshot};

pub struct Sender<'a> {
    cfg: &'a Config,
    messages: Vec<String>,
    watcher: &'a mut AbortWatcher,
    chat_key: String,
    governor: &'a mut RateGovernor,
    pub sent: usize,
    pub failed: usize,
    quiet: bool,
    started: Option<Instant>,
    intervals: VecDeque<f64>,
    last_tick: Option<Instant>,
    window_pid: u32,
    targets: HashSet<String>,
    title_need: Vec<String>,
    title_deny: Vec<String>,
    chord: Vec<String>,
    clip_snap: Option<Snapshot>,
    main_warned: bool,
}

impl<'a> Sender<'a> {
    pub fn new(
        cfg: &'a Config,
        messages: Vec<String>,
        watcher: &'a mut AbortWatcher,
        chat_key: String,
        governor: &'a mut RateGovernor,
    ) -> Self {
        Self {
            cfg,
            messages,
            watcher,
            chat_key,
            governor,
            sent: 0,
            failed: 0,
            quiet: false,
            started: None,
            intervals: VecDeque::new(),
            last_tick: None,
            window_pid: 0,
            targets: w32::target_processes(&cfg.target),
            title_need: w32::split_patterns(&cfg.title_contains),
            title_deny: w32::split_patterns(&cfg.title_exclude),
            chord: w32::parse_chord(&cfg.press_key),
            clip_snap: None,
            main_warned: false,
        }
    }

    pub fn stop_reason(&self) -> Option<String> {
        self.watcher.reason().map(|s| s.to_string())
    }

    pub fn set_quiet(&mut self, q: bool) {
        self.quiet = q;
    }

    fn say(&self, text: &str) {
        if !self.quiet {
            println!("{text}");
        }
    }

    // ---------- 窗口校验 ----------
    fn check_windows(&mut self) -> Result<(), String> {
        let (title, pid) = w32::get_foreground_window();
        let class = w32::window_class();

        if self.cfg.lock_window && self.window_pid != 0 && pid != 0 && pid != self.window_pid {
            return Err(format!(
                "前台窗口已切换：pid {pid}（{title:?}）!= 锁定 pid {}",
                self.window_pid
            ));
        }

        if !self.targets.is_empty() {
            let name = w32::process_name(pid);
            if name.is_empty() || !self.targets.contains(&name) {
                let mut req: Vec<&String> = self.targets.iter().collect();
                req.sort();
                return Err(format!(
                    "前台不是目标进程：{}（{title:?}），要求 {req:?}",
                    if name.is_empty() { "?" } else { &name }
                ));
            }
        }

        if !self.title_deny.is_empty() && w32::title_excluded(&title, &self.title_deny) {
            return Err(format!("前台窗口命中排除规则：{title:?}"));
        }

        if !self.title_need.is_empty() && !w32::title_matches(&title, &self.title_need) {
            return Err(format!(
                "前台窗口标题不匹配：{title:?}，要求包含 {:?}",
                self.title_need
            ));
        }

        if w32::is_main_window(&title, &class) && self.title_need.is_empty() {
            let msg = format!(
                "前台是客户端主窗口（{title:?}，类 {}），标题里没有会话名，无法确认发给了谁。\
                 微信请双击会话把聊天拉成独立窗口，或用 --title-contains 指定会话名。",
                if class.is_empty() { "?" } else { &class }
            );
            if self.cfg.strict_window {
                return Err(msg);
            }
            if !self.main_warned {
                self.main_warned = true;
                self.say(&format!("  ! {msg}"));
            }
        }
        Ok(())
    }

    fn check_uipi(&self) -> bool {
        let (_t, pid) = w32::get_foreground_window();
        let target = w32::integrity_level(pid);
        let mine = w32::self_integrity();
        match (target, mine) {
            (Some(t), Some(m)) if t > m => {
                self.say(
                    "  ! 目标窗口以更高权限运行（完整性级别更高）。SendInput 会被系统静默丢弃，\
                     表面报成功但一个字都发不出去。请以管理员身份运行本工具。",
                );
                true
            }
            _ => false,
        }
    }

    // ---------- 内容写入 ----------
    fn set_clipboard(&self, text: &str) -> bool {
        for attempt in 0..3 {
            if w32::clip::set(text) && w32::clip::get() == text {
                return true;
            }
            logx::debug(&format!("剪贴板写入失败(第{}次)", attempt + 1));
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        false
    }

    fn write_content(&self, text: &str) -> Result<(), String> {
        if self.set_clipboard(text) {
            w32::paste()
        } else {
            logx::warn("剪贴板不可用，回退到直接键入");
            w32::type_text(text)
        }
    }

    /// 粘贴前清空输入框：上一轮残留或用户草稿会被拼进来一起发出去。
    fn clear_input(&self) {
        let ctrl_a = w32::parse_chord("ctrl+a");
        for _ in 0..2 {
            let _ = w32::chord(&ctrl_a);
            w32::sleep_ms(30);
            let _ = w32::press("delete");
            w32::sleep_ms(30);
        }
        w32::release_modifiers();
    }

    // ---------- 单条 ----------
    fn send_one(&mut self, text: &str) -> Result<bool, String> {
        self.check_windows()?;

        let key = self.chat_key.clone();
        if let Some(block) = self.governor.check(&key) {
            return Err(format!("速率护栏：{block}"));
        }

        if self.cfg.clear_input {
            self.clear_input();
        }
        self.write_content(text)?;

        let wait = self.cfg.settle.max(paste_commit_delay(text));
        if wait > 0.0 && !w32::sleep_interruptible(wait, self.watcher) {
            return Ok(false);
        }
        // 粘贴是异步提交的，回车前再确认一次窗口没变
        self.check_windows()?;
        let result = w32::chord(&self.chord);
        w32::release_modifiers(); // finally：别让修饰键卡住
        result?;
        self.governor.record(&key);
        Ok(true)
    }

    fn next_delay(&mut self) -> f64 {
        let mut delay = self.cfg.delay;
        if self.cfg.jitter > 0.0 {
            // 用时间做抖动源即可：这里不需要可复现
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as f64)
                .unwrap_or(0.0);
            let unit = nanos / 1_000_000_000.0;
            delay += (unit * 2.0 - 1.0) * self.cfg.jitter;
        }
        delay.max(0.0)
    }

    fn render_progress(&mut self, done: usize, total: usize) {
        let elapsed = self
            .started
            .map(|s| s.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        let mut rate = if elapsed > 0.0 { done as f64 / elapsed } else { 0.0 };
        let mut remain = if rate > 0.0 { (total - done) as f64 / rate } else { 0.0 };
        if !self.intervals.is_empty() {
            let mean: f64 = self.intervals.iter().sum::<f64>() / self.intervals.len() as f64;
            if mean > 0.0 {
                remain = (total - done) as f64 * mean;
                rate = 1.0 / mean;
            }
        }
        let pct = if total > 0 { done as f64 / total as f64 * 100.0 } else { 100.0 };
        let bar_len = 18usize;
        let filled = (bar_len as f64 * pct / 100.0) as usize;
        let bar: String = "█".repeat(filled.min(bar_len)) + &"·".repeat(bar_len - filled.min(bar_len));
        let line = format!(
            "\r[{bar}] {done}/{total} {pct:5.1}% | 已用 {} | ETA {} | 失败 {}",
            fmt_duration(elapsed),
            fmt_duration(remain),
            self.failed
        );
        print!("{line:<96}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = rate;
    }

    fn await_target(&mut self) -> bool {
        let mut what = if self.targets.is_empty() {
            "任意窗口".to_string()
        } else {
            let mut v: Vec<&String> = self.targets.iter().collect();
            v.sort();
            format!("{v:?}")
        };
        if !self.title_need.is_empty() {
            what.push_str(&format!(" + 标题含 {:?}", self.title_need));
        }
        self.say(&format!(
            "  等待前台切到目标 {what}，最多 {:.0} 秒…",
            self.cfg.target_wait
        ));
        let deadline = Instant::now() + std::time::Duration::from_secs_f64(self.cfg.target_wait);
        while Instant::now() < deadline {
            if self.watcher.poll() {
                if !self.quiet {
                    println!();
                }
                return false;
            }
            if self.check_windows().is_ok() {
                self.say("\r  已确认目标窗口 ✓");
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        if !self.quiet {
            println!();
        }
        false
    }

    fn snapshot_clipboard(&mut self) {
        if !self.cfg.restore_clipboard {
            return;
        }
        let snap = w32::clip::snapshot();
        if snap.has_nontext {
            self.say("  · 剪贴板里有图片/文件等非文本内容，结束后只能恢复其中的文本。");
        }
        self.clip_snap = Some(snap);
    }

    fn restore_clipboard(&mut self) {
        if !self.cfg.restore_clipboard {
            return;
        }
        if let Some(snap) = self.clip_snap.take() {
            if w32::clip::restore(&snap) {
                logx::info("已恢复原剪贴板内容");
            }
        }
    }

    // ---------- 主循环 ----------
    pub fn run(&mut self, await_target: bool, countdown: Option<f64>) -> Result<(), String> {
        let total = self.messages.len();
        self.started = Some(Instant::now());
        self.last_tick = self.started;
        self.snapshot_clipboard();
        self.check_uipi();

        if self.cfg.lock_window {
            let (_t, pid) = w32::get_foreground_window();
            self.window_pid = pid;
            if pid != 0 {
                logx::info(&format!("锁定前台窗口：pid={pid}"));
            }
        }

        if await_target && (!self.targets.is_empty() || !self.title_need.is_empty()) {
            if !self.await_target() {
                let reason = self
                    .watcher
                    .reason()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        format!("等待 {:.0}s 内未切到目标窗口", self.cfg.target_wait)
                    });
                self.watcher.stop(&reason);
                self.finish();
                return Ok(());
            }
        }

        let wait = countdown.unwrap_or(self.cfg.countdown);
        if wait > 0.0 {
            self.say(&format!("  {wait:.0} 秒后开始，请切到目标窗口…"));
            if !w32::sleep_interruptible(wait, self.watcher) {
                self.finish();
                return Ok(());
            }
        }

        if !self.quiet {
            println!();
        }
        let mut index = 0usize;
        while index < total {
            if self.watcher.poll() {
                break;
            }
            let text = self.messages[index].clone();
            if w32::failsafe() {
                self.watcher.stop("鼠标移至屏幕左上角（FailSafe）");
                break;
            }
            match self.send_one(&text) {
                Ok(true) => self.sent += 1,
                Ok(false) => break, // 等待期间被中止，这条没按发送键
                Err(msg) => {
                    self.failed += 1;
                    logx::error(&format!("第 {} 条发送异常：{msg}", index + 1));
                    let fatal = msg.contains("前台窗口已切换")
                        || msg.contains("前台不是目标进程")
                        || msg.contains("前台窗口标题不匹配")
                        || msg.contains("命中排除规则")
                        || msg.contains("速率护栏");
                    if fatal {
                        self.watcher.stop(&msg);
                        break;
                    }
                    if self.cfg.backoff_on_fail > 0.0 {
                        self.say(&format!(
                            "  ! 退避 {:.0}s 后继续…",
                            self.cfg.backoff_on_fail
                        ));
                        if !w32::sleep_interruptible(self.cfg.backoff_on_fail, self.watcher) {
                            break;
                        }
                    }
                }
            }

            let now = Instant::now();
            if let Some(last) = self.last_tick {
                self.intervals.push_back(now.duration_since(last).as_secs_f64());
                if self.intervals.len() > 20 {
                    self.intervals.pop_front();
                }
            }
            self.last_tick = Some(now);
            self.render_progress(self.sent + self.failed, total);

            if self.cfg.verify_first && index == 0 && self.sent == 1 {
                self.say("\n  · 已发送第 1 条，检查目标窗口是否收到。");
                print!("  继续发送？(Y/n): ");
                use std::io::Write;
                let _ = std::io::stdout().flush();
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                let ans = line.trim().to_lowercase();
                if ans == "n" || ans == "no" || ans == "否" {
                    self.watcher.stop("首条校验后人工停止");
                    break;
                }
            }

            if index + 1 < total {
                let delay = self.next_delay();
                if !w32::sleep_interruptible(delay, self.watcher) {
                    break;
                }
            }
            index += 1;
        }

        self.finish();
        Ok(())
    }

    fn finish(&mut self) {
        if !self.quiet {
            println!();
        }
        self.summary();
        self.restore_clipboard();
    }

    pub fn summary(&mut self) {
        let elapsed = self.started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
        let planned = self.messages.len();
        let done = self.sent + self.failed;
        self.say("\n【执行结果】");
        self.say(&format!("  计划发送：{planned} 条"));
        self.say(&format!("  成功发送：{} 条", self.sent));
        if self.failed > 0 {
            self.say(&format!("  失败条数：{} 条", self.failed));
        }
        self.say(&format!(
            "  实际耗时：{:.1}s（{}）",
            elapsed,
            fmt_duration(elapsed)
        ));
        if elapsed > 0.0 && self.sent > 0 {
            self.say(&format!("  平均速度：{:.2} 条/秒", self.sent as f64 / elapsed));
        }
        if done < planned {
            let reason = self.watcher.reason().unwrap_or("未知原因").to_string();
            self.say(&format!(
                "  提前结束：剩余 {} 条未发送（{reason}）",
                planned - done
            ));
        }
        let stats = self.governor.stats();
        self.say(&format!("  {stats}"));
        logx::info(&format!(
            "完成 计划={planned} 成功={} 失败={} 耗时={:.1}s 结束原因={}",
            self.sent,
            self.failed,
            elapsed,
            self.watcher.reason().unwrap_or("正常完成")
        ));
    }
}
