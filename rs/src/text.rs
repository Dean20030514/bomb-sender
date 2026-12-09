//! 内容切块、权重、微变异、消息构造、词库与联系人列表。

use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::rng::Rng;
use crate::template::{self, Ctx};

pub const VARY_MODES: [&str; 4] = ["none", "space", "zwj", "both"];

fn resolve(path_str: &str) -> PathBuf {
    let p = PathBuf::from(path_str);
    if p.is_absolute() {
        p
    } else {
        crate::config::app_dir().join(p)
    }
}

/// 'a.txt,b.txt' -> [[a 的非空行], [b 的非空行]]
pub fn load_pools(spec: &str) -> Result<Vec<Vec<String>>, String> {
    let mut pools = Vec::new();
    for raw in spec.split(',') {
        let s = raw.trim();
        if s.is_empty() {
            continue;
        }
        let path = resolve(s);
        if !path.exists() {
            return Err(format!("词库文件不存在：{}", path.display()));
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("词库读取失败 {}：{e}", path.display()))?;
        let lines: Vec<String> = text
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        pools.push(lines);
    }
    Ok(pools)
}

/// 联系人列表：每行一个，# 开头是注释；CSV 只取第一列（引号内的逗号属于内容）。
pub fn load_contacts(path_str: &str) -> Result<Vec<String>, String> {
    let path = resolve(path_str);
    if !path.exists() {
        return Err(format!("联系人列表不存在：{}", path.display()));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("联系人列表读取失败 {}：{e}", path.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    let mut names: Vec<String> = Vec::new();
    for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let name = first_csv_field(line);
        let name = name.trim();
        if !name.is_empty() && !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    Ok(names)
}

fn first_csv_field(line: &str) -> String {
    let mut chars = line.chars().peekable();
    if chars.peek() == Some(&'"') {
        chars.next();
        let mut out = String::new();
        while let Some(c) = chars.next() {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    out.push('"');
                    chars.next();
                } else {
                    break;
                }
            } else {
                out.push(c);
            }
        }
        return out;
    }
    line.split(',').next().unwrap_or("").to_string()
}

/// split_lines：每个非空行一段；否则按独占一行的 --- 分段；再否则整体一段。
pub fn split_blocks(content: &str, split_lines: bool) -> Vec<String> {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    if split_lines {
        return normalized
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.to_string())
            .collect();
    }
    let mut parts: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in normalized.lines() {
        if line.trim() == "---" {
            parts.push(current.join("\n"));
            current.clear();
        } else {
            current.push(line);
        }
    }
    parts.push(current.join("\n"));
    let blocks: Vec<String> = parts
        .into_iter()
        .map(|p| p.trim_matches('\n').to_string())
        .filter(|p| !p.trim().is_empty())
        .collect();
    if blocks.is_empty() {
        vec![normalized]
    } else {
        blocks
    }
}

/// '3,1,1' -> [b0,b0,b0,b1,b2]。权重数量对不上时忽略权重；全 0 返回空。
pub fn expand_weights(blocks: &[String], weights: &str) -> Vec<String> {
    let raw: Vec<&str> = weights.split(',').map(|w| w.trim()).filter(|w| !w.is_empty()).collect();
    if raw.is_empty() || raw.len() != blocks.len() {
        return blocks.to_vec();
    }
    let mut out: Vec<String> = Vec::new();
    for (block, w) in blocks.iter().zip(raw.iter()) {
        let n = match w.parse::<f64>() {
            Ok(v) => v.max(0.0) as usize,
            Err(_) => return blocks.to_vec(),
        };
        for _ in 0..n {
            out.push(block.clone());
        }
    }
    out
}

/// 第 1 条永远原样，避免用户没法核对到底发了什么。
pub fn apply_vary(text: &str, mode: &str, rng: &mut Rng, index: usize) -> String {
    let mode = mode.to_lowercase();
    if mode == "none" || index <= 1 || text.is_empty() {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    if mode == "space" || mode == "both" {
        let n = 1 + rng.below(2);
        for _ in 0..n {
            chars.push(' ');
        }
    }
    if mode == "zwj" || mode == "both" {
        let pos = rng.below(chars.len().max(1));
        chars.insert(pos.min(chars.len().saturating_sub(1)), '\u{200b}');
    }
    chars.into_iter().collect()
}

pub fn build_messages(
    cfg: &Config,
    count: usize,
    pools: &[Vec<String>],
    seed: Option<u64>,
    chat_name: &str,
) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let blocks = split_blocks(&cfg.content, cfg.split_lines);
    if blocks.is_empty() || blocks.iter().all(|b| b.trim().is_empty()) {
        return Vec::new();
    }
    let blocks = expand_weights(&blocks, &cfg.weights);
    if blocks.is_empty() {
        return Vec::new();
    }

    let base_seed = seed.unwrap_or(cfg.seed);
    let mut rng = Rng::new(base_seed);
    let mut warned = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(count);

    for i in 0..count {
        let block = &blocks[i % blocks.len()];
        let ctx = Ctx {
            index: i + 1,
            total: count,
            pools,
            now: chrono::Local::now(),
            chat_name,
        };
        let rendered = template::render(block, &ctx, &mut rng, &mut warned);
        out.push(apply_vary(&rendered, &cfg.vary, &mut rng, i + 1));
    }
    out
}

/// 供 path 相关测试用
#[allow(dead_code)]
pub fn exists(p: &Path) -> bool {
    p.exists()
}
