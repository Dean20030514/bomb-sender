//! 黄金对照：v3.2 起这是唯一的行为基准（此前由 `tools/golden.py` 在
//! Rust 与 Python 两个实现之间逐字节对照，Python 版已删除）。
//!
//! 25 组参数各跑一次 `--dry-run --preview 20 --no-save -y`，把标准化后的完整输出
//! 与 `tests/golden/*.txt` 逐字节比对，退出码也一起比。
//!
//! 基线是在两个实现 25/25 逐字节一致时采集的，之后一直沿用。改动了输出就先看差异，
//! 确认是有意的再重新采集。
//!
//! 重新采集（只在确认差异是有意的时候）：
//! ```text
//! BOMB_GOLDEN_BLESS=1 cargo test --test golden
//! ```
//! 然后 review `git diff rs/tests/golden/`。

use std::path::{Path, PathBuf};
use std::process::Command;

/// 标准化：丢掉带「日志：」的行（每次路径都不同）、版本号统一成 vX、去掉引号。
fn normalize(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in raw.replace("\r\n", "\n").split('\n') {
        if line.contains("日志：") {
            continue;
        }
        let line = strip_quotes(&version_x(line));
        out.push(line.trim_end().to_string());
    }
    while out.last().map(|l| l.is_empty()).unwrap_or(false) {
        out.pop();
    }
    out
}

fn strip_quotes(s: &str) -> String {
    s.replace(['"', '\''], "")
}

/// `v3.0` / `v2.3` → `vX`（Python repr 用单引号、Rust Debug 用双引号，已在上面去掉）
fn version_x(s: &str) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let is_ver = b[i] == 'v'
            && i + 1 < b.len()
            && b[i + 1].is_ascii_digit()
            && i + 2 < b.len()
            && b[i + 2] == '.';
        if is_ver {
            out.push_str("vX");
            i += 2;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
                i += 1;
            }
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("rs/ 应该在项目根下")
        .to_path_buf()
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

/// 最初的 25 组参数（与已删除的 `tools/golden.py` 相同，覆盖渲染/护栏/批量的主要分支）。
const CASES: &[(&str, &[&str])] = &[
    ("01-plain", &["-c", "固定内容", "-n", "3"]),
    ("02-index-template", &["-c", "第 {n} 条 / {total}", "-n", "5"]),
    ("03-pad-zero", &["-c", "补零 {n:03d}", "-n", "12"]),
    ("04-width", &["-c", "宽度 {n:3}", "-n", "5"]),
    ("05-escape", &["-c", "要字面量 {{n}} 而不是 7", "-n", "2"]),
    ("06-unknown-placeholder", &["-c", "保留 {nope} 原样", "-n", "2"]),
    ("07-chat-literal", &["-c", "发给 {chat}", "-n", "2"]),
    ("08-blocks-weights", &["-c", "第一段\n---\n第二段", "--weights", "2,1", "-n", "7"]),
    ("09-split-lines", &["-c", "甲\n乙\n丙", "--split-lines", "-n", "7"]),
    ("10-zero-weights", &["-c", "a\n---\nb", "--weights", "0,0", "-n", "3"]),
    ("11-pool", &["-c", "取词 {pool}", "--pool", "示例-词库-a.txt", "-n", "3"]),
    ("12-delay-jitter", &["-c", "x", "-n", "4", "-d", "5", "--jitter", "2"]),
    ("13-jitter-over-delay", &["-c", "x", "-n", "3", "-d", "1", "--jitter", "3"]),
    ("14-low-delay-warning", &["-c", "x", "-n", "2", "-d", "0.5"]),
    ("15-press-key", &["-c", "x", "-n", "2", "--press-key", "ctrl+enter"]),
    ("16-target-title", &[
        "-c", "x", "-n", "2", "--target", "wechat", "--title-contains", "文件传输助手",
    ]),
    ("17-window", &["-c", "x", "-n", "2", "--window", "09:00-18:00"]),
    ("18-no-limits", &["-c", "x", "-n", "2", "--no-limits"]),
    ("19-no-restore-clipboard", &["-c", "x", "-n", "2", "--no-restore-clipboard"]),
    ("20-batch-plan", &[
        "--batch", "示例-联系人.txt", "--per-contact", "2", "-c", "嗨 {n}", "-n", "2",
    ]),
    ("21-batch-per-contact", &[
        "--batch", "示例-联系人.txt", "--per-contact", "3", "-c", "{chat} 你好", "-n", "3",
    ]),
    ("22-empty-content", &["-c", "   ", "-n", "2"]),
    ("23-zero-count", &["-c", "x", "-n", "0"]),
    ("24-bad-window", &["-c", "x", "-n", "2", "--window", "9点-18点"]),
    ("25-bad-target", &["-c", "x", "-n", "2", "--target", ""]),
];

fn run_case(args: &[&str]) -> (i32, String) {
    let exe = env!("CARGO_BIN_EXE_bomb");
    let root = project_root();
    // 独立的 app 目录：项目根的 sender_config.json 会带上用户上次的 batch/间隔，
    // 那样快照就不再是确定的（v3.3 起 batch 也写进配置，踩过）。
    let dir = std::env::temp_dir().join(format!("bomb-golden-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    // 用例引用到的示例文件（联系人 / 词库）也一起搬过去
    if let Ok(entries) = std::fs::read_dir(&root) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("示例-") && name.ends_with(".txt") {
                let _ = std::fs::copy(e.path(), dir.join(&name));
            }
        }
    }
    let base = ["--dry-run", "--preview", "20", "--no-save", "-y"];
    let out = Command::new(exe)
        .args(base)
        .args(args)
        .current_dir(&root)
        .env("BOMB_APP_DIR", &dir)
        .output()
        .expect("启动被测 exe 失败");
    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code().unwrap_or(-1), text)
}

fn render(code: i32, lines: &[String]) -> String {
    let mut s = format!("exit: {code}\n");
    for l in lines {
        s.push_str(l);
        s.push('\n');
    }
    s
}

#[test]
fn golden_dry_run_matches_baseline() {
    let bless = std::env::var("BOMB_GOLDEN_BLESS").map(|v| v == "1").unwrap_or(false);
    let dir = golden_dir();
    if bless {
        std::fs::create_dir_all(&dir).expect("建 golden 目录失败");
    }

    let mut failures: Vec<String> = Vec::new();
    for (name, args) in CASES {
        let (code, text) = run_case(args);
        let got = render(code, &normalize(&text));
        let path = dir.join(format!("{name}.txt"));

        if bless {
            std::fs::write(&path, &got).expect("写基线失败");
            continue;
        }

        let want = match std::fs::read_to_string(&path) {
            Ok(w) => w,
            Err(e) => {
                failures.push(format!("{name}: 基线缺失（{e}）。先跑 BOMB_GOLDEN_BLESS=1"));
                continue;
            }
        };
        if got != want {
            let mut detail = format!("--- 基线 ---\n{want}--- 实际 ---\n{got}");
            if detail.len() > 1600 {
                detail.truncate(1600);
                detail.push_str("\n（截断）");
            }
            failures.push(format!("{name}: 输出不一致\n{detail}"));
        }
    }

    if bless {
        eprintln!("已写入 {} 组基线到 {}", CASES.len(), dir.display());
        return;
    }
    assert!(
        failures.is_empty(),
        "黄金对照 {}/{} 通过\n\n{}",
        CASES.len() - failures.len(),
        CASES.len(),
        failures.join("\n\n")
    );
}

#[test]
fn normalize_rules() {
    // 契约：只丢含「日志：」的行，然后掐掉尾部空行。正文里的「尾部空行」四个字是内容，必须保留。
    let got = normalize("a v3.0 b \"引号\"\n日志：C:/x/logs/send.log\n尾部空行\r\n\r\n");
    assert_eq!(got, vec!["a vX b 引号".to_string(), "尾部空行".to_string()]);
    assert_eq!(version_x("v2.3 与 v3.10"), "vX 与 vX");
    assert_eq!(version_x("vx 不是版本"), "vx 不是版本");
    // 只有空行与日志行时，结果为空（不留占位）。
    assert!(normalize("\n日志：x\n\n").is_empty());
}
