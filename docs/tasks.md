# Task control

`anthology` records the background work a session starts so a lead can see it, stop it, and wait for one outcome without a polling loop. Records are scoped by the folder a task was started in and live under the `tasks` key of `<config>/anthology/state.json`. Nothing is named for a particular project or tool.

## Commands

- `anthology tasks [--json] [--cwd DIR]` — list recorded tasks with id, status, owner and last output path. `--json` prints one compact JSON array. Only tasks in the given folder (or below it) are shown.
- `anthology stop-all [--task ID] [--cwd DIR]` — send `SIGTERM` to recorded running pids in the same scope and mark them stopped. `--task ID` narrows it to one record. Pids outside the scope, pid 1 and the current process are never signalled.
- `anthology watch --timeout DUR -- COMMAND [ARGS...]` — run one child process, inherit its output, and wait for it with a single deadline timer. `DUR` accepts `s`, `m` and `h` (default `30m`). Exit status is the child's status, or `8` when the deadline fires and the child had to be stopped. There is no `sleep` polling loop.

## Rules

- A task record is session-local state, not a queue: bounded, atomically written, and never a place for secrets.
- `stop-all` is the hard stop a lead can use when the owner says "stop". It stops only work this binary recorded for this folder.
- Prefer `watch --timeout` over a shell `until` loop: the deadline is event-driven and has a defined exit code.
