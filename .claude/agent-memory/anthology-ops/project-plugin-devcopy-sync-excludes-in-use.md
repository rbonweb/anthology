---
name: 'Dev-copy sync of installed plugin must exclude .in_use'
description: 'rsync --delete into the installed anthology plugin folder would remove live .in_use PID markers unless excluded'
metadata:
  type: project
  modified: 2026-12-06
---

The installed plugin folder under ~/.claude/plugins/cache/anthology/anthology/<version>/ holds a .in_use folder of PID files that live sessions use. A plain rsync -a --delete from plugins/anthology/ in the build tree deletes it. Why: the markers are not in the repo tree, so --delete treats them as stale. Use --exclude=.in_use --exclude=.git. Also: bin/anthology has no guard subcommand, so use skills list as the read-only smoke check, and check content with rsync -a -c --itemize-changes to separate real changes from mtime-only ones.
