# LiteMerge – Lightweight PDF & PPTX Merger

**LiteMerge** is an ultra-lightweight, offline-first Windows desktop application written in **pure Rust** with a native GUI (`eframe` / `egui` over OpenGL) — **no LibreOffice required for `.pptx`, no Microsoft Office, no WebView2, no Tauri, no Electron, and no browser runtime**.

It merges PDF and PowerPoint (`.pptx`) documents into a single PDF in the order you choose, using an in-process Rust PPTX-to-PDF engine powered by [`office2pdf`](https://github.com/developer0hye/office2pdf) (Typst), packaged as a single standalone Windows x64 executable.

---

## Supported Formats

| Format | Support | Engine |
|--------|---------|--------|
| **`.pdf`** | Native (lossless) | Pure-Rust `lopdf` page-tree merger |
| **`.pptx`** | Native (offline, zero external tools) | Pure-Rust `office2pdf` (Typst) |
| **`.ppt`** *(legacy binary)* | Optional fallback only | Requires LibreOffice if installed; otherwise clearly reported as unsupported — save as `.pptx` to convert natively |

---

## Key Features

- **Native `.pptx` Conversion**: Converts OOXML `.pptx` presentations directly inside the Rust process — no LibreOffice, Microsoft Office, subprocesses, or internet connection required.
- **Lossless PDF Merging**: Merges multiple PDFs via `lopdf` preserving fonts, vectors, and images.
- **Mixed Merge**: Combine `.pdf` and `.pptx` files together in any sequence.
- **Drag & Drop**: Drag files directly from Windows Explorer onto the window or click **Browse Files**.
- **Reorder & Remove**: Move items up (`↑`) or down (`↓`), remove individual files, or clear the list.
- **Safe Output Handling**: Never modifies input files; auto-numbers output (`name (1).pdf`, `name (2).pdf`, …) when a file already exists; cleans up temp files automatically via RAII.
- **Live Engine Status & Progress**: Header status pill displays `Native PPTX Engine Ready`, `Converting...`, `Conversion Successful`, `Conversion Failed`, or `Unsupported Format`, paired with a live progress bar.
- **Light & Dark Themes**: Toggle between Dark and Light modes from the header.
- **Offline & Private**: 100% local processing; zero telemetry, accounts, cloud APIs, or background services.

---

## Conversion Notes & Known Limitations

LiteMerge uses `office2pdf` `0.12.1` (`default-features = false`, omitting Typst's optional LaTeX/math font bundle to keep the executable compact while retaining Windows system font discovery, embedded PPTX font extraction, and bundled `Noto Sans` / `Noto Serif` / `Selawik` fallbacks).

- **Legacy `.ppt` (OLE2 binary):** Not supported natively by `office2pdf`. Convert to `.pptx` or install LibreOffice as an optional fallback.
- **Encrypted / password-protected `.pptx`:** Rejected cleanly with a descriptive error (`EncryptedFile`).
- **Dynamic elements:** Slide animations, transitions, and embedded audio/video are not rendered in static PDF output.
- **Complex formatting & fonts:** Uninstalled exotic fonts fall back to system/bundled faces (with non-fatal warnings shown in the UI). Math equations may require a math font installed on Windows if unembedded. Some complex SmartArt, 3D effects, or chart styles can render partially and emit warnings.
- **No console window:** When optional LibreOffice fallback is invoked for legacy `.ppt`, LiteMerge prefers `soffice.com` with `CREATE_NO_WINDOW` and null stdin.

---

## Dependencies

| Crate | Purpose | License |
|-------|---------|---------|
| `eframe` (`glow`, `default_fonts`) | Native OpenGL desktop GUI | MIT / Apache-2.0 |
| `lopdf` | Lossless PDF parsing & merging | MIT |
| `office2pdf` (`default-features = false`) | Pure-Rust `.pptx` → PDF conversion | Apache-2.0 |
| `rfd` | Native Windows Open/Save dialogs | MIT |
| `tempfile` | RAII temporary directories | MIT / Apache-2.0 |
| `winresource` *(build)* | Embedded icon, metadata & manifest | MIT |
| `zip` *(dev-only)* | Builds `.pptx` fixtures in tests | MIT |

---

## Project Structure

```
d:\merger\
├── assets\
│   ├── icon.ico              # Embedded Windows executable icon
│   └── icon.png              # Runtime window icon
├── scripts\
│   └── package-windows.ps1   # Tests, builds x64 release, verifies DLLs, packages zip + sha256
├── src\
│   ├── main.rs               # Native eframe entrypoint & viewport configuration
│   ├── app.rs                # Native egui UI, status indicators, drag-and-drop, worker channels
│   ├── converter.rs          # Native office2pdf PPTX converter & optional .ppt fallback router
│   ├── converter_tests.rs    # Automated PPTX test suite & optional LibreOffice comparison
│   ├── files.rs              # File dialogs, overwrite guard, auto-numbering, merge pipeline
│   ├── libreoffice.rs        # Optional silent fallback for legacy .ppt files only
│   └── merger.rs             # Pure-Rust PDF parsing, page-tree rebuilding & merging
├── .cargo\config.toml        # Static CRT config for MSVC builds
├── build.rs                  # Embeds icon, version metadata & Windows 10/11 DPI manifest
└── Cargo.toml
```

---

## Running & Installation

Double-click `LiteMerge.exe` (inside `release\` or extracted from `LiteMerge-v0.2.0-windows-x64.zip`).

- **No Rust or Cargo required.**
- **No LibreOffice or Microsoft Office required for `.pdf` and `.pptx`.**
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

# Run all unit & PPTX conversion tests (including optional LibreOffice comparison)
cargo test -- --nocapture

# Build, verify PE/DLL imports, and package standalone release zip + SHA-256
.\scripts\package-windows.ps1
```

Outputs in `release\`:
- `release\LiteMerge.exe` — standalone Windows x64 executable
- `release\LiteMerge-v0.2.0-windows-x64.zip` — distributable archive (`LiteMerge.exe` + `README.txt`)
- `release\LiteMerge-v0.2.0-windows-x64.zip.sha256` — SHA-256 checksum

*(If an older 32-bit `C:\MinGW\bin` is on your `PATH`, exclude it and place `w64devkit\bin` and `%USERPROFILE%\.cargo\bin` ahead of it; `package-windows.ps1` does this automatically.)*
