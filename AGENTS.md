# Open Nami Agent Instructions

## Commands

* `cargo test`: Run unit tests.
* `cargo check`: Check types.
* `cargo build --release`: Bundle to `target/release/open-nami`.
* `cargo run`: Launch the interactive TUI (locates `src/main.rs`).
* `./target/release/open-nami --doctor`: Diagnostics.

## Architecture

Terminal-first bulk social media profile downloader for Instagram, TikTok, Facebook & X, powered by Rust, `gallery-dl`, `yt-dlp`, Ratatui and Crossterm. Native extractors in `src/extractors/` with engine fallback in `src/engines.rs`; SQLite registry (`~/.open-nami/nami.db`) and `config.json` are compatible with the former TypeScript build.
See `GLOSSARY.md` for domain terminology and anti-bot hardening rules.

---

## Agent skills

### Issue tracker

GitHub Issues at OpenSelena/open-nami via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Canonical 5-role triage label vocabulary (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context (`GLOSSARY.md` and `docs/adr/` at repo root). See `docs/agents/domain.md`.

---

## Local Overrides & Session Protocol

If present, private developer environment overrides, local notes, or personal tool paths are read from `AGENTS.local.md` (git-ignored).
All agents and subagents must strictly adhere to the pre-task retrieval and post-task writeback protocols specified in `AGENTS.local.md` before concluding any task.
