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
    /// A usage limit; `resets_at` is an ISO-8601 time when the text names one.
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
        let resets_at = find_iso(text)
            .or_else(|| retry_after_secs(&lower).map(|s| iso_utc(now.saturating_add(s))));
        return Failure::Quota { resets_at };
    }
    Failure::Down
}

/// The first ISO-8601 date and time in the text, as written: `YYYY-MM-DDTHH:MM`, then optional
/// seconds, a fraction and a zone (`Z`, `+HH:MM`, `+HHMM` or `+HH`).
fn find_iso(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let digits =
        |i: usize, n: usize| i + n <= b.len() && b[i..i + n].iter().all(u8::is_ascii_digit);
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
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
        let mut end = i + 16;
        if at(end, b':') && digits(end + 1, 2) {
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
        if at(end, b'Z') {
            end += 1;
        } else if (at(end, b'+') || at(end, b'-')) && digits(end + 1, 2) {
            if at(end + 3, b':') && digits(end + 4, 2) {
                end += 6;
            } else if digits(end + 3, 2) {
                end += 5;
            } else {
                end += 3;
            }
        }
        // Every byte matched above is ASCII, so both ends are character boundaries.
        return Some(text[i..end].to_string());
    }
    None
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
fn iso_utc(t: i64) -> String {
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
        let f = classify_at(Some(429), "back 2026-12-06T03:00:00.250+05:30.", NOW);
        assert_eq!(f, quota_at("2026-12-06T03:00:00.250+05:30"));
        let f = classify_at(Some(429), "back 2026-12-06T03:00 soon", NOW);
        assert_eq!(f, quota_at("2026-12-06T03:00"));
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
