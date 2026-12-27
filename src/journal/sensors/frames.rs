//! Independent scalar encoder and decoder for a 48-bit empty-history block.
//! On the wire the least significant byte comes first. No query is used when encoding.
use anyhow::{Result, ensure};
use sha2::{Digest as _, Sha256};

const A: u64 = 2001;
// One-based lists here are represented by array offsets.
const SLOTS: [&[usize]; 3] = [
    &[0, 3, 6, 9, 11],
    &[0, 1, 3, 4, 6, 7, 9, 11],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
];
const RADIUS: [u64; 3] = [2000, 73, 30];

const fn choose(n: u64, k: u64) -> u64 {
    if k > n {
        return 0;
    }
    let mut i = 1;
    let mut c = 1;
    while i <= k {
        c = c * (n + 1 - i) / i;
        i += 1;
    }
    c
}

const SPLIT: u64 = choose(A + 4, 5);
const FINE: u64 = SPLIT + A * choose(80, 7);
const END: u64 = FINE + A * choose(41, 11);
const BASE: [u64; 3] = [0, SPLIT, FINE];

fn encode(x: &[i32; 12]) -> [u8; 6] {
    let mode = match x[11] - x[0] {
        0..=30 => 2,
        31..=73 => 1,
        _ => 0,
    };
    let origin = if mode == 0 { -1000 } else { x[0] };
    let mut index = 0;
    for (j, &i) in SLOTS[mode].iter().skip(usize::from(mode != 0)).enumerate() {
        index += choose((x[i] - origin) as u64 + j as u64, j as u64 + 1);
    }
    if mode > 0 {
        index = index * A + (origin + 1000) as u64;
    }
    let word = BASE[mode] + index;
    let mut bytes = [0; 6];
    bytes.copy_from_slice(&word.to_le_bytes()[..6]);
    bytes
}

fn decode(bytes: [u8; 6]) -> Result<(usize, [i32; 12])> {
    let code = bytes
        .into_iter()
        .rev()
        .fold(0u64, |v, b| 256 * v + u64::from(b));
    ensure!(code < END, "Unknown six-byte code");
    let mode = usize::from(code >= SPLIT) + usize::from(code >= FINE);
    let mut rest = code - BASE[mode];
    let mut y = [i32::MAX; 12];
    let off = usize::from(mode > 0);
    let origin = if mode == 0 {
        -1000
    } else {
        y[0] = (rest % A) as i32 - 1000;
        rest /= A;
        y[0]
    };
    let slots = &SLOTS[mode][off..];
    let mut last = RADIUS[mode];
    for (j, &pos) in slots.iter().enumerate().rev() {
        let j = j as u64;
        let mut lo = 0;
        while lo < last {
            let middle = (lo + last).div_ceil(2);
            if choose(middle + j, j + 1) <= rest {
                lo = middle;
            } else {
                last = middle - 1;
            }
        }
        rest -= choose(lo + j, j + 1);
        y[pos] = origin + lo as i32;
    }
    ensure!(rest == 0 && y[11] <= 1000, "Bad rank digits");
    Ok((mode, y))
}

fn ends(values: &[i32; 12], slots: &[usize], q: i32) -> (i32, i32) {
    let mut lo = 0;
    for &j in slots {
        if values[j] >= q {
            return (lo, j as i32);
        }
        lo = j as i32 + 1;
    }
    (lo, 12)
}

/// Rather than using the engine's inverse formulas, enumerate each possible number of low samples.
fn twice_midpoint(x: &[i32; 12], q: i32, rounding: bool) -> Result<i32> {
    let (a, b) = (x[0], x[11]);
    if b < q {
        return Ok(24);
    }
    if a >= q {
        return Ok(0);
    }
    let sum = x.iter().sum::<i32>();
    let first = if rounding {
        (sum + 6).div_euclid(12) * 12 - 6
    } else {
        sum
    };
    let last = first + if rounding { 11 } else { 0 };
    let mut feasible = (1..12).filter(|k| {
        let min = a * k + q * (11 - k) + b;
        let max = a + (q - 1) * (k - 1) + b * (12 - k);
        min <= last && max >= first
    });
    let low = feasible
        .next()
        .ok_or_else(|| anyhow::anyhow!("No possible count"))?;
    Ok(low + feasible.next_back().unwrap_or(low))
}

pub(super) const METHODS: [&str; 8] = [
    "Mean", "Sum", "PAA", "Escape", "Five", "Nested", "Scale", "Cell",
];

/// Ground truth and predictions are in half sample intervals.
#[derive(Default)]
pub(super) struct Case {
    pub truth: i32,
    pub mixed: bool,
    pub counts: [i32; 8],
    pub widths: [i32; 3],
}

impl Case {
    pub fn add(&mut self, block: &[i32], q: i32, digest: &mut Sha256) -> Result<()> {
        let mut x: [i32; 12] = block.try_into()?;
        x.sort_unstable();
        let word = encode(&x);
        let (mode, rank) = decode(word)?;
        ensure!(
            SLOTS[mode].iter().all(|&p| rank[p] == x[p]),
            "Changed order statistic"
        );
        digest.update(word);
        let actual = x.partition_point(|v| *v < q) as i32;
        self.mixed |= actual > 0 && actual < 12;
        self.truth += actual * 2;
        let (lo, hi) = ends(&rank, SLOTS[mode], q);
        let (a, b) = ends(&x, SLOTS[0], q);
        ensure!(
            a <= lo && lo <= actual && actual <= hi && hi <= b && hi - lo <= 2,
            "Uncovered count"
        );
        let sum = twice_midpoint(&x, q, false)?;
        let wide = x.windows(2).map(|w| w[1] - w[0]).max().unwrap_or_default();
        let extended = x.windows(2).filter(|w| w[1] - w[0] >= 3).count();
        let exact = wide <= 7 || (wide <= 66 && extended <= 2);
        let paa = block
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|v| v.iter().sum::<i32>() + 1 < 3 * q)
            .count() as i32
            * 6;
        let mut scaled = actual;
        let (mut min, mut max) = (actual, actual);
        let w = x[11] - x[0];
        if w > 0 && x[0] < q && q <= x[11] {
            let bin = |t: i32| ((t - x[0]) * 44 + w) / (2 * w);
            let inner = &x[1..11];
            scaled = 1 + inner.partition_point(|&v| x[0] + (bin(v) * w + 11) / 22 < q) as i32;
            min = 1 + inner.partition_point(|&v| bin(v) < bin(q)) as i32;
            max = 1 + inner.partition_point(|&v| bin(v) <= bin(q - 1)) as i32;
            ensure!(min <= actual && actual <= max, "Quantizer interval");
        }
        let predictions = [
            twice_midpoint(&x, q, true)?,
            sum,
            paa,
            if exact { 2 * actual } else { sum },
            a + b,
            lo + hi,
            2 * scaled,
            min + max,
        ];
        for (acc, n) in self.counts.iter_mut().zip(predictions) {
            *acc += n;
        }
        self.widths[0] += hi - lo;
        self.widths[1] += b - a;
        self.widths[2] += max - min;
        Ok(())
    }
}

pub(super) fn sample(x: &[i32], q: i32, phase: usize, h: usize) -> i32 {
    let mut count = 0;
    for i in 0..x.len() {
        let j = phase + i.saturating_sub(phase) / h * h;
        let y = x.get(j + h).unwrap_or(&x[j]);
        let d = i.saturating_sub(j) as i32;
        let num = x[j] * h as i32 + d * (*y - x[j]);
        if num + i32::from(h == 3) < h as i32 * q {
            count += 2;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_order_and_extreme_profiles() -> Result<()> {
        assert_eq!(END, 281_351_033_752_269);
        assert!(decode([255; 6]).is_err());
        for (span, mode) in [(0, 2), (30, 2), (31, 1), (73, 1), (74, 0), (2000, 0)] {
            for t in 1..12 {
                let mut z = [1000; 12];
                z[..t].fill(1000 - span);
                let data = encode(&z);
                let (m, block) = decode(data)?;
                assert_eq!(m, mode);
                for &idx in SLOTS[m] {
                    assert_eq!(block[idx], z[idx]);
                }
                if span == 2000 && (t == 1 || t == 3) {
                    assert_eq!(data, [0x3c, 0xbe, 0x6f, 0x27, 0x5b, 0xf4]);
                }
            }
        }
        Ok(())
    }
    #[test]
    fn crossing_extremum_and_scalar_challenge() -> Result<()> {
        let mut sharp = 0;
        for i in 0u32..4096 {
            let x: [i32; 12] = std::array::from_fn(|j| ((i >> j) & 1) as i32);
            let flips = x.windows(2).filter(|w| w[0] != w[1]).count() as i32;
            for start in 0..4 {
                let loss = (sample(&x, 1, start, 4) / 2 - 12 + i.count_ones() as i32).abs();
                assert!(loss <= 3 * flips);
                sharp += usize::from(loss == 3 * flips && loss > 0);
            }
        }
        assert_eq!(sharp, 34);
        let mut x = [-1; 12];
        x[0] = -1000;
        x[11] = 1000;
        let mut c = Case::default();
        c.add(&x, 0, &mut Sha256::new())?;
        assert_eq!(
            (c.truth, c.counts[6], c.counts[7], c.widths[2]),
            (22, 2, 12, 10)
        );
        Ok(())
    }
}
