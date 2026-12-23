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

#[derive(Debug, Clone)]
pub struct LibreOfficeStatus {
    pub is_available: bool,
    pub path: Option<String>,
    pub version: Option<String>,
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

fn prefer_soffice_com(path: PathBuf) -> PathBuf {
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("soffice.exe"))
    {
        if let Some(parent) = path.parent() {
            let com = parent.join("soffice.com");
            if com.is_file() {
                return com;
            }
        }
    }
    path
}

fn parse_product_key(ini: &str) -> Option<String> {
    ini.lines().find_map(|line| {
        let value = line.trim().strip_prefix("ProductKey=")?.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

/// Searches for the LibreOffice soffice launcher across standard locations on Windows
/// without spawning any external process.
pub fn find_libreoffice_executable() -> Option<PathBuf> {
    // 1. Check custom environment variable
    if let Ok(custom_path) = std::env::var("LIBREOFFICE_PATH") {
        let p = PathBuf::from(custom_path);
        if p.is_file() {
            return Some(prefer_soffice_com(p));
        }
        if let Some(found) = resolve_soffice_in_dir(&p) {
            return Some(found);
        }
    }

    // 2. Scan PATH entries directly
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Some(found) = resolve_soffice_in_dir(&dir) {
                return Some(found);
            }
        }
    }

    // 3. Check standard Program Files installation directories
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

    // 4. Check %LOCALAPPDATA%\Programs\LibreOffice\program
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

/// Checks whether LibreOffice is installed and reads its product version from `bootstrap.ini`
/// without launching `soffice`.
pub fn check_libreoffice() -> LibreOfficeStatus {
    match find_libreoffice_executable() {
        Some(exe_path) => {
            let path_str = exe_path.to_string_lossy().to_string();
            let version_str = exe_path
                .parent()
                .map(|dir| dir.join("bootstrap.ini"))
                .and_then(|ini_path| std::fs::read_to_string(ini_path).ok())
                .and_then(|contents| parse_product_key(&contents));

            LibreOfficeStatus {
                is_available: true,
                path: Some(path_str),
                version: version_str.or_else(|| Some("LibreOffice (Installed)".to_string())),
            }
        }
        None => LibreOfficeStatus {
            is_available: false,
            path: None,
            version: None,
        },
    }
}

/// Converts a presentation file (.ppt or .pptx) to PDF using LibreOffice in headless mode.
/// Returns the path to the converted PDF file located inside `out_dir`.
pub fn convert_presentation_to_pdf(input_file: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let soffice = find_libreoffice_executable().ok_or_else(|| {
        "LibreOffice is not installed or could not be found. \
        Please install LibreOffice to convert PPT/PPTX files to PDF."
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

    let expected_pdf = out_dir.join(format!("{}.pdf", file_stem));

    // Execute headless conversion without spawning a console window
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
        .map_err(|e| format!("Failed to launch LibreOffice process: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "LibreOffice conversion failed for '{}': {}",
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
        // Sometimes LibreOffice normalizes characters in the output file name; check directory
        if let Ok(entries) = std::fs::read_dir(out_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("pdf") {
                    return Ok(p);
                }
            }
        }

        Err(format!(
            "Conversion finished but output PDF was not found for '{}'.",
            input_file.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_product_key() {
        let ini = "[Bootstrap]\r\nInstallMode=<installmode>\r\nProductKey=LibreOffice 26.8\r\nUserInstallation=$SYSUSERCONFIG/LibreOffice/4\r\n";
        assert_eq!(parse_product_key(ini).as_deref(), Some("LibreOffice 26.8"));
        assert_eq!(parse_product_key("[Bootstrap]\nProductKey=\n"), None);
        assert_eq!(parse_product_key("[Bootstrap]\nOther=Value\n"), None);
    }
}
