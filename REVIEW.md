# REVIEW.md

Rules for reviewing a pull request. The rules for writing one are in [AGENTS.md](AGENTS.md).

## What Important means here

- A behaviour break, data loss on the user's daemon, or a leaked secret
- Any change under these paths whose pull request does not say why it is safe: `Cargo.toml`, `Cargo.lock`, `app/Cargo.toml`, `crates/engine/Cargo.toml`, the public API of `crates/engine/src/`, `app/src/commands.rs`, `scripts/`, `.github/`, `AGENTS.md`, `REVIEW.md`

## Do not report

- What `./scripts/verify.sh` checks: `notes`, `fmt`, `clippy`, `test`, `secrets`, `audit`
- The contents of `Cargo.lock` beyond which dependencies were added or updated

## Always check

- Each rule under "What only review checks" in [AGENTS.md](AGENTS.md)
- A changed path or test command is updated in [docs/feature-map.md](docs/feature-map.md)
- Each finding cites `file:line`
