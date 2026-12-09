//! 内容模板：{n} {n:03d} {total} {time} {date} {datetime} {ts} {uuid}
//! {rand:a|b} {randint:1-100} {pool} {pool1} {chat}；转义 {{ 与 }}。

use chrono::{DateTime, Local};
use std::collections::HashSet;

use crate::rng::Rng;

pub struct Ctx<'a> {
    pub index: usize,
    pub total: usize,
    pub pools: &'a [Vec<String>],
    pub now: DateTime<Local>,
    pub chat_name: &'a str,
}

fn fmt_time(dt: &DateTime<Local>, fmt: &str) -> String {
    use chrono::format::{Item, StrftimeItems};
    if StrftimeItems::new(fmt).any(|i| matches!(i, Item::Error)) {
        return dt.format("%H:%M:%S").to_string();
    }
    let items: Vec<Item> = StrftimeItems::new(fmt).collect();
    dt.format_with_items(items.into_iter()).to_string()
}

/// 数字格式化：空 -> 原样；"3" -> 补零到 3 位；"03d" / "d" / "x" 走 format!。
fn fmt_int(value: usize, spec: &str) -> String {
    let spec = spec.trim();
    if spec.is_empty() {
        return value.to_string();
    }
    if spec.chars().all(|c| c.is_ascii_digit()) {
        let width: usize = spec.parse().unwrap_or(0);
        return format!("{value:0width$}");
    }
    match spec {
        "d" => value.to_string(),
        "x" => format!("{value:x}"),
        "X" => format!("{value:X}"),
        _ => {
            if let Some(stripped) = spec.strip_suffix('d') {
                let width: usize = stripped.trim_start_matches('0').parse().unwrap_or(0);
                return format!("{value:0width$}");
            }
            value.to_string()
        }
    }
}

fn parse_range(arg: &str) -> Option<(i64, i64)> {
    let a = arg.trim();
    for sep in ['-', '~', ','] {
        if let Some((lo, hi)) = a.split_once(sep) {
            let lo = lo.trim().parse::<i64>().ok()?;
            let hi = hi.trim().parse::<i64>().ok()?;
            return Some((lo.min(hi), lo.max(hi)));
        }
    }
    None
}

fn choose_pool<'a>(ctx: &'a Ctx, name: &str, rng: &mut Rng) -> Option<&'a str> {
    if ctx.pools.is_empty() {
        return None;
    }
    let idx = if name == "pool" || name == "pool1" {
        0
    } else {
        let digits = &name["pool".len()..];
        if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        digits.parse::<usize>().ok()? - 1
    };
    let pool = ctx.pools.get(idx)?;
    if pool.is_empty() {
        return None;
    }
    Some(&pool[rng.below(pool.len())])
}

fn expand(
    inner: &str,
    token: &str,
    ctx: &Ctx,
    rng: &mut Rng,
    warned: &mut HashSet<String>,
) -> String {
    let (raw_name, arg) = match inner.split_once(':') {
        Some((n, a)) => (n, a),
        None => (inner, ""),
    };
    let name = raw_name.trim().to_lowercase();
    if name.is_empty() {
        return token.to_string();
    }
    match name.as_str() {
        "n" | "index" | "seq" | "i" => fmt_int(ctx.index, arg),
        "total" | "count" => fmt_int(ctx.total, arg),
        "time" => fmt_time(&ctx.now, if arg.is_empty() { "%H:%M:%S" } else { arg }),
        "date" => fmt_time(&ctx.now, if arg.is_empty() { "%Y-%m-%d" } else { arg }),
        "datetime" => fmt_time(
            &ctx.now,
            if arg.is_empty() { "%Y-%m-%d %H:%M:%S" } else { arg },
        ),
        "ts" | "timestamp" => ctx.now.timestamp().to_string(),
        "uuid" | "rand_id" => format!("{:08x}", rng.next_u64() as u32),
        "chat" => {
            if ctx.chat_name.is_empty() {
                token.to_string() // 没给会话名时保留字面量，别把用户的文本吃掉
            } else {
                ctx.chat_name.to_string()
            }
        }
        "rand" | "random" | "choice" => {
            if arg.is_empty() {
                return token.to_string();
            }
            let options: Vec<&str> = arg.split('|').collect();
            options[rng.below(options.len())].to_string()
        }
        "randint" | "random_int" => match parse_range(arg) {
            Some((lo, hi)) => rng.range_incl(lo, hi).to_string(),
            None => token.to_string(),
        },
        _ => {
            if name.starts_with("pool") {
                if let Some(v) = choose_pool(ctx, &name, rng) {
                    return v.to_string();
                }
                return token.to_string();
            }
            if warned.insert(name.clone()) {
                crate::logx::warn(&format!("未知占位符 {{{name}}}，原样保留"));
            }
            token.to_string()
        }
    }
}

pub fn render(src: &str, ctx: &Ctx, rng: &mut Rng, warned: &mut HashSet<String>) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '{' {
            if i + 1 < chars.len() && chars[i + 1] == '{' {
                out.push('{');
                i += 2;
                continue;
            }
            let mut j = i + 1;
            let mut closed = false;
            while j < chars.len() {
                if chars[j] == '{' {
                    break;
                }
                if chars[j] == '}' {
                    closed = true;
                    break;
                }
                j += 1;
            }
            if closed {
                let inner: String = chars[i + 1..j].iter().collect();
                let token = format!("{{{inner}}}");
                out.push_str(&expand(&inner, &token, ctx, rng, warned));
                i = j + 1;
                continue;
            }
            out.push('{');
            i += 1;
            continue;
        }
        if c == '}' {
            if i + 1 < chars.len() && chars[i + 1] == '}' {
                out.push('}');
                i += 2;
                continue;
            }
            out.push('}');
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}
