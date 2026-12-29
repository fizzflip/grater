//! Strict calendar date parsing (IST exam morning -> UTC epoch ms).

use anyhow::{Result, bail};
use gate_domain::MS_PER_DAY_MS;

/// 09:30 IST = 04:00 UTC.
const EXAM_START_UTC_OFFSET_MS: i64 = 4 * 3_600_000;

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Howard Hinnant's `days_from_civil`: days since Unix epoch (1970-01-01).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64; // [0, 399]
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe as i64 - 719_468
}

pub(crate) fn parse_exam_date_ms(exam_date_iso: &str) -> Result<i64> {
    let b = exam_date_iso.as_bytes();
    let canonical = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !canonical {
        bail!("exam_date_iso must be YYYY-MM-DD");
    }
    let year: i64 = exam_date_iso[0..4].parse()?;
    let month: u32 = exam_date_iso[5..7].parse()?;
    let day: u32 = exam_date_iso[8..10].parse()?;
    let max_day = days_in_month(year, month);
    if max_day == 0 || day == 0 || day > max_day {
        bail!("exam_date_iso must be a valid calendar date (YYYY-MM-DD)");
    }
    // 09:30 IST = 04:00 UTC
    Ok(days_from_civil(year, month, day) * MS_PER_DAY_MS + EXAM_START_UTC_OFFSET_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_exam_date_is_strict_and_ist_morning() {
        // 2027-02-07 04:00:00 UTC == 09:30:00 IST == 1_801_972_800_000 ms since Unix epoch.
        let ms = parse_exam_date_ms("2027-02-07").unwrap();
        assert_eq!(ms, 1_801_972_800_000);
        assert!(parse_exam_date_ms("2024-02-29").is_ok());
        assert!(parse_exam_date_ms("2000-02-29").is_ok());
        for bad in [
            "",
            "2027-2-7",
            " 2027-02-07",
            "2027-02-07 ",
            "2027/02/07",
            "2027-00-10",
            "2027-13-01",
            "2027-02-00",
            "2027-02-30",
            "2025-02-29",
            "2100-02-29",
        ] {
            assert!(
                parse_exam_date_ms(bad).is_err(),
                "expected error for {bad:?}"
            );
        }
    }
}
