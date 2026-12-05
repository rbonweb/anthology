//! Failure classes: what a refused request means for the connection that sent it.

use anthology_core::clock::{now_epoch, utc_date};

/// Why a run could not go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The account has no credit.
    Credit,
    /// The key is not accepted.
    Auth,
    /// The key may not use this model.
    Access,
    /// A usage limit; `resets_at` is a UTC time written `YYYY-MM-DDTHH:MM:SSZ`, when the text
    /// names one.
    Quota { resets_at: Option<String> },
    /// Anything else: the service is down or unreachable.
    Down,
}

impl Failure {
    /// True when the connection itself is no good until the user acts.
    pub fn kills_connection(&self) -> bool {
        matches!(self, Failure::Credit | Failure::Auth | Failure::Access)
    }
}

/// Sorts a refused request by status and message text, in a fixed order: credit, auth, access,
/// quota, then down.
pub fn classify(status: Option<u16>, text: &str) -> Failure {
    classify_at(status, text, now_epoch().floor() as i64)
}

/// [`classify`] with the clock given: `now` is epoch seconds, the base of a `retry-after` time.
pub fn classify_at(status: Option<u16>, text: &str, now: i64) -> Failure {
    let lower = text.to_lowercase();
    if lower.contains("credit balance is too low") || status == Some(402) {
        return Failure::Credit;
    }
    if status == Some(401) {
        return Failure::Auth;
    }
    if lower.contains("model access is disabled") || status == Some(403) {
        return Failure::Access;
    }
    if status == Some(429)
        || lower.contains("quota")
        || lower.contains("usage limit")
        || lower.contains("rate limit")
    {
        let resets_at = find_iso_epoch(text)
            .or_else(|| retry_after_secs(&lower).map(|s| now.saturating_add(s)))
            .map(iso_utc);
        return Failure::Quota { resets_at };
    }
    Failure::Down
}

/// The first ISO-8601 date and time in the text, as epoch seconds in UTC: `YYYY-MM-DDTHH:MM`,
/// then optional seconds, a fraction (dropped) and a zone (`Z`, `+HH:MM`, `+HHMM` or `+HH`). A
/// time with no zone is UTC. A date or time that does not exist is passed over.
fn find_iso_epoch(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let digits =
        |i: usize, n: usize| i + n <= b.len() && b[i..i + n].iter().all(u8::is_ascii_digit);
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    // The number in `n` digits at `i`; the caller has checked they are digits.
    let num = |i: usize, n: usize| -> i64 {
        b[i..i + n]
            .iter()
            .fold(0, |acc, d| acc * 10 + i64::from(d - b'0'))
    };
    for i in 0..b.len() {
        let shape = digits(i, 4)
            && at(i + 4, b'-')
            && digits(i + 5, 2)
            && at(i + 7, b'-')
            && digits(i + 8, 2)
            && at(i + 10, b'T')
            && digits(i + 11, 2)
            && at(i + 13, b':')
            && digits(i + 14, 2);
        if !shape {
            continue;
        }
        let (year, month, day) = (num(i, 4), num(i + 5, 2), num(i + 8, 2));
        let (hour, minute) = (num(i + 11, 2), num(i + 14, 2));
        let mut end = i + 16;
        let mut second = 0;
        if at(end, b':') && digits(end + 1, 2) {
            second = num(end + 1, 2);
            end += 3;
            if at(end, b'.') {
                let mut j = end + 1;
                while digits(j, 1) {
                    j += 1;
                }
                if j > end + 1 {
                    end = j;
                }
            }
        }
        let mut offset = 0;
        if (at(end, b'+') || at(end, b'-')) && digits(end + 1, 2) {
            let hours = num(end + 1, 2);
            let minutes = if at(end + 3, b':') && digits(end + 4, 2) {
                num(end + 4, 2)
            } else if digits(end + 3, 2) {
                num(end + 3, 2)
            } else {
                0
            };
            let sign = if at(end, b'-') { -1 } else { 1 };
            offset = sign * (hours * 3600 + minutes * 60);
        }
        let real = (1..=12).contains(&month)
            && (1..=days_in_month(year, month)).contains(&day)
            && hour < 24
            && minute < 60
            && second < 60;
        if !real {
            continue;
        }
        let day_start = days_from_civil(year, month, day) * 86_400;
        return Some(day_start + hour * 3600 + minute * 60 + second - offset);
    }
    None
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01 to the civil date (proleptic Gregorian; Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The seconds after `retry-after` in lowercase text, past a separator such as `:`, `=` or a quote.
fn retry_after_secs(lower: &str) -> Option<i64> {
    const KEY: &str = "retry-after";
    let rest = &lower[lower.find(KEY)? + KEY.len()..];
    let rest = rest.trim_start_matches([':', '=', '"', '\'', ' ', '\\']);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    // Ten years is far past any real reset; it keeps the sum in range.
    digits.parse::<i64>().ok().map(|s| s.min(315_360_000))
}

/// `YYYY-MM-DDTHH:MM:SSZ` for an epoch second.
pub(crate) fn iso_utc(t: i64) -> String {
    let s = t.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        utc_date(t).iso(),
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-05T10:00:00Z
    const NOW: i64 = 1_796_464_800;

    fn quota_at(t: &str) -> Failure {
        Failure::Quota {
            resets_at: Some(t.to_string()),
        }
    }

    #[test]
    fn credit_comes_first_by_text_or_402() {
        assert_eq!(
            classify_at(
                Some(400),
                "Credit balance is too low to access the API",
                NOW
            ),
            Failure::Credit
        );
        assert_eq!(classify_at(Some(402), "", NOW), Failure::Credit);
        assert_eq!(
            classify_at(Some(429), "Credit balance is too low", NOW),
            Failure::Credit
        );
    }

    #[test]
    fn auth_and_access_follow_their_statuses() {
        assert_eq!(classify_at(Some(401), "nope", NOW), Failure::Auth);
        assert_eq!(classify_at(Some(403), "nope", NOW), Failure::Access);
        assert_eq!(
            classify_at(None, "Model access is disabled", NOW),
            Failure::Access
        );
    }

    #[test]
    fn quota_by_status_or_by_words() {
        assert!(matches!(
            classify_at(Some(429), "", NOW),
            Failure::Quota { resets_at: None }
        ));
        for t in [
            "monthly quota used",
            "Usage limit reached",
            "hit a rate limit",
        ] {
            assert!(
                matches!(classify_at(None, t, NOW), Failure::Quota { .. }),
                "{t}"
            );
        }
    }

    #[test]
    fn an_iso_time_in_the_text_is_the_reset() {
        let f = classify_at(
            Some(429),
            "limit hit, resets at 2026-12-06T03:00:00Z please",
            NOW,
        );
        assert_eq!(f, quota_at("2026-12-06T03:00:00Z"));
    }

    #[test]
    fn the_reset_is_written_in_utc() {
        let at = |text: &str| classify_at(Some(429), text, NOW);
        // An offset is applied, a fraction dropped, a missing zone is UTC.
        assert_eq!(
            at("back 2026-12-06T03:00:00.250+05:30."),
            quota_at("2026-12-05T21:30:00Z")
        );
        assert_eq!(
            at("back 2026-12-06T03:00:00-0800 x"),
            quota_at("2026-12-06T11:00:00Z")
        );
        assert_eq!(
            at("back 2026-12-06T03:00:00+02 x"),
            quota_at("2026-12-06T01:00:00Z")
        );
        assert_eq!(
            at("back 2026-12-06T03:00 soon"),
            quota_at("2026-12-06T03:00:00Z")
        );
        assert_eq!(
            at("back 2026-12-06T03:00:07 soon"),
            quota_at("2026-12-06T03:00:07Z")
        );
        // A year, month and day roll over.
        assert_eq!(
            at("2026-12-31T23:30:00-01:00"),
            quota_at("2027-01-01T00:30:00Z")
        );
        assert_eq!(
            at("2028-02-28T23:30:00-01:00"),
            quota_at("2028-02-29T00:30:00Z")
        );
    }

    #[test]
    fn a_time_that_is_not_a_date_gives_no_reset() {
        for t in [
            "2026-13-06T03:00:00Z",
            "2026-12-32T03:00:00Z",
            "2026-12-06T25:00:00Z",
            "2026-12-06T03:61:00Z",
        ] {
            assert_eq!(
                classify_at(Some(429), t, NOW),
                Failure::Quota { resets_at: None },
                "{t}"
            );
        }
    }

    #[test]
    fn retry_after_seconds_become_a_utc_time() {
        let f = classify_at(Some(429), "retry-after: 90", NOW);
        assert_eq!(f, quota_at("2026-12-05T10:01:30Z"));
        let f = classify_at(None, r#"rate limit, "Retry-After":"3600""#, NOW);
        assert_eq!(f, quota_at("2026-12-05T11:00:00Z"));
        // Past midnight the date rolls over.
        let f = classify_at(Some(429), "retry-after=50400", NOW);
        assert_eq!(f, quota_at("2026-12-06T00:00:00Z"));
    }

    #[test]
    fn retry_after_without_a_number_gives_no_time() {
        assert_eq!(
            classify_at(Some(429), "retry-after: soon", NOW),
            Failure::Quota { resets_at: None }
        );
    }

    #[test]
    fn anything_else_is_down() {
        assert_eq!(classify_at(Some(500), "boom", NOW), Failure::Down);
        assert_eq!(classify_at(None, "", NOW), Failure::Down);
        assert_eq!(classify_at(Some(400), "bad request", NOW), Failure::Down);
    }

    #[test]
    fn only_credit_auth_and_access_kill_the_connection() {
        for f in [Failure::Credit, Failure::Auth, Failure::Access] {
            assert!(f.kills_connection(), "{f:?}");
        }
        for f in [Failure::Quota { resets_at: None }, Failure::Down] {
            assert!(!f.kills_connection(), "{f:?}");
        }
    }
}
