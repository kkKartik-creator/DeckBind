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
    pub page_count: Option<u32>,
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
    let is_pptx = ext == "pptx";

    if !is_pdf && !is_pptx {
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
        is_presentation: is_pptx,
        page_count: None,
    })
}

/// Returns the page count for a `.pdf` or slide count for a `.pptx` without modifying the file.
pub fn count_document_pages(path: &Path) -> Option<u32> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "pdf" => lopdf::Document::load(path)
            .ok()
            .map(|d| d.get_pages().len() as u32)
            .filter(|&n| n > 0),
        "pptx" => {
            let bytes = std::fs::read(path).ok()?;
            count_pptx_slides_from_zip(&bytes)
        }
        _ => None,
    }
}

/// Minimal pure-Rust ZIP central-directory scanner for counting `ppt/slides/slide<N>.xml` entries.
fn count_pptx_slides_from_zip(data: &[u8]) -> Option<u32> {
    const EOCD_SIG: u32 = 0x0605_4b50;
    const CD_SIG: u32 = 0x0201_4b50;
    const EOCD_MIN_LEN: usize = 22;

    if data.len() < EOCD_MIN_LEN {
        return None;
    }

    let search_start = data.len().saturating_sub(EOCD_MIN_LEN + u16::MAX as usize);
    let mut eocd_pos = None;
    for i in (search_start..=data.len() - EOCD_MIN_LEN).rev() {
        if u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) == EOCD_SIG {
            eocd_pos = Some(i);
            break;
        }
    }
    let eocd = eocd_pos?;

    let total_entries = u16::from_le_bytes([data[eocd + 10], data[eocd + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        data[eocd + 12],
        data[eocd + 13],
        data[eocd + 14],
        data[eocd + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        data[eocd + 16],
        data[eocd + 17],
        data[eocd + 18],
        data[eocd + 19],
    ]) as usize;

    let cd_end = cd_offset.checked_add(cd_size)?;
    if cd_end > data.len() {
        return None;
    }

    let mut pos = cd_offset;
    let mut slides = 0u32;

    for _ in 0..total_entries {
        if pos + 46 > cd_end {
            break;
        }
        let sig = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
        if sig != CD_SIG {
            break;
        }
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;

        let name_start = pos + 46;
        let name_end = name_start.checked_add(name_len)?;
        if name_end > cd_end {
            break;
        }
        if let Ok(name) = std::str::from_utf8(&data[name_start..name_end])
            && is_pptx_slide_entry(name)
        {
            slides += 1;
        }

        pos = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
    }

    (slides > 0).then_some(slides)
}

fn is_pptx_slide_entry(entry: &str) -> bool {
    let Some(rest) = entry.strip_prefix("ppt/slides/slide") else {
        return false;
    };
    let Some(num) = rest.strip_suffix(".xml") else {
        return false;
    };
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
}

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

pub fn compose_output_path(folder: &Path, filename: &str) -> PathBuf {
    let trimmed = filename.trim();
    let base = if trimmed.is_empty() {
        "merged_document.pdf".to_string()
    } else if trimmed.to_ascii_lowercase().ends_with(".pdf") {
        trimmed.to_string()
    } else {
        format!("{trimmed}.pdf")
    };

    if folder.as_os_str().is_empty() {
        PathBuf::from(base)
    } else {
        folder.join(base)
    }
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

fn normalized_path_for_compare(path: &Path) -> PathBuf {
    if let Ok(canon) = path.canonicalize() {
        return canon;
    }
    if let (Some(parent), Some(file_name)) = (path.parent(), path.file_name())
        && let Ok(parent_canon) = parent.canonicalize()
    {
        return parent_canon.join(file_name);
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
            return Err(PipelineError::UnsupportedFormat(
                "Legacy .ppt format is not supported. Save the file as .pptx and try again."
                    .to_string(),
            ));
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
                "Unsupported file format for '{file_name}'. Only .pdf and .pptx files are supported."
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

    #[test]
    fn test_compose_output_path() {
        let dir = Path::new("out_dir");
        assert_eq!(
            compose_output_path(dir, ""),
            dir.join("merged_document.pdf")
        );
        assert_eq!(
            compose_output_path(dir, "   "),
            dir.join("merged_document.pdf")
        );
        assert_eq!(
            compose_output_path(dir, "quarterly"),
            dir.join("quarterly.pdf")
        );
        assert_eq!(
            compose_output_path(dir, "Report.PDF"),
            dir.join("Report.PDF")
        );
        assert_eq!(
            compose_output_path(Path::new(""), "alone"),
            PathBuf::from("alone.pdf")
        );
        assert_eq!(compose_output_path(dir, "रिपोर्ट"), dir.join("रिपोर्ट.pdf"));
        assert_eq!(compose_output_path(dir, "报告书"), dir.join("报告书.pdf"));
        assert_eq!(
            compose_output_path(dir, "रिपोर्ट.pdf"),
            dir.join("रिपोर्ट.pdf")
        );
        assert_eq!(
            compose_output_path(dir, "报告书.PDF"),
            dir.join("报告书.PDF")
        );
        assert_eq!(compose_output_path(dir, "résumé"), dir.join("résumé.pdf"));
        assert_eq!(compose_output_path(dir, "report"), dir.join("report.pdf"));
        assert_eq!(compose_output_path(dir, "a"), dir.join("a.pdf"));
    }

    #[test]
    fn test_count_document_pages_pdf_and_pptx() {
        use lopdf::{Document, Object, dictionary};
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let dir = tempfile::Builder::new()
            .prefix("litemerge_pagecount_test_")
            .tempdir()
            .expect("create temp dir");

        // 2-page PDF fixture
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let p1 = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        let p2 = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![p1.into(), p2.into()],
                "Count" => 2,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        let pdf_path = dir.path().join("two.pdf");
        doc.save(&pdf_path).expect("save pdf");
        assert_eq!(count_document_pages(&pdf_path), Some(2));

        // 3-slide PPTX ZIP fixture (with decoy rels/layout entries)
        let pptx_path = dir.path().join("three.pptx");
        let mut buf = Vec::new();
        {
            let cursor = std::io::Cursor::new(&mut buf);
            let mut zip = zip::ZipWriter::new(cursor);
            let opts = SimpleFileOptions::default();
            for name in [
                "ppt/slides/slide1.xml",
                "ppt/slides/slide2.xml",
                "ppt/slides/slide10.xml",
                "ppt/slides/_rels/slide1.xml.rels",
                "ppt/slideLayouts/slideLayout1.xml",
                "ppt/slideMasters/slideMaster1.xml",
            ] {
                zip.start_file(name, opts).expect("start zip entry");
                zip.write_all(b"<xml/>").expect("write zip entry");
            }
            zip.finish().expect("finish zip");
        }
        std::fs::write(&pptx_path, buf).expect("write pptx");
        assert_eq!(count_document_pages(&pptx_path), Some(3));

        // Invalid bytes return None
        let bad_pdf = dir.path().join("bad.pdf");
        std::fs::write(&bad_pdf, b"garbage").expect("write bad pdf");
        assert_eq!(count_document_pages(&bad_pdf), None);

        let bad_pptx = dir.path().join("bad.pptx");
        std::fs::write(&bad_pptx, b"not a zip").expect("write bad pptx");
        assert_eq!(count_document_pages(&bad_pptx), None);
    }
}
