//! The scope of the hard block: user-facing prose and design deliverables still fail, internal
//! plans and scratch files under temp folders pass, and the existing waiver markers keep working.
//!
//! `would_block` is the hook's decision for a whole-file Write in miniature: the file must have a
//! checked extension, must not be exempt by path or name, and must have an unwaived finding. The
//! rule engine sees every file; only the path decides whether a finding becomes a refusal.

use std::path::Path;

use anthology_slop::{Kind, check_all, kind_of, paths};

const ROOT: &str = "/repo";

const TELL_MARKDOWN: &str = "We delve into the cache layer.\n";
const TELL_HTML: &str = "<p>Elevate your morning routine.</p>\n";
const TELL_JSX: &str =
    "export const A = () => <div className=\"bg-gradient-to-r from-indigo-500 to-purple-600\" />\n";
const TELL_CSS: &str = ".hero { background: linear-gradient(135deg, #6366f1, #a855f7); }\n";

/// Whether a Write of `doc` to `path` is refused by the gate.
fn would_block(root: &Path, path: &Path, doc: &str) -> bool {
    let Some(kind) = kind_of(path) else {
        return false;
    };
    if paths::exempt(path, Some(root), None) {
        return false;
    }
    check_all(kind, doc).iter().any(|f| f.waiver.is_none())
}

#[test]
fn a_user_facing_marketing_page_still_blocks() {
    let root = Path::new(ROOT);
    let page = root.join("site/pricing.html");
    assert!(!paths::exempt(&page, Some(root), None));
    assert!(
        would_block(root, &page, TELL_HTML),
        "marketing copy was not blocked"
    );
    // scoping changes the decision, not the rule: the tell is still a finding
    assert!(
        check_all(Kind::Html, TELL_HTML)
            .iter()
            .any(|f| { f.rule == "text.ai-vocab" && f.waiver.is_none() })
    );
}

#[test]
fn user_facing_blog_posts_and_user_docs_still_block() {
    let root = Path::new(ROOT);
    for rel in ["blog/2026-12-15-guide.md", "docs/guide.md", "README.md"] {
        let file = root.join(rel);
        assert!(!paths::exempt(&file, Some(root), None), "{rel}");
        assert!(would_block(root, &file, TELL_MARKDOWN), "{rel}");
    }
}

#[test]
fn user_facing_design_deliverables_still_block() {
    let root = Path::new(ROOT);
    for (rel, doc) in [
        ("src/components/Hero.tsx", TELL_JSX),
        ("styles/theme.css", TELL_CSS),
    ] {
        let file = root.join(rel);
        assert!(!paths::exempt(&file, Some(root), None), "{rel}");
        assert!(would_block(root, &file, doc), "{rel}");
    }
}

#[test]
fn an_internal_plan_is_not_hard_blocked() {
    let root = Path::new(ROOT);
    for rel in ["docs/superpowers/plans/2026-12-15-build.md", "PLAN.md"] {
        let plan = root.join(rel);
        assert_eq!(kind_of(&plan), Some(Kind::Markdown), "{rel}");
        assert!(paths::exempt(&plan, Some(root), None), "{rel}");
        assert!(!would_block(root, &plan, TELL_MARKDOWN), "{rel}");
    }
    // the same prose is still a tell in the rule engine; the path alone lifts the hard block
    assert!(
        check_all(Kind::Markdown, TELL_MARKDOWN)
            .iter()
            .any(|f| f.rule == "text.ai-vocab" && f.waiver.is_none())
    );
}

#[test]
fn a_scratch_file_under_a_temp_folder_is_not_hard_blocked() {
    let root = Path::new(ROOT);
    for rel in ["tmp/notes.md", "scratch/ideas.md", "internal/review.mdx"] {
        let file = root.join(rel);
        assert!(paths::exempt(&file, Some(root), None), "{rel}");
        assert!(!would_block(root, &file, TELL_MARKDOWN), "{rel}");
    }
    // a temp folder outside any repo counts too
    let outside = Path::new("/tmp/job/scratch.md");
    assert!(!would_block(
        outside.parent().unwrap(),
        outside,
        TELL_MARKDOWN
    ));
}

#[test]
fn waivers_still_lift_the_block_on_a_user_facing_file() {
    let root = Path::new(ROOT);
    let page = root.join("docs/guide.md");
    assert!(would_block(root, &page, "We delve into it.\n"));

    let waived = "We delve into it. <!-- slop-ok: text.ai-vocab the product is named Delve -->\n";
    assert!(!would_block(root, &page, waived));
    assert!(
        check_all(Kind::Markdown, waived)
            .iter()
            .any(|f| f.waiver.as_deref() == Some("the product is named Delve"))
    );

    let ignored = "<!-- slop-ignore-start -->\nWe delve into it.\n<!-- slop-ignore-end -->\n";
    assert!(!would_block(root, &page, ignored));
    assert!(check_all(Kind::Markdown, ignored).is_empty());
}
