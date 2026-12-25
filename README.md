# LiteMerge – Lightweight PDF & PPTX Merger

> **Preview**
> - **Screenshot:** *Placeholder — add a fresh screenshot here (`assets/screenshot.png`).*
> - **Demo GIF:** *Placeholder — record and add a short demo GIF here (`assets/demo.gif`).*

**LiteMerge** is an ultra-lightweight, offline-first Windows desktop application written in **pure Rust** with a native GUI (`eframe` / `egui` over OpenGL) — **no LibreOffice, no Microsoft Office, no WebView2, no Tauri, no Electron, and no browser runtime**.

It merges PDF and PowerPoint (`.pptx`) documents into a single PDF in the order you choose, using an in-process Rust PPTX-to-PDF engine powered by [`office2pdf`](https://github.com/developer0hye/office2pdf) (Typst), packaged as a single standalone Windows x64 executable.

---

## Supported Formats

| Format | Support | Engine |
|--------|---------|--------|
| **`.pdf`** | Native (faithful merge; see limitations) | Pure-Rust `lopdf` (`litemerge-core`) |
| **`.pptx`** | Native (offline, zero external tools) | Pure-Rust `office2pdf` (Typst) |
| **`.ppt`** *(legacy binary)* | Not supported | Save as `.pptx` before importing |

---

## Key Features

- **Native `.pptx` Conversion**: Converts OOXML `.pptx` presentations directly inside the Rust process — no LibreOffice, Microsoft Office, subprocesses, or internet connection required.
- **Faithful PDF Merging**: Merges PDFs via `lopdf` preserving page dimensions, rotation (direct and inherited), fonts, vectors, images, **nested bookmarks** (grouped under each document's title), **internal links and named destinations** (with collision disambiguation across both PDF 1.1 `/Dests` and PDF 1.2+ `/Names -> /Dests`), and **`AcroForm` fields** (with root field-name disambiguation so values are never merged).
- **Per-File Page Ranges**: Select specific pages or ranges per queued `.pdf` or `.pptx` (e.g., `1-3,5`), with inline validation before merging and automatic bookmark/field pruning for excluded pages.
- **Cancel Support**: Cancel an in-progress merge cleanly via the **Cancel** button. No partial output file is written, and temporary files are removed automatically.
- **Mixed Merge**: Combine `.pdf` and `.pptx` files together in any sequence.
- **In-App PDF Preview**: Click any queued `.pdf` row (or right-click → **Preview PDF**) to preview pages offline via `hayro` with pagination and zoom.
- **Drag & Drop Reordering**: Drag files from Windows Explorer to import; reorder the queue with the drag handle, up/down controls, or right-click menu.
- **Safe Output Handling**: Never modifies input files; auto-numbers output (`name (1).pdf`, `name (2).pdf`, …) when a file already exists; handles Unicode filenames safely; catches worker/converter panics cleanly so the UI never hangs.
- **Monochromatic Dark & Light Themes**: Futuristic wireframe dark theme (`#090909` / `#171717` / `#EDEDED`) with matching light and system modes in Settings (`Ctrl+,`).
- **Offline & Private**: 100% local processing; zero telemetry, accounts, cloud APIs, subprocesses, or background services.

---

## Conversion Notes & Known Limitations

LiteMerge uses `office2pdf` `0.12.1` (`default-features = false`, omitting Typst's optional LaTeX/math font bundle to keep the executable compact while retaining Windows system font discovery, embedded PPTX font extraction, and bundled `Noto Sans` / `Noto Serif` / `Selawik` fallbacks).

- **Encrypted / password-protected files:** Rejected cleanly with a descriptive error message (`EncryptedFile` for `.pptx`; explicit `doc.is_encrypted()` guard for user-password-protected PDFs; preview error with external-open button). Owner-only PDFs with an empty user password can still be merged.
- **PDF form & signature limits:** XFA forms, JavaScript actions that hardcode renamed field names, and cryptographic signatures cannot be reliably preserved across merges.
- **Cooperative cancellation:** Because `office2pdf` converts a single presentation synchronously, clicking **Cancel** stops processing between files and before writing the final merged PDF.
- **Legacy `.ppt` (OLE2 binary):** Unsupported. Save the presentation as `.pptx` first.
- **Preview CMap limits:** `hayro` is built with `embed-fonts` only (without `embed-cmaps`) to keep the executable compact; rare CJK or special-encoding PDFs may miss glyphs in preview (use **Open** for full viewer fidelity).
- **Dynamic elements:** Slide animations, transitions, and embedded audio/video are not rendered in static PDF output.
- **Complex formatting & fonts:** Uninstalled exotic fonts fall back to system/bundled faces (with non-fatal warnings shown in the UI). Math equations may require a math font installed on Windows if unembedded. Some complex SmartArt, 3D effects, or chart styles can render partially and emit warnings.

---

## Dependencies

| Crate | Purpose | License |
|-------|---------|---------|
| `litemerge-core` *(workspace)* | Non-GUI PDF merging, native `.pptx` conversion, page ranges & pipeline | MIT |
| `eframe` (`glow`, `default_fonts`) | Native OpenGL desktop GUI | MIT / Apache-2.0 |
| `hayro` (`embed-fonts`) | Offline in-app PDF page preview rasterizer | MIT / Apache-2.0 |
| `lopdf` | PDF parsing, faithful merging & bookmarks | MIT |
| `office2pdf` (`default-features = false`) | Pure-Rust `.pptx` → PDF conversion | Apache-2.0 |
| `rfd` | Native Windows Open/Save/Folder dialogs | MIT |
| `tempfile` | RAII temporary directories | MIT / Apache-2.0 |
| `winresource` *(build)* | Embedded icon, metadata & manifest | MIT |
| `zip` *(dev-only)* | Builds `.pptx` fixtures in tests | MIT |

---

## Project Structure

```
d:\merger\
├── .github\workflows\
│   ├── ci.yml                # Windows CI: fmt, clippy -D warnings, test, cargo audit
│   └── release.yml           # Tag-triggered (v*) Windows x64 zip + SHA-256 release
├── assets\
│   ├── icons\                # Multi-size PNG icons (16×16 to 256×256)
│   ├── favicon.ico / .png    # Favicons
│   ├── icon.ico / .png / .svg # Embedded Windows EXE, runtime & master vector icon
│   ├── logo.svg              # Transparent brand mark
│   └── screenshot.png        # Existing screenshot (placeholder above for fresh capture)
├── crates\litemerge-core\    # Core library crate (zero GUI framework dependencies)
│   ├── Cargo.toml
│   └── src\
│       ├── lib.rs            # Public re-exports
│       ├── converter.rs      # Native office2pdf PPTX converter (with panic guard)
│       ├── converter_tests.rs # Automated PPTX conversion & rejection test suite
│       ├── merger.rs         # Faithful PDF merging, page filtering & cancellation
│       ├── page_range.rs     # 1-based page range parser & syntax validator
│       └── pipeline.rs       # End-to-end merge pipeline, page counts & Unicode paths
├── scripts\
│   └── package-windows.ps1   # Tests, builds x64 release, verifies DLLs, packages zip + sha256
├── src\
│   ├── app\
│   │   ├── mod.rs            # LiteMergeApp state, sidebar, header, status bar, worker guards
│   │   ├── workspace.rs      # Upload area, queue integration, output config, cancel/results
│   │   ├── settings.rs       # Appearance, default output directory & engine info
│   │   └── about.rs          # Brand showcase, architecture summary & shortcuts
│   ├── files.rs              # Native rfd dialogs, OS launchers & re-exports from litemerge-core
│   ├── icons.rs              # DPI-independent vector UI icons & brand mark
│   ├── main.rs               # Native eframe entrypoint & viewport configuration
│   ├── preview.rs            # In-app offline PDF preview modal (hayro)
│   ├── queue.rs              # Animated 3-row document queue with DnD & page-range inputs
│   ├── theme.rs              # Monochromatic dark/light design system & font loader
│   └── wireframe.rs          # Subtle corner wireframe & convergence painters
├── .cargo\config.toml        # Static CRT (MSVC) & --exclude-all-symbols (GNU)
├── build.rs                  # Embeds icon, version metadata & Windows 10/11 DPI manifest
├── Cargo.toml                # Cargo workspace root
├── CHANGELOG.md              # Release history
└── LICENSE                   # MIT License
```

---

## Running & Installation

Double-click `LiteMerge.exe` (inside `release\` or extracted from `LiteMerge-v1.1.0-windows-x64.zip`).

- **No Rust or Cargo required.**
- **No LibreOffice or Microsoft Office required.**
- **No WebView2 or VC++ Redistributable required.**

---

## Building & Packaging from Source

### Prerequisites
- [Rust](https://rustup.rs/) (`>= 1.95`, `stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`)
- MinGW-w64 (`w64devkit`) or Visual Studio C++ Build Tools
- Windows 10/11

### Commands

```powershell
cd d:\merger

# Run formatting, lints, and all workspace tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build, verify PE/DLL imports, and package standalone release zip + SHA-256
.\scripts\package-windows.ps1
```

Outputs in `release\`:
- `release\LiteMerge.exe` — standalone Windows x64 executable
- `release\LiteMerge-v1.1.0-windows-x64.zip` — distributable archive (`LiteMerge.exe` + `README.txt`)
- `release\LiteMerge-v1.1.0-windows-x64.zip.sha256` — SHA-256 checksum

*(If an older 32-bit `C:\MinGW\bin` is on your `PATH`, exclude it and place `w64devkit\bin` and `%USERPROFILE%\.cargo\bin` ahead of it; `package-windows.ps1` does this automatically.)*

---

## License

LiteMerge is licensed under the [MIT License](LICENSE).
