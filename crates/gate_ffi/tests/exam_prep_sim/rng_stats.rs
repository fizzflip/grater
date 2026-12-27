//! PRNG, CRN hashing, normal CDF, paired stats, Spearman correlation, and thread pool.

use gate_test_support::XorShift64;

pub(crate) fn rand_f64(rng: &mut XorShift64) -> f64 {
    // Upper 53 bits for uniform [0, 1).
    ((rng.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
}

pub(crate) fn rand_normal(rng: &mut XorShift64) -> f64 {
    // Irwin-Hall approximation (mean 0, std 1) — deterministic and allocation-free.
    let mut sum = 0.0;
    for _ in 0..12 {
        sum += rand_f64(rng);
    }
    sum - 6.0
}

pub(crate) fn fnv1a_64(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Decoupled Common-Random-Numbers stream per `(seed, day, q_id)` so strategies
/// experience identical difficulty/perception draws regardless of queue order.
pub(crate) fn crn_answer_rng(seed: u64, day: i64, q_id: &str) -> XorShift64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    h = fnv1a_64(h, &seed.to_le_bytes());
    h = fnv1a_64(h, &day.to_le_bytes());
    h = fnv1a_64(h, q_id.as_bytes());
    XorShift64(if h == 0 { 0x9E37_79B9_7F4A_7C15 } else { h })
}

/// Abramowitz & Stegun 7.1.26 approximation of standard normal CDF (max error < 1.5e-7).
pub(crate) fn std_normal_cdf(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * ax);
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-ax * ax).exp();
    0.5 * (1.0 + sign * y)
}

pub(crate) fn paired_diff_stats(a: &[f64], b: &[f64]) -> (f64, f64, f64) {
    assert_eq!(a.len(), b.len());
    let n = a.len();
    if n == 0 {
        return (0.0, 0.0, 0.0);
    }
    let diffs: Vec<f64> = a.iter().zip(b).map(|(x, y)| x - y).collect();
    let m = mean(&diffs);
    if n < 2 {
        return (m, 0.0, 0.0);
    }
    let s = stddev(&diffs) * ((n as f64) / ((n - 1) as f64)).sqrt();
    let se = s / (n as f64).sqrt();
    let t975 = match n - 1 {
        1 => 12.706,
        2 => 4.303,
        3 => 3.182,
        4 => 2.776,
        5 => 2.571,
        6..=8 => 2.365,
        9..=12 => 2.201,
        13..=20 => 2.093,
        21..=35 => 2.045,
        _ => 1.960,
    };
    (m, se, t975 * se)
}

pub(crate) fn spearman_rank_corr(xs: &[f64], ys: &[f64]) -> f64 {
    let n = xs.len();
    if n < 2 || n != ys.len() {
        return 0.0;
    }
    let rank = |vs: &[f64]| -> Vec<f64> {
        let mut idx: Vec<usize> = (0..vs.len()).collect();
        idx.sort_by(|&a, &b| vs[a].total_cmp(&vs[b]));
        let mut r = vec![0.0; vs.len()];
        for (pos, &i) in idx.iter().enumerate() {
            r[i] = (pos + 1) as f64;
        }
        r
    };
    let rx = rank(xs);
    let ry = rank(ys);
    let mx = mean(&rx);
    let my = mean(&ry);
    let num: f64 = rx.iter().zip(&ry).map(|(a, b)| (a - mx) * (b - my)).sum();
    let den_x: f64 = rx.iter().map(|a| (a - mx) * (a - mx)).sum();
    let den_y: f64 = ry.iter().map(|b| (b - my) * (b - my)).sum();
    let den = (den_x * den_y).sqrt();
    if den > 0.0 { num / den } else { 0.0 }
}

pub(crate) fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

pub(crate) fn stddev(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let m = mean(xs);
    (xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / xs.len() as f64).sqrt()
}

// ---------- Parallel execution helper ----------

pub(crate) fn run_jobs_parallel<T: Send, F: Fn(usize) -> T + Sync>(count: usize, f: F) -> Vec<T> {
    let workers = std::thread::available_parallelism()
        .map_or(2, std::num::NonZeroUsize::get)
        .min(count.max(1));
    if workers <= 1 || count <= 1 {
        return (0..count).map(&f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<T>> = (0..count).map(|_| None).collect();
    let f_ref = &f;
    let next_ref = &next;
    let mut buckets: Vec<Vec<(usize, T)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if idx >= count {
                            break;
                        }
                        local.push((idx, f_ref(idx)));
                    }
                    local
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for local in buckets.drain(..) {
        for (idx, val) in local {
            out[idx] = Some(val);
        }
    }
    out.into_iter().map(Option::unwrap).collect()
}
