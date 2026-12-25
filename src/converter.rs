use crate::libreoffice;
use office2pdf::config::{ConvertOptions, Format};
use office2pdf::error::ConvertError;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PptxConvertOutput {
    pub pdf_path: PathBuf,
    #[allow(dead_code)]
    pub page_count: u32,
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub enum ConversionError {
    UnsupportedFormat(String),
    EncryptedFile(String),
    CorruptedOrParseError(String),
    RenderError(String),
    FallbackError(String),
}

impl ConversionError {
    pub fn is_unsupported_format(&self) -> bool {
        matches!(self, Self::UnsupportedFormat(_))
    }
}

impl fmt::Display for ConversionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat(msg)
            | Self::EncryptedFile(msg)
            | Self::CorruptedOrParseError(msg)
            | Self::RenderError(msg)
            | Self::FallbackError(msg) => f.write_str(msg),
        }
    }
}

fn pdf_page_count(pdf_bytes: &[u8]) -> u32 {
    lopdf::Document::load_mem(pdf_bytes)
        .map(|doc| doc.get_pages().len() as u32)
        .unwrap_or(0)
}

/// Converts a `.pptx` (OOXML) presentation to PDF in-process using `office2pdf`.
/// Never modifies the input file and spawns no external processes.
pub fn convert_pptx_native(
    input_file: &Path,
    out_dir: &Path,
) -> Result<PptxConvertOutput, ConversionError> {
    if !input_file.is_file() {
        return Err(ConversionError::CorruptedOrParseError(format!(
            "Presentation file not found: {}",
            input_file.display()
        )));
    }

    let file_name = input_file
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("presentation.pptx");
    let file_stem = input_file
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("presentation");

    let data = std::fs::read(input_file).map_err(|e| {
        ConversionError::CorruptedOrParseError(format!("Failed to read '{file_name}': {e}"))
    })?;

    let options = ConvertOptions::default();
    let result =
        office2pdf::convert_bytes(&data, Format::Pptx, &options).map_err(|err| match err {
            ConvertError::UnsupportedEncryption => ConversionError::EncryptedFile(format!(
                "'{file_name}' is encrypted or password-protected and cannot be converted. \
                 Remove the password protection and try again."
            )),
            ConvertError::UnsupportedFormat(msg) => ConversionError::UnsupportedFormat(format!(
                "Unsupported format for '{file_name}': {msg}"
            )),
            ConvertError::Parse(msg) => ConversionError::CorruptedOrParseError(format!(
                "Failed to parse '{file_name}': {msg}. The file may be corrupted or invalid."
            )),
            ConvertError::Io(e) => ConversionError::CorruptedOrParseError(format!(
                "I/O error while processing '{file_name}': {e}"
            )),
            ConvertError::Render(msg) => ConversionError::RenderError(format!(
                "Failed to render '{file_name}' to PDF: {msg}"
            )),
        })?;

    if !result.pdf.starts_with(b"%PDF-") {
        return Err(ConversionError::RenderError(format!(
            "Native converter did not produce a valid PDF for '{file_name}'."
        )));
    }

    std::fs::create_dir_all(out_dir).map_err(|e| {
        ConversionError::CorruptedOrParseError(format!(
            "Failed to prepare temporary output folder '{}': {e}",
            out_dir.display()
        ))
    })?;

    let pdf_path = out_dir.join(format!("{file_stem}.pdf"));
    std::fs::write(&pdf_path, &result.pdf).map_err(|e| {
        ConversionError::CorruptedOrParseError(format!(
            "Failed to write converted PDF for '{file_name}': {e}"
        ))
    })?;

    let page_count = result
        .metrics
        .as_ref()
        .map(|m| m.page_count)
        .filter(|&c| c > 0)
        .unwrap_or_else(|| pdf_page_count(&result.pdf));

    let warnings = result.warnings.iter().map(ToString::to_string).collect();

    Ok(PptxConvertOutput {
        pdf_path,
        page_count,
        warnings,
    })
}

/// Converts a presentation file to PDF:
/// - `.pptx` is converted natively in pure Rust via `office2pdf`.
/// - Legacy `.ppt` uses LibreOffice only if already installed as an optional fallback.
pub fn convert_presentation(
    input_file: &Path,
    out_dir: &Path,
) -> Result<PptxConvertOutput, ConversionError> {
    let ext = input_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "pptx" => convert_pptx_native(input_file, out_dir),
        "ppt" => {
            if libreoffice::find_libreoffice_executable().is_some() {
                let pdf_path = libreoffice::convert_presentation_to_pdf(input_file, out_dir)
                    .map_err(ConversionError::FallbackError)?;
                let page_count = std::fs::read(&pdf_path)
                    .ok()
                    .map(|bytes| pdf_page_count(&bytes))
                    .unwrap_or(0);
                Ok(PptxConvertOutput {
                    pdf_path,
                    page_count,
                    warnings: vec![
                        "Legacy .ppt converted via optional LibreOffice fallback.".to_string(),
                    ],
                })
            } else {
                Err(ConversionError::UnsupportedFormat(
                    "Legacy .ppt format is not supported by the native PPTX engine. \
                     Save the file as .pptx (or install LibreOffice for optional legacy .ppt fallback)."
                        .to_string(),
                ))
            }
        }
        other => Err(ConversionError::UnsupportedFormat(format!(
            "Unsupported presentation format '.{other}'. Only .pptx is natively supported."
        ))),
    }
}

#[cfg(test)]
#[path = "converter_tests.rs"]
mod converter_tests;
