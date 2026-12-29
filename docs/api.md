# Local API (`/v1`)

`kilat daemon` serves this API over a Unix socket (`$XDG_RUNTIME_DIR/kilat.sock`, mode 0600) and never opens a network
port. One session is active at a time. JSON in and out; errors are `{"error": "..."}`. Check it by hand with
`curl --unix-socket $XDG_RUNTIME_DIR/kilat.sock http://x/v1/status`.

| Call | Does | Answers |
|------|------|---------|
| `GET /v1/status` | Version and the active session | `{"version", "active": id or null}` |
| `POST /v1/sessions` | Starts a session | `201 {"id"}`; `409 {"error", "active": id}` if one is running; `400` empty task; `422` bad body |
| `GET /v1/sessions/{id}` | State of a session | `{"id", "task", "state": "running" or "ended", "events", "halt"}` |
| `GET /v1/sessions/{id}/events` | Server-sent events: every event from the start, then live, closing after the last | one `data:` line per event |
| `GET /v1/sessions/{id}/steps/{n}` | The screenshot the model saw at step n | `image/jpeg`, or `404` |
| `POST /v1/sessions/{id}/confirm` | Answers the held action: body `{"allowed": true or false}` | `204`; `409` if nothing is waiting |
| `POST /v1/sessions/{id}/stop` | Ends the run now, without asking the model | `202`; `409` if it already ended |

The start body is `{"task", "base_url", "model", "no_tools"?, "max_steps"?, "max_time"?, "confirm_timeout"?,
"max_actions_per_sec"?}` with the same defaults as the CLI flags. The API key is never in it: the daemon reads
`KILAT_API_KEY` from its own environment (a keyring comes with the settings screen).

Events are the loop's events, each with a `kind`: `captured`, `acted`, `confirming`, `answered`, `invalid`, `halted`.
The last is always `halted`, with `halt` one of `done`, `failed`, `stopped`, `step_budget`, `time_budget`.
A held action waits for `/confirm`; with no answer within `confirm_timeout` it counts as denied (ADR-0006).

The daemon opens the screen and input for each session and closes them after, so the screen-share indicator is off
between runs. Sessions are kept in memory (the last 50); the trace and screenshots are on disk as for `kilat run`.
