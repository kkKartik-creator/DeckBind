pub mod converter;
pub mod merger;
pub mod pipeline;

pub use converter::{ConversionError, PptxConvertOutput, convert_pptx_native};
pub use merger::{merge_documents, merge_pdf_files};
pub use pipeline::{
    FileInfo, MergeSummary, PipelineError, compose_output_path, count_document_pages,
    format_file_size, parse_file_info, run_merge_pipeline, unique_output_path,
};
