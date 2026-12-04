//! The quiet-check mod drops a scheduled check prompt only when it holds a fixed marker. The lead
//! learns the marker from `large-builds`, so the constant in `quietcheck.ts` and the skill text must
//! name the same token; a change to either alone would leave every check prompt un-droppable (or a
//! dropped one the lead never asked for).

use regex::Regex;
use repo_tests::repo;

const MOD: &str = "plugins/anthology/hooks/mods/quietcheck.ts";
const SKILL: &str = "plugins/anthology/skills/large-builds/SKILL.md";

fn mod_marker() -> String {
    let text = repo::read(MOD);
    let re = Regex::new(r"export const QUIET_CHECK_MARKER = '([^']+)'").unwrap();
    re.captures(&text)
        .unwrap_or_else(|| panic!("{MOD}: no `export const QUIET_CHECK_MARKER = '...'`"))[1]
        .to_string()
}

#[test]
fn quiet_check_marker_in_large_builds_is_the_constant_in_quietcheck() {
    let marker = mod_marker();
    assert_eq!(
        marker, "[anthology:quiet-check]",
        "{MOD}: the marker changed; update the skill, docs/mods.md and this pin together"
    );
    let skill = repo::read(SKILL);
    assert!(
        skill.contains(&format!("the marker `{marker}`")),
        "{SKILL}: the 10-minute check bullet must tell the lead to put the marker `{marker}` in its prompt"
    );
}

#[test]
fn large_builds_arms_the_check_with_a_recurring_cron_never_a_wakeup() {
    let skill = repo::read(SKILL);
    assert!(
        skill.contains("recurring ~10-minute check (CronCreate)"),
        "{SKILL}: the check is a recurring CronCreate"
    );
    assert!(
        skill.contains("Never use ScheduleWakeup or a dynamic `/loop`"),
        "{SKILL}: no ScheduleWakeup or dynamic /loop"
    );
}
