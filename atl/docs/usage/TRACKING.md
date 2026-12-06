# ATL Tracking

ATL records how much **bash output** each filtered command removed, so `atl gain` can report your savings.

Everything the tracker stores is measured on bash output bytes, converted to estimated tokens (`bytes / 4`). Bash output is one contributor to input tokens, alongside your prompt, the system prompt and conversation history, and input tokens are in turn only part of the bill, which also counts output tokens. `savings_pct` is therefore a **bash output byte ratio** — not a cost figure and not a share of your token bill.

See [How ATL Savings Work](../guide/resources/savings-explained.md) for the full breakdown.

## Where the data lives

Tracking data is stored locally in a SQLite database named `history.db`:

| Platform | Default path |
|----------|--------------|
| Linux | `~/.local/share/atl/history.db` |
| macOS | `~/Library/Application Support/atl/history.db` |
| Windows | `%LOCALAPPDATA%\atl\history.db` |

To use a different location, either set the `ATL_DB_PATH` environment variable (highest priority) or set it in `config.toml`:

```toml
[tracking]
database_path = "/custom/path/history.db"
```

## What is stored

For each command ATL runs, the database records:

| Field | Description |
|-------|-------------|
| `timestamp` | When the command ran (UTC) |
| `original_cmd` | The command as typed (e.g. `git log --oneline -5`) |
| `atl_cmd` | The ATL command that ran (e.g. `atl git log --oneline -5`) |
| `project_path` | The working directory, used by `atl gain --project` |
| `input_tokens` | Estimated tokens in the raw output (`bytes / 4`) |
| `output_tokens` | Estimated tokens after filtering (`bytes / 4`) |
| `saved_tokens` | `input_tokens - output_tokens` |
| `savings_pct` | `saved / input × 100`, a bash output byte ratio |
| `exec_time_ms` | Execution time in milliseconds |

The same database also holds filter parse failures and hook rewrite decisions, which feed `atl gain` and `atl session`.

Commands ATL passes through without filtering are tracked at 0% reduction. They still count toward
`commands` and the token totals, but they are left out of `total_time_ms` and `avg_time_ms` (in the
summary, the daily/weekly/monthly breakdowns, and the JSON/CSV exports). Timing classification uses
the stored label: canonical passthrough, fallback, bypass, proxy, and the unambiguous legacy
`atl ... (passthrough)` labels are untimed, while ordinary filtered labels remain timed even when the
filter emits zero output. Releases up to v1.1.0 stored two passthroughs under an ordinary label,
`atl curl ...` for a binary response and `atl git show ...` for raw blob bytes. Those rows cannot be
told apart from filtered runs, so they count as timed, including the ones v1.1.0 left out because
they had no captured output.
A passthrough row's duration is the wrapped process's lifetime, which can be the whole session for an
interactive TUI such as `atl claude`.

## Invocation and retrieval accounting

`atl gain --history --format json` exports an `output_accounting` object and
the latest 100 `commands` and 100 `recall_events`. The totals cover all retained
rows in their respective cohorts, not just those pages. `--project` keeps the
rows of both sets recorded in the current directory or any directory below it.

- `invocation_id` is a local opaque identifier for an ATL process. A process
  may record multiple command rows, so the command row's `id` remains its key.
  Old rows keep a null `invocation_id`.
- Each measured `atl recall` emission has its own event ID and an `invoking_id`.
  Partial selections, `--grep`, empty matches and repeated reads count separately.
  `emitted_bytes` counts bytes the stdout writer accepted, and `output_tokens`
  estimates tokens from those bytes. A failed lookup records no emission.
  A write failure records only bytes accepted before the error, if any.
- Hash references don't identify a specific capture. Their
  `source_invocation_id` and `source_capture_id` are null.
  `unattributed_recall_events` counts the events with no `source_invocation_id`.

`initial_input_tokens`, `initial_output_tokens` and `commands_without_invocation_id`
(command rows with a null `invocation_id`) use the same headline cap as
`summary`; `initial_oversized_excluded` reports the omitted row count. The
retrieval totals count all measured recall events for their own dates and
projects, without imposing the initial-command cap. The two cohorts shouldn't
be subtracted to infer net savings. They do not measure model context or
billing.

`measurement_complete` is false: historical reads, external tee reads, stderr
and tracking failures are not measured here. `atl gain --recalls` remains a
separate unique-content metric. `retention_days` reports the configured tracking
retention, and `atl gain --reset` clears both histories. IDs are not sent in
telemetry.

## Privacy

- The tracking database is **local only** and never leaves your machine.
- It is separate from telemetry. Telemetry is off by default and sends only anonymous aggregates if you opt in — see [Telemetry & Privacy](../guide/resources/telemetry.md).

## Retention

Records older than **90 days** are deleted automatically when new records are written.

## Viewing your data

```bash
atl gain                  # summary
atl gain --project        # current project only
atl gain --daily          # day by day
atl gain --weekly         # week by week
atl gain --monthly        # month by month
atl gain --history        # last 10 commands
```

See [Token Savings Analytics](../guide/analytics/gain.md) for the full `atl gain` surface.

## Exporting

```bash
atl gain --all --format json > savings.json
atl gain --all --format csv  > savings.csv
```

Example JSON entry for one day (illustrative values):

```json
{
  "date": "2026-01-01",
  "commands": 100,
  "input_tokens": 500000,
  "output_tokens": 100000,
  "saved_tokens": 400000,
  "savings_pct": 80.0,
  "total_time_ms": 20000,
  "avg_time_ms": 200
}
```

Weekly entries carry `week_start` and `week_end` instead of `date`; monthly entries carry `month` (`YYYY-MM`).

You can also query the database directly:

```bash
sqlite3 ~/.local/share/atl/history.db \
  "SELECT timestamp, atl_cmd, saved_tokens FROM commands
   ORDER BY timestamp DESC LIMIT 10"
```

## Backup

```bash
cp ~/.local/share/atl/history.db ~/backups/atl-history-$(date +%Y%m%d).db
```

## Reset

```bash
atl gain --reset          # asks for confirmation
atl gain --reset --yes    # skip the prompt (scripts)
```

Alternatively, delete the database file; it is recreated on the next command:

```bash
rm ~/.local/share/atl/history.db
```

## Troubleshooting

### Database locked error

If you see "database is locked" errors:
- Make sure no other tool holds the database open for writing
- Check file permissions on `history.db`
- As a last resort, delete it: `rm ~/.local/share/atl/history.db && atl gain`

### Token counts don't match my provider

Token estimation uses `~4 bytes = 1 token`. The percentage is reliable because the same estimator is applied to raw and filtered output, but absolute counts are approximate. For exact counts, run the raw and filtered output through your model's own tokenizer.

## See Also

- [Token Savings Analytics](../guide/analytics/gain.md)
- [Audit Guide](AUDIT_GUIDE.md)
- [README.md](../../README.md)
