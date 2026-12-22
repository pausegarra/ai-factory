# Repository Guidelines

## Project Structure & Modules

`crates/factory-core/` contains the Rust engine, organized by domain, application, and infrastructure; its integration tests live in `crates/factory-core/tests/`. `crates/factory-desktop/` contains the GPUI shell, native integrations, assets and interface. Keep new code within the existing `context/factory` boundaries. `docs/` holds specifications, plans, and verification records; `.ci/` contains Linux build helpers, and `.github/workflows/` defines CI.

## Build, Test, and Development Commands

Use `cargo run -p factory-desktop` for development, `cargo build --release -p factory-desktop` to compile the native app, and `cargo test --workspace --locked` for tests. See README for packaging and isolated visual checks. CI also requires:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

## Coding Style & Naming Conventions

Use standard `rustfmt` formatting and preserve the domain, application and infrastructure boundaries. Use `snake_case` for Rust modules and tests.

## Testing Guidelines

Add UI tests alongside the GPUI modules in `crates/factory-desktop/` and engine integration tests under `crates/factory-core/tests/`. No coverage threshold is configured. Engine tests use local HTTP fixtures and fake agent processes; they must not call live GitHub services.

## Commits & Pull Requests

History contains only `Initial commit`, so no commit convention is established. Use a concise imperative subject, such as `feat: add workflow retry` or `fix: preserve run status`. PRs should explain behavior and scope, list validation commands and results, link related issues when available, and include screenshots for UI changes.

## Security & Configuration

Never commit GitHub tokens, local settings, or generated build output. Keep tests isolated from live accounts and services; use fixtures or fake CLI processes.
