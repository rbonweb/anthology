---
name: 'Helper PR 454 (read folder private check, fd reads, iso_epoch) review'
description: 'Commit 10f87fb6: scope ancestor check exists but read folder ancestor is not refused; intermediate-path swap and non-key hard links remain'
metadata:
  type: project
  modified: 2026-12-06
---

Commit 10f87fb6 (PR 454). Fixed and verified by reading: firmlink spelled folder or scope that is or lies in a private folder (identity of ancestors plus .config/anthology-helper name test), spec and input read from the checked fd with O_NOFOLLOW, key-file hard link by dev and inode, iso_epoch fully checked (utc_date downstream does not overflow). Open: check_read_job applies holds_private to scope entries only, so --folder /System/Volumes/Data/Users/<u> (realpath keeps the firmlink spelling; verified on macOS: same dev and inode as /Users/<u>) plus a harmless scope passes, the worker allow rule is the firmlink spelling and the spelling-based deny for the key folder does not match. open_nofollow guards only the last path component, and the parent-private test reuses the pre-open string, so a swapped intermediate directory reaches helper-folder files and other .env files; only cfg.key_file is judged by identity. Why it matters: read-mode allow is folder/** (scope is advisory), so the folder check is the real wall.
