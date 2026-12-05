---
name: 'Dedicated runner: Rust shards 2x slower because unoptimized test code is 4x slower per thread'
description: 'Why PR 418 shards took 10.8 min on the dedicated runner, what was ruled out, and the opt-level 1 fix with measured times'
metadata:
  type: project
  modified: 2026-12-05
---

Measured on the dedicated runner machine (a virtual machine with 2.1 GHz Xeon-class vCPUs). The shard time is CPU-bound test run time, not compile, I/O, memory or cgroup limits. The same fw_i test binary took 117 s on the dedicated runner, 29 s on a local workstation and 23.5 s on a hosted runner. Micro benchmarks show indirect calls 6.9x, small memcpy through the PLT 7.3x and deep recursion 4.1x slower than on the workstation, while a plain ALU loop is 1.2x: the vCPU predicts indirect branches and returns badly, which hits opt-level 0 Rust (calls everywhere) and spares tight loops such as the SHA-256 benchmark. Ruled out with numbers: 4 CPU / 7 GB limits (an unlimited run gave the same per-binary times; throttling under 1 percent in tests), cold cache (cold only adds about 45 s, sccache holds the deps), disk (tmpfs for target and /tmp: 653.5 s vs 654.4 s on disk), swap (none), nested container limits (same 4 CPU / 7 GB as the runner). Fix that worked: CARGO_PROFILE_DEV_OPT_LEVEL=1 for the dedicated runner (scripts/rust-test.sh must pass it through env -i). Shard 2 went 619 s to 134 s warm. All 8 shards at once, 4 CPU cap and 3.5 GB each: slowest 395 s (repo-tests shard, process-spawn bound), others 160-200 s. A 2 CPU cap slowed that shard to 610 s. Docker tmpfs for /tmp needs the exec option or tests that run copied binaries fail. Why it matters: do not turn the dedicated runner on at opt-level 0.
