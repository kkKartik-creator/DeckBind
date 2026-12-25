# Changelog

All notable changes to DeckBind are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.2.1] - 2026-12-25

### Security
- Excluded pages could remain recoverable in merged PDFs in 1.2.0.
  Re-create any affected files and replace copies you have shared.

## [1.2.0] - 2026-12-25

### Added
- Faithful PDF merging: preserves nested bookmarks under each document's title, internal links and deduplicated named destinations (PDF 1.1 `/Dests` and PDF 1.2+ `/Names -> /Dests`), and deduplicated `AcroForm` fields without merging values.
- Explicit rejection of user-password-protected PDFs with a clear error message instead of silently skipping them.
- Expanded merger test suite covering encrypted PDFs, rotated pages (direct and inherited), mixed page sizes (including inherited `MediaBox`), and a 25-document / 100-page merge with input immutability checks.
- `crates/deckbind-core` workspace library crate holding PDF merging, native PPTX conversion, and pipeline logic with no GUI framework dependencies.
- GitHub Actions CI checks for `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cargo audit`.
- Tag-triggered GitHub Actions release workflow (`.github/workflows/release.yml`) publishing the Windows x64 zip archive and SHA-256 checksum.
- Per-file page-range selection (e.g., `1-3,5`) with inline validation, `deckbind-core::page_range` parser, and pruning of excluded bookmarks and form fields.
- Cooperative **Cancel** button during merging that stops between files/steps without leaving a partial output file.

### Fixed
- UTF-8 panic in `compose_output_path` on non-ASCII filenames (e.g., `रिपोर्ट`, `报告书`).
- Worker and `office2pdf` panics caught via `std::panic::catch_unwind` so the UI never hangs on "Converting".
- All `cargo clippy --all-targets -- -D warnings` lints resolved.

### Changed
- Renamed project from LiteMerge to **DeckBind** (`deckbind` / `deckbind-core`).
- Split monolithic `src/app.rs` into `src/app/{mod,workspace,settings,about}.rs`.
- `scripts/package-windows.ps1` now runs `cargo test --workspace` and accepts optional `-Target` and `-VersionOverride` parameters.

## [1.1.0] - 2026-12-25

### Added
- Complete monochromatic wireframe brand identity, dark/light/system themes, and multi-size Windows icon suite (`assets/icon.ico`, SVG master, PNG sizes).
- In-app offline PDF preview modal powered by `hayro` (`embed-fonts`) with pagination and zoom.
- Compact 3-row capped document queue with animated drag-and-drop reordering and context menu.
- MIT `LICENSE`, initial Windows CI workflow, and application screenshot.

## [1.0.0] - 2026-12-25

### Added
- Initial standalone Windows x64 desktop release built with pure Rust (`eframe`/`egui`).
- Offline PDF merging via `lopdf` and native in-process `.pptx`-to-PDF conversion via `office2pdf` (no LibreOffice, Microsoft Office, or WebView2 required).
- Drag-and-drop file importing, reordering, auto-numbered collision-safe output paths, and automatic temporary file cleanup.
