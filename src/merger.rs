use lopdf::{Bookmark, Dictionary, Document, Error, Object, ObjectId};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// Resolves inherited page attributes like MediaBox, CropBox, Resources, and Rotate.
fn inherited_page_attribute(
    doc: &Document,
    page_id: ObjectId,
    key: &[u8],
) -> lopdf::Result<Option<Object>> {
    let mut current = page_id;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) {
            return Err(Error::ReferenceCycle(current));
        }
        let node = doc.get_dictionary(current)?;
        if let Ok(value) = node.get(key) {
            match doc.dereference(value) {
                Ok((_, Object::Null)) | Err(Error::ObjectNotFound(_)) => {}
                Ok(_) => return Ok(Some(value.clone())),
                Err(error) => return Err(error),
            }
        }
        match node.get(b"Parent") {
            Err(_) | Ok(Object::Null) => return Ok(None),
            Ok(parent) => current = parent.as_reference()?,
        }
    }
}

/// Materializes inherited attributes into the page dictionary itself so they survive renumbering.
fn materialize_page_attributes(doc: &Document, page_id: ObjectId) -> lopdf::Result<Dictionary> {
    let mut page = doc.get_dictionary(page_id)?.clone();
    let media_box = inherited_page_attribute(doc, page_id, b"MediaBox")?
        .unwrap_or_else(|| Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]));
    let crop_box =
        inherited_page_attribute(doc, page_id, b"CropBox")?.unwrap_or_else(|| media_box.clone());
    let resources = inherited_page_attribute(doc, page_id, b"Resources")?
        .unwrap_or_else(|| Object::Dictionary(Dictionary::new()));
    let rotation =
        inherited_page_attribute(doc, page_id, b"Rotate")?.unwrap_or(Object::Integer(0));

    page.set("MediaBox", media_box);
    page.set("CropBox", crop_box);
    page.set("Resources", resources);
    page.set("Rotate", rotation);
    Ok(page)
}

/// Merges a list of loaded PDF documents in order into a single combined Document.
pub fn merge_documents(documents: Vec<(String, Document)>) -> Result<(Document, u32), String> {
    if documents.is_empty() {
        return Err("No documents provided to merge.".to_string());
    }

    let mut max_id = 1u32;
    let mut documents_pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut combined_doc = Document::with_version("1.5");
    let mut total_page_count = 0u32;

    // Collect all pages and objects from each document
    for (title, mut doc) in documents {
        // Materialize inherited page attributes
        let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
        for &page_id in &page_ids {
            if let Ok(materialized) = materialize_page_attributes(&doc, page_id) {
                doc.objects
                    .insert(page_id, Object::Dictionary(materialized));
            }
        }

        // Renumber objects so IDs do not collide
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        let pages = doc.get_pages();
        let mut first_page_obj = None;

        for &obj_id in pages.values() {
            if first_page_obj.is_none() {
                first_page_obj = Some(obj_id);
            }
            if let Ok(obj) = doc.get_object(obj_id) {
                documents_pages.insert(obj_id, obj.to_owned());
                total_page_count += 1;
            }
        }

        // Add a bookmark for each merged document if it has at least one page
        if let Some(first_obj) = first_page_obj {
            combined_doc.add_bookmark(Bookmark::new(title, [0.0, 0.0, 0.0], 0, first_obj), None);
        }

        documents_objects.extend(doc.objects);
    }

    if documents_pages.is_empty() {
        return Err("The provided documents do not contain any valid pages.".to_string());
    }

    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    // Separate Pages, Catalog, and other objects
    for (object_id, object) in documents_objects.into_iter() {
        match object.type_name().unwrap_or(b"") {
            b"Catalog" => {
                catalog_object = Some((
                    if let Some((id, _)) = catalog_object {
                        id
                    } else {
                        object_id
                    },
                    object,
                ));
            }
            b"Pages" => {
                if let Ok(dict) = object.as_dict() {
                    let mut dict = dict.clone();
                    if let Some((_, ref old_obj)) = pages_object {
                        if let Ok(old_dict) = old_obj.as_dict() {
                            dict.extend(old_dict);
                        }
                    }
                    pages_object = Some((
                        if let Some((id, _)) = pages_object {
                            id
                        } else {
                            object_id
                        },
                        Object::Dictionary(dict),
                    ));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {} // Handled separately
            _ => {
                combined_doc.objects.insert(object_id, object);
            }
        }
    }

    let pages_id = pages_object.map(|(id, _)| id).unwrap_or((max_id, 0));
    let catalog_id = catalog_object
        .map(|(id, _)| id)
        .unwrap_or((pages_id.0 + 1, 0));

    // Point each page's Parent to the combined Pages root
    for (&object_id, object) in documents_pages.iter() {
        if let Ok(dict) = object.as_dict() {
            let mut dict = dict.clone();
            dict.set("Parent", pages_id);
            combined_doc
                .objects
                .insert(object_id, Object::Dictionary(dict));
        }
    }

    // Build the consolidated Pages root dictionary
    let mut pages_dict = Dictionary::new();
    pages_dict.set("Type", "Pages");
    pages_dict.set("Count", documents_pages.len() as u32);
    pages_dict.set(
        "Kids",
        documents_pages
            .into_keys()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
    combined_doc
        .objects
        .insert(pages_id, Object::Dictionary(pages_dict));

    // Build the consolidated Catalog dictionary
    let mut catalog_dict = Dictionary::new();
    catalog_dict.set("Type", "Catalog");
    catalog_dict.set("Pages", pages_id);
    catalog_dict.set("PageMode", "UseOutlines");
    combined_doc
        .objects
        .insert(catalog_id, Object::Dictionary(catalog_dict));

    combined_doc.trailer.set("Root", catalog_id);
    combined_doc.max_id = combined_doc.objects.len() as u32;

    // Finalize bookmarks and clean up numbering
    combined_doc.renumber_objects();
    combined_doc.adjust_zero_pages();
    if let Some(outline_id) = combined_doc.build_outline() {
        if let Ok(dict) = combined_doc.catalog_mut() {
            dict.set("Outlines", Object::Reference(outline_id));
        }
    }

    Ok((combined_doc, total_page_count))
}

/// Reads a list of PDF files, merges them, and saves to the output path.
pub fn merge_pdf_files<F>(
    pdf_paths: &[PathBuf],
    output_path: &Path,
    mut on_progress: F,
) -> Result<(u32, u64), String>
where
    F: FnMut(usize, usize, &str),
{
    if pdf_paths.is_empty() {
        return Err("No input PDF files provided.".to_string());
    }

    let total = pdf_paths.len();
    let mut loaded_docs: Vec<(String, Document)> = Vec::with_capacity(total);

    for (index, path) in pdf_paths.iter().enumerate() {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("document.pdf");

        on_progress(index, total, &format!("Reading {}...", file_name));

        if !path.exists() {
            return Err(format!("File does not exist: {}", path.display()));
        }

        let doc = Document::load(path).map_err(|e| {
            format!(
                "Failed to read PDF '{}': {}. The file may be invalid, password-protected, or corrupted.",
                file_name, e
            )
        })?;

        loaded_docs.push((file_name.to_string(), doc));
    }

    on_progress(total, total, "Combining pages...");

    let (mut merged_doc, page_count) = merge_documents(loaded_docs)?;

    on_progress(total, total, "Saving output PDF...");

    // Ensure parent directory exists
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create output directory '{}': {}",
                    parent.display(),
                    e
                )
            })?;
        }
    }

    merged_doc.save(output_path).map_err(|e| {
        format!(
            "Failed to save merged PDF to '{}': {}",
            output_path.display(),
            e
        )
    })?;

    let file_size = std::fs::metadata(output_path)
        .map(|m| m.len())
        .unwrap_or(0);

    Ok((page_count, file_size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::Stream;
    use lopdf::content::{Content, Operation};
    use lopdf::dictionary;

    fn make_test_pdf(text: &str) -> Document {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 24.into()]),
                Operation::new("Td", vec![50.into(), 700.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc
    }

    #[test]
    fn test_merge_two_documents() {
        let doc1 = make_test_pdf("First document text");
        let doc2 = make_test_pdf("Second document text");

        let (merged, total_pages) = merge_documents(vec![
            ("Doc1.pdf".to_string(), doc1),
            ("Doc2.pdf".to_string(), doc2),
        ])
        .expect("merge failed");

        assert_eq!(total_pages, 2);
        assert_eq!(merged.get_pages().len(), 2);

        // Test saving to memory buffer
        let mut buf = Vec::new();
        let mut merged_copy = merged.clone();
        merged_copy
            .save_to(&mut buf)
            .expect("failed to save to buf");
        assert!(!buf.is_empty());

        // Verify reopened document
        let reopened = Document::load_mem(&buf).expect("failed to load saved pdf");
        assert_eq!(reopened.get_pages().len(), 2);
    }

    #[test]
    fn test_merge_pdf_files_and_reject_corrupted() {
        let dir = tempfile::Builder::new()
            .prefix("litemerge_test_")
            .tempdir()
            .expect("failed to create temp dir");

        let p1 = dir.path().join("one.pdf");
        let p2 = dir.path().join("two.pdf");
        let p3 = dir.path().join("three.pdf");
        let out = dir.path().join("merged.pdf");

        make_test_pdf("One").save(&p1).expect("save one");
        make_test_pdf("Two").save(&p2).expect("save two");
        make_test_pdf("Three").save(&p3).expect("save three");

        let mut progress_calls = 0usize;
        let (pages, size) = merge_pdf_files(&[p1.clone(), p2, p3], &out, |_, _, _| {
            progress_calls += 1;
        })
        .expect("merge_pdf_files should succeed");

        assert_eq!(pages, 3);
        assert!(size > 0);
        assert!(progress_calls >= 3);

        let reopened = Document::load(&out).expect("load merged");
        assert_eq!(reopened.get_pages().len(), 3);

        // Corrupted PDF should return a clean error
        let bad = dir.path().join("corrupt.pdf");
        std::fs::write(&bad, b"not a valid pdf file").expect("write corrupt");
        let bad_out = dir.path().join("bad_out.pdf");
        let err = merge_pdf_files(&[p1, bad], &bad_out, |_, _, _| {})
            .expect_err("corrupted PDF should fail");
        assert!(err.contains("corrupt.pdf"), "unexpected error: {err}");
    }
}
