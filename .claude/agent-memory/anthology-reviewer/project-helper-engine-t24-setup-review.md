---
name: 'Helper engine task 24 (helper setup preview and apply) review findings'
description: 'Head 7e0e2929: brief and says hold; CHANGES for apply without config.json.lock, repo switch not pre-checked, stray key folder unowned'
metadata:
  type: project
  modified: 2026-12-06
---

Head 7e0e2929 (range c903c015..7e0e2929). The eight says lines match the brief byte for byte (grep -F against the diff). SetupArgs matches; preview and apply gained a Repo struct and a switch closure because anthology-runtime depends on anthology-helper (brief step 3 allows the closure). Findings: I1 apply does load, edit, save with no exclusive lock on config.json.lock, while Task 22 fix commit 70286d66 (lock_config private to cmd/helper/connections.rs) takes it, so a concurrent connections add is lost; the T24 branch does not contain that commit. I2 apply never runs repo_diff, so a bad repo anthology.json (not an object) saves the config and then fails with config_written true; repo_diff also misses write_setting refusals (.claude link, nlink over 1). I3 Global Constraints say setup finds a key file left in ~/.config/anthology/ and prints mv and chmod, but no task or JSON key owns it, so such a user gets offer false and silence. Minors: unified() builds an n by m u32 table (a 1 MiB repo file aborts on allocation); old config diff is rendered from the parsed struct so unknown keys vanish unseen; check rows use reason "auth: HTTP 401: ..." while Task 22 final shape is bare word plus detail; detect joins the reader thread after kill (a grandchild holding stdout blocks past 15 s); raw file name in the check_key_file error. Why it matters: a second writer of config.json needs the same lock as connections.
