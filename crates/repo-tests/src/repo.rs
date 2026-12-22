//! The repository root and its files (F1, minimal; m-R11). BS1 and RL1 use the root helpers as
//! is; MT1 extends it with the `tests/_repo.py` data.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The repository root: two levels above this crate's manifest.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `rel` (a `/`-separated path) under the repository root.
pub fn path(rel: &str) -> PathBuf {
    root().join(rel)
}

/// The UTF-8 text of `rel`; panics with the path when it cannot be read.
pub fn read(rel: &str) -> String {
    let p = path(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The tracked paths (`git ls-files`), or `None` when git cannot list them here: no git, or a
/// linked worktree whose git directory is outside the container.
pub fn tracked_files() -> Option<Vec<String>> {
    let out = Command::new("git")
        .args(["-c", "core.fsmonitor=false", "ls-files", "-z"])
        .current_dir(root())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let listing = String::from_utf8_lossy(&out.stdout);
    Some(
        listing
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// The knowledge folders of the anthology plugin (`KNOWLEDGE` in `tests/_repo.py`).
pub const KNOWLEDGE: &str = "plugins/anthology/knowledge";
/// The anthology-superpowers plugin folder (`SUPERPOWERS`).
pub const SUPERPOWERS: &str = "plugins/anthology-superpowers";

/// `x` is `knowledge/x/SKILL.md`; `ds/x` is `knowledge/design-skills/skills/x/SKILL.md`
/// and `av/x` is `knowledge/architecture-visualization/skills/x/SKILL.md`
/// (repo-relative, `/`-separated).
pub fn knowledge_path(reference: &str) -> String {
    match reference.strip_prefix("ds/") {
        Some(name) => format!("{KNOWLEDGE}/design-skills/skills/{name}/SKILL.md"),
        None => match reference.strip_prefix("av/") {
            Some(name) => {
                format!("{KNOWLEDGE}/architecture-visualization/skills/{name}/SKILL.md")
            }
            None => format!("{KNOWLEDGE}/{reference}/SKILL.md"),
        },
    }
}

/// The SKILL.md of an anthology-superpowers skill (repo-relative).
pub fn superpowers_skill_path(name: &str) -> String {
    format!("{SUPERPOWERS}/skills/{name}/SKILL.md")
}

const KWP: &str = "anthropics-knowledge-work-plugins";
const UX: &str = "uxkin-agent";

/// The 22 connector-free knowledge folders (Part 1 section 6): folder name, upstream repo slug,
/// path inside it. `code-review` is shipped as `code-review-checklist`. Same order as
/// `STRIPPED_KNOWLEDGE` in `tests/_repo.py`.
pub fn stripped_knowledge() -> Vec<(String, &'static str, String)> {
    let mut out = Vec::new();
    for n in [
        "architecture",
        "system-design",
        "testing-strategy",
        "tech-debt",
        "documentation",
        "deploy-checklist",
    ] {
        out.push((n.to_string(), KWP, format!("engineering/skills/{n}")));
    }
    out.push((
        "code-review-checklist".to_string(),
        KWP,
        "engineering/skills/code-review".to_string(),
    ));
    for n in ["design-handoff", "research-synthesis"] {
        out.push((n.to_string(), KWP, format!("design/skills/{n}")));
    }
    for n in [
        "write-spec",
        "sprint-planning",
        "roadmap-update",
        "competitive-brief",
        "synthesize-research",
        "product-brainstorming",
    ] {
        out.push((n.to_string(), KWP, format!("product-management/skills/{n}")));
    }
    for n in [
        "seo-audit",
        "campaign-plan",
        "content-creation",
        "email-sequence",
    ] {
        out.push((n.to_string(), KWP, format!("marketing/skills/{n}")));
    }
    for n in ["landing-page", "web-review", "web-design-system"] {
        out.push((
            n.to_string(),
            UX,
            format!("plugins/website-design/skills/{n}"),
        ));
    }
    out
}

/// The folders `test_knowledge.UNCHANGED` names.
pub const UNCHANGED_KNOWLEDGE: [&str; 3] =
    ["frontend-design", "web-design-guidelines", "design-skills"];

/// Knowledge folders written by hand in this repo: no `vendor/sources.json` entry targets them,
/// `anthology-dev vendor` never touches them, and `knowledge.rs` guards the list.
pub const FIRST_PARTY_KNOWLEDGE: [&str; 8] = [
    "execution-defaults",
    "dashboard-copy",
    "on-page-seo",
    "responsive-design",
    "design-system-capture",
    "design-debt-review",
    "component-library-alignment",
    "architecture-visualization",
];

/// The seven general engineering skills vendored from addyosmani/agent-skills (MIT), one source
/// entry each in `vendor/sources.json`. Each folder is `skills/<name>` of the upstream repo.
pub const AGENT_SKILLS_KNOWLEDGE: [&str; 7] = [
    "security-and-hardening",
    "code-review-and-quality",
    "performance-optimization",
    "documentation-and-adrs",
    "api-and-interface-design",
    "observability-and-instrumentation",
    "shipping-and-launch",
];

/// Knowledge folders that hold shared references and templates for other knowledge files: they
/// have no `SKILL.md` and no agent reads them, a skill links into them.
pub const SUPPORT_KNOWLEDGE: [&str; 1] = ["blog"];

/// `test_knowledge.EXPECTED_KNOWLEDGE`: the stripped 22, the unchanged 3, seven more, the
/// copy and marketing folders (14 marketingskills names, `brand-review`,
/// `landing-page-copywriter`, `ux-microcopy`, the 7 blog names), the seven agent-skills packs,
/// the architecture-visualization bundle, the eight first-party packs (including the global
/// `execution-defaults` preload), and the 50 packs ported from rbonweb/agents (15 validation-chain,
/// 12 product, 9 marketing, 2 misc, 6 context-engineering and 6 frontend).
pub fn expected_knowledge() -> BTreeSet<String> {
    let mut set: BTreeSet<String> = stripped_knowledge()
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    set.extend(UNCHANGED_KNOWLEDGE.iter().map(|s| (*s).to_string()));
    set.extend(
        [
            "ui-taste",
            "caveman",
            "design-taste-frontend",
            "karpathy-guidelines",
            "website-clone",
            "humanizer",
            "avoid-ai-design",
        ]
        .map(String::from),
    );
    set.extend(
        [
            "product-marketing",
            "copywriting",
            "copy-editing",
            "emails",
            "social",
            "ad-creative",
            "launch",
            "public-relations",
            "cro",
            "ab-testing",
            "analytics",
            "programmatic-seo",
            "ai-seo",
            "content-strategy",
            "brand-review",
            "landing-page-copywriter",
            "ux-microcopy",
            "blog",
            "blog-write",
            "blog-brief",
            "blog-outline",
            "blog-cluster",
            "blog-discourse",
            "blog-factcheck",
        ]
        .map(String::from),
    );
    set.extend(AGENT_SKILLS_KNOWLEDGE.iter().map(|s| (*s).to_string()));
    set.extend(FIRST_PARTY_KNOWLEDGE.iter().map(|s| (*s).to_string()));
    set.extend(
        [
            // Validation chain (rbonweb/agents).
            "idea-scoring",
            "decision-memo",
            "pivot-engine",
            "tam-sam-som-builder",
            "pricing-and-wtp",
            "cac-modeler",
            "retention-predictor",
            "competitor-mapper",
            "desire-evaluator",
            "distribution-analysis",
            "trend-analysis",
            "trend-to-product-mapper",
            "user-background-interviewer",
            "user-segmentation-profiler",
            "weakness-detection",
            // Product and requirements.
            "requirements-elicitation",
            "feature-prioritization",
            "feature-brief",
            "happy-path-audit",
            "unhappy-paths",
            "usability-test-plan",
            "launch-review",
            "flow-test",
            "ux-review",
            "product-ab-test-design",
            "experiment-readout",
            "instrument-feature",
            // Marketing.
            "pricing",
            "onboarding",
            "signup",
            "referrals",
            "churn-prevention",
            "offers",
            "marketing-psychology",
            "schema",
            // Misc.
            "customer-research",
            "superdesign",
            // Context engineering.
            "context-fundamentals",
            "context-compression",
            "multi-agent-patterns",
            "evaluation",
            "project-development",
            "tool-design",
            // Frontend.
            "react-best-practices",
            "frontend-patterns",
            "on-page-seo",
            "responsive-design",
            "design-system-capture",
            "design-debt-review",
            "component-library-alignment",
        ]
        .map(String::from),
    );
    set
}

/// What an agent of the roster must be (`EXPECTED_ROSTER` in `tests/_repo.py`).
#[derive(Debug, Clone)]
pub struct AgentSpec {
    pub name: &'static str,
    pub model: &'static str,
    /// `"no"`, `"yes"`, `"docs"` (docs-only: Markdown in the main clone, no worktree) or `"ops"`
    /// (the lead's mechanical jobs: Bash and the edit tools, no worktree).
    pub edits: &'static str,
    pub worktree: bool,
    /// anthology-superpowers skills in the agent's `skills`.
    pub preloads: Vec<&'static str>,
    /// Refs for [`knowledge_path`] read on every start (the always lines), in Startup order
    /// after caveman: the global `execution-defaults` preload first, then the agent's own.
    pub knowledge: Vec<&'static str>,
    /// Refs on conditional Startup lines ("`, only ..."), in Startup order after `knowledge`.
    pub conditional: Vec<&'static str>,
}

/// The 17-agent roster (Part 1 section 5), in the order of `EXPECTED_ROSTER`, then `blog-writer`,
/// `ops`, `specialist`, `qa`, `code-simplifier` and `editor`.
pub fn expected_roster() -> Vec<AgentSpec> {
    let spec = |name, model, edits, worktree, preloads, knowledge, conditional| AgentSpec {
        name,
        model,
        edits,
        worktree,
        preloads,
        knowledge,
        conditional,
    };
    vec![
        spec(
            "researcher",
            "sonnet",
            "no",
            false,
            vec![],
            vec!["execution-defaults", "synthesize-research"],
            vec![
                "competitive-brief",
                "research-synthesis",
                "ds/ux-research",
                "ds/journey-mapping",
                "customer-research",
                "user-background-interviewer",
                "user-segmentation-profiler",
                "idea-scoring",
                "decision-memo",
                "pivot-engine",
                "weakness-detection",
                "desire-evaluator",
                "tam-sam-som-builder",
                "pricing-and-wtp",
                "cac-modeler",
                "retention-predictor",
                "competitor-mapper",
                "distribution-analysis",
                "trend-analysis",
                "trend-to-product-mapper",
                "evaluation",
            ],
        ),
        spec(
            "architect",
            "sonnet",
            "no",
            false,
            vec![],
            vec![
                "execution-defaults",
                "system-design",
                "architecture",
                "testing-strategy",
            ],
            vec![
                "security-and-hardening",
                "api-and-interface-design",
                "documentation-and-adrs",
                "context-fundamentals",
                "context-compression",
                "multi-agent-patterns",
                "evaluation",
                "project-development",
                "tool-design",
                "av/system-modeler",
                "av/c4model",
                "av/flow-visualizer",
                "av/dependency-impact-analyzer",
                "av/deployment-topology-analyzer",
                "av/evolution-planner",
                "av/legacy-system-visualizer",
                "av/risk-quality-reviewer",
                "av/architecture-health",
                "av/architecture-communicator",
                "av/graphviz",
            ],
        ),
        spec(
            "implementer",
            "sonnet",
            "yes",
            true,
            vec![],
            vec!["execution-defaults", "karpathy-guidelines"],
            vec![
                "observability-and-instrumentation",
                "flow-test",
                "unhappy-paths",
                "tool-design",
            ],
        ),
        spec(
            "specialist",
            "sonnet",
            "yes",
            true,
            vec![],
            vec!["execution-defaults", "karpathy-guidelines"],
            vec![],
        ),
        spec(
            "debugger",
            "sonnet",
            "yes",
            true,
            vec![],
            vec!["execution-defaults", "karpathy-guidelines"],
            vec!["performance-optimization"],
        ),
        spec(
            "reviewer",
            "sonnet",
            "no",
            false,
            vec![],
            vec![
                "execution-defaults",
                "code-review-checklist",
                "karpathy-guidelines",
            ],
            vec![
                "tech-debt",
                "code-review-and-quality",
                "deploy-checklist",
                "shipping-and-launch",
                "security-and-hardening",
                "performance-optimization",
                "observability-and-instrumentation",
                "brand-review",
                "copy-editing",
                "ux-review",
            ],
        ),
        spec(
            "scout",
            "haiku",
            "no",
            false,
            vec![],
            vec!["execution-defaults"],
            vec![],
        ),
        spec(
            "docs-writer",
            "haiku",
            "yes",
            true,
            vec![],
            vec!["execution-defaults", "documentation"],
            vec![
                "documentation-and-adrs",
                "humanizer",
                "ds/ux-writing",
                "ux-microcopy",
                "dashboard-copy",
            ],
        ),
        spec(
            "ui-designer",
            "sonnet",
            "yes",
            true,
            vec![],
            vec!["execution-defaults", "frontend-design", "avoid-ai-design"],
            vec![
                "design-taste-frontend",
                "landing-page",
                "react-best-practices",
                "frontend-patterns",
                "responsive-design",
                "ui-taste",
                "web-design-system",
                "ds/design-systems",
                "design-system-capture",
                "design-handoff",
                "ds/interaction-design",
                "ds/design-elevation",
                "website-clone",
                "ux-microcopy",
                "dashboard-copy",
                "superdesign",
            ],
        ),
        spec(
            "ui-reviewer",
            "sonnet",
            "no",
            false,
            vec![],
            vec![
                "execution-defaults",
                "web-design-guidelines",
                "web-review",
                "ds/design-critique",
                "ds/accessibility-audit",
                "avoid-ai-design",
            ],
            vec!["design-debt-review", "component-library-alignment"],
        ),
        spec(
            "product-planner",
            "sonnet",
            "docs",
            false,
            vec![],
            vec!["execution-defaults", "write-spec"],
            vec![
                "sprint-planning",
                "roadmap-update",
                "product-brainstorming",
                "ds/ux-strategy",
                "ds/design-ops",
                "humanizer",
                "requirements-elicitation",
                "feature-prioritization",
                "feature-brief",
                "happy-path-audit",
                "unhappy-paths",
                "usability-test-plan",
                "launch-review",
                "idea-scoring",
                "decision-memo",
                "pivot-engine",
                "weakness-detection",
                "tam-sam-som-builder",
                "trend-to-product-mapper",
                "user-background-interviewer",
                "user-segmentation-profiler",
            ],
        ),
        spec(
            "marketer",
            "sonnet",
            "docs",
            false,
            vec![],
            vec!["execution-defaults", "product-marketing"],
            vec![
                "humanizer",
                "copywriting",
                "landing-page-copywriter",
                "pricing",
                "offers",
                "marketing-psychology",
                "copy-editing",
                "emails",
                "email-sequence",
                "onboarding",
                "signup",
                "referrals",
                "churn-prevention",
                "social",
                "ad-creative",
                "launch",
                "public-relations",
                "cro",
                "ab-testing",
                "analytics",
                "product-ab-test-design",
                "experiment-readout",
                "instrument-feature",
                "seo-audit",
                "programmatic-seo",
                "ai-seo",
                "schema",
                "on-page-seo",
                "content-strategy",
                "content-creation",
                "campaign-plan",
                "competitor-mapper",
                "tam-sam-som-builder",
                "pricing-and-wtp",
                "cac-modeler",
                "retention-predictor",
                "distribution-analysis",
            ],
        ),
        spec(
            "blog-writer",
            "sonnet",
            "docs",
            false,
            vec![],
            vec!["execution-defaults", "blog-write"],
            vec![
                "blog-factcheck",
                "humanizer",
                "blog-discourse",
                "blog-brief",
                "blog-outline",
                "blog-cluster",
            ],
        ),
        spec(
            "ops",
            "haiku",
            "ops",
            false,
            vec![],
            vec!["execution-defaults"],
            vec![],
        ),
        spec(
            "qa",
            "sonnet",
            "no",
            false,
            vec![],
            vec!["execution-defaults", "karpathy-guidelines"],
            vec![
                "testing-strategy",
                "ds/accessibility-audit",
                "responsive-design",
                "flow-test",
                "unhappy-paths",
            ],
        ),
        spec(
            "code-simplifier",
            "sonnet",
            "yes",
            true,
            vec![],
            vec!["execution-defaults", "karpathy-guidelines"],
            vec![],
        ),
        spec(
            "editor",
            "sonnet",
            "docs",
            false,
            vec![],
            vec!["execution-defaults", "humanizer"],
            vec!["copy-editing", "brand-review"],
        ),
    ]
}

/// The roster entry called `name`; panics when there is none.
pub fn roster_agent(name: &str) -> AgentSpec {
    expected_roster()
        .into_iter()
        .find(|a| a.name == name)
        .unwrap_or_else(|| panic!("{name} is not in the roster"))
}

/// The sorted names of the entries of `rel` (a directory); panics when it cannot be read.
pub fn list_dir(rel: &str) -> Vec<String> {
    let p = path(rel);
    let mut names: Vec<String> = std::fs::read_dir(&p)
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roster_data_matches_tests_repo_py() {
        assert_eq!(expected_roster().len(), 17);
        assert_eq!(stripped_knowledge().len(), 22);
        assert_eq!(expected_knowledge().len(), 116);
        assert_eq!(roster_agent("ui-designer").knowledge.len(), 3);
        assert_eq!(roster_agent("ui-designer").conditional.len(), 16);
        assert!(knowledge_path("ds/x").ends_with("design-skills/skills/x/SKILL.md"));
        assert!(knowledge_path("av/x").ends_with("architecture-visualization/skills/x/SKILL.md"));
    }

    #[test]
    fn the_root_holds_the_workspace_and_atl() {
        assert!(path("Cargo.toml").is_file());
        assert!(path("atl/Cargo.toml").is_file());
        assert!(read("rust-toolchain.toml").contains("[toolchain]"));
    }
}
