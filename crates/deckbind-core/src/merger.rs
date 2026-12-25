use crate::page_range::parse_page_range;
use lopdf::{Dictionary, Document, Error, Object, ObjectId, StringFormat};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_TREE_DEPTH: usize = 64;

#[derive(Debug)]
pub enum MergeError {
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for MergeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("Merge cancelled."),
            Self::Failed(msg) => f.write_str(msg),
        }
    }
}

pub struct MergeInput {
    pub title: String,
    pub doc: Document,
    pub page_range: Option<String>,
}

fn is_cancelled(cancel_flag: Option<&AtomicBool>) -> bool {
    cancel_flag.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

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
    let rotation = inherited_page_attribute(doc, page_id, b"Rotate")?.unwrap_or(Object::Integer(0));

    page.set("MediaBox", media_box);
    page.set("CropBox", crop_box);
    page.set("Resources", resources);
    page.set("Rotate", rotation);
    Ok(page)
}

fn encode_pdf_text_string(s: &str) -> Object {
    if s.is_ascii() {
        Object::string_literal(s.as_bytes().to_vec())
    } else {
        let mut bom = vec![0xFE, 0xFF];
        bom.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
        Object::string_literal(bom)
    }
}

/// Produces a unique PDF string byte key without colliding with any key in `used`.
fn disambiguate_bytes(orig: &[u8], doc_idx: usize, used: &mut HashSet<Vec<u8>>) -> Vec<u8> {
    if !used.contains(orig) {
        used.insert(orig.to_vec());
        return orig.to_vec();
    }

    let is_utf16be = orig.starts_with(&[0xFE, 0xFF]);
    for attempt in 0u32.. {
        let suffix = if attempt == 0 {
            format!("_doc{}", doc_idx + 1)
        } else {
            format!("_doc{}_{attempt}", doc_idx + 1)
        };
        let mut candidate = orig.to_vec();
        if is_utf16be {
            candidate.extend(suffix.encode_utf16().flat_map(u16::to_be_bytes));
        } else {
            candidate.extend_from_slice(suffix.as_bytes());
        }
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("unbounded loop always finds a unique suffix")
}

type NamedDestEntry = (Vec<u8>, Object, bool);

/// Walks a PDF 1.2+ `/Names -> /Dests` name tree recursively and records node IDs to discard.
fn collect_dest_name_tree(
    doc: &Document,
    tree_obj: &Object,
    out: &mut Vec<NamedDestEntry>,
    discard_ids: &mut HashSet<ObjectId>,
    depth: usize,
) {
    if depth >= MAX_TREE_DEPTH {
        return;
    }
    let dict = match tree_obj {
        Object::Reference(id) => {
            if !discard_ids.insert(*id) {
                return;
            }
            match doc.get_dictionary(*id) {
                Ok(d) => d,
                Err(_) => return,
            }
        }
        Object::Dictionary(d) => d,
        _ => return,
    };

    if let Ok(kids_obj) = dict.get_deref(b"Kids", doc)
        && let Ok(kids) = kids_obj.as_array()
    {
        for kid in kids {
            collect_dest_name_tree(doc, kid, out, discard_ids, depth + 1);
        }
    }

    if let Ok(names_obj) = dict.get_deref(b"Names", doc)
        && let Ok(names) = names_obj.as_array()
    {
        for [key, val] in names.as_chunks::<2>().0 {
            if let Ok(key_bytes) = key.as_str() {
                out.push((key_bytes.to_vec(), val.clone(), false));
            }
        }
    }
}

/// Collects both PDF 1.1 catalog `/Dests` dictionary entries and PDF 1.2+ `/Names -> /Dests` entries.
fn collect_named_dests(
    doc: &Document,
    catalog: &Dictionary,
) -> (Vec<NamedDestEntry>, HashSet<ObjectId>) {
    let mut out = Vec::new();
    let mut discard_ids = HashSet::new();

    if let Ok(dests_obj) = catalog.get(b"Dests") {
        let dests_dict = match dests_obj {
            Object::Reference(id) => {
                discard_ids.insert(*id);
                doc.get_dictionary(*id).ok()
            }
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(dict) = dests_dict {
            for (key, val) in dict.iter() {
                out.push((key.clone(), val.clone(), true));
            }
        }
    }

    if let Ok(names_obj) = catalog.get(b"Names") {
        let names_dict = match names_obj {
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            Object::Dictionary(d) => Some(d),
            _ => None,
        };
        if let Some(names) = names_dict
            && let Ok(dests_tree) = names.get(b"Dests")
        {
            collect_dest_name_tree(doc, dests_tree, &mut out, &mut discard_ids, 0);
        }
    }

    (out, discard_ids)
}

fn rewrite_dest_value(
    val: &mut Object,
    string_map: &HashMap<Vec<u8>, Vec<u8>>,
    name_map: &HashMap<Vec<u8>, Vec<u8>>,
) {
    match val {
        Object::String(bytes, _) => {
            if let Some(new_bytes) = string_map.get(bytes.as_slice()) {
                *val = Object::String(new_bytes.clone(), StringFormat::Literal);
            }
        }
        Object::Name(bytes) => {
            if let Some(new_bytes) = name_map.get(bytes.as_slice()) {
                *val = Object::String(new_bytes.clone(), StringFormat::Literal);
            }
        }
        _ => {}
    }
}

fn rewrite_dest_refs_in_dict(
    dict: &mut Dictionary,
    string_map: &HashMap<Vec<u8>, Vec<u8>>,
    name_map: &HashMap<Vec<u8>, Vec<u8>>,
) {
    let is_goto = matches!(dict.get(b"S"), Ok(Object::Name(n)) if n == b"GoTo");
    for (k, v) in dict.iter_mut() {
        if k == b"Dest" || (is_goto && k == b"D") {
            rewrite_dest_value(v, string_map, name_map);
        } else {
            rewrite_dest_refs_in_object(v, string_map, name_map);
        }
    }
}

fn rewrite_dest_refs_in_object(
    obj: &mut Object,
    string_map: &HashMap<Vec<u8>, Vec<u8>>,
    name_map: &HashMap<Vec<u8>, Vec<u8>>,
) {
    match obj {
        Object::Dictionary(dict) => rewrite_dest_refs_in_dict(dict, string_map, name_map),
        Object::Array(arr) => {
            for item in arr {
                rewrite_dest_refs_in_object(item, string_map, name_map);
            }
        }
        Object::Stream(stream) => rewrite_dest_refs_in_dict(&mut stream.dict, string_map, name_map),
        _ => {}
    }
}

/// Counts an outline item plus its visible descendant subtree (cycle-guarded).
fn count_outline_subtree(
    doc: &Document,
    item_id: ObjectId,
    visited: &mut HashSet<ObjectId>,
) -> i64 {
    if !visited.insert(item_id) {
        return 0;
    }
    let mut total = 1i64;
    let Ok(dict) = doc.get_dictionary(item_id) else {
        return total;
    };
    if let Ok(first) = dict.get(b"First").and_then(Object::as_reference) {
        let mut cur = Some(first);
        let mut sib_visited = HashSet::new();
        while let Some(cid) = cur {
            if !sib_visited.insert(cid) {
                break;
            }
            total += count_outline_subtree(doc, cid, visited);
            cur = doc
                .get_dictionary(cid)
                .ok()
                .and_then(|d| d.get(b"Next").ok())
                .and_then(|o| o.as_reference().ok());
        }
    }
    total
}

struct SourceOutline {
    old_root_id: Option<ObjectId>,
    first: ObjectId,
    last: ObjectId,
    visible_count: i64,
    top_children: Vec<ObjectId>,
}

fn outline_direct_target_page(doc: &Document, dict: &Dictionary) -> Option<ObjectId> {
    let dest = if let Ok(d) = dict.get(b"Dest") {
        doc.dereference(d).ok()?.1
    } else {
        let a = dict.get_deref(b"A", doc).ok()?.as_dict().ok()?;
        if !matches!(a.get(b"S"), Ok(Object::Name(n)) if n == b"GoTo") {
            return None;
        }
        doc.dereference(a.get(b"D").ok()?).ok()?.1
    };
    dest.as_array().ok()?.first()?.as_reference().ok()
}

/// Recursively collects outline items whose direct target page is not excluded,
/// promoting surviving children if a parent item pointed to an excluded page.
fn collect_kept_outline_items(
    doc: &mut Document,
    first_id: ObjectId,
    kept_pages: &HashSet<ObjectId>,
    visited: &mut HashSet<ObjectId>,
    depth: usize,
) -> Vec<ObjectId> {
    if depth >= MAX_TREE_DEPTH {
        return Vec::new();
    }

    let mut siblings = Vec::new();
    let mut cur = Some(first_id);
    while let Some(cid) = cur {
        if !visited.insert(cid) {
            break;
        }
        let next = doc
            .get_dictionary(cid)
            .ok()
            .and_then(|d| d.get(b"Next").ok())
            .and_then(|o| o.as_reference().ok());
        siblings.push(cid);
        cur = next;
    }

    let mut kept_siblings = Vec::new();
    for cid in siblings {
        let (target_excluded, child_first) = {
            let Ok(dict) = doc.get_dictionary(cid) else {
                continue;
            };
            let target_excluded =
                outline_direct_target_page(doc, dict).is_some_and(|pid| !kept_pages.contains(&pid));
            let child_first = dict.get(b"First").and_then(Object::as_reference).ok();
            (target_excluded, child_first)
        };

        let kept_children = child_first
            .map(|fid| collect_kept_outline_items(doc, fid, kept_pages, visited, depth + 1))
            .unwrap_or_default();

        if target_excluded {
            kept_siblings.extend(kept_children);
            continue;
        }

        relink_outline_children(doc, cid, &kept_children);
        kept_siblings.push(cid);
    }

    kept_siblings
}

fn relink_outline_children(doc: &mut Document, parent_id: ObjectId, children: &[ObjectId]) {
    for i in 0..children.len() {
        let cid = children[i];
        if let Ok(dict) = doc.get_dictionary_mut(cid) {
            dict.set("Parent", parent_id);
            if i > 0 {
                dict.set("Prev", children[i - 1]);
            } else {
                dict.remove(b"Prev");
            }
            if i + 1 < children.len() {
                dict.set("Next", children[i + 1]);
            } else {
                dict.remove(b"Next");
            }
        }
    }

    let visible_count: i64 = children
        .iter()
        .map(|&cid| count_outline_subtree(doc, cid, &mut HashSet::new()))
        .sum();
    if let Ok(parent_dict) = doc.get_dictionary_mut(parent_id) {
        if let (Some(&first), Some(&last)) = (children.first(), children.last()) {
            parent_dict.set("First", first);
            parent_dict.set("Last", last);
            parent_dict.set("Count", visible_count);
        } else {
            parent_dict.remove(b"First");
            parent_dict.remove(b"Last");
            parent_dict.remove(b"Count");
        }
    }
}

fn extract_outline_children(
    doc: &mut Document,
    catalog: &Dictionary,
    kept_pages: Option<&HashSet<ObjectId>>,
) -> Option<SourceOutline> {
    let outlines_obj = catalog.get(b"Outlines").ok()?;
    let (old_root_id, root_dict) = match outlines_obj {
        Object::Reference(id) => (Some(*id), doc.get_dictionary(*id).ok()?),
        Object::Dictionary(d) => (None, d),
        _ => return None,
    };

    let first = root_dict
        .get(b"First")
        .and_then(Object::as_reference)
        .ok()?;

    let top_children = if let Some(kept) = kept_pages {
        let kept_top = collect_kept_outline_items(doc, first, kept, &mut HashSet::new(), 0);
        for i in 0..kept_top.len() {
            if let Ok(dict) = doc.get_dictionary_mut(kept_top[i]) {
                if i > 0 {
                    dict.set("Prev", kept_top[i - 1]);
                } else {
                    dict.remove(b"Prev");
                }
                if i + 1 < kept_top.len() {
                    dict.set("Next", kept_top[i + 1]);
                } else {
                    dict.remove(b"Next");
                }
            }
        }
        kept_top
    } else {
        let mut list = Vec::new();
        let mut cur = Some(first);
        let mut sib_visited = HashSet::new();
        while let Some(cid) = cur {
            if !sib_visited.insert(cid) {
                break;
            }
            list.push(cid);
            cur = doc
                .get_dictionary(cid)
                .ok()
                .and_then(|d| d.get(b"Next").ok())
                .and_then(|o| o.as_reference().ok());
        }
        list
    };

    let first = *top_children.first()?;
    let last = *top_children.last()?;
    let mut all_visited = HashSet::new();
    let visible_count: i64 = top_children
        .iter()
        .map(|&cid| count_outline_subtree(doc, cid, &mut all_visited))
        .sum();

    Some(SourceOutline {
        old_root_id,
        first,
        last,
        visible_count,
        top_children,
    })
}

fn merge_dr_dicts(target: &mut Dictionary, source: &Dictionary, doc: &Document) {
    for (category, src_val) in source.iter() {
        let src_dict = match doc.dereference(src_val) {
            Ok((_, Object::Dictionary(d))) => d,
            _ => {
                if !target.has(category) {
                    target.set(category.clone(), src_val.clone());
                }
                continue;
            }
        };
        if let Ok(Object::Dictionary(existing)) = target.get_mut(category) {
            for (k, v) in src_dict.iter() {
                if !existing.has(k) {
                    existing.set(k.clone(), v.clone());
                }
            }
        } else if !target.has(category) {
            target.set(category.clone(), Object::Dictionary(src_dict.clone()));
        }
    }
}

struct MergedAcroForm {
    fields: Vec<Object>,
    calc_order: Vec<Object>,
    dr: Dictionary,
    da: Option<Object>,
    need_appearances: bool,
}

impl MergedAcroForm {
    fn new() -> Self {
        Self {
            fields: Vec::new(),
            calc_order: Vec::new(),
            dr: Dictionary::new(),
            da: None,
            need_appearances: false,
        }
    }

    fn has_fields(&self) -> bool {
        !self.fields.is_empty()
    }

    fn into_dictionary(self) -> Dictionary {
        let mut dict = Dictionary::new();
        dict.set("Fields", Object::Array(self.fields));
        if !self.dr.is_empty() {
            dict.set("DR", Object::Dictionary(self.dr));
        }
        if let Some(da) = self.da {
            dict.set("DA", da);
        }
        if !self.calc_order.is_empty() {
            dict.set("CO", Object::Array(self.calc_order));
        }
        if self.need_appearances {
            dict.set("NeedAppearances", Object::Boolean(true));
        }
        dict
    }
}

fn collect_acroform(
    doc: &mut Document,
    catalog: &Dictionary,
    doc_idx: usize,
    kept_pages: Option<&HashSet<ObjectId>>,
    used_field_names: &mut HashSet<Vec<u8>>,
    merged: &mut MergedAcroForm,
    discard_ids: &mut HashSet<ObjectId>,
) {
    let Ok(acro_obj) = catalog.get(b"AcroForm") else {
        return;
    };
    let acro_dict = match acro_obj {
        Object::Reference(id) => {
            discard_ids.insert(*id);
            match doc.get_dictionary(*id) {
                Ok(d) => d.clone(),
                Err(_) => return,
            }
        }
        Object::Dictionary(d) => d.clone(),
        _ => return,
    };

    let src_da = acro_dict.get(b"DA").ok().cloned();
    if merged.da.is_none() {
        merged.da = src_da.clone();
    }
    if acro_dict
        .get(b"NeedAppearances")
        .and_then(Object::as_bool)
        .unwrap_or(false)
    {
        merged.need_appearances = true;
    }
    if let Ok(dr_obj) = acro_dict.get(b"DR")
        && let Ok((_, Object::Dictionary(dr_dict))) = doc.dereference(dr_obj)
    {
        let dr_owned = dr_dict.clone();
        merge_dr_dicts(&mut merged.dr, &dr_owned, doc);
    }
    if let Ok(co_obj) = acro_dict.get(b"CO")
        && let Ok((_, Object::Array(co_arr))) = doc.dereference(co_obj)
    {
        merged.calc_order.extend(co_arr.iter().cloned());
    }

    let field_refs: Vec<Object> = match acro_dict.get(b"Fields") {
        Ok(obj) => match doc.dereference(obj) {
            Ok((_, Object::Array(arr))) => arr.clone(),
            _ => Vec::new(),
        },
        Err(_) => Vec::new(),
    };

    for field_ref in field_refs {
        let Ok(fid) = field_ref.as_reference() else {
            merged.fields.push(field_ref);
            continue;
        };
        if let Some(kept) = kept_pages
            && let Ok(field_dict) = doc.get_dictionary(fid)
            && let Ok(page_ref) = field_dict.get(b"P").and_then(Object::as_reference)
            && !kept.contains(&page_ref)
        {
            continue;
        }
        if let Ok(field_dict) = doc.get_dictionary_mut(fid) {
            if let Ok(name_bytes) = field_dict.get(b"T").and_then(Object::as_str) {
                let unique = disambiguate_bytes(name_bytes, doc_idx, used_field_names);
                if unique.as_slice() != name_bytes {
                    field_dict.set("T", Object::String(unique, StringFormat::Literal));
                }
            }
            if !field_dict.has(b"DA")
                && let Some(da) = &src_da
            {
                field_dict.set("DA", da.clone());
            }
        }
        merged.fields.push(field_ref);
    }
}

fn targets_removed(doc: &Document, value: &Object, removed: &HashSet<ObjectId>) -> bool {
    let Ok((_, value)) = doc.dereference(value) else {
        return false;
    };
    match value {
        Object::Array(dest) => dest
            .first()
            .and_then(|o| o.as_reference().ok())
            .is_some_and(|id| removed.contains(&id)),
        Object::Dictionary(action) => action
            .get(b"D")
            .is_ok_and(|d| targets_removed(doc, d, removed)),
        _ => false,
    }
}

/// Strips every reference to an excluded page or its annotations.
fn scrub_removed_refs(doc: &Document, object: &mut Object, removed: &HashSet<ObjectId>) {
    match object {
        Object::Reference(id) if removed.contains(id) => *object = Object::Null,
        Object::Array(items) => {
            for item in items {
                scrub_removed_refs(doc, item, removed);
            }
        }
        Object::Dictionary(dict) => scrub_dict(doc, dict, removed),
        Object::Stream(stream) => scrub_dict(doc, &mut stream.dict, removed),
        _ => {}
    }
}

fn scrub_dict(doc: &Document, dict: &mut Dictionary, removed: &HashSet<ObjectId>) {
    for key in [b"Dest".as_slice(), b"A"] {
        if dict
            .get(key)
            .is_ok_and(|v| targets_removed(doc, v, removed))
        {
            dict.remove(key);
        }
    }
    for (key, value) in dict.iter_mut() {
        if matches!(key.as_slice(), b"Annots" | b"Fields" | b"Kids" | b"CO")
            && let Object::Array(items) = value
        {
            items.retain(|o| !o.as_reference().is_ok_and(|id| removed.contains(&id)));
        }
        scrub_removed_refs(doc, value, removed);
    }
}

/// Merges a list of loaded PDF documents in order into a single combined Document.
/// Preserves:
/// 1. Bookmarks (nested under each file's title),
/// 2. Internal links and named destinations (disambiguating colliding names),
/// 3. AcroForm fields (disambiguating colliding root field names without merging values).
pub fn merge_documents(documents: Vec<(String, Document)>) -> Result<(Document, u32), String> {
    let inputs = documents
        .into_iter()
        .map(|(title, doc)| MergeInput {
            title,
            doc,
            page_range: None,
        })
        .collect();
    merge_documents_with_options(inputs, None).map_err(|e| e.to_string())
}

/// Merges loaded PDF documents with optional per-document page ranges and cooperative cancellation.
pub fn merge_documents_with_options(
    documents: Vec<MergeInput>,
    cancel_flag: Option<&AtomicBool>,
) -> Result<(Document, u32), MergeError> {
    if documents.is_empty() {
        return Err(MergeError::Failed(
            "No documents provided to merge.".to_string(),
        ));
    }

    let mut max_id = 1u32;
    let mut ordered_pages: Vec<(ObjectId, Object)> = Vec::new();
    let mut combined_doc = Document::with_version("1.5");
    let mut total_page_count = 0u32;

    let mut used_dest_names: HashSet<Vec<u8>> = HashSet::new();
    let mut merged_named_dests: BTreeMap<Vec<u8>, Object> = BTreeMap::new();

    let mut used_field_names: HashSet<Vec<u8>> = HashSet::new();
    let mut merged_acroform = MergedAcroForm::new();

    let mut doc_outline_wrappers: Vec<(ObjectId, i64)> = Vec::new();
    let mut removed_ids: HashSet<ObjectId> = HashSet::new();

    // Collect pages, bookmarks, named destinations, and AcroForm fields per document
    for (doc_idx, input) in documents.into_iter().enumerate() {
        if is_cancelled(cancel_flag) {
            return Err(MergeError::Cancelled);
        }

        let title = input.title;
        let mut doc = input.doc;
        if doc.is_encrypted() {
            return Err(MergeError::Failed(format!(
                "'{title}' is encrypted or password-protected and cannot be merged. Remove the password and try again."
            )));
        }

        let orig_pages = doc.get_pages();
        let selected_orig_ids: Vec<ObjectId> = match input.page_range.as_deref() {
            Some(spec) if !spec.trim().is_empty() => {
                let page_nums = parse_page_range(spec, orig_pages.len() as u32).map_err(|e| {
                    MergeError::Failed(format!("Invalid page range for '{title}': {e}"))
                })?;
                page_nums
                    .into_iter()
                    .filter_map(|n| orig_pages.get(&n).copied())
                    .collect()
            }
            _ => orig_pages.values().copied().collect(),
        };
        let is_filtered = input
            .page_range
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

        for &page_id in &selected_orig_ids {
            if let Ok(materialized) = materialize_page_attributes(&doc, page_id) {
                doc.objects
                    .insert(page_id, Object::Dictionary(materialized));
            }
        }

        // Renumber objects so IDs never collide across source documents
        let id_offset = max_id;
        doc.renumber_objects_with(id_offset);
        max_id = doc.max_id + 1;

        let pages_after = doc.get_pages();
        let orig_num_by_id: HashMap<ObjectId, u32> =
            orig_pages.iter().map(|(&num, &oid)| (oid, num)).collect();
        let selected_ids: Vec<ObjectId> = if is_filtered {
            selected_orig_ids
                .iter()
                .filter_map(|oid| {
                    orig_num_by_id
                        .get(oid)
                        .and_then(|n| pages_after.get(n))
                        .copied()
                })
                .collect()
        } else {
            pages_after.values().copied().collect()
        };
        let kept_pages: Option<HashSet<ObjectId>> =
            is_filtered.then(|| selected_ids.iter().copied().collect());

        let mut first_page_obj = None;
        for &obj_id in &selected_ids {
            if first_page_obj.is_none() {
                first_page_obj = Some(obj_id);
            }
            if let Ok(obj) = doc.get_object(obj_id) {
                ordered_pages.push((obj_id, obj.to_owned()));
                total_page_count += 1;
            }
        }

        let Some(first_page) = first_page_obj else {
            continue;
        };

        let catalog_opt = doc.catalog().ok().cloned();
        let mut discard_ids: HashSet<ObjectId> = HashSet::new();

        // Excluded pages and their annotations must not reach the output
        if let Some(kept) = &kept_pages {
            for &page_id in pages_after.values().filter(|id| !kept.contains(id)) {
                removed_ids.insert(page_id);
                if let Ok(page) = doc.get_dictionary(page_id)
                    && let Ok(annots) = page.get_deref(b"Annots", &doc)
                    && let Ok(annots) = annots.as_array()
                {
                    removed_ids.extend(annots.iter().filter_map(|o| o.as_reference().ok()));
                }
            }
        }

        // 1. Named destinations & internal link rewriting
        if let Some(catalog) = &catalog_opt {
            let (raw_dests, dest_discard) = collect_named_dests(&doc, catalog);
            discard_ids.extend(dest_discard);

            if !raw_dests.is_empty() {
                let mut string_map: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
                let mut name_map: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();

                for (orig_key, dest_val, from_pdf11) in raw_dests {
                    let unique_key = disambiguate_bytes(&orig_key, doc_idx, &mut used_dest_names);
                    if from_pdf11 {
                        name_map.insert(orig_key.clone(), unique_key.clone());
                    } else {
                        string_map.insert(orig_key.clone(), unique_key.clone());
                    }
                    // Also map the alternate form if a GoTo link referenced a /Dests key as a string
                    if from_pdf11 {
                        string_map
                            .entry(orig_key)
                            .or_insert_with(|| unique_key.clone());
                    }
                    merged_named_dests.insert(unique_key, dest_val);
                }

                for (obj_id, obj) in doc.objects.iter_mut() {
                    if !discard_ids.contains(obj_id) {
                        rewrite_dest_refs_in_object(obj, &string_map, &name_map);
                    }
                }
            }
        }

        // 2. Bookmarks nested under this document's filename/title
        let wrapper_id: ObjectId = (max_id, 0);
        max_id += 1;

        let mut wrapper_dict = Dictionary::new();
        wrapper_dict.set("Title", encode_pdf_text_string(&title));
        wrapper_dict.set(
            "Dest",
            Object::Array(vec![first_page.into(), Object::Name(b"Fit".to_vec())]),
        );

        let mut wrapper_subtree_count = 1i64;
        if let Some(catalog) = &catalog_opt
            && let Some(src_outline) =
                extract_outline_children(&mut doc, catalog, kept_pages.as_ref())
        {
            if let Some(old_root) = src_outline.old_root_id {
                discard_ids.insert(old_root);
            }
            for child_id in src_outline.top_children {
                if let Ok(child_dict) = doc.get_dictionary_mut(child_id) {
                    child_dict.set("Parent", wrapper_id);
                }
            }
            wrapper_dict.set("First", src_outline.first);
            wrapper_dict.set("Last", src_outline.last);
            wrapper_dict.set("Count", src_outline.visible_count);
            wrapper_subtree_count += src_outline.visible_count;
        }
        doc_outline_wrappers.push((wrapper_id, wrapper_subtree_count));
        combined_doc
            .objects
            .insert(wrapper_id, Object::Dictionary(wrapper_dict));

        // 3. AcroForm fields with duplicate root field name resolution
        if let Some(catalog) = &catalog_opt {
            collect_acroform(
                &mut doc,
                catalog,
                doc_idx,
                kept_pages.as_ref(),
                &mut used_field_names,
                &mut merged_acroform,
                &mut discard_ids,
            );
        }

        // Copy all remaining document objects (preserving outline items, annotations, widgets, fonts)
        for (object_id, object) in doc.objects {
            if discard_ids.contains(&object_id) {
                continue;
            }
            match object.type_name().unwrap_or(b"") {
                b"Catalog" | b"Pages" | b"Page" | b"Outlines" => {}
                _ => {
                    combined_doc.objects.insert(object_id, object);
                }
            }
        }
    }

    if ordered_pages.is_empty() {
        return Err(MergeError::Failed(
            "The provided documents do not contain any valid pages.".to_string(),
        ));
    }

    // Allocate consolidated root structures
    let pages_id: ObjectId = (max_id, 0);
    max_id += 1;
    let catalog_id: ObjectId = (max_id, 0);
    max_id += 1;
    let outlines_root_id: ObjectId = (max_id, 0);
    max_id += 1;

    // Point every page's Parent to the consolidated Pages root
    let mut kids: Vec<Object> = Vec::with_capacity(ordered_pages.len());
    for (page_id, page_obj) in ordered_pages {
        if let Ok(mut dict) = page_obj.as_dict().cloned() {
            dict.set("Parent", pages_id);
            combined_doc
                .objects
                .insert(page_id, Object::Dictionary(dict));
            kids.push(Object::Reference(page_id));
        }
    }

    let mut pages_dict = Dictionary::new();
    pages_dict.set("Type", "Pages");
    pages_dict.set("Count", kids.len() as u32);
    pages_dict.set("Kids", Object::Array(kids));
    combined_doc
        .objects
        .insert(pages_id, Object::Dictionary(pages_dict));

    // Link all document wrapper bookmarks under consolidated Outlines root
    let mut total_outline_count = 0i64;
    for i in 0..doc_outline_wrappers.len() {
        let (wid, wcount) = doc_outline_wrappers[i];
        total_outline_count += wcount;
        if let Ok(dict) = combined_doc.get_dictionary_mut(wid) {
            dict.set("Parent", outlines_root_id);
            if i > 0 {
                dict.set("Prev", doc_outline_wrappers[i - 1].0);
            }
            if i + 1 < doc_outline_wrappers.len() {
                dict.set("Next", doc_outline_wrappers[i + 1].0);
            }
        }
    }
    let mut outlines_dict = Dictionary::new();
    outlines_dict.set("Type", "Outlines");
    outlines_dict.set("First", doc_outline_wrappers[0].0);
    outlines_dict.set(
        "Last",
        doc_outline_wrappers[doc_outline_wrappers.len() - 1].0,
    );
    outlines_dict.set("Count", total_outline_count);
    combined_doc
        .objects
        .insert(outlines_root_id, Object::Dictionary(outlines_dict));

    // Build consolidated Catalog
    let mut catalog_dict = Dictionary::new();
    catalog_dict.set("Type", "Catalog");
    catalog_dict.set("Pages", pages_id);
    catalog_dict.set("Outlines", outlines_root_id);
    catalog_dict.set("PageMode", "UseOutlines");

    // Consolidated /Names -> /Dests name tree (sorted by byte key)
    if !merged_named_dests.is_empty() {
        let first_key = merged_named_dests.keys().next().cloned().unwrap();
        let last_key = merged_named_dests.keys().next_back().cloned().unwrap();
        let mut names_arr: Vec<Object> = Vec::with_capacity(merged_named_dests.len() * 2);
        for (k, v) in merged_named_dests {
            names_arr.push(Object::String(k, StringFormat::Literal));
            names_arr.push(v);
        }
        let dests_tree_id: ObjectId = (max_id, 0);
        max_id += 1;
        let mut dests_tree = Dictionary::new();
        dests_tree.set("Names", Object::Array(names_arr));
        dests_tree.set(
            "Limits",
            Object::Array(vec![
                Object::String(first_key, StringFormat::Literal),
                Object::String(last_key, StringFormat::Literal),
            ]),
        );
        combined_doc
            .objects
            .insert(dests_tree_id, Object::Dictionary(dests_tree));

        let names_id: ObjectId = (max_id, 0);
        max_id += 1;
        let mut names_dict = Dictionary::new();
        names_dict.set("Dests", dests_tree_id);
        combined_doc
            .objects
            .insert(names_id, Object::Dictionary(names_dict));
        catalog_dict.set("Names", names_id);
    }

    // Consolidated /AcroForm
    if merged_acroform.has_fields() {
        let acro_id: ObjectId = (max_id, 0);
        combined_doc.objects.insert(
            acro_id,
            Object::Dictionary(merged_acroform.into_dictionary()),
        );
        catalog_dict.set("AcroForm", acro_id);
    }

    combined_doc
        .objects
        .insert(catalog_id, Object::Dictionary(catalog_dict));
    combined_doc.trailer.set("Root", catalog_id);
    if !removed_ids.is_empty() {
        for id in &removed_ids {
            combined_doc.objects.remove(id);
        }
        let ids: Vec<ObjectId> = combined_doc.objects.keys().copied().collect();
        for id in ids {
            if let Some(mut object) = combined_doc.objects.remove(&id) {
                scrub_removed_refs(&combined_doc, &mut object, &removed_ids);
                combined_doc.objects.insert(id, object);
            }
        }
    }
    // Drop anything no longer reachable, such as content of excluded pages
    combined_doc.prune_objects();
    combined_doc.max_id = combined_doc.objects.len() as u32;

    combined_doc.renumber_objects();
    combined_doc.adjust_zero_pages();

    Ok((combined_doc, total_page_count))
}

/// Reads a list of PDF files, merges them, and saves to the output path.
pub fn merge_pdf_files<F>(
    pdf_paths: &[PathBuf],
    output_path: &Path,
    on_progress: F,
) -> Result<(u32, u64), String>
where
    F: FnMut(usize, usize, &str),
{
    let inputs: Vec<(PathBuf, Option<String>)> =
        pdf_paths.iter().map(|p| (p.clone(), None)).collect();
    merge_pdf_files_with_options(&inputs, output_path, None, on_progress).map_err(|e| e.to_string())
}

/// Reads PDF files with optional page ranges and cooperative cancellation, merges, and saves.
pub fn merge_pdf_files_with_options<F>(
    inputs: &[(PathBuf, Option<String>)],
    output_path: &Path,
    cancel_flag: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<(u32, u64), MergeError>
where
    F: FnMut(usize, usize, &str),
{
    if inputs.is_empty() {
        return Err(MergeError::Failed(
            "No input PDF files provided.".to_string(),
        ));
    }

    let total = inputs.len();
    let mut loaded_docs: Vec<MergeInput> = Vec::with_capacity(total);

    for (index, (path, page_range)) in inputs.iter().enumerate() {
        if is_cancelled(cancel_flag) {
            return Err(MergeError::Cancelled);
        }

        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("document.pdf");

        on_progress(index, total, &format!("Reading {}...", file_name));

        if !path.exists() {
            return Err(MergeError::Failed(format!(
                "File does not exist: {}",
                path.display()
            )));
        }

        let doc = Document::load(path).map_err(|e| {
            MergeError::Failed(format!(
                "Failed to read PDF '{}': {}. The file may be invalid, password-protected, or corrupted.",
                file_name, e
            ))
        })?;

        if doc.is_encrypted() {
            return Err(MergeError::Failed(format!(
                "'{file_name}' is encrypted or password-protected and cannot be merged. Remove the password and try again."
            )));
        }

        loaded_docs.push(MergeInput {
            title: file_name.to_string(),
            doc,
            page_range: page_range.clone(),
        });
    }

    if is_cancelled(cancel_flag) {
        return Err(MergeError::Cancelled);
    }

    on_progress(total, total, "Combining pages...");

    let (mut merged_doc, page_count) = merge_documents_with_options(loaded_docs, cancel_flag)?;

    if is_cancelled(cancel_flag) {
        return Err(MergeError::Cancelled);
    }

    on_progress(total, total, "Saving output PDF...");

    // Ensure parent directory exists
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            MergeError::Failed(format!(
                "Failed to create output directory '{}': {}",
                parent.display(),
                e
            ))
        })?;
    }

    merged_doc.save(output_path).map_err(|e| {
        MergeError::Failed(format!(
            "Failed to save merged PDF to '{}': {}",
            output_path.display(),
            e
        ))
    })?;

    let file_size = std::fs::metadata(output_path).map(|m| m.len()).unwrap_or(0);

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
            .prefix("deckbind_test_")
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

    fn make_two_page_pdf(t1: &str, t2: &str) -> (Document, ObjectId, ObjectId, ObjectId) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let mut page_ids = Vec::new();
        for text in [t1, t2] {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 18.into()]),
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
            page_ids.push(page_id);
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_ids[0].into(), page_ids[1].into()],
                "Count" => 2,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        (doc, catalog_id, page_ids[0], page_ids[1])
    }

    fn outline_children_ids(doc: &Document, parent_id: ObjectId) -> Vec<ObjectId> {
        let mut out = Vec::new();
        let Ok(parent) = doc.get_dictionary(parent_id) else {
            return out;
        };
        let Ok(mut cur) = parent.get(b"First").and_then(Object::as_reference) else {
            return out;
        };
        let mut visited = HashSet::new();
        while visited.insert(cur) {
            out.push(cur);
            match doc
                .get_dictionary(cur)
                .ok()
                .and_then(|d| d.get(b"Next").ok())
                .and_then(|o| o.as_reference().ok())
            {
                Some(next) => cur = next,
                None => break,
            }
        }
        out
    }

    fn outline_title_string(doc: &Document, item_id: ObjectId) -> String {
        let dict = doc.get_dictionary(item_id).expect("outline dict");
        let bytes = dict
            .get(b"Title")
            .expect("outline title")
            .as_str()
            .expect("title bytes");
        if bytes.starts_with(&[0xFE, 0xFF]) {
            let units: Vec<u16> = bytes[2..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(bytes).to_string()
        }
    }

    fn outline_target_page(doc: &Document, item_id: ObjectId) -> Option<ObjectId> {
        let dict = doc.get_dictionary(item_id).ok()?;
        let dest = if let Ok(d) = dict.get(b"Dest") {
            doc.dereference(d).ok()?.1
        } else {
            let a = dict.get_deref(b"A", doc).ok()?.as_dict().ok()?;
            doc.dereference(a.get(b"D").ok()?).ok()?.1
        };
        dest.as_array().ok()?.first()?.as_reference().ok()
    }

    #[test]
    fn test_merge_preserves_nested_bookmarks() {
        // Doc 1: Chapter 1 (page 1) -> Section 1.1 (page 2)
        let (mut doc1, cat1, p1_1, p1_2) = make_two_page_pdf("D1P1", "D1P2");
        let outlines1 = doc1.new_object_id();
        let ch1 = doc1.new_object_id();
        let sec1 = doc1.new_object_id();
        doc1.objects.insert(
            sec1,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Section 1.1"),
                "Parent" => ch1,
                "Dest" => vec![p1_2.into(), Object::Name(b"Fit".to_vec())],
            }),
        );
        doc1.objects.insert(
            ch1,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Chapter 1"),
                "Parent" => outlines1,
                "First" => sec1,
                "Last" => sec1,
                "Count" => 1,
                "Dest" => vec![p1_1.into(), Object::Name(b"Fit".to_vec())],
            }),
        );
        doc1.objects.insert(
            outlines1,
            Object::Dictionary(dictionary! {
                "Type" => "Outlines",
                "First" => ch1,
                "Last" => ch1,
                "Count" => 2,
            }),
        );
        doc1.get_dictionary_mut(cat1)
            .unwrap()
            .set("Outlines", outlines1);

        // Doc 2: Chapter 2 (page 2) via /A << /S /GoTo /D [page2 /Fit] >>
        let (mut doc2, cat2, _p2_1, p2_2) = make_two_page_pdf("D2P1", "D2P2");
        let outlines2 = doc2.new_object_id();
        let ch2 = doc2.new_object_id();
        doc2.objects.insert(
            ch2,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Chapter 2"),
                "Parent" => outlines2,
                "A" => dictionary! {
                    "S" => "GoTo",
                    "D" => vec![p2_2.into(), Object::Name(b"Fit".to_vec())],
                },
            }),
        );
        doc2.objects.insert(
            outlines2,
            Object::Dictionary(dictionary! {
                "Type" => "Outlines",
                "First" => ch2,
                "Last" => ch2,
                "Count" => 1,
            }),
        );
        doc2.get_dictionary_mut(cat2)
            .unwrap()
            .set("Outlines", outlines2);

        let (mut merged, total) = merge_documents(vec![
            ("Doc1.pdf".to_string(), doc1),
            ("Doc2.pdf".to_string(), doc2),
        ])
        .expect("merge failed");
        assert_eq!(total, 4);

        let mut buf = Vec::new();
        merged.save_to(&mut buf).expect("save merged");
        let reopened = Document::load_mem(&buf).expect("reload merged");
        let pages = reopened.get_pages();
        assert_eq!(pages.len(), 4);

        let outlines_id = reopened
            .catalog()
            .expect("catalog")
            .get(b"Outlines")
            .expect("Outlines")
            .as_reference()
            .expect("Outlines ref");
        let top = outline_children_ids(&reopened, outlines_id);
        assert_eq!(top.len(), 2, "expected 2 top-level document bookmarks");
        assert_eq!(outline_title_string(&reopened, top[0]), "Doc1.pdf");
        assert_eq!(outline_title_string(&reopened, top[1]), "Doc2.pdf");
        assert_eq!(outline_target_page(&reopened, top[0]), Some(pages[&1]));
        assert_eq!(outline_target_page(&reopened, top[1]), Some(pages[&3]));

        let d1_kids = outline_children_ids(&reopened, top[0]);
        assert_eq!(d1_kids.len(), 1, "Doc1 should nest Chapter 1");
        assert_eq!(outline_title_string(&reopened, d1_kids[0]), "Chapter 1");
        assert_eq!(outline_target_page(&reopened, d1_kids[0]), Some(pages[&1]));

        let ch1_kids = outline_children_ids(&reopened, d1_kids[0]);
        assert_eq!(ch1_kids.len(), 1, "Chapter 1 should nest Section 1.1");
        assert_eq!(outline_title_string(&reopened, ch1_kids[0]), "Section 1.1");
        assert_eq!(outline_target_page(&reopened, ch1_kids[0]), Some(pages[&2]));

        let d2_kids = outline_children_ids(&reopened, top[1]);
        assert_eq!(d2_kids.len(), 1, "Doc2 should nest Chapter 2");
        assert_eq!(outline_title_string(&reopened, d2_kids[0]), "Chapter 2");
        assert_eq!(outline_target_page(&reopened, d2_kids[0]), Some(pages[&4]));
    }

    #[test]
    fn test_merge_preserves_links_and_deduplicates_named_destinations() {
        // Doc 1: direct link + GoTo named dest "intro" in /Names -> /Dests
        let (mut doc1, cat1, p1_1, p1_2) = make_two_page_pdf("D1P1", "D1P2");
        let direct1 = doc1.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => vec![0.into(), 0.into(), 100.into(), 20.into()],
            "Dest" => vec![p1_2.into(), Object::Name(b"Fit".to_vec())],
        });
        let named1 = doc1.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => vec![0.into(), 30.into(), 100.into(), 50.into()],
            "A" => dictionary! {
                "S" => "GoTo",
                "D" => Object::string_literal("intro"),
            },
        });
        doc1.get_dictionary_mut(p1_1)
            .unwrap()
            .set("Annots", vec![direct1.into(), named1.into()]);
        let dests_tree1 = doc1.add_object(dictionary! {
            "Names" => vec![
                Object::string_literal("intro"),
                vec![p1_2.into(), Object::Name(b"Fit".to_vec())].into(),
            ],
        });
        let names1 = doc1.add_object(dictionary! { "Dests" => dests_tree1 });
        doc1.get_dictionary_mut(cat1).unwrap().set("Names", names1);

        // Doc 2: PDF 1.1 /Dest /intro + GoTo /D (intro) + catalog /Dests << /intro [p2_2 /Fit] >>
        let (mut doc2, cat2, p2_1, p2_2) = make_two_page_pdf("D2P1", "D2P2");
        let pdf11_link = doc2.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => vec![0.into(), 0.into(), 100.into(), 20.into()],
            "Dest" => Object::Name(b"intro".to_vec()),
        });
        let goto2 = doc2.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => vec![0.into(), 30.into(), 100.into(), 50.into()],
            "A" => dictionary! {
                "S" => "GoTo",
                "D" => Object::string_literal("intro"),
            },
        });
        doc2.get_dictionary_mut(p2_1)
            .unwrap()
            .set("Annots", vec![pdf11_link.into(), goto2.into()]);
        let dests2 = doc2.add_object(dictionary! {
            "intro" => vec![p2_2.into(), Object::Name(b"Fit".to_vec())],
        });
        doc2.get_dictionary_mut(cat2).unwrap().set("Dests", dests2);

        let (mut merged, total) = merge_documents(vec![
            ("Doc1.pdf".to_string(), doc1),
            ("Doc2.pdf".to_string(), doc2),
        ])
        .expect("merge failed");
        assert_eq!(total, 4);

        let mut buf = Vec::new();
        merged.save_to(&mut buf).expect("save merged");
        let reopened = Document::load_mem(&buf).expect("reload merged");
        let pages = reopened.get_pages();

        let catalog = reopened.catalog().expect("catalog");
        let names = catalog
            .get_deref(b"Names", &reopened)
            .expect("Names")
            .as_dict()
            .expect("Names dict");
        let dests_tree = names
            .get_deref(b"Dests", &reopened)
            .expect("Names/Dests")
            .as_dict()
            .expect("Dests tree");
        let names_arr = dests_tree
            .get(b"Names")
            .expect("Dests /Names array")
            .as_array()
            .expect("array");
        let mut named_map: BTreeMap<Vec<u8>, ObjectId> = BTreeMap::new();
        for [k_obj, v_obj] in names_arr.as_chunks::<2>().0 {
            let k = k_obj.as_str().expect("dest key bytes").to_vec();
            let v = reopened
                .dereference(v_obj)
                .expect("dest val")
                .1
                .as_array()
                .expect("dest array");
            named_map.insert(k, v[0].as_reference().expect("dest page ref"));
        }
        assert_eq!(named_map.len(), 2, "expected 2 distinct named destinations");

        assert_eq!(named_map.get(b"intro".as_slice()).copied(), Some(pages[&2]));
        let d2_key = named_map
            .keys()
            .find(|k| k.as_slice() != b"intro")
            .expect("disambiguated key for Doc2")
            .clone();
        assert_eq!(named_map.get(&d2_key).copied(), Some(pages[&4]));

        // Check page 1 links (Doc 1)
        let p1_annots = reopened
            .get_dictionary(pages[&1])
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        let a1_direct = reopened
            .get_dictionary(p1_annots[0].as_reference().unwrap())
            .unwrap();
        assert_eq!(
            a1_direct.get(b"Dest").unwrap().as_array().unwrap()[0]
                .as_reference()
                .unwrap(),
            pages[&2]
        );
        let a1_named = reopened
            .get_dictionary(p1_annots[1].as_reference().unwrap())
            .unwrap();
        let a1_d = a1_named
            .get_deref(b"A", &reopened)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"D")
            .unwrap()
            .as_str()
            .unwrap();
        assert_eq!(a1_d, b"intro");

        // Check page 3 links (Doc 2 page 1) both resolve to disambiguated key
        let p3_annots = reopened
            .get_dictionary(pages[&3])
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        let a2_pdf11 = reopened
            .get_dictionary(p3_annots[0].as_reference().unwrap())
            .unwrap();
        assert_eq!(
            a2_pdf11.get(b"Dest").unwrap().as_str().unwrap(),
            d2_key.as_slice()
        );
        let a2_goto = reopened
            .get_dictionary(p3_annots[1].as_reference().unwrap())
            .unwrap();
        let a2_d = a2_goto
            .get_deref(b"A", &reopened)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"D")
            .unwrap()
            .as_str()
            .unwrap();
        assert_eq!(a2_d, d2_key.as_slice());
    }

    #[test]
    fn test_merge_preserves_acroform_and_deduplicates_field_names() {
        let (mut doc1, cat1, p1_1, _) = make_two_page_pdf("Form1", "Form1P2");
        let f1 = doc1.add_object(dictionary! {
            "FT" => "Tx",
            "Subtype" => "Widget",
            "Type" => "Annot",
            "Rect" => vec![50.into(), 500.into(), 200.into(), 520.into()],
            "T" => Object::string_literal("FullName"),
            "V" => Object::string_literal("Alice"),
            "P" => p1_1,
        });
        doc1.get_dictionary_mut(p1_1)
            .unwrap()
            .set("Annots", vec![f1.into()]);
        let helv1 = doc1.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let acro1 = doc1.add_object(dictionary! {
            "Fields" => vec![f1.into()],
            "NeedAppearances" => true,
            "DA" => Object::string_literal("/Helv 12 Tf 0 g"),
            "DR" => dictionary! { "Font" => dictionary! { "Helv" => helv1 } },
        });
        doc1.get_dictionary_mut(cat1)
            .unwrap()
            .set("AcroForm", acro1);

        let (mut doc2, cat2, p2_1, _) = make_two_page_pdf("Form2", "Form2P2");
        let f2_dup = doc2.add_object(dictionary! {
            "FT" => "Tx",
            "Subtype" => "Widget",
            "Type" => "Annot",
            "Rect" => vec![50.into(), 500.into(), 200.into(), 520.into()],
            "T" => Object::string_literal("FullName"),
            "V" => Object::string_literal("Bob"),
            "P" => p2_1,
        });
        let f2_uniq = doc2.add_object(dictionary! {
            "FT" => "Tx",
            "Subtype" => "Widget",
            "Type" => "Annot",
            "Rect" => vec![50.into(), 460.into(), 200.into(), 480.into()],
            "T" => Object::string_literal("Department"),
            "V" => Object::string_literal("Engineering"),
            "P" => p2_1,
        });
        doc2.get_dictionary_mut(p2_1)
            .unwrap()
            .set("Annots", vec![f2_dup.into(), f2_uniq.into()]);
        let acro2 = doc2.add_object(dictionary! {
            "Fields" => vec![f2_dup.into(), f2_uniq.into()],
        });
        doc2.get_dictionary_mut(cat2)
            .unwrap()
            .set("AcroForm", acro2);

        let (mut merged, _) = merge_documents(vec![
            ("Form1.pdf".to_string(), doc1),
            ("Form2.pdf".to_string(), doc2),
        ])
        .expect("merge failed");

        let mut buf = Vec::new();
        merged.save_to(&mut buf).expect("save merged");
        let reopened = Document::load_mem(&buf).expect("reload merged");

        let acro = reopened
            .catalog()
            .expect("catalog")
            .get_deref(b"AcroForm", &reopened)
            .expect("AcroForm must be preserved")
            .as_dict()
            .expect("AcroForm dict");
        assert_eq!(
            acro.get(b"NeedAppearances").and_then(Object::as_bool).ok(),
            Some(true)
        );
        assert!(
            acro.get_deref(b"DR", &reopened)
                .ok()
                .and_then(|o| o.as_dict().ok())
                .and_then(|d| d.get_deref(b"Font", &reopened).ok())
                .is_some(),
            "AcroForm /DR /Font must be preserved"
        );

        let fields = acro
            .get(b"Fields")
            .expect("Fields")
            .as_array()
            .expect("Fields array");
        assert_eq!(fields.len(), 3, "expected 3 root AcroForm fields");

        let mut names = HashSet::new();
        let mut values = HashSet::new();
        for fref in fields {
            let fid = fref.as_reference().expect("field ref");
            let fd = reopened.get_dictionary(fid).expect("field dict");
            let name = fd
                .get(b"T")
                .expect("field /T")
                .as_str()
                .expect("T bytes")
                .to_vec();
            let val = fd
                .get(b"V")
                .expect("field /V")
                .as_str()
                .expect("V bytes")
                .to_vec();
            assert!(
                names.insert(name.clone()),
                "duplicate field name remained: {}",
                String::from_utf8_lossy(&name)
            );
            values.insert(String::from_utf8_lossy(&val).to_string());
        }
        assert_eq!(values.len(), 3);
        assert!(values.contains("Alice"));
        assert!(values.contains("Bob"));
        assert!(values.contains("Engineering"));
    }

    fn make_encrypted_pdf(text: &str, user_pw: &str, owner_pw: &str) -> Document {
        use lopdf::encryption::{EncryptionState, EncryptionVersion, Permissions};

        let mut doc = make_test_pdf(text);
        doc.trailer.set(
            "ID",
            vec![
                Object::string_literal("0123456789abcdef"),
                Object::string_literal("0123456789abcdef"),
            ],
        );
        let state = EncryptionState::try_from(EncryptionVersion::V1 {
            document: &doc,
            owner_password: owner_pw,
            user_password: user_pw,
            permissions: Permissions::default(),
        })
        .expect("build encryption state");
        doc.encrypt(&state).expect("encrypt pdf");
        doc
    }

    #[test]
    fn test_merge_encrypted_pdfs() {
        let dir = tempfile::Builder::new()
            .prefix("deckbind_encrypted_test_")
            .tempdir()
            .expect("create temp dir");

        let plain = dir.path().join("plain.pdf");
        let locked = dir.path().join("locked.pdf");
        let owner_only = dir.path().join("owner_only.pdf");

        make_test_pdf("PLAIN_TEXT")
            .save(&plain)
            .expect("save plain");
        make_encrypted_pdf("LOCKED_TEXT", "secret", "owner")
            .save(&locked)
            .expect("save locked");
        make_encrypted_pdf("OWNER_ONLY_TEXT", "", "owner")
            .save(&owner_only)
            .expect("save owner_only");

        let locked_bytes_before = std::fs::read(&locked).expect("read locked bytes");

        let out1 = dir.path().join("out1.pdf");
        let err1 = merge_pdf_files(&[plain.clone(), locked.clone()], &out1, |_, _, _| {})
            .expect_err("merging user-password-protected PDF must fail");
        assert!(err1.contains("locked.pdf"), "unexpected error: {err1}");
        assert!(
            err1.to_ascii_lowercase().contains("password"),
            "unexpected error: {err1}"
        );
        assert!(!out1.exists(), "output file must not be created on error");
        assert_eq!(
            std::fs::read(&locked).expect("re-read locked bytes"),
            locked_bytes_before,
            "encrypted input file must not be modified"
        );

        let out2 = dir.path().join("out2.pdf");
        let err2 = merge_pdf_files(std::slice::from_ref(&locked), &out2, |_, _, _| {})
            .expect_err("merging locked PDF alone must fail");
        assert!(err2.contains("locked.pdf"), "unexpected error: {err2}");
        assert!(
            err2.to_ascii_lowercase().contains("password"),
            "unexpected error: {err2}"
        );

        let out3 = dir.path().join("out3.pdf");
        let (pages, _) = merge_pdf_files(&[plain, owner_only], &out3, |_, _, _| {})
            .expect("owner-only PDF with empty user password should merge");
        assert_eq!(pages, 2);
        let reopened = Document::load(&out3).expect("load merged owner-only");
        assert_eq!(reopened.get_pages().len(), 2);
        let p1_text = reopened.extract_text(&[1]).unwrap_or_default();
        let p2_text = reopened.extract_text(&[2]).unwrap_or_default();
        assert!(p1_text.contains("PLAIN_TEXT"), "page 1 was: {p1_text}");
        assert!(p2_text.contains("OWNER_ONLY_TEXT"), "page 2 was: {p2_text}");
    }

    #[test]
    fn test_merge_preserves_rotated_pages() {
        // Doc 1: explicit /Rotate 90 and /Rotate 180
        let (mut doc1, _, p1_1, p1_2) = make_two_page_pdf("R90", "R180");
        doc1.get_dictionary_mut(p1_1).unwrap().set("Rotate", 90);
        doc1.get_dictionary_mut(p1_2).unwrap().set("Rotate", 180);

        // Doc 2: inherited /Rotate 270 from /Pages, page 2 overrides with /Rotate 0
        let (mut doc2, _, p2_1, p2_2) = make_two_page_pdf("R270", "R0");
        let pages2_id = doc2
            .get_dictionary(p2_1)
            .unwrap()
            .get(b"Parent")
            .unwrap()
            .as_reference()
            .unwrap();
        doc2.get_dictionary_mut(pages2_id)
            .unwrap()
            .set("Rotate", 270);
        doc2.get_dictionary_mut(p2_2).unwrap().set("Rotate", 0);

        let (mut merged, total) = merge_documents(vec![
            ("Rot1.pdf".to_string(), doc1),
            ("Rot2.pdf".to_string(), doc2),
        ])
        .expect("merge rotated pages");
        assert_eq!(total, 4);

        let mut buf = Vec::new();
        merged.save_to(&mut buf).expect("save merged");
        let reopened = Document::load_mem(&buf).expect("reload merged");
        let pages = reopened.get_pages();
        let rotations: Vec<i64> = (1u32..=4)
            .map(|n| {
                reopened
                    .get_dictionary(pages[&n])
                    .unwrap()
                    .get(b"Rotate")
                    .expect("Rotate must be preserved")
                    .as_i64()
                    .expect("Rotate integer")
            })
            .collect();
        assert_eq!(rotations, vec![90, 180, 270, 0]);
    }

    #[test]
    fn test_merge_preserves_mixed_page_sizes() {
        let mut doc1 = Document::with_version("1.5");
        let pages1_id = doc1.new_object_id();
        let p_a4 = doc1.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages1_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        let p_letter = doc1.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages1_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        doc1.objects.insert(
            pages1_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![p_a4.into(), p_letter.into()],
                "Count" => 2,
            }),
        );
        let cat1 = doc1.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages1_id });
        doc1.trailer.set("Root", cat1);

        let mut doc2 = Document::with_version("1.5");
        let pages2_id = doc2.new_object_id();
        let p_land = doc2.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages2_id,
            "MediaBox" => vec![0.into(), 0.into(), 842.into(), 595.into()],
        });
        let p_tabloid_inherited = doc2.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages2_id,
        });
        doc2.objects.insert(
            pages2_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![p_land.into(), p_tabloid_inherited.into()],
                "Count" => 2,
                "MediaBox" => vec![0.into(), 0.into(), 792.into(), 1224.into()],
            }),
        );
        let cat2 = doc2.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages2_id });
        doc2.trailer.set("Root", cat2);

        let (mut merged, total) = merge_documents(vec![
            ("Sizes1.pdf".to_string(), doc1),
            ("Sizes2.pdf".to_string(), doc2),
        ])
        .expect("merge mixed sizes");
        assert_eq!(total, 4);

        let mut buf = Vec::new();
        merged.save_to(&mut buf).expect("save merged");
        let reopened = Document::load_mem(&buf).expect("reload merged");
        let pages = reopened.get_pages();
        let boxes: Vec<Vec<i64>> = (1u32..=4)
            .map(|n| {
                reopened
                    .get_dictionary(pages[&n])
                    .unwrap()
                    .get(b"MediaBox")
                    .expect("MediaBox")
                    .as_array()
                    .expect("MediaBox array")
                    .iter()
                    .map(|o| o.as_i64().expect("coord"))
                    .collect()
            })
            .collect();
        assert_eq!(
            boxes,
            vec![
                vec![0, 0, 595, 842],
                vec![0, 0, 612, 792],
                vec![0, 0, 842, 595],
                vec![0, 0, 792, 1224],
            ]
        );
    }

    #[test]
    fn test_merge_large_document_set_and_input_immutability() {
        let dir = tempfile::Builder::new()
            .prefix("deckbind_large_test_")
            .tempdir()
            .expect("create temp dir");

        let mut paths = Vec::new();
        for doc_num in 1..=25u32 {
            let mut doc = Document::with_version("1.5");
            let pages_id = doc.new_object_id();
            let font_id = doc.add_object(dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => "Helvetica",
            });
            let resources_id = doc.add_object(dictionary! {
                "Font" => dictionary! { "F1" => font_id },
            });
            let mut page_ids = Vec::new();
            for page_num in 1..=4u32 {
                let marker = format!("DOC_{doc_num:02}_PAGE_{page_num}");
                let content = Content {
                    operations: vec![
                        Operation::new("BT", vec![]),
                        Operation::new("Tf", vec!["F1".into(), 14.into()]),
                        Operation::new("Td", vec![50.into(), 700.into()]),
                        Operation::new("Tj", vec![Object::string_literal(marker)]),
                        Operation::new("ET", vec![]),
                    ],
                };
                let cid = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
                let pid = doc.add_object(dictionary! {
                    "Type" => "Page",
                    "Parent" => pages_id,
                    "Contents" => cid,
                    "Resources" => resources_id,
                    "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                });
                page_ids.push(pid);
            }
            doc.objects.insert(
                pages_id,
                Object::Dictionary(dictionary! {
                    "Type" => "Pages",
                    "Kids" => page_ids.iter().map(|id| (*id).into()).collect::<Vec<Object>>(),
                    "Count" => 4,
                }),
            );
            let outlines_id = doc.new_object_id();
            let bm_id = doc.add_object(dictionary! {
                "Title" => Object::string_literal(format!("Bookmark {doc_num}")),
                "Parent" => outlines_id,
                "Dest" => vec![page_ids[0].into(), Object::Name(b"Fit".to_vec())],
            });
            doc.objects.insert(
                outlines_id,
                Object::Dictionary(dictionary! {
                    "Type" => "Outlines",
                    "First" => bm_id,
                    "Last" => bm_id,
                    "Count" => 1,
                }),
            );
            let cat_id = doc.add_object(dictionary! {
                "Type" => "Catalog",
                "Pages" => pages_id,
                "Outlines" => outlines_id,
            });
            doc.trailer.set("Root", cat_id);

            let path = dir.path().join(format!("doc_{doc_num:02}.pdf"));
            doc.save(&path).expect("save doc");
            paths.push(path);
        }

        let first_before = std::fs::read(&paths[0]).expect("read first");
        let last_before = std::fs::read(&paths[24]).expect("read last");
        let out = dir.path().join("merged_100.pdf");

        let (total_pages, file_size) =
            merge_pdf_files(&paths, &out, |_, _, _| {}).expect("merge 25x4 pdfs");
        assert_eq!(total_pages, 100);
        assert!(file_size > 0);

        let reopened = Document::load(&out).expect("reload large merged pdf");
        assert_eq!(reopened.get_pages().len(), 100);

        let t1 = reopened.extract_text(&[1]).unwrap_or_default();
        let t50 = reopened.extract_text(&[50]).unwrap_or_default();
        let t100 = reopened.extract_text(&[100]).unwrap_or_default();
        assert!(t1.contains("DOC_01_PAGE_1"), "page 1 was: {t1}");
        assert!(t50.contains("DOC_13_PAGE_2"), "page 50 was: {t50}");
        assert!(t100.contains("DOC_25_PAGE_4"), "page 100 was: {t100}");

        let outlines_id = reopened
            .catalog()
            .expect("catalog")
            .get(b"Outlines")
            .expect("Outlines")
            .as_reference()
            .expect("Outlines ref");
        let top = outline_children_ids(&reopened, outlines_id);
        assert_eq!(top.len(), 25, "expected 25 top-level document bookmarks");

        assert_eq!(
            std::fs::read(&paths[0]).expect("re-read first"),
            first_before
        );
        assert_eq!(
            std::fs::read(&paths[24]).expect("re-read last"),
            last_before
        );
    }

    fn make_multi_page_pdf(prefix: &str, count: u32) -> (Document, Vec<ObjectId>, ObjectId) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let mut page_ids = Vec::new();
        for n in 1..=count {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 18.into()]),
                    Operation::new("Td", vec![50.into(), 700.into()]),
                    Operation::new("Tj", vec![Object::string_literal(format!("{prefix}_P{n}"))]),
                    Operation::new("ET", vec![]),
                ],
            };
            let cid = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let pid = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "Contents" => cid,
                "Resources" => resources_id,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            });
            page_ids.push(pid);
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => page_ids.iter().map(|id| (*id).into()).collect::<Vec<Object>>(),
                "Count" => count,
            }),
        );
        let cat_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", cat_id);
        (doc, page_ids, cat_id)
    }

    #[test]
    fn test_merge_with_page_ranges() {
        let (mut d1, p1_ids, cat1) = make_multi_page_pdf("A", 5);
        // Add bookmark pointing to excluded page 3 with a child on kept page 5
        let outlines1 = d1.new_object_id();
        let bm_p3 = d1.new_object_id();
        let bm_p5 = d1.new_object_id();
        d1.objects.insert(
            bm_p5,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Keep P5"),
                "Parent" => bm_p3,
                "Dest" => vec![p1_ids[4].into(), Object::Name(b"Fit".to_vec())],
            }),
        );
        d1.objects.insert(
            bm_p3,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Drop P3"),
                "Parent" => outlines1,
                "First" => bm_p5,
                "Last" => bm_p5,
                "Count" => 1,
                "Dest" => vec![p1_ids[2].into(), Object::Name(b"Fit".to_vec())],
            }),
        );
        d1.objects.insert(
            outlines1,
            Object::Dictionary(dictionary! {
                "Type" => "Outlines",
                "First" => bm_p3,
                "Last" => bm_p3,
                "Count" => 2,
            }),
        );
        d1.get_dictionary_mut(cat1)
            .unwrap()
            .set("Outlines", outlines1);

        let (d2, _, _) = make_multi_page_pdf("B", 3);

        let (mut merged, total) = merge_documents_with_options(
            vec![
                MergeInput {
                    title: "A.pdf".to_string(),
                    doc: d1,
                    page_range: Some("1-2,5".to_string()),
                },
                MergeInput {
                    title: "B.pdf".to_string(),
                    doc: d2,
                    page_range: Some("2".to_string()),
                },
            ],
            None,
        )
        .expect("page range merge");
        assert_eq!(total, 4);

        let mut buf = Vec::new();
        merged.save_to(&mut buf).expect("save merged");
        let reopened = Document::load_mem(&buf).expect("reload merged");
        let texts: Vec<String> = (1..=4)
            .map(|n| reopened.extract_text(&[n]).unwrap_or_default())
            .collect();
        assert!(texts[0].contains("A_P1"), "p1: {}", texts[0]);
        assert!(texts[1].contains("A_P2"), "p2: {}", texts[1]);
        assert!(texts[2].contains("A_P5"), "p3: {}", texts[2]);
        assert!(texts[3].contains("B_P2"), "p4: {}", texts[3]);

        // Surviving child bookmark promoted under A.pdf
        let outlines_id = reopened
            .catalog()
            .unwrap()
            .get(b"Outlines")
            .unwrap()
            .as_reference()
            .unwrap();
        let top = outline_children_ids(&reopened, outlines_id);
        let a_kids = outline_children_ids(&reopened, top[0]);
        assert_eq!(a_kids.len(), 1);
        assert_eq!(outline_title_string(&reopened, a_kids[0]), "Keep P5");
        assert_eq!(
            outline_target_page(&reopened, a_kids[0]),
            Some(reopened.get_pages()[&3])
        );

        // Out-of-range specification returns clean error
        let (d_bad, _, _) = make_multi_page_pdf("C", 3);
        let err = merge_documents_with_options(
            vec![MergeInput {
                title: "C.pdf".to_string(),
                doc: d_bad,
                page_range: Some("1-9".to_string()),
            }],
            None,
        )
        .expect_err("out-of-range must fail");
        assert!(matches!(err, MergeError::Failed(ref msg) if msg.contains("C.pdf")));
    }

    #[test]
    fn test_merge_respects_cancel_flag() {
        let dir = tempfile::Builder::new()
            .prefix("deckbind_cancel_test_")
            .tempdir()
            .expect("create temp dir");
        let p1 = dir.path().join("one.pdf");
        let out = dir.path().join("should_not_exist.pdf");
        make_test_pdf("One").save(&p1).expect("save one");

        let cancel = AtomicBool::new(true);
        let res = merge_pdf_files_with_options(&[(p1, None)], &out, Some(&cancel), |_, _, _| {});
        assert!(matches!(res, Err(MergeError::Cancelled)));
        assert!(!out.exists(), "cancelled merge must not create output file");
    }
}
