//! 命令行参数（clap derive）。v3.2 起这是唯一实现；v3.4 起按用途分组显示。
//!
//! `-h` 只列常用项，一次性的调参开关（搜索热键、各种等待、state 路径、
//! 以及被 `--preset` 取代的两个总开关）仍然可用，但不占帮助屏幕。

use clap::Parser;

use crate::config::Config;

const EPILOG: &str = "\
示例：
  轰炸.exe -c \"测试\" -n 20 -d 5 --target wechat
  轰炸.exe -c \"打卡 ｛n｝/｛total｝\" -n 10 -d 5 --target wechat --title-contains 文件传输助手
  轰炸.exe -f 内容.txt --split-lines -n 50 -d 8 --jitter 3 --vary space
  轰炸.exe -c \"你好\" -n 5 --window 09:00-18:00
  轰炸.exe --batch 示例-联系人.txt --per-contact 3 -d 8 --target wechat
  轰炸.exe -c \"测试\" -n 5 --dry-run --preview 3
  轰炸.exe --self-test
";

#[derive(Parser, Debug, Clone)]
#[command(
    name = "轰炸",
    version = "3.4",
    about = "前台窗口自动发送器：把内容粘贴到焦点输入框并发送。",
    after_help = EPILOG
)]
pub struct Cli {
    // ---------- 内容 ----------
    /// 要发送的文本（支持 ｛n｝｛time｝｛rand:a|b｝｛pool｝ 等占位符，写法见 使用说明.txt）
    #[arg(short = 'c', long, help_heading = "内容")]
    pub content: Option<String>,
    /// 从 UTF-8 文本文件读内容
    #[arg(short = 'f', long, help_heading = "内容")]
    pub file: Option<String>,
    /// 按行拆成多条轮流发
    #[arg(long = "split-lines", help_heading = "内容")]
    pub split_lines: bool,
    /// 词库文件，内容里用 {pool} 取词（逗号分隔多个）
    #[arg(long, help_heading = "内容")]
    pub pool: Option<String>,
    /// 多段权重，如 3,1,1（配合独占一行的 --- 分段）
    #[arg(long, help_heading = "内容")]
    pub weights: Option<String>,
    /// 重复内容微变异：none / space / zwj / both
    #[arg(long, help_heading = "内容")]
    pub vary: Option<String>,
    /// 随机种子，同样的种子渲染出同样的内容
    #[arg(long, help_heading = "内容")]
    pub seed: Option<u64>,

    // ---------- 节奏 ----------
    /// 发多少条
    #[arg(short = 'n', long, help_heading = "节奏")]
    pub count: Option<u32>,
    /// 两条之间的间隔秒数（默认 3.0，低于 2.5 会警告）
    #[arg(short = 'd', long, help_heading = "节奏")]
    pub delay: Option<f64>,
    /// 间隔随机浮动幅度秒数（默认 1.0）
    #[arg(long, help_heading = "节奏")]
    pub jitter: Option<f64>,
    /// 粘贴后回车前的最短等待秒数（长文本会自动加长）
    #[arg(long, help_heading = "节奏")]
    pub settle: Option<f64>,
    /// 开始前的倒计时秒数
    #[arg(long, help_heading = "节奏")]
    pub countdown: Option<f64>,
    /// 发送键，支持组合键：enter / ctrl+enter / alt+s
    #[arg(long = "press-key", help_heading = "节奏")]
    pub press_key: Option<String>,
    /// 只在此时段发送，如 09:00-18:00
    #[arg(long, help_heading = "节奏")]
    pub window: Option<String>,
    /// 时段外的处理：skip（跳过）或 wait（等到时段内）
    #[arg(long = "outside-window", help_heading = "节奏")]
    pub outside_window: Option<String>,

    // ---------- 目标与安全 ----------
    /// 目标进程白名单：wechat / qq，或直接写进程名（逗号分隔）
    #[arg(long, help_heading = "目标与安全")]
    pub target: Option<String>,
    /// 前台窗口标题必须包含这个名字（逗号分隔，re: 前缀走正则）
    #[arg(long = "title-contains", help_heading = "目标与安全")]
    pub title_contains: Option<String>,
    /// 标题命中这个就不发（逗号分隔，re: 前缀走正则）
    #[arg(long = "title-exclude", help_heading = "目标与安全")]
    pub title_exclude: Option<String>,
    /// 前台是客户端主窗口、标题里没有会话名时直接拒发
    #[arg(long = "strict-window", help_heading = "目标与安全")]
    pub strict_window: bool,
    /// 锁定开始时那一个窗口，前台换成别的窗口就停
    #[arg(long = "lock-window", help_heading = "目标与安全")]
    pub lock_window: bool,
    /// 等多久切到目标窗口，超时就不发
    #[arg(long = "target-wait", help_heading = "目标与安全")]
    pub target_wait: Option<f64>,
    /// 发完第一条就暂停，人工确认收到后再继续
    #[arg(long = "verify-first", help_heading = "目标与安全")]
    pub verify_first: bool,
    /// 结束后不恢复原剪贴板内容
    #[arg(long = "no-restore-clipboard", help_heading = "目标与安全")]
    pub no_restore_clipboard: bool,
    /// 粘贴前不清空输入框（默认会 Ctrl+A + Delete 两遍）
    #[arg(long = "no-clear-input", help_heading = "目标与安全")]
    pub no_clear_input: bool,

    // ---------- 速率护栏 ----------
    /// 节奏档位：natural（默认）/ calm / fast / off。只改限流形状，不动间隔
    #[arg(long, help_heading = "速率护栏")]
    pub preset: Option<String>,
    /// 滚动 1 小时最多发多少条（默认 60，0 = 不限）
    #[arg(long = "max-per-hour", help_heading = "速率护栏")]
    pub max_per_hour: Option<u32>,
    /// 滚动 24 小时最多发多少条（默认 200，0 = 不限）
    #[arg(long = "max-per-day", help_heading = "速率护栏")]
    pub max_per_day: Option<u32>,
    /// 同一个会话 1 小时最多发多少条（默认 30，0 = 不限）
    #[arg(long = "max-per-chat-hour", help_heading = "速率护栏")]
    pub max_per_chat_hour: Option<u32>,
    /// 单条失败后等多少秒再继续（0 = 不等待）
    #[arg(long = "backoff-on-fail", help_heading = "速率护栏")]
    pub backoff_on_fail: Option<f64>,
    /// 允许同时跑多个实例（同时跑会互相抢键盘，计数也不再跨运行累加）
    #[arg(long = "allow-multi", help_heading = "速率护栏")]
    pub allow_multi: bool,
    /// 旧开关：一次性关掉全部速率护栏（保留给已有脚本，等价于三个上限全 0 且关短窗）
    #[arg(long = "no-limits", hide = true)]
    pub no_limits: bool,
    /// 旧开关：关掉短窗模型；等价于 --preset 里不含短窗的档位
    #[arg(long = "no-short-window", hide = true)]
    pub no_short_window: bool,

    // ---------- 批量 ----------
    /// 联系人列表文件，每行一个名字（# 开头是注释）
    #[arg(long, help_heading = "批量")]
    pub batch: Option<String>,
    /// 每个人发多少条（默认用 -n）
    #[arg(long = "per-contact", help_heading = "批量")]
    pub per_contact: Option<u32>,
    /// 两个人之间的间隔秒数
    #[arg(long = "batch-gap", help_heading = "批量")]
    pub batch_gap: Option<f64>,
    /// 断点续跑：跳过 state 文件里已完成的人
    #[arg(long, help_heading = "批量")]
    pub resume: bool,
    /// 批量时跳过标题校验（危险：标题对不上也照发）
    #[arg(long = "skip-title-check", help_heading = "批量")]
    pub skip_title_check: bool,
    /// state 文件路径（默认 batch_state_<列表名>.json）
    #[arg(long, hide = true)]
    pub state: Option<String>,
    /// 打开会话用的搜索热键，默认 ctrl+f
    #[arg(long = "search-hotkey", hide = true)]
    pub search_hotkey: Option<String>,
    /// 触发搜索后等多久
    #[arg(long = "search-wait", hide = true)]
    pub search_wait: Option<f64>,
    /// 回车打开会话后等多久
    #[arg(long = "open-wait", hide = true)]
    pub open_wait: Option<f64>,

    // ---------- 运行 ----------
    /// 中止热键：f12（轮询）/ f10 / esc / pause（后三个会独占该键）
    #[arg(long, help_heading = "运行")]
    pub hotkey: Option<String>,
    /// 只打印计划，不碰键盘
    #[arg(long = "dry-run", help_heading = "运行")]
    pub dry_run: bool,
    /// 打印前 N 条渲染结果
    #[arg(long, help_heading = "运行")]
    pub preview: Option<usize>,
    /// 只跑内置自检，不碰键鼠
    #[arg(long = "self-test", help_heading = "运行")]
    pub self_test: bool,
    /// 跳过"输入 YES 确认"
    #[arg(short = 'y', long = "yes", help_heading = "运行")]
    pub yes: bool,
    /// 不写配置、不写 usage.json（计数只在本次运行内有效）
    #[arg(long = "no-save", help_heading = "运行")]
    pub no_save: bool,
    /// 详细日志（同时打到 stderr）
    #[arg(short = 'v', long, help_heading = "运行")]
    pub verbose: bool,
    /// 打开图形面板（不带任何参数直接双击 exe 也走面板）
    #[arg(long = "gui", help_heading = "运行")]
    pub gui: bool,
}

impl Cli {
    /// 把命令行覆盖到配置上：只有显式给出的参数才覆盖（配置文件里的值作为缺省）。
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
        set!(preset);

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
            cfg.short_window = false;
        }
        if self.no_short_window {
            cfg.short_window = false;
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
