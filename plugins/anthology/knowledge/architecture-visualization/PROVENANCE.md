# Provenance

This bundle is a first-party copy in Anthology of the architecture-visualization skill set:
11 of the 13 skills of the Qoder marketplace plugin `architecture-visualization` 0.1.0.
It has no `vendor/sources.json` entry: the repository the skills were copied from
(`rbonweb/agents`) carries no license file, and its `THIRD_PARTY.md` says license terms were
still being confirmed, so it cannot be pinned as an MIT or Apache-2.0 vendor source. The
Anthology owner cleared licensing for this copy; the Anthology Apache-2.0 license in
`LICENSE` (this folder) applies to it.

## Sources

- **Skills**: `https://github.com/rbonweb/agents`, commit
  `4657506b55f31d08c24ef785a541b42571400545`, folders `.agents/skills/<skill>` for the 11
  skills listed below. That repository copied them, as installed, from the Qoder plugin
  marketplace plugin `architecture-visualization` 0.1.0 (Qoder, https://qoder.com/,
  https://github.com/qoderai).
- **Shared references**: recovered from the installed copy of the same Qoder plugin
  (`architecture-visualization` 0.1.0, its top-level `references/*.md`), which
  `rbonweb/agents` did not copy. They fill the `../../references/*.md` links every
  `SKILL.md` already carried. `architecture-tooling-assessment.md` from that folder is not
  shipped: none of the 11 skills links it and it describes the 13-skill Qoder plugin shape.
- **Structurizr DSL** is referenced for compatibility only; no Structurizr source, CLI or
  Java artifact is bundled. Structurizr DSL is Apache-2.0
  (https://github.com/structurizr/dsl).

## Layout

Each skill keeps its upstream folder shape, `skills/<skill>/SKILL.md` plus that skill's
`references/`. The six shared references sit in this bundle's `references/`, so
`../../references/<name>.md` from any `skills/<skill>/SKILL.md` resolves to
`references/<name>.md` in this bundle. The port to this folder shape needed no link-depth
change.

## Changes from upstream

- The 11 skill folders are copied in full (each `SKILL.md` and its `references/`).
- **Shared references shipped**: `architecture-contract.md`, `architecture-evidence-model.md`,
  `diagram-output-formats.md`, `diagram-delivery-recipes.md`,
  `structurizr-canvas-pipeline.md`, `business-application-fitness.md`.
- **Wording made product-neutral** for Anthropic's Claude Code, which has no Qoder viewer:
  - Qoder viewer and Qoder Canvas instructions became generic viewer or renderer wording in
    `references/architecture-contract.md`, `references/diagram-output-formats.md`,
    `references/diagram-delivery-recipes.md`, `references/structurizr-canvas-pipeline.md`,
    `skills/architecture-communicator/SKILL.md`, `skills/c4model/SKILL.md`,
    `skills/c4model/references/c4model-examples.md`, `skills/graphviz/SKILL.md`,
    `skills/graphviz/references/graphviz-scenarios.md`,
    `skills/flow-visualizer/references/data-flow-recipes.md`,
    `skills/system-modeler/SKILL.md`, and
    `skills/system-modeler/references/system-landscape-recipes.md`.
  - The Qoder CLI plugin smoke in `skills/architecture-health/SKILL.md` and
    `skills/architecture-health/references/living-architecture-recipes.md` became a generic
    plugin skill smoke with a `<plugin-cli>` placeholder.
  - Plugin-repository maintenance commands (`npm run validate:examples`) were removed from
    the c4model and graphviz workflows and replaced with a parseability note in
    `graphviz-scenarios.md`.
  - Dead example paths from the Qoder plugin repository
    (`examples/c4/big-bank-internet-banking/`, `../structurizr4js/...`) in
    `skills/c4model/references/c4model-examples.md` were removed; the inline example stays.
  - References to the omitted `explore` router in the nine `SKILL.md` shared-gates lines
    became "If these shared gates are not already loaded, read:", and
    `references/business-application-fitness.md` routes broad requests to `system-modeler`.
- Added `PROVENANCE.md` (this file) and `LICENSE`.

## Omitted skills

`explore` (router) and `drawio` (optional Draw.io delivery) are not copied.

## Skills

- architecture-communicator
- architecture-health
- c4model
- dependency-impact-analyzer
- deployment-topology-analyzer
- evolution-planner
- flow-visualizer
- graphviz
- legacy-system-visualizer
- risk-quality-reviewer
- system-modeler
