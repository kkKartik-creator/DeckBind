use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// Prefers `soffice.com` (console launcher that respects CREATE_NO_WINDOW and never calls AllocConsole)
/// over `soffice.exe` (GUI wrapper that spawns a console window on Windows).
fn resolve_soffice_in_dir(dir: &Path) -> Option<PathBuf> {
    let com = dir.join("soffice.com");
    if com.is_file() {
        return Some(com);
    }
    let exe = dir.join("soffice.exe");
    if exe.is_file() {
        return Some(exe);
    }
    None
}

/// Searches standard Windows locations and `PATH` for an optional LibreOffice installation
/// used solely as a fallback for legacy `.ppt` files. Never spawns a process.
pub fn find_libreoffice_executable() -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Some(found) = resolve_soffice_in_dir(&dir) {
                return Some(found);
            }
        }
    }

    let standard_dirs = [
        r"C:\Program Files\LibreOffice\program",
        r"C:\Program Files (x86)\LibreOffice\program",
        r"C:\Program Files\OpenOffice 4\program",
        r"C:\Program Files (x86)\OpenOffice 4\program",
    ];

    for dir in &standard_dirs {
        if let Some(found) = resolve_soffice_in_dir(Path::new(dir)) {
            return Some(found);
        }
    }

    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local_app_data)
            .join("Programs")
            .join("LibreOffice")
            .join("program");
        if let Some(found) = resolve_soffice_in_dir(&dir) {
            return Some(found);
        }
    }

    None
}

/// Optional fallback conversion for legacy `.ppt` files using LibreOffice in headless mode.
/// Returns the path to the converted PDF located inside `out_dir`.
pub fn convert_presentation_to_pdf(input_file: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let soffice = find_libreoffice_executable().ok_or_else(|| {
        "LibreOffice is not installed. Legacy .ppt files require LibreOffice fallback or converting the file to .pptx."
            .to_string()
    })?;

    if !input_file.is_file() {
        return Err(format!(
            "Presentation file not found: {}",
            input_file.display()
        ));
    }

    let file_stem = input_file
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid file name".to_string())?;

    let expected_pdf = out_dir.join(format!("{file_stem}.pdf"));

    let output = hidden_command(&soffice)
        .arg("--headless")
        .arg("--invisible")
        .arg("--nodefault")
        .arg("--nofirststartwizard")
        .arg("--convert-to")
        .arg("pdf")
        .arg("--outdir")
        .arg(out_dir)
        .arg(input_file)
        .output()
        .map_err(|e| format!("Failed to launch LibreOffice fallback: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "LibreOffice fallback conversion failed for '{}': {}",
            input_file.file_name().unwrap_or_default().to_string_lossy(),
            if stderr.trim().is_empty() {
                "Unknown error during conversion"
            } else {
                stderr.trim()
            }
        ));
    }

    if expected_pdf.is_file() {
        Ok(expected_pdf)
    } else {
        if let Ok(entries) = std::fs::read_dir(out_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("pdf") {
                    return Ok(p);
                }
            }
        }

        Err(format!(
            "Fallback conversion finished but output PDF was not found for '{}'.",
            input_file.display()
        ))
    }
}
