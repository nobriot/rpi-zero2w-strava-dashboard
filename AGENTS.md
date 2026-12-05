# AGENTS.md

## Approach

- Think before acting. Read existing files before writing code.
- Be concise in output but thorough in reasoning.
- Prefer editing over rewriting whole files.
- Do not re-read files you have already read unless the file may have changed.
- Test your code before declaring done.
- No sycophantic openers or closing fluff.
- Keep solutions simple and direct. No over-engineering.
- Avoid hacky solutions that are too direct and break the current code
- If unsure: say so. Never guess or invent file paths.
- User instructions always override this file.

## Efficiency

- Read before writing. Understand the problem before coding.
- No redundant file reads. Read each file once.
- One focused coding pass. Avoid write-delete-rewrite cycles.
- Test once, fix if needed, verify once. No unnecessary iterations.
- Budget: 50 tool calls maximum. Work efficiently.

## Output

- Return code first. Explanation after, only if non-obvious.
- No inline prose. Use comments sparingly - only where logic is unclear.
- No boilerplate unless explicitly requested.

## Code Rules

- No abstractions for single-use operations.
- No speculative features or "you might also want..."
- Read the file before modifying it. Never edit blind.
- No docstrings or type annotations on code not being changed.
- No error handling for scenarios that cannot happen.
- Three similar lines is better than a premature abstraction.
- Make the code easy to maintain for humans

## Debugging Rules

- Never speculate about a bug without reading the relevant code first.
- State what you found, where, and the fix. One pass.
- If cause is unclear: say so. Do not guess.

## ASCII Only in the code

- No em dashes, smart quotes, Unicode bullets.
- Plain hyphens and straight quotes only.
- Code output must be copy-paste safe.
- UI elements may use special chars, keep them in strings (renderer)

## Build & Test

```bash
cargo build                          # build default member (dashboard)
cargo build --workspace              # build all crates
RUST_MIN_STACK=16777216 cargo test --workspace  # run all tests (unit + snapshot)
cargo test --package strava          # most unit tests live in the strava crate
cargo test -p strava types::athlete_stats::tests::test_zero_distance  # single test by name
RUST_MIN_STACK=16777216 cargo test -p display --test snapshots  # snapshot tests
RUST_LOG=debug cargo run -- --once   # run once with debug logging
```

Requires Rust edition 2024 (rust-version 1.100+). No CI pipeline.

A `justfile` wraps the common tasks (`just` lists them: `test`, `lint`, `snapshot`,
`snapshot-update`, `preview`, `preview-config`, `cross`, `deploy`, `book`, ...).

## Picture generation

Check what is rendered using the dashboard --save-png option.

```bash
cargo run -- --once --save-png tmp/test.png --scale 1
```

Being offline: 

```bash
sudo unshare --net target/debug/strava-dashboard --once --save-png /tmp/offline.png --config /home/nicolas/.config/rpi-zero2w-strava-dashboard/config.toml
```

## Linting

After changing files, please format the code and run clippy (same as `just lint`
and the `prek.toml` pre-commit hooks). Formatting uses nightly rustfmt with the
project `rustfmt.toml` (2-space indent, visual indent style).

```bash
cargo clippy --all-targets --all-features -- -D warnings
cargo +nightly fmt --all
```

### Cross-compilation (RPi Zero 2W)

```bash
cargo install cross                  # once
cross build --release --target aarch64-unknown-linux-gnu
```

Config: `Cross.toml`. The binary lands at `target/aarch64-unknown-linux-gnu/release/strava-dashboard`.
`just deploy <user@host> [config]` cross-compiles, copies binary + `dist/strava-dashboard.service` and restarts it.

## Architecture

Cargo workspace - 3 libraries, 1 binary:

| Crate | Type | Runs on | Purpose |
|-------|------|---------|---------|
| `strava` | lib | — | Strava API client, OAuth, caching, stats computation. Most logic + most unit tests |
| `common` | lib | — | Shared types (`DashboardStats`, battery status, ...) so `strava` and `display` don't depend on each other |
| `display` | lib | — | Waveshare 7.3" ACeP e-paper driver (SPI/GPIO), dashboard renderer, icons, fonts. Snapshot tests |
| `dashboard` | bin (default) | RPi | Package `rpi-zero2w-strava-dashboard`, binary `strava-dashboard`. CLI args, config, main loop, scheduling, power management, INA219 battery. Depends on `common`, `strava`, `display` |

### Dependency graph

```
common (lib)
  ├──► strava (lib)
  │    └──► dashboard (bin)
  ├──► display (lib)
  │    └──► dashboard (bin)
  └──► dashboard (bin)
```

### Data flow

**Dashboard cycle:** `main` → `runloop::run` → `cycle::run` → `stats::fetch` (`strava::client::Client`: authenticate, fetch, cache) → `strava::stats::compute()` → `render::present` → `display::renderer::render_dashboard()` → `Epd7in3e::display_image()` → sleep (power/battery plan in `runloop`/`power`/`schedule`) → repeat

## Conventions

- **Error handling**: `thiserror` enums per crate (`StravaError`, `DisplayError`, `DashError`). The binary defines a local `Result<T>` alias.
- **HTTP client**: `reqwest::blocking` (synchronous, not async).
- **Serde**: API types derive `Serialize + Deserialize` with `#[serde(default)]` on optional fields. Field renames via `#[serde(rename = "...")]`.
- **Logging**: `log` macros + `env_logger` in binaries. Use `RUST_LOG=info` or `debug`.
- **Units**: Strava API returns meters/seconds. Conversion methods live on the types (e.g., `distance_km()`, `avg_speed_kmh()`, `format_pace_per_km()`).
- **Caching**: File-based JSON cache in `~/.cache/rpi-zero2w-strava-dashboard/<athlete_id>/`. Per-key TTL (default 3h; activities 1h, past-year activities 7d, stats 12h, athlete 7d - see `strava/src/client.rs`). Athlete entry lives at root level; stats/activities/avatar are per-athlete.
- **Config**: TOML at `~/.config/rpi-zero2w-strava-dashboard/config.toml`.

## Snapshot Tests

Visual snapshot tests render dashboards from fixture data and compare against reference images.

- **Fixtures**: `tests/fixtures/` — cached Strava API responses per athlete ID
- **Configs**: `tests/*.toml` — display configs tested (mapped via `tests/fixtures.toml`)
- **References**: `tests/snapshots/` — baseline PNGs to compare against
- **Output**: `tmp/snapshots/` — rendered PNGs with git commit hash + diff images

```bash
RUST_MIN_STACK=16777216 cargo test -p display --test snapshots           # run
RUST_MIN_STACK=16777216 UPDATE_SNAPSHOTS=1 cargo test -p display --test snapshots  # update references
```

## Documentation

User docs are an mdBook in `book/` (`just book`, `just book-serve`). Keep them in sync when
changing CLI flags, config options or setup steps. Example config: `dist/config.example.toml`.

## Git Workflow

Do **not** commit changes. Only modify code and let the user review and commit manually.
