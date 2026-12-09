//! 内置自检：不碰键鼠，用来确认 exe 是好的。对应 Python 版 --self-test。

use chrono::TimeZone;

use crate::rng::Rng;
use crate::template::{render, Ctx};
use crate::text;
use crate::timewin;
use crate::w32;

pub fn run() -> i32 {
    let mut checks: Vec<(String, bool, String)> = Vec::new();
    macro_rules! check {
        ($name:expr, $got:expr, $want:expr) => {{
            let got = $got;
            let want = $want;
            let ok = got == want;
            let detail = if ok {
                String::new()
            } else {
                format!("得到 {got:?}，期望 {want:?}")
            };
            checks.push(($name.to_string(), ok, detail));
        }};
    }
    macro_rules! check_true {
        ($name:expr, $cond:expr) => {{
            let ok = $cond;
            let detail = if ok {
                String::new()
            } else {
                "条件不成立".to_string()
            };
            checks.push(($name.to_string(), ok, detail));
        }};
    }

    // 按键与目标进程
    check!("parse_chord enter", w32::parse_chord("enter"), vec!["enter".to_string()]);
    check!(
        "parse_chord Ctrl+Enter",
        w32::parse_chord("Ctrl+Enter"),
        vec!["ctrl".to_string(), "enter".to_string()]
    );
    let mut t1: Vec<String> = w32::target_processes("wechat").into_iter().collect();
    t1.sort();
    check!(
        "target wechat",
        t1,
        vec!["wechat.exe".to_string(), "weixin.exe".to_string()]
    );
    let mut t2: Vec<String> = w32::target_processes("wechat,qq").into_iter().collect();
    t2.sort();
    check_true!("target 逗号别名展开", t2.contains(&"weixin.exe".to_string()) && t2.contains(&"qq.exe".to_string()));

    // 标题校验
    check_true!(
        "title 命中",
        w32::title_matches("文件传输助手 - 微信", &["文件传输助手".to_string()])
    );
    check_true!(
        "title 未命中",
        !w32::title_matches("微信", &["文件传输助手".to_string()])
    );
    check_true!("title 正则", w32::title_matches("张三", &["re:^张".to_string()]));
    check_true!("主窗口识别", w32::is_main_window("微信", ""));
    check_true!("聊天窗不是主窗口", !w32::is_main_window("张三 - 微信", ""));

    // 节奏
    check!("expected_interval 无抖动", timewin::expected_interval(3.0, 0.0), 3.0);
    check!("expected_interval 抖动小于间隔", timewin::expected_interval(3.0, 1.0), 3.0);
    check!("paste_commit_delay 下限", timewin::paste_commit_delay("a"), 0.06);
    check!("paste_commit_delay 上限", timewin::paste_commit_delay(&"a".repeat(500)), 0.4);
    check!("fmt_duration 65s", timewin::fmt_duration(65.0), "01:05".to_string());

    // 时段
    check!(
        "window 解析",
        timewin::parse_window("09:00-18:00"),
        Some((540, 1080))
    );
    let late = chrono::Local.with_ymd_and_hms(2026, 1, 1, 23, 30, 0).unwrap();
    let evening = chrono::Local.with_ymd_and_hms(2026, 1, 1, 20, 0, 0).unwrap();
    check_true!("window 跨零点", timewin::in_window(&late, Some((1320, 360))));
    check_true!("window 时段外", !timewin::in_window(&evening, Some((540, 1080))));

    // 模板
    let pools: Vec<Vec<String>> = Vec::new();
    let mut rng = Rng::new(1);
    let mut warned = std::collections::HashSet::new();
    let ctx = Ctx {
        index: 7,
        total: 20,
        pools: &pools,
        now: chrono::Local::now(),
        chat_name: "",
    };
    check!("{n}", render("{n}", &ctx, &mut rng, &mut warned), "7".to_string());
    check!("{n:03d}", render("{n:03d}", &ctx, &mut rng, &mut warned), "007".to_string());
    check!("{total}", render("{total}", &ctx, &mut rng, &mut warned), "20".to_string());
    check!("转义 {{", render("{{n}}", &ctx, &mut rng, &mut warned), "{n}".to_string());
    check!("未知占位符保留", render("{nope}", &ctx, &mut rng, &mut warned), "{nope}".to_string());
    let r = render("{rand:a|b}", &ctx, &mut rng, &mut warned);
    check_true!("rand 取值域", r == "a" || r == "b");
    let ri: i64 = render("{randint:1-5}", &ctx, &mut rng, &mut warned)
        .parse()
        .unwrap_or(-1);
    check_true!("randint 区间", (1..=5).contains(&ri));

    // 切块与权重
    check!(
        "split_blocks",
        text::split_blocks("第一段\n---\n第二段", false),
        vec!["第一段".to_string(), "第二段".to_string()]
    );
    check!(
        "expand_weights",
        text::expand_weights(
            &["a".to_string(), "b".to_string()],
            "2,1"
        ),
        vec!["a".to_string(), "a".to_string(), "b".to_string()]
    );
    check_true!(
        "全 0 权重为空",
        text::expand_weights(&["a".to_string(), "b".to_string()], "0,0").is_empty()
    );

    // 变异
    let mut rng2 = Rng::new(0);
    check!("vary 第 1 条不变", text::apply_vary("abc", "space", &mut rng2, 1), "abc".to_string());

    // 消息构造
    let cfg = crate::config::Config {
        content: "hi {n}".to_string(),
        count: 3,
        ..Default::default()
    };
    check!(
        "build_messages 渲染",
        text::build_messages(&cfg, 3, &[], None, ""),
        vec!["hi 1".to_string(), "hi 2".to_string(), "hi 3".to_string()]
    );

    // 护栏
    let mut gov = crate::rate::RateGovernor::new(2, 10, 1);
    gov.record("a");
    check_true!("护栏 单会话", gov.check("a").is_some());
    check_true!("护栏 其它会话不受影响", gov.check("b").is_none());

    // 窗口 API 可用
    let (title, pid) = w32::get_foreground_window();
    check_true!("GetForegroundWindow 可调用", !title.is_empty() || pid != 0);

    let failed = checks.iter().filter(|c| !c.1).count();
    for (name, ok, detail) in &checks {
        let mark = if *ok { "✓" } else { "✗" };
        if detail.is_empty() {
            println!("  {mark} {name}");
        } else {
            println!("  {mark} {name}  {detail}");
        }
    }
    println!("\n自检：{}/{} 通过", checks.len() - failed, checks.len());
    if failed == 0 { 0 } else { 1 }
}
