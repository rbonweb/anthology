---
name: 'ureq calls that carry a key, tested on the testkit server'
description: 'How the helper crate builds ureq agents and tests them without TLS'
metadata:
  type: project
  modified: 2026-12-05
---

anthology-helper http.rs builds a ureq agent with http_status_as_error(false) (else 4xx bodies are lost), max_redirects(0) so a key never follows a redirect, proxy(None) because only anthology-cli reads the process env, and RootCerts::PlatformVerifier (same as runtime fetch.rs). Tests point the Endpoints at TestServer::http() (plain http, routes by path, any method, static bodies, records headers but not request bodies). To assert a request body, bind a std TcpListener in the test. Why: the testkit server cannot echo or capture bodies. The remote lint job also runs rustfmt and clippy on tests: a tuple array with a fn type needs a type alias (clippy type_complexity), and mod lines in lib.rs must stay alphabetical or fmt fails.
