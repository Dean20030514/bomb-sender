//! 命令行参数（clap derive），与 Python 版 v2.3 的参数一一对应。

use clap::Parser;

use crate::config::Config;

const EPILOG: &str = "\
示例：
  轰炸.exe -c \"测试\" -n 20 -d 5 --target wechat
  轰炸.exe -c \"打卡 {n}/{total}\" -n 10 -d 5 --target wechat --title-contains 文件传输助手
  轰炸.exe -f 内容.txt --split-lines -n 50 -d 8 --jitter 3 --vary space
  轰炸.exe -c \"你好\" -n 5 --window 09:00-18:00
  轰炸.exe --batch 示例-联系人.txt --per-contact 3 -d 8 --target wechat
  轰炸.exe -c \"测试\" -n 5 --dry-run --preview 3
  轰炸.exe --self-test
";

#[derive(Parser, Debug, Clone)]
#[command(
    name = "轰炸",
    version = "3.0",
    about = "前台窗口自动发送器：把内容粘贴到焦点输入框并发送。",
    after_help = EPILOG
)]
pub struct Cli {
    // 内容
    #[arg(short = 'c', long)]
    pub content: Option<String>,
    #[arg(short = 'f', long)]
    pub file: Option<String>,
    #[arg(long = "split-lines")]
    pub split_lines: bool,
    #[arg(long)]
    pub pool: Option<String>,
    #[arg(long)]
    pub weights: Option<String>,
    #[arg(long)]
    pub vary: Option<String>,
    #[arg(long)]
    pub seed: Option<u64>,

    // 节奏
    #[arg(short = 'n', long)]
    pub count: Option<u32>,
    #[arg(short = 'd', long)]
    pub delay: Option<f64>,
    #[arg(long)]
    pub settle: Option<f64>,
    #[arg(long)]
    pub jitter: Option<f64>,
    #[arg(long)]
    pub countdown: Option<f64>,
    #[arg(long = "press-key")]
    pub press_key: Option<String>,
    #[arg(long)]
    pub window: Option<String>,
    #[arg(long = "outside-window")]
    pub outside_window: Option<String>,

    // 安全
    #[arg(long)]
    pub target: Option<String>,
    #[arg(long = "target-wait")]
    pub target_wait: Option<f64>,
    #[arg(long = "title-contains")]
    pub title_contains: Option<String>,
    #[arg(long = "title-exclude")]
    pub title_exclude: Option<String>,
    #[arg(long = "lock-window")]
    pub lock_window: bool,
    #[arg(long = "strict-window")]
    pub strict_window: bool,
    #[arg(long = "verify-first")]
    pub verify_first: bool,
    #[arg(long = "no-restore-clipboard")]
    pub no_restore_clipboard: bool,
    #[arg(long = "no-clear-input")]
    pub no_clear_input: bool,
    #[arg(long = "max-per-hour")]
    pub max_per_hour: Option<u32>,
    #[arg(long = "max-per-day")]
    pub max_per_day: Option<u32>,
    #[arg(long = "max-per-chat-hour")]
    pub max_per_chat_hour: Option<u32>,
    #[arg(long = "no-limits")]
    pub no_limits: bool,
    #[arg(long = "backoff-on-fail")]
    pub backoff_on_fail: Option<f64>,
    #[arg(long = "allow-multi")]
    pub allow_multi: bool,

    // 批量
    #[arg(long)]
    pub batch: Option<String>,
    #[arg(long = "per-contact")]
    pub per_contact: Option<u32>,
    #[arg(long = "batch-gap")]
    pub batch_gap: Option<f64>,
    #[arg(long)]
    pub resume: bool,
    #[arg(long)]
    pub state: Option<String>,
    #[arg(long = "search-hotkey")]
    pub search_hotkey: Option<String>,
    #[arg(long = "search-wait")]
    pub search_wait: Option<f64>,
    #[arg(long = "open-wait")]
    pub open_wait: Option<f64>,
    #[arg(long = "skip-title-check")]
    pub skip_title_check: bool,

    // 运行方式
    #[arg(long)]
    pub hotkey: Option<String>,
    #[arg(long = "dry-run")]
    pub dry_run: bool,
    #[arg(long)]
    pub preview: Option<usize>,
    #[arg(long = "self-test")]
    pub self_test: bool,
    #[arg(short = 'y', long = "yes")]
    pub yes: bool,
    #[arg(long = "no-save")]
    pub no_save: bool,
    #[arg(short = 'v', long)]
    pub verbose: bool,
}

impl Cli {
    /// 把命令行覆盖到配置上。语义与 Python 版 apply_args 一致：
    /// 只有显式给出的参数才覆盖（配置文件里的值作为缺省）。
    pub fn apply(&self, cfg: &mut Config) {
        if let Some(path) = &self.file {
            match std::fs::read_to_string(path) {
                Ok(s) => cfg.content = s,
                Err(e) => {
                    println!("文件读取失败：{path}（{e}）");
                    std::process::exit(2);
                }
            }
        }
        if let Some(v) = &self.content {
            cfg.content = v.clone();
        }

        macro_rules! set {
            ($field:ident) => {
                if let Some(v) = &self.$field {
                    cfg.$field = v.clone();
                }
            };
        }
        macro_rules! set_num {
            ($field:ident) => {
                if let Some(v) = self.$field {
                    cfg.$field = v;
                }
            };
        }
        set_num!(count);
        set_num!(delay);
        set_num!(settle);
        set_num!(jitter);
        set_num!(countdown);
        set_num!(seed);
        set_num!(target_wait);
        set_num!(max_per_hour);
        set_num!(max_per_day);
        set_num!(max_per_chat_hour);
        set_num!(backoff_on_fail);
        set_num!(per_contact);
        set_num!(batch_gap);
        set_num!(search_wait);
        set_num!(open_wait);
        set!(press_key);
        set!(pool);
        set!(weights);
        set!(vary);
        set!(window);
        set!(outside_window);
        set!(target);
        set!(title_contains);
        set!(title_exclude);
        set!(hotkey);
        set!(batch);
        set!(state);
        set!(search_hotkey);

        if let Some(n) = self.preview {
            cfg.preview = n;
        }
        if self.split_lines {
            cfg.split_lines = true;
        }
        if self.no_restore_clipboard {
            cfg.restore_clipboard = false;
        }
        if self.no_clear_input {
            cfg.clear_input = false;
        }
        if self.no_limits {
            cfg.max_per_hour = 0;
            cfg.max_per_day = 0;
            cfg.max_per_chat_hour = 0;
        }
        cfg.lock_window = self.lock_window || cfg.lock_window;
        cfg.strict_window = self.strict_window || cfg.strict_window;
        cfg.verify_first = self.verify_first || cfg.verify_first;
        cfg.skip_title_check = self.skip_title_check || cfg.skip_title_check;
        cfg.dry_run = self.dry_run;
        cfg.skip_confirm = self.yes;
        cfg.allow_multi = self.allow_multi;
        cfg.resume = self.resume || cfg.resume;
        cfg.save_config = !self.no_save;
    }
}
