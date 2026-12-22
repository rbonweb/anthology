//! The agent roster (`memory_sync.ROSTER`), kept equal to `plugins/anthology/agents/*.md`.
//!
//! `port/difftest/oracle/data.py` compares it with the Python value.

/// The anthology agents, sorted.
pub const ROSTER: [&str; 17] = [
    "architect",
    "blog-writer",
    "code-simplifier",
    "debugger",
    "docs-writer",
    "editor",
    "implementer",
    "marketer",
    "ops",
    "product-planner",
    "qa",
    "researcher",
    "reviewer",
    "scout",
    "specialist",
    "ui-designer",
    "ui-reviewer",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roster_is_sorted_and_unique() {
        assert!(ROSTER.windows(2).all(|w| w[0] < w[1]));
    }
}
