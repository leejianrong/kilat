# Local API (`/v1`)

`kilat daemon` serves this API over a Unix socket (`$XDG_RUNTIME_DIR/kilat.sock`, mode 0600) and never opens a network
port. One session is active at a time. JSON in and out; errors are `{"error": "..."}`. Check it by hand with
`curl --unix-socket $XDG_RUNTIME_DIR/kilat.sock http://x/v1/status`.

| Call | Does | Answers |
|------|------|---------|
| `GET /v1/status` | Version and the active session | `{"version", "active": id or null}` |
| `POST /v1/sessions` | Starts a session; optional `max_cost` (US dollars: halts with `cost_budget` once the calls have cost that, checked before each step, so it can overshoot by a step) and `price` (`{"input","output"}`, dollars per million tokens, default from the model's profile) | `201 {"id"}`; `409 {"error", "active": id}` if one is running; `400` empty task; `422` bad body |
| `GET /v1/sessions/{id}` | State of a session | `{"id", "task", "state": "running" or "ended", "events", "halt", "usage", "cost"}` (`cost` is null without a price) |
| `GET /v1/sessions/{id}/events` | Server-sent events: every event from the start, then live, closing after the last | one `data:` line per event |
| `GET /v1/sessions/{id}/steps/{n}` | The screenshot the model saw at step n | `image/jpeg`, or `404` |
| `POST /v1/sessions/{id}/confirm` | Answers the held action: body `{"allowed": true or false}` | `204`; `409` if nothing is waiting |
| `POST /v1/sessions/{id}/stop` | Ends the run now, without asking the model | `202`; `409` if it already ended |
| `POST /v1/sessions/{id}/messages` | Adds a message from the person; the model gets it with the next screenshot and an event `steered` is recorded. Body `{"text"}` | `202`; `400` empty; `409` if the session ended |
| `GET /v1/fence` | Server-sent events for a companion window: `capture` or `act` (step aside), `clear` (come back) | one `data:` line per phase |
| `POST /v1/fence/ack` | The window is out of the way; the agent goes ahead (it waits 300 ms at most) | `204` |

| `GET /v1/settings` | `{"base_url", "model", "no_tools", "has_key", "acknowledged"}`, plus `privacy_notice` until accepted. Never the key | `200` |
| `PUT /v1/settings` | Any of `base_url`, `model`, `no_tools`, and write-only `api_key` (a value saves it in the keyring, `""` removes it) | `204`; `422` if invalid; `503` if the keyring is unavailable |
| `POST /v1/settings/acknowledge` | Accepts the privacy notice | `204` |

The start body is `{"task", "base_url"?, "model"?, "no_tools"?, "max_steps"?, "max_time"?, "confirm_timeout"?,
"max_actions_per_sec"?}`. A missing `base_url`, `model` or `no_tools` comes from the saved settings, so a UI that only
has a task field works. Until the privacy notice is accepted a start returns `412 {"error": "privacy_not_acknowledged",
"notice"}`; with no model anywhere it returns `422`. The API key is never in the body: the daemon uses
`KILAT_API_KEY` from its own environment if set, else the keyring entry. No endpoint returns the key.

Events are the loop's events, each with a `kind`: `captured`, `acted`, `confirming`, `answered`, `invalid`, `halted`.
The last is always `halted`, with `halt` one of `done`, `failed`, `stopped`, `step_budget`, `time_budget`.
A held action waits for `/confirm`; with no answer within `confirm_timeout` it counts as denied (ADR-0006).

The daemon opens the screen and input for each session and closes them after, so the screen-share indicator is off
between runs. Sessions are kept in memory (the last 50); the trace and screenshots are on disk as for `kilat run`.

The desktop app (`app/`) is a client of this API like the CLI: its Rust side relays HTTP over the socket and the page does the rest.
