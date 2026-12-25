# LiteMerge – Lightweight PDF & PPTX Merger

![LiteMerge Document Workspace](assets/screenshot.png)

**LiteMerge** is an ultra-lightweight, offline-first Windows desktop application written in **pure Rust** with a native GUI (`eframe` / `egui` over OpenGL) — **no LibreOffice, no Microsoft Office, no WebView2, no Tauri, no Electron, and no browser runtime**.

It merges PDF and PowerPoint (`.pptx`) documents into a single PDF in the order you choose, using an in-process Rust PPTX-to-PDF engine powered by [`office2pdf`](https://github.com/developer0hye/office2pdf) (Typst), packaged as a single standalone Windows x64 executable.

---

## Supported Formats

| Format | Support | Engine |
|--------|---------|--------|
| **`.pdf`** | Native (page-content merge; see limitations) | Pure-Rust `lopdf` page-tree merger |
| **`.pptx`** | Native (offline, zero external tools) | Pure-Rust `office2pdf` (Typst) |
| **`.ppt`** *(legacy binary)* | Not supported | Save as `.pptx` before importing |

---

## Key Features

- **Native `.pptx` Conversion**: Converts OOXML `.pptx` presentations directly inside the Rust process — no LibreOffice, Microsoft Office, subprocesses, or internet connection required.
- **PDF Merging**: Merges multiple PDFs via `lopdf` preserving page content (fonts, vectors, and images) while adding a top-level bookmark per merged document.
- **Mixed Merge**: Combine `.pdf` and `.pptx` files together in any sequence.
- **In-App PDF Preview**: Click any queued `.pdf` row (or right-click → **Preview PDF**) to preview pages offline via `hayro` with pagination and zoom.
- **Drag & Drop Reordering**: Drag files from Windows Explorer to import; reorder the queue with the drag handle, up/down controls, or right-click menu.
- **Safe Output Handling**: Never modifies input files; auto-numbers output (`name (1).pdf`, `name (2).pdf`, …) when a file already exists; handles Unicode filenames safely; cleans up temp files automatically via RAII.
- **Monochromatic Dark & Light Themes**: Futuristic wireframe dark theme (`#090909` / `#171717` / `#EDEDED`) with matching light and system modes in Settings (`Ctrl+,`).
- **Offline & Private**: 100% local processing; zero telemetry, accounts, cloud APIs, subprocesses, or background services.

---

## Conversion Notes & Known Limitations

LiteMerge uses `office2pdf` `0.12.1` (`default-features = false`, omitting Typst's optional LaTeX/math font bundle to keep the executable compact while retaining Windows system font discovery, embedded PPTX font extraction, and bundled `Noto Sans` / `Noto Serif` / `Selawik` fallbacks).

- **PDF catalog structures dropped on merge:** While page content (fonts, vectors, and images) is preserved, merging builds a new PDF catalog. Original bookmarks/outlines, fillable form definitions (`AcroForm`), and named link targets are dropped, so fillable forms and some internal links can stop working. A fresh top-level bookmark is created for each merged document.
- **Legacy `.ppt` (OLE2 binary):** Unsupported. Save the presentation as `.pptx` first.
- **Encrypted / password-protected files:** Rejected cleanly with a descriptive error (`EncryptedFile` for `.pptx`; preview error with external-open button for PDFs).
- **Preview CMap limits:** `hayro` is built with `embed-fonts` only (without `embed-cmaps`) to keep the executable compact; rare CJK or special-encoding PDFs may miss glyphs in preview (use **Open** for full viewer fidelity).
- **Dynamic elements:** Slide animations, transitions, and embedded audio/video are not rendered in static PDF output.
- **Complex formatting & fonts:** Uninstalled exotic fonts fall back to system/bundled faces (with non-fatal warnings shown in the UI). Math equations may require a math font installed on Windows if unembedded. Some complex SmartArt, 3D effects, or chart styles can render partially and emit warnings.

---

## Dependencies

| Crate | Purpose | License |
|-------|---------|---------|
| `eframe` (`glow`, `default_fonts`) | Native OpenGL desktop GUI | MIT / Apache-2.0 |
| `hayro` (`embed-fonts`) | Offline in-app PDF page preview rasterizer | MIT / Apache-2.0 |
| `lopdf` | PDF parsing, page-tree merging & bookmarks | MIT |
| `office2pdf` (`default-features = false`) | Pure-Rust `.pptx` → PDF conversion | Apache-2.0 |
| `rfd` | Native Windows Open/Save/Folder dialogs | MIT |
| `tempfile` | RAII temporary directories | MIT / Apache-2.0 |
| `winresource` *(build)* | Embedded icon, metadata & manifest | MIT |
| `zip` *(dev-only)* | Builds `.pptx` fixtures in tests | MIT |

---

## Project Structure

```
d:\merger\
├── .github\workflows\ci.yml  # GitHub Actions CI (rustfmt + cargo test on Windows)
├── assets\
│   ├── icons\                # Multi-size PNG icons (16×16 to 256×256)
│   ├── favicon.ico / .png    # Favicons
│   ├── icon.ico / .png / .svg # Embedded Windows EXE, runtime & master vector icon
│   ├── logo.svg              # Transparent brand mark
│   └── screenshot.png        # Application screenshot
├── scripts\
│   └── package-windows.ps1   # Tests, builds x64 release, verifies DLLs, packages zip + sha256
├── src\
│   ├── app\
│   │   ├── mod.rs            # LiteMergeApp state, sidebar, header, status bar, worker guards
│   │   ├── workspace.rs      # Upload area, queue integration, output config, progress/results
│   │   ├── settings.rs       # Appearance, default output directory & engine info
│   │   └── about.rs          # Brand showcase, architecture summary & shortcuts
│   ├── converter.rs          # Native office2pdf PPTX converter (with panic guard)
│   ├── converter_tests.rs    # Automated PPTX conversion & rejection test suite
│   ├── files.rs              # File/folder dialogs, page counts, Unicode output paths, pipeline
│   ├── icons.rs              # DPI-independent vector UI icons & brand mark
│   ├── main.rs               # Native eframe entrypoint & viewport configuration
│   ├── merger.rs             # Pure-Rust PDF parsing, page-tree rebuilding & merging
│   ├── preview.rs            # In-app offline PDF preview modal (hayro)
│   ├── queue.rs              # Animated 3-row document queue with DnD reordering
│   ├── theme.rs              # Monochromatic dark/light design system & font loader
│   └── wireframe.rs          # Subtle corner wireframe & convergence painters
├── .cargo\config.toml        # Static CRT (MSVC) & --exclude-all-symbols (GNU)
├── build.rs                  # Embeds icon, version metadata & Windows 10/11 DPI manifest
├── Cargo.toml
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

# Run all unit & PPTX conversion tests
cargo test -- --nocapture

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
