---
name: 'Helper key file and per-run scripts: line rule parity and test traps'
description: 'keyfile.rs and scripts.rs share one line rule with an awk script; fmt orders pub mod lines; how tests keep the key out of output'
metadata:
  type: project
  modified: 2026-12-05
---

The Rust reader (keyfile.rs) and the apiKeyHelper awk script (scripts.rs) must apply the same line rule: strip one trailing CR, strip export plus spaces, first VAR= line wins, one pair of matching quotes removed. The test the_key_helper_script_reads_what_read_key_reads pins the parity; change both together. Why: a key that reads differently in Rust and in the script gives setup a pass and the worker a bad key. Tests build the canary at run time and use assert! with a form number, never assert_eq on the value, so a failure cannot print a key. The key file must be exactly mode 600 (BadMode otherwise); the folder mode is only reported (dir_mode_ok). Links and folders are NotRegular (symlink_metadata), and the opened file is compared by dev and inode with the checked one. rustfmt sorts pub mod lines in lib.rs, so a parallel task must insert its line in alphabetical place, not append, or lint fails on fmt. macOS awk (BWK) and mawk both run the script: octal escapes 042 and 047 are used so the sh single-quoted program holds no quote.
