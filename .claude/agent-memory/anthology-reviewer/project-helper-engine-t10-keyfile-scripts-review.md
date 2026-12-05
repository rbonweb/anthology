---
name: 'Helper engine task 10 (key file, per-run scripts) review findings'
description: 'Head 7b8951c3: spec holds; gaps are wrapper env not scrubbed, folder mode unenforced by any consumer, awk empty-value exit 0, image and key_path unvalidated'
metadata:
  type: project
  modified: 2026-12-05
---

Round 1 at 7b8951c3 (base b1fe8462): CHANGES. Spec holds (five brief tests per file present, wrapper body matches brief; sh_quote on docker path and image is a benign extra). Open: (1) run-tests inherits the worker env, so DOCKER_HOST, DOCKER_CONFIG, PATH set by a worker reach the docker CLI; scrub or set them in the wrapper. (2) dir_mode_ok is reported only; no consumer exists yet, so the setup or run-start task must refuse on false; the key helper script re-checks nothing at run time. (3) The awk script prints an empty line and exits 0 when the value is empty or missing, where read_key gives VarMissing. (4) key_path not required absolute (awk reads a leading dash as an option and name=x as an assignment); image not checked for a leading dash; folder with a colon would break -v (fails closed). (5) write_script and private_dir chmod by path after create, follows a swapped link (same uid only); use the file handle. (6) No mutation check was run. Why: later tasks that wire the helper must close 1 and 2. Parity gaps awk vs Rust: 64 KB read cap and lossy UTF-8 only in Rust.
