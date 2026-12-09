//! Rust 侧单元测试：把 Python 版 173 个断言里"逻辑层"的那部分搬过来。
//!
//! 不测需要真实键鼠/剪贴板/窗口的路径（那些由 --self-test 与手工验证覆盖）。

#![cfg(test)]

use super::*;

use std::collections::HashSet;

use rng::Rng;
use template::{render, Ctx};
use timewin::*;
use w32::input::vk_of;
use w32::wininfo::foreground_matches;
use w32::*;

fn ctx<'a>(pools: &'a [Vec<String>], chat: &'a str) -> Ctx<'a> {
    Ctx {
        index: 1,
        total: 1,
        pools,
        now: chrono::Local::now(),
        chat_name: chat,
    }
}

// ---------------- 按键 ----------------
#[test]
fn chord_parsing() {
    assert_eq!(parse_chord("enter"), vec!["enter".to_string()]);
    assert_eq!(
        parse_chord("Ctrl+Enter"),
        vec!["ctrl".to_string(), "enter".to_string()]
    );
    assert_eq!(parse_chord("  "), vec!["enter".to_string()]);
    assert_eq!(parse_chord("+alt++s+"), vec!["alt".to_string(), "s".to_string()]);
    assert_eq!(describe_chord(&["ctrl".into(), "enter".into()]), "CTRL+ENTER");
    assert_eq!(describe_chord(&["enter".into()]), "ENTER");
}

#[test]
fn vk_lookup() {
    assert_eq!(vk_of("enter").unwrap(), 0x0D);
    assert_eq!(vk_of("ENTER").unwrap(), 0x0D);
    assert_eq!(vk_of("f12").unwrap(), 0x7B);
    assert_eq!(vk_of("a").unwrap(), 'A' as u16);
    assert!(vk_of("没有这个键").is_err());
}

// ---------------- 目标进程 ----------------
#[test]
fn target_aliases() {
    let s = target_processes("wechat");
    assert!(s.contains("weixin.exe") && s.contains("wechat.exe"));
    let s = target_processes("微信");
    assert!(s.contains("weixin.exe"));
    let s = target_processes("qq");
    assert!(s.contains("qq.exe") && s.contains("qqnt.exe"));
    // 逗号分隔要逐个展开别名（Python 版曾在这里出错）
    let s = target_processes("wechat,qq");
    assert!(s.contains("weixin.exe") && s.contains("qq.exe"));
    // 自定义进程名原样保留
    let s = target_processes("notepad.exe");
    assert!(s.contains("notepad.exe"));
    assert!(target_processes("").is_empty());
}

#[test]
fn foreground_match_empty_is_unconstrained() {
    assert!(foreground_matches(&HashSet::new()));
}

// ---------------- 标题 ----------------
#[test]
fn title_matching() {
    let pats = vec!["文件传输助手".to_string()];
    assert!(title_matches("文件传输助手", &pats));
    assert!(title_matches("文件传输助手 - 微信", &pats));
    assert!(title_matches("FILES", &vec!["files".to_string()]));
    assert!(!title_matches("微信", &pats));
    assert!(title_matches("张三", &vec!["re:^张".to_string()]));
    assert!(title_matches("anything", &vec![]));
    // 非法正则不应 panic，也不能命中
    assert!(!title_matches("x", &vec!["re:[".to_string()]));
}

#[test]
fn title_exclusion() {
    let pats = vec!["群".to_string()];
    assert!(title_excluded("工作群", &pats));
    assert!(!title_excluded("张三", &pats));
    assert!(!title_excluded("x", &vec![]));
}

#[test]
fn main_window_detection() {
    assert!(is_main_window("微信", ""));
    assert!(is_main_window("WeChat", ""));
    assert!(is_main_window(" 微信 ", ""));
    assert!(is_main_window("QQ", ""));
    assert!(is_main_window("任意标题", "WeChatMainWindow"));
    assert!(!is_main_window("张三", "mmui::ChatSingleWindow"));
    assert!(!is_main_window("张三 - 微信", ""));
}

// ---------------- 时段 ----------------
#[test]
fn window_parsing() {
    assert_eq!(parse_window("09:00-18:00"), Some((540, 1080)));
    assert_eq!(parse_window(" 22:30 - 06:15 "), Some((1350, 375)));
    assert_eq!(parse_window("9点-18点"), None);
    assert_eq!(parse_window("25:00-26:00"), None);
    assert_eq!(parse_window(""), None);
}

#[test]
fn window_membership() {
    use chrono::TimeZone;
    let at = |h, m| chrono::Local.with_ymd_and_hms(2026, 1, 1, h, m, 0).unwrap();
    // 普通区间：start 闭、end 开
    assert!(in_window(&at(9, 0), Some((540, 1080))));
    assert!(in_window(&at(17, 59), Some((540, 1080))));
    assert!(!in_window(&at(18, 0), Some((540, 1080))));
    assert!(!in_window(&at(8, 59), Some((540, 1080))));
    // 跨零点
    assert!(in_window(&at(23, 30), Some((1320, 360))));
    assert!(in_window(&at(1, 0), Some((1320, 360))));
    assert!(!in_window(&at(12, 0), Some((1320, 360))));
    // start == end 视为全天
    assert!(in_window(&at(3, 0), Some((600, 600))));
    // 无限制
    assert!(in_window(&at(3, 0), None));
}

// ---------------- 节奏 ----------------
#[test]
fn interval_expectation() {
    assert!((expected_interval(3.0, 0.0) - 3.0).abs() < 1e-12);
    assert!((expected_interval(3.0, 1.0) - 3.0).abs() < 1e-12);
    assert!((expected_interval(3.0, 3.0) - 3.0).abs() < 1e-12);
    assert!((expected_interval(3.0, 5.0) - 3.2).abs() < 1e-12);
    assert!((expected_interval(0.0, 10.0) - 2.5).abs() < 1e-12);
    assert!((expected_interval(2.0, 6.0) - 8.0 / 3.0).abs() < 1e-12);
    assert!((expected_interval(3.0, -1.0) - 3.0).abs() < 1e-12);
}

#[test]
fn paste_delay_bounds() {
    for t in ["", "a", "abcd", "中文"] {
        assert_eq!(paste_commit_delay(t), PASTE_COMMIT_FLOOR);
    }
    assert!((paste_commit_delay(&"a".repeat(10)) - 10.0 * PASTE_COMMIT_PER_CHAR).abs() < 1e-12);
    assert_eq!(paste_commit_delay(&"a".repeat(500)), PASTE_COMMIT_CEIL);
    // 单调不减
    let mut prev = 0.0;
    for n in 0..400 {
        let cur = paste_commit_delay(&"a".repeat(n));
        assert!(cur >= prev - 1e-12);
        prev = cur;
    }
}

#[test]
fn duration_format() {
    assert_eq!(fmt_duration(0.0), "00:00");
    assert_eq!(fmt_duration(65.0), "01:05");
    assert_eq!(fmt_duration(3661.0), "1:01:01");
    assert_eq!(fmt_duration(-5.0), "00:00");
}

// ---------------- 模板 ----------------
#[test]
fn template_numbers() {
    let pools: Vec<Vec<String>> = Vec::new();
    let mut rng = Rng::new(1);
    let mut w = HashSet::new();
    let mut c = ctx(&pools, "");
    c.index = 7;
    c.total = 20;
    assert_eq!(render("{n}", &c, &mut rng, &mut w), "7");
    assert_eq!(render("{index}", &c, &mut rng, &mut w), "7");
    assert_eq!(render("{n:03d}", &c, &mut rng, &mut w), "007");
    assert_eq!(render("{n:3}", &c, &mut rng, &mut w), "007");
    assert_eq!(render("{n:x}", &c, &mut rng, &mut w), "7");
    assert_eq!(render("{total}", &c, &mut rng, &mut w), "20");
}

#[test]
fn template_escapes_and_unknown() {
    let pools: Vec<Vec<String>> = Vec::new();
    let mut rng = Rng::new(1);
    let mut w = HashSet::new();
    let c = ctx(&pools, "");
    assert_eq!(render("{{n}}", &c, &mut rng, &mut w), "{n}");
    assert_eq!(render("}}", &c, &mut rng, &mut w), "}");
    assert_eq!(render("{nope}", &c, &mut rng, &mut w), "{nope}");
    assert_eq!(render("没有占位符", &c, &mut rng, &mut w), "没有占位符");
    // 未闭合的花括号原样保留
    assert_eq!(render("{未闭合", &c, &mut rng, &mut w), "{未闭合");
    assert_eq!(render("}", &c, &mut rng, &mut w), "}");
    // 嵌套不吞内容
    assert_eq!(render("{a{b}c}", &c, &mut rng, &mut w), "{a{b}c}");
}

#[test]
fn template_random() {
    let pools: Vec<Vec<String>> = Vec::new();
    let mut rng = Rng::new(42);
    let mut w = HashSet::new();
    let c = ctx(&pools, "");
    for _ in 0..50 {
        let v = render("{rand:甲|乙|丙}", &c, &mut rng, &mut w);
        assert!(["甲", "乙", "丙"].contains(&v.as_str()));
        let n: i64 = render("{randint:1-6}", &c, &mut rng, &mut w).parse().unwrap();
        assert!((1..=6).contains(&n));
    }
    // 空参数
    assert_eq!(render("{rand:}", &c, &mut rng, &mut w), "{rand:}");
    // 反向区间自动归一
    let n: i64 = render("{randint:5-1}", &c, &mut rng, &mut w).parse().unwrap();
    assert!((1..=5).contains(&n));
    // uuid 走同一个 rng，seed 固定时可复现
    let a: String = {
        let mut r = Rng::new(9);
        render("{uuid}", &c, &mut r, &mut HashSet::new())
    };
    let b: String = {
        let mut r = Rng::new(9);
        render("{uuid}", &c, &mut r, &mut HashSet::new())
    };
    assert_eq!(a, b);
    assert_eq!(a.len(), 8);
}

#[test]
fn template_pools_and_chat() {
    let pools = vec![
        vec!["词一".to_string(), "词二".to_string()],
        vec!["第二组".to_string()],
    ];
    let mut rng = Rng::new(3);
    let mut w = HashSet::new();
    let c = ctx(&pools, "张三");
    for _ in 0..20 {
        let v = render("{pool}", &c, &mut rng, &mut w);
        assert!(["词一", "词二"].contains(&v.as_str()));
    }
    assert_eq!(render("{pool2}", &c, &mut rng, &mut w), "第二组");
    // 越界池保留字面量
    assert_eq!(render("{pool9}", &c, &mut rng, &mut w), "{pool9}");
    // chat
    assert_eq!(render("发给 {chat}", &c, &mut rng, &mut w), "发给 张三");
    let empty = ctx(&pools, "");
    assert_eq!(render("发给 {chat}", &empty, &mut rng, &mut w), "发给 {chat}");
    // 没有词库时 pool 原样保留
    let none = ctx(&[], "");
    assert_eq!(render("{pool}", &none, &mut rng, &mut w), "{pool}");
}

#[test]
fn template_time_tokens() {
    use chrono::TimeZone;
    let pools: Vec<Vec<String>> = Vec::new();
    let mut rng = Rng::new(1);
    let mut w = HashSet::new();
    let mut c = ctx(&pools, "");
    c.now = chrono::Local.with_ymd_and_hms(2026, 12, 9, 8, 5, 3).unwrap();
    assert_eq!(render("{time}", &c, &mut rng, &mut w), "08:05:03");
    assert_eq!(render("{date}", &c, &mut rng, &mut w), "2026-12-09");
    assert_eq!(
        render("{datetime}", &c, &mut rng, &mut w),
        "2026-12-09 08:05:03"
    );
    assert_eq!(render("{time:%H时}", &c, &mut rng, &mut w), "08时");
    // 非法格式不 panic，退回默认
    assert_eq!(render("{time:%Q}", &c, &mut rng, &mut w).is_empty(), false);
}

// ---------------- 变异 ----------------
#[test]
fn vary_rules() {
    let mut rng = Rng::new(1);
    assert_eq!(text::apply_vary("abc", "none", &mut rng, 5), "abc");
    // 第 1 条永远原样
    assert_eq!(text::apply_vary("abc", "both", &mut rng, 1), "abc");
    let s = text::apply_vary("abc", "space", &mut rng, 2);
    assert!(s.starts_with("abc") && s.trim_end() == "abc" && s.len() > 3);
    let z = text::apply_vary("abc", "zwj", &mut rng, 2);
    assert_eq!(z.chars().filter(|c| *c == '\u{200b}').count(), 1);
    assert_eq!(z.chars().filter(|c| *c != '\u{200b}').count(), 3);
    let b = text::apply_vary("abc", "both", &mut rng, 3);
    assert!(b.contains('\u{200b}'));
    // 空文本不炸
    assert_eq!(text::apply_vary("", "both", &mut rng, 3), "");
}

// ---------------- 切块与消息 ----------------
#[test]
fn block_splitting() {
    assert_eq!(
        text::split_blocks("a\n---\nb", false),
        vec!["a".to_string(), "b".to_string()]
    );
    assert_eq!(
        text::split_blocks("a\r\n---\r\nb", false),
        vec!["a".to_string(), "b".to_string()]
    );
    assert_eq!(
        text::split_blocks("x\ny\n\nz", true),
        vec!["x".to_string(), "y".to_string(), "z".to_string()]
    );
    assert_eq!(text::split_blocks("单个", false), vec!["单个".to_string()]);
    // 全空的段被丢掉
    assert_eq!(
        text::split_blocks("---\n---\na", false),
        vec!["a".to_string()]
    );
}

#[test]
fn weight_expansion() {
    let blocks = vec!["a".to_string(), "b".to_string()];
    assert_eq!(text::expand_weights(&blocks, "2,1").len(), 3);
    assert_eq!(text::expand_weights(&blocks, ""), blocks);
    // 数量对不上时忽略权重
    assert_eq!(text::expand_weights(&blocks, "5"), blocks);
    // 全 0 返回空
    assert!(text::expand_weights(&blocks, "0,0").is_empty());
}

fn cfg_with(content: &str, count: u32) -> config::Config {
    config::Config {
        content: content.to_string(),
        count,
        ..Default::default()
    }
}

#[test]
fn message_building() {
    let cfg = cfg_with("hi {n}", 3);
    assert_eq!(
        text::build_messages(&cfg, 3, &[], None, ""),
        vec!["hi 1", "hi 2", "hi 3"]
    );
    // 多段循环
    let cfg = cfg_with("a\n---\nb", 3);
    assert_eq!(
        text::build_messages(&cfg, 3, &[], None, ""),
        vec!["a", "b", "a"]
    );
    // 0 条
    assert!(text::build_messages(&cfg, 0, &[], None, "").is_empty());
    // 空内容
    let cfg = cfg_with("   ", 2);
    assert!(text::build_messages(&cfg, 2, &[], None, "").is_empty());
    // 权重全 0（Python 版曾在这里除零）
    let cfg = config::Config {
        content: "a\n---\nb".to_string(),
        weights: "0,0".to_string(),
        count: 3,
        ..Default::default()
    };
    assert!(text::build_messages(&cfg, 3, &[], None, "").is_empty());
    // seed 固定 -> 可复现
    let cfg = cfg_with("{rand:1|2|3|4}", 8);
    let a = text::build_messages(&cfg, 8, &[], Some(7), "");
    let b = text::build_messages(&cfg, 8, &[], Some(7), "");
    assert_eq!(a, b);
}

// ---------------- 护栏 ----------------
#[test]
fn governor_limits() {
    let mut g = rate::RateGovernor::new(2, 0, 0);
    assert!(g.check("").is_none());
    g.record("");
    g.record("");
    assert!(g.check("").is_some());

    let mut g = rate::RateGovernor::new(0, 2, 0);
    g.record("x");
    g.record("x");
    assert!(g.check("x").is_some());

    let mut g = rate::RateGovernor::new(0, 0, 1);
    g.record("会话A");
    assert!(g.check("会话A").is_some());
    assert!(g.check("会话B").is_none()); // 其他会话不受影响

    // 0 表示不限
    let mut g = rate::RateGovernor::new(0, 0, 0);
    for _ in 0..100 {
        g.record("a");
    }
    assert!(g.check("a").is_none());
    assert!(g.stats().contains("24 小时"));
}

// ---------------- 配置/联系人 ----------------
#[test]
fn contacts_parsing() {
    // 不用 %TEMP%：这个环境里子进程写 %TEMP% 会被拦
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/testtmp");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("c.txt");
    std::fs::write(&path, "# 注释\n张三\n李四,备注\n\n王五\n张三\n\"张,六\",x\n")
        .unwrap();
    let names = text::load_contacts(path.to_str().unwrap()).unwrap();
    assert_eq!(names, vec!["张三", "李四", "王五", "张,六"]);
    let _ = std::fs::remove_file(&path);
    assert!(text::load_contacts("不存在的文件.txt").is_err());
}

#[test]
fn config_defaults_and_roundtrip() {
    let cfg = config::Config::default();
    assert_eq!(cfg.count, 10);
    assert!((cfg.delay - 3.0).abs() < 1e-9);
    assert!((cfg.jitter - 1.0).abs() < 1e-9);
    assert!(cfg.restore_clipboard);
    assert!(cfg.clear_input);
    assert_eq!(cfg.max_per_hour, 60);

    // 只对本次运行有意义的字段不应被序列化
    let mut c2 = cfg.clone();
    c2.dry_run = true;
    c2.preview = 5;
    c2.batch = "x.txt".to_string();
    let json = serde_json::to_string(&c2).unwrap();
    assert!(!json.contains("\"dry_run\""));
    assert!(!json.contains("\"preview\""));
    assert!(!json.contains("\"batch\":"));
    // 缺字段用默认值（旧配置文件兼容）
    let back: config::Config = serde_json::from_str("{\"count\": 7}").unwrap();
    assert_eq!(back.count, 7);
    assert!((back.delay - 3.0).abs() < 1e-9);
}

#[test]
fn validate_rules() {
    let mut cfg = cfg_with("", 1);
    assert!(cfg.validate().is_err());
    let mut cfg = cfg_with("x", 0);
    assert!(cfg.validate().is_err());
    let mut cfg = cfg_with("x", 1);
    cfg.delay = -1.0;
    assert!(cfg.validate().is_err());
    let mut cfg = cfg_with("x", 1);
    cfg.vary = "乱写".to_string();
    assert!(cfg.validate().is_err());
    let mut cfg = cfg_with("x", 1);
    cfg.window = "9点".to_string();
    assert!(cfg.validate().is_err());
    let mut cfg = cfg_with("x", 1);
    assert!(cfg.validate().is_ok());
}
