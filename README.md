# DeckBind

Offline Windows desktop app for merging PDF and PowerPoint (`.pptx`) files into a single PDF, written in pure Rust with a native `eframe`/`egui` OpenGL interface — no LibreOffice, Microsoft Office, WebView2, Tauri, Electron, or internet connection required.

**Download:** [Latest release](https://github.com/kkKartik-creator/DeckBind/releases/latest) · [DeckBind-v1.2.1-windows-x64.zip](https://github.com/kkKartik-creator/DeckBind/releases/download/v1.2.1/DeckBind-v1.2.1-windows-x64.zip) (~17.8 MiB / `18,667,166` bytes zip; standalone `DeckBind.exe` is ~41.5 MiB / `43,482,112` bytes, bundling the `office2pdf`/Typst converter, fallback fonts, and `hayro` PDF rasterizer).

![DeckBind Document Workspace](assets/screenshot.png)

## Demo

![DeckBind UI walkthrough](assets/demo.gif)

---

## Supported Formats

| Format | Support | Engine |
|--------|---------|--------|
| **`.pdf`** | Native merge (see limitations) | Pure-Rust `lopdf` (`deckbind-core`) |
| **`.pptx`** | Native offline conversion | Pure-Rust `office2pdf` (Typst) |
| **`.ppt`** *(legacy binary)* | Not supported | Save as `.pptx` before importing |

---

## Key Features

- **Native `.pptx` Conversion**: Converts OOXML `.pptx` presentations in-process with no external Office install, subprocesses, or network calls.
- **Faithful PDF Merging**: Preserves page dimensions, rotation (direct and inherited), fonts, vectors, images, nested bookmarks (grouped under each file's title), internal links and named destinations (across PDF 1.1 `/Dests` and PDF 1.2+ `/Names -> /Dests`), and `AcroForm` fields without merging colliding field values.
- **Per-File Page Ranges**: Select specific pages or ranges per queued `.pdf` or `.pptx` (e.g., `1-3,5`), with inline validation before merging and automatic pruning of excluded bookmarks, links, and form fields.
- **Cooperative Cancellation**: Cancel an in-progress merge via the **Cancel** button. Processing stops between files and before writing the output PDF, leaving no partial output file; temporary files are cleaned up on drop.
- **Mixed Merge & Reordering**: Import via Windows Explorer drag-and-drop or **Browse Files**; reorder `.pdf` and `.pptx` entries together via drag handle, up/down buttons, or context menu.
- **In-App PDF Preview**: Click any queued `.pdf` row (or right-click → **Preview PDF**) to inspect pages offline via `hayro` with pagination and zoom.
- **Safe Output Handling**: Never modifies input files; auto-numbers output (`name (1).pdf`, `name (2).pdf`, …) on collisions; handles Unicode filenames safely; catches converter/worker panics via `catch_unwind` so the UI never freezes.
- **Dark, Light & System Themes**: Switch themes in the sidebar or Settings (`Ctrl+,`).
- **Offline & Local**: Zero telemetry, accounts, cloud APIs, or background services.

---

## Engineering Challenges

### 1. Merging bookmarks, named destinations, and `AcroForm` fields without collisions
Building a new PDF catalog from scratch drops navigation and form data, while naively copying catalogs merges unrelated objects with the same names. In [`crates/deckbind-core/src/merger.rs`](crates/deckbind-core/src/merger.rs), DeckBind materializes inherited page attributes (`MediaBox`, `CropBox`, `Resources`, `Rotate`) before renumbering objects so page layout survives reparenting; nests each input's outline tree under a per-file wrapper bookmark while rewriting sibling links and subtree counts; collects both PDF 1.1 `/Dests` and PDF 1.2+ `/Names -> /Dests` name trees, disambiguating colliding keys (including UTF-16BE strings) and rewriting every `/Dest` and `/GoTo /D` reference; and merges `/AcroForm` `/Fields`, `/DR`, `/DA`, `/CO`, and `/NeedAppearances` while renaming colliding root `/T` fields so separate form values are never combined.

### 2. Preventing excluded pages from leaking in page-range merges
When a user selects a subset of pages (e.g., `1,3` from a 3-page PDF), omitting page 2 from `/Pages /Kids` is not enough: indirect references from surviving annotations, bookmarks, or form arrays can keep the excluded page's content stream reachable and recoverable inside the output file. DeckBind tracks every omitted page and its `/Annots` in `removed_ids`, promotes surviving child bookmarks when a parent targeted an excluded page, scrubs dangling references and `/Dest`/`/A` dict keys across remaining objects, strips excluded entries from `Annots`, `Fields`, `Kids`, and `CO`, and runs `prune_objects()` before saving. Verified by [`crates/deckbind-core/tests/page_range_leak.rs`](crates/deckbind-core/tests/page_range_leak.rs).

---

## Conversion Notes & Known Limitations

DeckBind uses `office2pdf` `0.12.1` (`default-features = false`, omitting Typst's optional LaTeX/math font bundle while keeping Windows system font discovery, embedded PPTX font extraction, and bundled `Noto Sans` / `Noto Serif` / `Selawik` fallbacks).

- **Encrypted / password-protected files:** Rejected with a descriptive error (`EncryptedFile` for `.pptx`; explicit `doc.is_encrypted()` guard for user-password-protected PDFs; preview error with external-open option). Owner-only PDFs with an empty user password can still be merged.
- **PDF form & signature limits:** XFA forms, JavaScript actions hardcoding renamed field names, and cryptographic signatures cannot be reliably preserved across merges.
- **Cooperative cancellation:** Because `office2pdf` converts a single presentation synchronously, **Cancel** takes effect between files and before writing the output PDF.
- **Legacy `.ppt` (OLE2 binary):** Unsupported. Save the presentation as `.pptx` first.
- **Preview CMap limits:** `hayro` is built with `embed-fonts` only (without `embed-cmaps`) to keep binary size down; rare CJK or special-encoding PDFs may miss glyphs in preview (use **Open** for full viewer fidelity).
- **Dynamic elements & complex formatting:** Slide animations, transitions, and embedded audio/video are not rendered. Uninstalled fonts fall back to system/bundled faces with non-fatal warnings. Math equations may need a math font installed on Windows if unembedded. Some SmartArt, 3D effects, or chart styles can render partially and emit warnings.

---

## Dependencies

| Crate | Purpose | License |
|-------|---------|---------|
| `deckbind-core` *(workspace)* | Non-GUI PDF merging, native `.pptx` conversion, page ranges & pipeline | MIT |
| `eframe` (`glow`, `default_fonts`) | Native OpenGL desktop GUI | MIT / Apache-2.0 |
| `hayro` (`embed-fonts`) | Offline in-app PDF page preview rasterizer | MIT / Apache-2.0 |
| `lopdf` | PDF parsing, merging & bookmarks | MIT |
| `office2pdf` (`default-features = false`) | Pure-Rust `.pptx` → PDF conversion | Apache-2.0 |
| `rfd` | Native Windows Open/Save/Folder dialogs | MIT |
| `tempfile` | RAII temporary directories | MIT / Apache-2.0 |
| `winresource` *(build)* | Embedded icon, metadata & manifest | MIT |
| `zip` *(dev-only)* | Builds `.pptx` fixtures in tests | MIT |

---

## Project Structure

```
DeckBind/
├── .github/workflows/
│   ├── ci.yml                # Windows CI: fmt, clippy -D warnings, test, cargo audit
│   └── release.yml           # Tag-triggered (v*) Windows x64 zip + SHA-256 release
├── assets/
│   ├── icons/                # Multi-size PNG icons (16×16 to 256×256)
│   ├── favicon.ico / .png    # Favicons
│   ├── icon.ico / .png / .svg # Embedded Windows EXE, runtime & master vector icon
│   ├── logo.svg              # Transparent brand mark
│   ├── demo.gif              # UI walkthrough GIF
│   └── screenshot.png        # Application screenshot
├── crates/deckbind-core/     # Core library crate (zero GUI framework dependencies)
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs            # Public re-exports
│   │   ├── converter.rs      # Native office2pdf PPTX converter (with panic guard)
│   │   ├── converter_tests.rs # Automated PPTX conversion & rejection test suite
│   │   ├── merger.rs         # Faithful PDF merging, page filtering & cancellation
│   │   ├── page_range.rs     # 1-based page range parser & syntax validator
│   │   └── pipeline.rs       # End-to-end merge pipeline, page counts & Unicode paths
│   └── tests/
│       └── page_range_leak.rs # Regression test verifying excluded pages do not leak
├── scripts/
│   └── package-windows.ps1   # Tests, builds x64 release, verifies DLLs, packages zip + sha256
├── src/
│   ├── app/
│   │   ├── mod.rs            # DeckBindApp state, sidebar, header, status bar, worker guards
│   │   ├── workspace.rs      # Upload area, queue integration, output config, cancel/results
│   │   ├── settings.rs       # Appearance, default output directory & engine info
│   │   └── about.rs          # Version info, architecture summary & shortcuts
│   ├── files.rs              # Native rfd dialogs, OS launchers & re-exports from deckbind-core
│   ├── icons.rs              # DPI-independent vector UI icons & brand mark
│   ├── main.rs               # Native eframe entrypoint & viewport configuration
│   ├── preview.rs            # In-app offline PDF preview modal (hayro)
│   ├── queue.rs              # Animated 3-row document queue with DnD & page-range inputs
│   ├── theme.rs              # Dark/light design system & font loader
│   └── wireframe.rs          # Subtle corner wireframe & convergence painters
├── .cargo/config.toml        # Static CRT (MSVC) & --exclude-all-symbols (GNU)
├── build.rs                  # Embeds icon, version metadata & Windows 10/11 DPI manifest
├── Cargo.toml                # Cargo workspace root
├── CHANGELOG.md              # Release history
└── LICENSE                   # MIT License
```

---

## Running & Installation

Download and extract `DeckBind-v1.2.1-windows-x64.zip` from [GitHub Releases](https://github.com/kkKartik-creator/DeckBind/releases/latest), then double-click `DeckBind.exe`.

- No Rust or Cargo required.
- No LibreOffice or Microsoft Office required.
- No WebView2 or VC++ Redistributable required.

---

## Building & Packaging from Source

### Prerequisites
- [Rust](https://rustup.rs/) (`>= 1.95`, `stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`)
- MinGW-w64 (`w64devkit`) or Visual Studio C++ Build Tools
- Windows 10/11

### Commands

```powershell
git clone https://github.com/kkKartik-creator/DeckBind.git
cd DeckBind

# Run formatting, lints, and all workspace tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build, verify PE/DLL imports, and package standalone release zip + SHA-256
.\scripts\package-windows.ps1
```

Outputs in `release/`:
- `release/DeckBind.exe` — standalone Windows x64 executable (~41.5 MiB / `43,482,112` bytes)
- `release/DeckBind-v1.2.1-windows-x64.zip` — distributable archive (`DeckBind.exe` + `README.txt`, ~17.8 MiB)
- `release/DeckBind-v1.2.1-windows-x64.zip.sha256` — SHA-256 checksum

*(If an older 32-bit `C:\MinGW\bin` is on your `PATH`, exclude it and place `w64devkit\bin` and `%USERPROFILE%\.cargo\bin` ahead of it; `package-windows.ps1` does this automatically.)*

---

## License

DeckBind is licensed under the [MIT License](LICENSE).
