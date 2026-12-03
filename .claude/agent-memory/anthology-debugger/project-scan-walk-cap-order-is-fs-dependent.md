---
name: 'Scan walk cap keeps names in file system order, not sorted'
description: 'Why critical_beats_partial failed on musl and tmpfs, and how to write cap tests'
metadata:
  type: project
  modified: 2026-12-02
---

tree.rs list() cuts a folder to the file-cap room in read_dir order and only then sorts, so under max_files which names are scanned depends on the file system (ext4 vs tmpfs vs overlay). It is deliberate: a huge folder must not be read in full. Tests with a cap must not name the file the scan reaches: make every file bad, or assert on the files reached (s.files). Reproduce a failure on Linux by creating the tempdir with tempfile::tempdir_in("/dev/shm") (tmpfs lists in another order than the build container disk).
