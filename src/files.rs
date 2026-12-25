use crate::converter::{self, ConversionError};
use crate::merger::merge_pdf_files;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub path: PathBuf,
    pub name: String,
    #[allow(dead_code)]
    pub size: u64,
    pub size_formatted: String,
    pub extension: String,
    pub is_presentation: bool,
}

impl FileInfo {
    pub fn is_legacy_ppt(&self) -> bool {
        self.extension == "ppt"
    }
}

#[derive(Debug, Clone)]
pub struct MergeSummary {
    pub output_path: PathBuf,
    pub total_pages: u32,
    #[allow(dead_code)]
    pub file_size: u64,
    pub file_size_formatted: String,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum PipelineError {
    UnsupportedFormat(String),
    Failed(String),
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat(msg) | Self::Failed(msg) => f.write_str(msg),
        }
    }
}

impl From<ConversionError> for PipelineError {
    fn from(err: ConversionError) -> Self {
        if err.is_unsupported_format() {
            Self::UnsupportedFormat(err.to_string())
        } else {
            Self::Failed(err.to_string())
        }
    }
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

pub fn parse_file_info(path: &Path) -> Option<FileInfo> {
    if !path.is_file() {
        return None;
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let is_pdf = ext == "pdf";
    let is_ppt = ext == "ppt" || ext == "pptx";

    if !is_pdf && !is_ppt {
        return None;
    }

    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document")
        .to_string();

    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let size_formatted = format_file_size(size);

    Some(FileInfo {
        path: path.to_path_buf(),
        name,
        size,
        size_formatted,
        extension: ext,
        is_presentation: is_ppt,
    })
}

pub fn pick_input_files() -> Vec<FileInfo> {
    let files = rfd::FileDialog::new()
        .set_title("Select PDF or Presentation Files")
        .add_filter("Supported Documents (*.pdf, *.pptx)", &["pdf", "pptx"])
        .add_filter("PDF Documents (*.pdf)", &["pdf"])
        .add_filter("PowerPoint Presentations (*.pptx)", &["pptx"])
        .add_filter("Legacy PowerPoint (*.ppt, optional fallback)", &["ppt"])
        .add_filter("All Files (*.*)", &["*"])
        .pick_files();

    files
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| parse_file_info(&p))
        .collect()
}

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

fn normalized_path_for_compare(path: &Path) -> PathBuf {
    if let Ok(canon) = path.canonicalize() {
        return canon;
    }
    if let (Some(parent), Some(file_name)) = (path.parent(), path.file_name()) {
        if let Ok(parent_canon) = parent.canonicalize() {
            return parent_canon.join(file_name);
        }
    }
    path.to_path_buf()
}

fn paths_match(a: &Path, b: &Path) -> bool {
    let a_norm = normalized_path_for_compare(a);
    let b_norm = normalized_path_for_compare(b);
    #[cfg(windows)]
    {
        a_norm
            .to_string_lossy()
            .eq_ignore_ascii_case(&b_norm.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a_norm == b_norm
    }
}

pub fn unique_output_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }

    let parent = path.parent();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy());

    for n in 1u32.. {
        let name = match &ext {
            Some(ext) if !ext.is_empty() => format!("{stem} ({n}).{ext}"),
            _ => format!("{stem} ({n})"),
        };
        let candidate = match parent {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join(name),
            _ => PathBuf::from(name),
        };
        if !candidate.exists() {
            return candidate;
        }
    }

    path.to_path_buf()
}

pub fn run_merge_pipeline<F>(
    file_paths: &[PathBuf],
    output_path: &Path,
    on_progress: F,
) -> Result<MergeSummary, PipelineError>
where
    F: Fn(f32, String),
{
    if file_paths.is_empty() {
        return Err(PipelineError::Failed(
            "No files selected for merging.".to_string(),
        ));
    }

    if output_path.as_os_str().is_empty() || output_path.to_string_lossy().trim().is_empty() {
        return Err(PipelineError::Failed(
            "Please choose an output file location.".to_string(),
        ));
    }

    let resolved_output = unique_output_path(output_path);

    // Guard against overwriting any input file
    for src in file_paths {
        if paths_match(src, &resolved_output) {
            return Err(PipelineError::Failed(
                "Output file path cannot be the same as an input file.".to_string(),
            ));
        }
    }

    // Temporary directory for presentation conversions; removed automatically on drop
    let temp_dir = tempfile::Builder::new()
        .prefix("litemerge_temp_")
        .tempdir()
        .map_err(|e| {
            PipelineError::Failed(format!(
                "Failed to create temporary processing directory: {e}"
            ))
        })?;

    let total_files = file_paths.len();
    let mut resolved_pdf_paths: Vec<PathBuf> = Vec::with_capacity(total_files);
    let mut warnings: Vec<String> = Vec::new();

    // Step 1: Pre-process files (convert presentations in isolated subdirectories)
    for (i, input_path) in file_paths.iter().enumerate() {
        if !input_path.is_file() {
            return Err(PipelineError::Failed(format!(
                "File does not exist: {}",
                input_path.display()
            )));
        }

        let file_name = input_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file");

        let ext = input_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let fraction = (i as f32 / total_files as f32) * 0.5;

        if ext == "pptx" {
            on_progress(
                fraction,
                format!(
                    "[{}/{}] Converting '{}' (native PPTX engine)...",
                    i + 1,
                    total_files,
                    file_name
                ),
            );

            let sub_dir = temp_dir.path().join(format!("ppt_{i}"));
            std::fs::create_dir_all(&sub_dir).map_err(|e| {
                PipelineError::Failed(format!("Failed to create conversion temp folder: {e}"))
            })?;

            let output = converter::convert_pptx_native(input_path, &sub_dir)?;
            warnings.extend(output.warnings);
            resolved_pdf_paths.push(output.pdf_path);
        } else if ext == "ppt" {
            on_progress(
                fraction,
                format!(
                    "[{}/{}] Converting legacy '{}'...",
                    i + 1,
                    total_files,
                    file_name
                ),
            );

            let sub_dir = temp_dir.path().join(format!("ppt_{i}"));
            std::fs::create_dir_all(&sub_dir).map_err(|e| {
                PipelineError::Failed(format!("Failed to create conversion temp folder: {e}"))
            })?;

            let output = converter::convert_presentation(input_path, &sub_dir)?;
            warnings.extend(output.warnings);
            resolved_pdf_paths.push(output.pdf_path);
        } else if ext == "pdf" {
            on_progress(
                fraction,
                format!(
                    "[{}/{}] Validating PDF '{}'...",
                    i + 1,
                    total_files,
                    file_name
                ),
            );
            resolved_pdf_paths.push(input_path.clone());
        } else {
            return Err(PipelineError::UnsupportedFormat(format!(
                "Unsupported file format for '{}'. Only .pdf and .pptx are natively supported (legacy .ppt requires optional LibreOffice fallback).",
                file_name
            )));
        }
    }

    // Step 2: Merge all PDFs
    on_progress(0.6, "Combining PDF pages...".to_string());

    let (total_pages, file_size) = merge_pdf_files(
        &resolved_pdf_paths,
        &resolved_output,
        |step_idx, total_steps, msg| {
            let pct = 0.6 + ((step_idx as f32 / total_steps.max(1) as f32) * 0.35);
            on_progress(pct.min(0.95), msg.to_string());
        },
    )
    .map_err(PipelineError::Failed)?;

    let out_name = resolved_output
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "output.pdf".to_string());
    on_progress(
        1.0,
        format!("Success! Merged {total_pages} pages into '{out_name}'."),
    );

    Ok(MergeSummary {
        output_path: resolved_output,
        total_pages,
        file_size,
        file_size_formatted: format_file_size(file_size),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unique_output_path() {
        let dir = tempfile::Builder::new()
            .prefix("litemerge_unique_test_")
            .tempdir()
            .expect("create temp dir");

        let base = dir.path().join("doc.pdf");
        assert_eq!(unique_output_path(&base), base);

        std::fs::write(&base, b"a").expect("write base");
        let first = dir.path().join("doc (1).pdf");
        assert_eq!(unique_output_path(&base), first);

        std::fs::write(&first, b"b").expect("write first");
        let second = dir.path().join("doc (2).pdf");
        assert_eq!(unique_output_path(&base), second);

        let no_ext = dir.path().join("doc");
        std::fs::write(&no_ext, b"c").expect("write no_ext");
        assert_eq!(unique_output_path(&no_ext), dir.path().join("doc (1)"));
    }
}
