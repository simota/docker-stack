# Clarity ledger

A record of one pass over the repository for ambiguity (code, names, types or docs
that can be read two ways) and redundancy (one rule or fact kept in more than one
place). Each entry names where it was, why it was a problem, what was done and how
it was checked. Kinds of change: **clarification** (behaviour kept), **bug fix**
(behaviour was wrong), **spec change** (behaviour changed on purpose).

Statuses: **resolved** (fixed and verified), **kept** (looked at, left as it is on
purpose, with the reason), **on hold** (a real problem whose fix needs a decision or
evidence this pass did not have).

Verification for every resolved entry: `cargo fmt --check`, `cargo clippy
--all-targets -- -D warnings`, and the app and engine test suites (app 161, engine
lib 80 at the end; baseline was app 156, engine lib 78), then `./scripts/verify.sh
--full`. `crates/engine/tests/live.rs` was not run with `DOCKER_STACK_LIVE=1`. Screen
changes were not checked in a window.

## Resolved

| # | Where | Problem | Change | Kind | Commit |
|---|---|---|---|---|---|
| 1 | Comments and test names across `app/` and `crates/engine/` | IDs such as `A-003`, `R-03`, `P-012:` referred to an audit document that is not in the repository; Snapshot/StatePatch/streams docs still described the Tauri IPC design (serialising, IPC batches, "design doc §4") | Removed the IDs; rewrote the docs to say what the native UI does | clarification | 4d15151 |
| 2 | `dto::Image.containers` | `f64` holding `-1` when the daemon did not count; the Images list showed it as Unused, Clean up counted it as removable for dangling images but unknown for tagged ones, removal treated it as not in use | `Option<u32>`; `Image::in_use()`; Images page shows "—"; cleanup preview handles `None` explicitly | bug fix | 2cc03b7 |
| 3 | `Tr::cleanup_done` | Decided "nothing reclaimed" by comparing the formatted string with `"0 B"` | `Notice::Pruned.reclaimed` is `f64`; the nothing case is decided on the number, with its own `cleanup_nothing` string | clarification | 2cc03b7 |
| 4 | Short IDs (engine template/recreate, `ui::model`, commands, pages) | The 12-character short id was written nine times across both crates | `engine::short_id` | clarification | 7e79416 |
| 5 | Compose project label and anonymous-volume rule (`dto.rs`, `recreate.rs`, `template.rs`) | The label string and the 64-hex rule were repeated | `COMPOSE_PROJECT_LABEL`, `VolumeSummary::compose_project()`, `is_anonymous()`, `template::is_anonymous_name` | clarification | 7e79416 |
| 6 | Request timeout (`engine/lib.rs`) | The per-request timeout was implicit for Unix/TCP and a literal for TLS, with no stated relation to `OP_TIMEOUT` | `REQUEST_TIMEOUT` applied to every connection (both 120 s, unchanged) | clarification | 7e79416 |
| 7 | Unused engine API (`Engine::ping`, `Engine::api_version`, `ContainerState::label`, `ContainerSummary::short_id`) | Second ways to do what other functions do; nothing called them | Removed | clarification | 7e79416 |
| 8 | Start button, Prune targets (`pages.rs`, `ui::model`) | Rows offered Start/Restart to dead, removing and unknown containers that `model::startable` leaves out; Images Prune counted dangling images a container uses, Clean up did not; each page worked out stopped/unused sets on its own | `model::startable`, `prunable_container`, `prunable_dangling_images`, `unused_networks`, `unused_volumes` used by every screen | bug fix | 979c584 |
| 9 | Containers Delete, Images Esc | Delete acted on the focused row only on Containers (other lists use the selection); Esc on Images left the run pane open | Same behaviour as other lists; README key table updated | bug fix | 71b8695 |
| 10 | On-screen strings | Meter names, verbs, `ID` and container state words were built outside `i18n.rs`; "Unpause" vs "Resume"; JA labels differed in meaning from EN (cleanup, created, restart policy, named-volume warning) | All moved to `i18n.rs` (`Tr::container_state`, `verb_*`, `meter_*`, `col_id`); EN/JA aligned; `Slot::Paused` → `Slot::Warn` | bug fix | 6704dfb |
| 11 | Log history limit, theme/language segments, temp file name (`config.rs`, `commands.rs`, settings page) | 10 000 and the clamp were written in three places; segment order in two | `LOG_HISTORY_MAX`, `clamp_log_lines`, `THEME_SEGMENTS`, `LANGUAGE_SEGMENTS` | clarification | 82efc9d |
| 12 | Name and image-reference rules (`commands.rs`, `run_spec.rs`) | Validated in two places with slightly different trimming; a bad volume entry did not say which entry | `run_spec::valid_name`, `run_spec::image_reference`; `InputProblem::BadVolumeName { entry }` | bug fix | d5d7a64 |
| 13 | Listed resource kinds (`state.rs`, `commands.rs`) | `ALL_RESOURCES` and three inline lists of the same four kinds | `state::LISTED_KINDS`, `changes_disk_usage` | clarification | 266aa28 |
| 14 | Prune/cleanup/stats/exec docs (engine) | Docs did not say that legacy APIs remove named volumes, what units samples use, or what dropping an exec session does | Docs state it; `FAN_OUT_CONCURRENCY` names what the constant is used for | clarification | bc6eac2 |
| 15 | Rootless target (`engine/target.rs`, `daemon.rs`) | A rootless socket found automatically had no context while the same socket picked from the list had `rootless (local)`: the banner offered "use rootless" while already on it, and the list did not mark it current; stored contexts were parsed in two places | One `rootless_entry`, one `read_stored_context`; `SYSTEM_SOCKET_PATH` shared | bug fix | 5b6f4e5 |
| 16 | UI docs and names (`pages.rs`, `widgets.rs`, `mod.rs`) | `ACTIONS_WIDTH` duplicated the button-width formula; `split` doc said it returns one value (it returns two); broken link to `List::ACTIONS`; `const ACTIONS` was a column index; `refresh_actions` only sets the compose note; `side_pane` doc said vertical (it is a row); `Sidebar` is the deck across the top | `buttons_width`, doc fixes, `ACTIONS_COLUMN`, `refresh_compose_note`, `Deck` | clarification | 21a0c34 |
| 17 | `RUST_LOG`, `model::updatable` | `RUST_LOG` takes one level word, not tracing directives, and silently falls back to `info`; the UI and the engine both refuse compose containers for Update without saying so | Doc comments | clarification | 48c28a7 |

## Kept

| Where | What looks redundant or loose | Why it stays |
|---|---|---|
| `Leases` `survives_reconnect` parameter | Callers pass a bool instead of the lease deciding | Keeps `Leases` unaware of operation kinds; every call site is explicit |
| `compose_env` ROOTLESS check | Looks unreachable when the target is already rootless | Defensive against a context that points at a rootless socket by path |
| `Backend::snapshot`, `state::notice` wrappers | Thin wrappers | They are the boundary between the UI and the `Driver` abstraction used by tests |
| `check_updates` `None => Unknown(String::new())` | Empty string | A digest the registry did not return; the UI treats it as unknown, which is the intent |
| `DAEMON_READY_TIMEOUT_SECS` beside `OP_TIMEOUT` | Two timeouts | Different waits (daemon start vs one API call) |
| `exits` exact matching on names | Could use prefixes | Exact match is what avoids confusing `web` with `web-1` |
| `Snapshot.revision: u32` wrapping | Could wrap | At one revision per state change, wrapping takes far longer than a session |
| Stream capacity in `streams.rs` and the literal 256 in compose | Same number | Two independent buffers; tying them would couple unrelated tuning |
| "context: {name}" formatted in two places | Same format | One is a log line, one is UI text through `i18n.rs` |
| `restarting` counted as running in one place and as warn in another | Two readings | One answers "is a process up" (actions), the other "should the user look" (colour) |
| Exec input checked in the UI and in the backend | Two checks | The UI check disables the button; the backend check is the guard |

## On hold

| Where | Problem | What is needed |
|---|---|---|
| `EngineError::Local` | One variant carries many different app-raised errors as English text, against the AGENTS rule that app errors are values worded by `Tr::error` | Typed variants plus EN/JA strings; a larger change across engine, dto and i18n |
| CPU count fallback | Stats use 1 when the daemon gives no CPU count, the aggregate uses host cores | Evidence of which daemons omit it and what they mean |
| `Notice` failure shapes | Some failures are `String`, some `UiError`; compose failures arrive as `Local` | Follows from the `EngineError::Local` decision |
| Stream identity naming | `session`, `id`, `sub` used for the same stream id; no newtype | A `StreamId` newtype through commands, streams and UI |
| `Op` / `OpKey::Run` | Payload differs between the two; `Op` lacks item labels for notices | Decide what a run is keyed by |
| Pulls and daemon start busy state | Tracked outside `OpKey`, with compose availability in three states | Decide whether they become `OpKey` variants |
| `ContainerExit` | Includes `Unhealthy`; keyed by `(String, bool)`; missing exit code becomes 0 | Rename and a typed key; `0` vs unknown needs a UI decision |
| `streams.rs` | Two copies of the flush block; the exec end drain bypasses flow control | Refactor with a test for the end-of-stream case |
| Detail pane Update/Networks buttons | Do not check `OpKey` busy state like row buttons do | Needs a window to check the change |
| Widget update helpers in `mod.rs` and `pages.rs` | Similar helpers in both | Needs a window to check the change |
| Tray menu | Items found by position | Needs a window to check the change |
| Log line caps | `LogBuffer` and the log view each cap lines | Decide which one owns the limit |
| `PruneKind` vs `CleanupStep` | Two enums over similar sets | They differ for images (dangling vs all); merging needs a design |

## Rules learned

- Check every "duplicate" against its callers before merging it: several apparent
  duplicates (`restarting`, exec input checks) answer different questions.
- A sentinel in a number (`-1`, `"0 B"`) is an ambiguity; prefer `Option` or a typed
  value, and decide on the value, not on its formatted text.
- When a rule lives in the engine, the UI copy should name the engine function or
  call it, so the two cannot drift.
- Doc comments that describe a previous design are worse than none; rewrite them
  from the code, not from the old text.
