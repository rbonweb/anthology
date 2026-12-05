---
name: 'Helper engine task 18 (OpenCode HTTP calls) review findings'
description: 'Head 80533ee8: spec holds, APPROVE with minors; redirect guard untested, bodies capped at ureq 10 MiB, no https_only, literal-only redaction'
metadata:
  type: project
  modified: 2026-12-05
---

Round 1 at 80533ee8 (base b1fe8462), http.rs in anthology-helper. APPROVE. Facts: ureq 3.5.2 default redirect_auth_headers is Never and ureq-proto strips only the Authorization header on a cross-host hop, so x-api-key would follow a redirect; max_redirects(0) plus max_redirects_will_error(false) is the only guard and no test covers it (3xx comes back as a response). read_to_string caps at 10 MiB (not a tight cap); a limit overflow becomes Err and loses the status. timeout_global covers connect, TLS and body. ureq debug logs allowlist non-sensitive headers, no logger is installed in the repo. Open: no https_only(true) (runtime fetch.rs sets it), redaction is the literal key only (no base64, JSON-escaped slash or partial), classify gets the raw body, retry-after header not passed, SWAP stand-ins Secret and Failure and classify must be replaced at merge (real keyfile::Secret has no new). Why: later tasks that wire setup must close the proxy gap (Endpoints has no proxy field) and the swap.
