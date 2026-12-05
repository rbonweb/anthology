---
name: 'Editing an existing vendor patch and rebuilding it'
description: 'Edit only the plus lines of vendor/patches/<name>.patch, fix the hunk header if the line count changes, then dev.sh vendor build <name>; sync only to re-pin a ref'
metadata:
  type: project
  modified: 2026-12-05
---

To change vendored text, edit the added lines of vendor/patches/<name>.patch in place. If the number of added lines changes, raise the new-side count in that hunk header (for example -44,8 +44,14 becomes +44,16); a later hunk in the same file would need its start shifted too. Then run scripts/dev.sh vendor build <name> to regenerate the shipped tree, then scripts/dev.sh vendor diff <name> and scripts/dev.sh vendor check. Build takes no ref and does not re-clone upstream, so it is quick; a run of vendor check before the build is the red step, because the shipped tree still has the old text. Use vendor sync <name> --ref <ref from vendor/sources.json> only to re-pin upstream: it re-clones, takes a few minutes on a busy machine, and the bare sync prints usage. sources.json stays unchanged when the ref is a tag. Run the commands one after the other: pgrep -f patterns match your own wait shell, and a check run beside a build reads half-written files. Plugin folder changes also need: version in plugin.json above the latest tag, the same plugin_version in the entry in vendor/sources.json (prior bumps changed both), and a fragment in changelog.d/<plugin>/<name>.md (the superpowers folder does not exist until a fragment creates it). Why: a wording patch on superpowers (2026-12-05) needed only build, and the old sync line would have re-cloned for nothing.
