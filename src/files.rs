pub use litemerge_core::pipeline::*;
use std::path::{Path, PathBuf};

pub fn pick_input_files() -> Vec<FileInfo> {
    let files = rfd::FileDialog::new()
        .set_title("Select PDF or Presentation Files")
        .add_filter("Supported Documents (*.pdf, *.pptx)", &["pdf", "pptx"])
        .add_filter("PDF Documents (*.pdf)", &["pdf"])
        .add_filter("PowerPoint Presentations (*.pptx)", &["pptx"])
        .add_filter("All Files (*.*)", &["*"])
        .pick_files();

    files
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| parse_file_info(&p))
        .collect()
}

#[allow(dead_code)]
pub fn pick_save_location(default_name: &str) -> Option<PathBuf> {
    let mut path = rfd::FileDialog::new()
        .set_title("Select Destination PDF")
        .set_file_name(default_name)
        .add_filter("PDF Document (*.pdf)", &["pdf"])
        .save_file()?;

    if path.extension().is_none() {
        path.set_extension("pdf");
    }
    Some(path)
}

pub fn pick_output_folder(initial_dir: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Select Destination Folder");
    if let Some(dir) = initial_dir.filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder()
}

pub fn open_file_in_os(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("File not found: {}", path.display()));
    }

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open '{}': {e}", path.display()))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open '{}': {e}", path.display()))?;
        Ok(())
    }
}

pub fn open_containing_folder(path: &Path) -> Result<(), String> {
    let target = if path.exists() {
        path
    } else if let Some(parent) = path.parent().filter(|p| p.exists()) {
        parent
    } else {
        return Err(format!("Folder not found for: {}", path.display()));
    };

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let mut cmd = std::process::Command::new("explorer.exe");
        if target.is_file() {
            let clean = target.display().to_string().replace('"', "");
            cmd.raw_arg(format!("/select,\"{clean}\""));
        } else {
            cmd.arg(target);
        }
        cmd.spawn()
            .map_err(|e| format!("Failed to open folder '{}': {e}", target.display()))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let dir = if target.is_file() {
            target.parent().unwrap_or(target)
        } else {
            target
        };
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        std::process::Command::new(opener)
            .arg(dir)
            .spawn()
            .map_err(|e| format!("Failed to open folder '{}': {e}", dir.display()))?;
        Ok(())
    }
}
