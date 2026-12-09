//! 可种子化的 PRNG（xorshift64*）。不引第三方 rand，避免 API 漂移。
//!
//! seed == 0 表示"每次都不一样"，与 Python 版 `cfg.seed or None` 的语义一致。

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        let s = if seed == 0 { time_seed() } else { seed };
        Rng(s | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        // 乘上 xorshift64* 的常数，改善低位分布（取模时更重要）
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// [0, n) 的整数
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    /// 闭区间 [lo, hi]
    pub fn range_incl(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo + 1) as u64;
        lo + (self.next_u64() % span) as i64
    }

    /// [lo, hi) 的浮点
    pub fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        if hi <= lo {
            return lo;
        }
        let unit = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        lo + unit * (hi - lo)
    }
}

fn time_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    nanos ^ (std::process::id() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}
