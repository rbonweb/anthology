//! Data-terms notes for the models setup shows (Task 24): a line of the provider's own words,
//! shown next to a role. A note is information only: it never makes a role accepted or refused.
//!
//! Source: the privacy table at <https://opencode.ai/docs/console/go/>, read on 2026-12-06. The
//! column over the "0 days" cells is headed "Data retention", so each of those notes carries the
//! header word. A model the table does not state anything about has no row: the page-wide
//! defaults and disputed claims are left out on purpose. Every note is at most 60 characters.

use crate::pairing::model_name;

/// `(model name, note)`. The Haiku note is the start of the provider's sentence "Requests are
/// retained for 30 days in accordance with Anthropic's Data Policies."
const ROWS: [(&str, &str); 5] = [
    ("glm-5.3-flash", "Data retention: 0 days"),
    ("glm-5.4", "Data retention: 0 days"),
    ("kimi-k3.1-pro", "Data retention: 0 days"),
    ("hy4", "Data retention: 0 days"),
    ("claude-haiku-5-5", "Requests are retained for 30 days"),
];

/// The note for `model`, matched on its model name (the part after the last `/`), ignoring case.
pub fn note(model: &str) -> Option<&'static str> {
    let name = model_name(model);
    ROWS.iter()
        .find(|(id, _)| id.eq_ignore_ascii_case(name))
        .map(|(_, note)| *note)
}
