use deckbind_core::{MergeInput, merge_documents_with_options};
use lopdf::{Document, Object, Stream, dictionary};

#[test]
fn excluded_pages_do_not_leak() {
    let mut d = Document::with_version("1.5");
    let pages = d.new_object_id();
    let ids: Vec<_> = (0..3).map(|_| d.new_object_id()).collect();
    for (i, text) in ["PUBLIC-ONE", "SECRET-SALARY", "PUBLIC-THREE"]
        .iter()
        .enumerate()
    {
        let c = d.add_object(Stream::new(
            dictionary! {},
            format!("BT ({text}) Tj ET").into_bytes(),
        ));
        let mut page = dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => c };
        if i == 0 {
            // a link on page 1 pointing to page 2
            let link = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link",
            "Rect" => vec![0.into(), 0.into(), 9.into(), 9.into()],
            "Dest" => vec![ids[1].into(), "Fit".into()] });
            page.set("Annots", vec![Object::Reference(link)]);
        }
        d.objects.insert(ids[i], Object::Dictionary(page));
    }
    d.objects.insert(
        pages,
        Object::Dictionary(dictionary! { "Type" => "Pages",
        "Kids" => ids.iter().map(|&i| Object::Reference(i)).collect::<Vec<_>>(), "Count" => 3 }),
    );
    let cat = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    d.trailer.set("Root", cat);

    let (mut out, n) = merge_documents_with_options(
        vec![MergeInput {
            title: "a.pdf".into(),
            doc: d,
            page_range: Some("1,3".into()),
        }],
        None,
    )
    .unwrap();
    let mut buf = Vec::new();
    out.save_to(&mut buf).unwrap();
    assert_eq!(n, 2);
    assert!(
        !buf.windows(13).any(|w| w == b"SECRET-SALARY"),
        "removed page text leaked"
    );
    let r = Document::load_mem(&buf).unwrap();
    let p1 = r.get_pages()[&1];
    let annot = r
        .get_dictionary(p1)
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()[0]
        .as_reference()
        .unwrap();
    assert!(
        !r.get_dictionary(annot).unwrap().has(b"Dest"),
        "link to removed page kept"
    );
}
