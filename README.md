# LiteMerge – Lightweight PDF & PPT Merger

**LiteMerge** is an ultra-lightweight, offline-first Windows desktop application written in **pure Rust** with a native GUI (`eframe` / `egui` over OpenGL) — **no WebView2, no Tauri, no Electron, no browser runtime, and no extra DLLs**.

It merges PDF and PowerPoint (`.ppt`, `.pptx`) documents into a single PDF in the order you choose, packaged as a single ~4.9 MB standalone executable.

---

## Key Features

- **Pure Native Single Binary**: Standalone `LiteMerge.exe` (~4.9 MB) with only standard Windows system DLL imports (zero `WebView2Loader.dll`).
- **Merge Multiple PDFs**: Fast, lossless merging using pure-Rust `lopdf` preserving full font, vector, and image quality.
- **PowerPoint Conversion**: Automatically detects and uses LibreOffice in headless mode (with no flashing console window) to convert `.ppt` and `.pptx` files on the fly.
- **Mixed Merge**: Combine PDFs and PowerPoint slides together in any sequence.
- **Drag & Drop**: Drag files directly from Windows Explorer onto the window or click **Browse Files**.
- **Reorder & Remove**: Move items up (`↑`) or down (`↓`), remove individual files, or clear the list.
- **Custom Output**: Type an output path or pick your destination folder and filename via the native Windows Save dialog.
- **Real-Time Progress**: Live progress bar and step label while converting and merging on a background thread.
- **Light & Dark Themes**: Toggle between Dark and Light modes right from the header.
- **Automatic Cleanup**: Temporary conversion files are stored in isolated temp folders and deleted automatically on completion.
- **Privacy & Offline First**: 100% local processing; zero internet access, zero telemetry, no background services, no accounts or database.

---

## Project Structure

```
d:\merger\
├── release\
│   └── LiteMerge.exe     # Standalone ~4.9 MB native Windows executable
├── assets\
│   ├── icon.ico          # Embedded Windows executable icon
│   └── icon.png          # Runtime window icon
├── src\
│   ├── main.rs           # Native eframe entrypoint & viewport configuration
│   ├── app.rs            # Native egui UI, drag-and-drop, themes, worker channels
│   ├── files.rs          # File picking, validation, temp-dir & merge pipeline
│   ├── libreoffice.rs    # Headless soffice detection & PPT/PPTX conversion
│   └── merger.rs         # Pure-Rust PDF parsing, page tree rebuilding & merging
├── scripts\
│   └── package-windows.ps1 # Builds, verifies DLL imports, and packages zip + sha256
├── .cargo\
│   └── config.toml       # Static CRT config for MSVC builds
├── build.rs              # Embeds Windows icon, version metadata, and manifest
└── Cargo.toml            # Minimal dependencies (eframe/glow, lopdf, rfd, tempfile)
```

---

## Standalone Distribution

Run the packaging script to build, run tests, verify zero non-system DLL imports, and create the distributable package:

```powershell
.\scripts\package-windows.ps1
```

Outputs (in `release\`):
- `release\LiteMerge.exe` — standalone Windows x64 executable (embedded icon, version info, and DPI/common-controls manifest)
- `release\LiteMerge-v0.2.0-windows-x64.zip` — end-user archive containing `LiteMerge.exe` and `README.txt`
- `release\LiteMerge-v0.2.0-windows-x64.zip.sha256` — SHA-256 checksum

No Rust, Cargo, VC++ Redistributable, or WebView2 runtime is required on the target machine.

---

## Running the Application

Double-click `LiteMerge.exe` inside `d:\merger\release\`:

```powershell
.\release\LiteMerge.exe
```

To enable `.ppt` / `.pptx` conversion, install [LibreOffice](https://www.libreoffice.org/download/download/) (`winget install TheDocumentFoundation.LibreOffice`). LiteMerge detects it automatically at startup (or via the `LIBREOFFICE_PATH` environment variable) and displays **LibreOffice Ready** in the header.

---

## Building from Source

### Prerequisites
- [Rust](https://rustup.rs/) (`stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`)
- MinGW-w64 (`w64devkit`) or Visual Studio C++ Build Tools
- Windows 10/11

### Build & Test Commands

```powershell
cd d:\merger

# Run unit tests
cargo test

# Build optimized standalone release executable (target\release\litemerge.exe)
cargo build --release
```

*(If an older 32-bit `C:\MinGW\bin` is on your `PATH`, exclude it and put `w64devkit\bin` and `%USERPROFILE%\.cargo\bin` ahead of it.)*
