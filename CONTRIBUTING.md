# Contributing to RepoLens

Thank you for considering contributing to **RepoLens**! This guide covers local environment setup, architectural boundaries, coding and security rules, verification commands, and the pull request workflow.

For a deeper walkthrough of module internals and adding new features end-to-end, also read [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). All participants are expected to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

---

## Development Setup

### Common Prerequisites

- **Rust** (`rustup`, `cargo`, Rust Edition 2021)
- **Node.js** (LTS)
- **pnpm**

### Platform-Specific Prerequisites

- **Windows**: Microsoft C++ Build Tools (MSVC) + Windows 10/11 SDK, and Microsoft Edge WebView2 Runtime.
- **macOS**: Xcode Command Line Tools (`xcode-select --install`).
- **Linux (Ubuntu / Debian)**:
  ```bash
  sudo apt update
  sudo apt install -y \
    libwebkit2gtk-4.1-dev \
    build-essential \
    libssl-dev \
    libayatana-appindicator3-dev \
    librsvg2-dev
  ```

### Install & Run

```bash
pnpm install
pnpm tauri dev
```

---

## Three-Layer Architecture & Crate Boundaries

Keep responsibilities strictly separated across the three layers:

1. **`crates/repolens-core` (Core Git Engine)**
   - Owns repository loading/canonicalization, reference discovery, commit history traversal (including `"rlc1:"` cursor and offset pagination plus `merge_commit_history_pages`), deterministic graph layout, unified diff generation, reference comparison, contributor analytics (with UTC cadence and bounded hotspots), cooperative cancellation and throttled progress reporting (`progress.rs`), and persistent local SQLite caching (`cache/`).
   - Also houses deterministic multi-scale synthetic repository fixtures (`crates/repolens-core/tests/common/mod.rs`) and the zero-dependency Rust benchmark runner (`crates/repolens-core/examples/bench_repolens.rs`).
   - Depends only on `git2`, `rusqlite` (`0.44`, `default-features = false, features = ["bundled"]`), `serde`, `serde_json`, and `thiserror` (plus `tempfile` in `[dev-dependencies]`).
   - **Never** add Tauri, UI, webview, or IPC dependencies here.

2. **`src-tauri` (Desktop Runtime & IPC Boundary)**
   - Owns `AppState`, `RepositorySessionRegistry` (`state/sessions.rs`), `OperationRegistry` / `OperationGuard` (`state/operations.rs`), UUID session mapping, `AppError` IPC serialization, `tauri-plugin-dialog`, and capability configuration (`src-tauri/capabilities/default.json`).
   - Command handlers (`src-tauri/src/commands/*.rs`) must stay thin, validate session IDs, emit `"repolens://operation-progress"` events cleanly when `operationId` is supplied, support cooperative cancellation (`cancel_repository_operation`), and offload blocking `git2` work to `tauri::async_runtime::spawn_blocking` without holding locks across `.await` so open sessions never block one another.
   - **Never** embed Git traversal, diffing, or graph algorithms inside `src-tauri`.

3. **`src/` (React 19 + TypeScript 6 Frontend)**
   - Owns workspace tabs, per-session operation/progress state, UI state, `EDGE_BUCKET_SIZE = 32` interval-indexed SVG rendering/virtualization with RAF drag throttling, diff/analytics presentation, and the 13 typed IPC calls + `"repolens://operation-progress"` event listener in `src/services/tauriClient.ts` paired with `src/types/repository.ts` (covered by the Vitest + React Testing Library suite in `tests/`, including `tests/graphPerf.test.tsx` and `tests/v03Features.test.tsx`).
   - Keep commit graph topology and repository math in `repolens-core`; keep viewport pixel coordinates, scroll virtualization, and UI interactions in the frontend.

---

## Coding, Security & Reliability Rules

Every change must uphold these core invariants:

- **No Git CLI shelling out**: Never invoke `Command::new("git")` or spawn external Git processes. All repository inspection must use `git2` in `crates/repolens-core`.
- **No `.unwrap()` or `.expect()` in production Rust**: Propagate typed `CoreError` and `AppError` errors cleanly across crate and IPC boundaries. (Test code in `#[cfg(test)]` and `tests/` may use `.expect(...)`.)
- **Strict read-only `git2` usage**: Never mutate repositories, references, working trees, objects, indexes, or Git config. Keep `git2` configured with `default-features = false` in root `Cargo.toml` so no network transports (HTTP/SSH) are compiled in. Keep SQLite caching (`crates/repolens-core/src/cache/`) strictly isolated in OS `app_cache_dir()` using parameterized SQL (`rusqlite::params!`) and live `git2` fallback.
- **Bounded resource limits**: Every traversal, diff, comparison, and analytics path must enforce explicit defaults and hard upper clamps (`DEFAULT_HISTORY_LIMIT` / `MAX_HISTORY_LIMIT`, `DEFAULT_MAX_DIFF_*` / `MAX_DIFF_*`, `MAX_INSPECTABLE_BLOB_BYTES`, `DEFAULT_COMPARE_*` / `MAX_COMPARE_*`, `DEFAULT_ANALYTICS_*` / `MAX_ANALYTICS_DIFF_COMMITS`) and emit clear truncation flags rather than crashing or hanging on huge repositories.
- **Cross-platform path safety**: Use `std::path::{Path, PathBuf}` in Rust (never assume `/` or `\` separators) and preserve `canonicalize_clean_path` handling for Windows verbatim prefixes (`\\?\`).
- **React 19 & TypeScript strictness**: Keep `tsconfig.json` flags clean (`strict`, `noUnusedLocals`, `noUnusedParameters`, `noUncheckedIndexedAccess`, `noFallthroughCasesInSwitch`) and satisfy ESLint (`eslint-plugin-react-hooks`, `@typescript-eslint/no-unused-vars`).
- **Accessibility & high-contrast support**: Maintain semantic landmarks, skip-link target `#main-content`, accessible names (`aria-label`, `<title>` on SVGs), keyboard navigation (`ArrowLeft`/`ArrowRight`/`ArrowUp`/`ArrowDown`/`Home`/`End`), and `@media (forced-colors: active)` styling support.
- **Minimal Tauri permissions**: Do not widen `src-tauri/capabilities/default.json` or relax the CSP in `src-tauri/tauri.conf.json` without clear justification and review.

---

## Verification Commands

Run the full Rust and frontend checks before submitting a pull request:

```bash
# Rust formatting, lints, and unit/integration/IPC tests
cargo fmt --check
cargo clippy --workspace --all-targets
cargo test --workspace

# Optional multi-scale Rust core benchmarks (default: 100, 500, 2000, 10000 commits)
cargo run --release -p repolens-core --example bench_repolens

# Frontend typecheck, lint, unit/component tests, and production bundle
pnpm typecheck
pnpm lint
pnpm test
pnpm build
```

---

## Pull Request Checklist

- [ ] Changes respect the 3-layer boundary (`repolens-core` / `src-tauri` / `src`).
- [ ] No `Command::new("git")`, no `.unwrap()` / `.expect()` in production Rust, and no Git write/network operations introduced.
- [ ] Any new or modified Rust/TypeScript DTO fields remain aligned with `#[serde(rename_all = "camelCase")]` across `crates/repolens-core/src/models/`, `src-tauri/`, and `src/types/repository.ts`.
- [ ] Bounded limits, truncation indicators, and empty/shallow/bare/binary edge cases are preserved and covered by tests.
- [ ] Keyboard navigation, ARIA labels/roles, and high-contrast styles are preserved for any UI changes.
- [ ] `cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, and `pnpm build` all pass with zero warnings/errors.
- [ ] Relevant documentation (`README.md`, `CHANGELOG.md`, `docs/`) is updated if user-facing behavior or IPC contracts changed.

---

## Licensing & Contributions

RepoLens is **Source-Available** software; noncommercial use is governed by the **PolyForm Noncommercial License 1.0.0** (`SPDX: PolyForm-Noncommercial-1.0.0`), see [LICENSE](LICENSE) and [docs/LICENSING.md](docs/LICENSING.md).

This project does not currently require a Contributor License Agreement (CLA) and does not claim exclusive commercial relicensing rights over external contributions. As noted in [docs/LICENSING.md](docs/LICENSING.md), commercial relicensing of future external contributions would require an appropriate contributor agreement or explicit permission from the respective contributors.

---

## Reporting Security Issues

Do **not** open public GitHub issues for suspected security vulnerabilities. Follow the private reporting process in [SECURITY.md](SECURITY.md).
