# Idle resource measurements on macOS

The regression to watch for is a window that keeps asking Metal for a
drawable while hidden. Include the first successful presentation after
showing the window again. Sampling RSS only while hidden missed most of
the increase.

## Reproduce

Build each revision in a separate worktree with its own target directory.
Use the same machine and leave the window alone during the run.

```sh
cargo build --locked --release -p docker-stack
python3 scripts/measure-cpu.py target/release/docker-stack 4 3 16
```

This runs the visible control against a private Unix socket. To measure
the hide/show cycle, use the same command after instrumenting both
disposable copies of `app/src/ui/mod.rs` identically.

1. In `DockerScreen`, add a start time (`Instant::now()`), a frame counter
   and a flag tracking whether the window has been shown again. Initialize
   `main_window` to `Some(false)`. In `main_window_visibility_changed`,
   set `self.config.tray = true` before the quit check.
2. At the start of `before_frame`, increment the counter. Once 30 seconds
   have elapsed, set `self.main_window = Some(true)` exactly once. Log
   visibility changes and the elapsed time and counter in `woken`. Avoid
   logging on every redraw as it changes the cost of the busy loop.
3. In the measurement script record the initial RSS alongside the starting
   CPU time. Call `read()` after measured polls 4, 8, 12, 14 and 16.
   Check that the first 12 polls were hidden and the last two visible.
   Divide the CPU time delta through poll 12 by the corresponding elapsed
   time to measure just the hidden interval.

## Results

Apple M4, 32 GiB, macOS 26.6.2, Rust 1.100.0, release build. Baseline
`1043f4f`. Four containers, three running, three warm-up polls followed
by 16 measured polls (48 stats requests over about 32 seconds). Two runs
per version, alternating baseline and candidate. CPU is for the app
process, with one core at 100%. RSS is in KiB.

| Metric | Baseline runs | Candidate runs |
| --- | --- | --- |
| CPU seconds during first 12 polls (about 24 s) | 24.04, 24.04 | 0.16, 0.26 |
| CPU over the full cycle | 85.406%, 85.447% | 0.717%, 1.029% |
| RSS at poll 12 | 103168, 103408 | 103312, 103568 |
| RSS at poll 16 after showing the window | 394640, 389168 | 107568, 107728 |

The retry interval can add up to 16 ms of requested sleep on the UI
thread after a missed presentation. Successful presentations clear the
delay. Check this workaround against the platform's redraw and queue
submission behavior when upgrading noa-gpui. These short runs do not
establish a long-term memory bound or a benefit on other platforms.
