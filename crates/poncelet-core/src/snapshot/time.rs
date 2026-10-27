//! UTC timestamps without a date library (ADR-0030).
//!
//! Conception (français) : les horodatages des instantanés, de la boîte noire et du
//! bloc-notes sont en UTC, au format ISO 8601 (`2026-10-27T14:03:12Z`), triables comme du
//! texte. Pas de dépendance nouvelle : la conversion jours → date civile suit
//! l'algorithme public de H. Hinnant (« chrono-compatible low-level date algorithms »).

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since the Unix epoch, now (0 if the clock is before 1970).
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Civil date `(year, month, day)` of a day count since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `(year, month, day, hour, minute, second)` of a Unix time, in UTC.
pub fn utc_parts(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    (
        y,
        m,
        d,
        (rem / 3600) as u32,
        (rem % 3600 / 60) as u32,
        (rem % 60) as u32,
    )
}

/// ISO 8601 UTC text of a Unix time: `2026-10-27T14:03:12Z`.
pub fn iso_utc(secs: i64) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// ISO 8601 UTC text of now.
pub fn iso_utc_now() -> String {
    iso_utc(unix_now())
}

/// Compact UTC stamp for file names: `20261027-140312`.
pub fn file_stamp(secs: i64) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(secs);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// Readable French text of an ISO stamp written by [`iso_utc`]: `27/10/2026 14:03 UTC`;
/// any other text is returned unchanged.
pub fn readable(iso: &str) -> String {
    let b = iso.as_bytes();
    if b.len() >= 16 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':' {
        format!(
            "{}/{}/{} {} UTC",
            &iso[8..10],
            &iso[5..7],
            &iso[0..4],
            &iso[11..16]
        )
    } else {
        iso.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        // 2026-10-27T14:03:12Z
        assert_eq!(iso_utc(1_793_109_792), "2026-10-27T14:03:12Z");
        assert_eq!(iso_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(file_stamp(1_793_109_792), "20261027-140312");
        assert_eq!(readable("2026-10-27T14:03:12Z"), "27/10/2026 14:03 UTC");
        assert_eq!(readable("bientôt"), "bientôt");
    }
}
