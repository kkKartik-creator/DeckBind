pub mod converter;
pub mod merger;
pub mod page_range;
pub mod pipeline;

pub use converter::{ConversionError, PptxConvertOutput, convert_pptx_native};
pub use merger::{
    MergeError, MergeInput, merge_documents, merge_documents_with_options, merge_pdf_files,
    merge_pdf_files_with_options,
};
pub use page_range::{parse_page_range, validate_page_range_syntax};
pub use pipeline::{
    FileInfo, MergeFileRequest, MergeSummary, PipelineError, compose_output_path,
    count_document_pages, format_file_size, parse_file_info, run_merge_pipeline,
    run_merge_pipeline_with_options, unique_output_path,
};
