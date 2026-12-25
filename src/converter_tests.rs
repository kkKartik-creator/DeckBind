use super::*;
use crate::files;
use crate::libreoffice;
use lopdf::Document;
use std::io::Write;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn write_entry(zip: &mut ZipWriter<&mut std::io::Cursor<Vec<u8>>>, name: &str, bytes: &[u8]) {
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(name, opts).expect("start zip entry");
    zip.write_all(bytes).expect("write zip entry");
}

/// Minimal valid RGB PNG encoder (uncompressed DEFLATE store block) so tests need zero extra crates.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in bytes {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn png_chunk(chunk_type: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(chunk_type);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

fn make_solid_png(width: u32, height: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((width * 3 + 1) * height) as usize);
    for _ in 0..height {
        raw.push(0); // filter type 0
        for _ in 0..width {
            raw.extend_from_slice(&[r, g, b]);
        }
    }
    // Wrap raw scanlines in a valid zlib stream with stored DEFLATE block(s)
    let mut zlib = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        zlib.push(if is_last { 0x01 } else { 0x00 });
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &zlib));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    png
}

struct SlideSpec {
    sp_tree_xml: String,
    bg_xml: String,
    extra_rels: Vec<(String, String, String)>, // (rId, type_uri, target)
}

impl SlideSpec {
    fn simple(sp_tree_xml: String) -> Self {
        Self {
            sp_tree_xml,
            bg_xml: String::new(),
            extra_rels: Vec::new(),
        }
    }
}

fn textbox_xml(id: u32, x: i64, y: i64, cx: i64, cy: i64, paragraphs_xml: &str) -> String {
    format!(
        r#"<p:sp>
  <p:nvSpPr>
    <p:cNvPr id="{id}" name="TextBox {id}"/>
    <p:cNvSpPr txBox="1"/>
    <p:nvPr/>
  </p:nvSpPr>
  <p:spPr>
    <a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>
    <a:prstGeom prst="rect"><a:avLst/></a:prstGeom>
    <a:noFill/>
  </p:spPr>
  <p:txBody>
    <a:bodyPr wrap="square"/>
    <a:lstStyle/>
    {paragraphs_xml}
  </p:txBody>
</p:sp>"#
    )
}

fn run_xml(
    text: &str,
    font: &str,
    size_pt: u32,
    bold: bool,
    italic: bool,
    underline: bool,
    hex_rgb: &str,
) -> String {
    let sz = size_pt * 100;
    let b = if bold { "1" } else { "0" };
    let i = if italic { "1" } else { "0" };
    let u = if underline { r#" u="sng""# } else { "" };
    format!(
        r#"<a:r>
  <a:rPr lang="en-US" sz="{sz}" b="{b}" i="{i}"{u}>
    <a:solidFill><a:srgbClr val="{hex_rgb}"/></a:solidFill>
    <a:latin typeface="{font}"/>
  </a:rPr>
  <a:t>{text}</a:t>
</a:r>"#
    )
}

fn build_pptx_bytes(
    slide_cx: i64,
    slide_cy: i64,
    slides: &[SlideSpec],
    extra_parts: &[(&str, &[u8], &str)], // (zip_path, bytes, content_type)
) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut cursor);

    let mut content_type_overrides = String::new();
    let mut pres_sld_ids = String::new();
    let mut pres_rels = String::new();

    for (idx, slide) in slides.iter().enumerate() {
        let n = idx + 1;
        let rid = format!("rId{n}");
        let sld_id = 256 + idx;
        content_type_overrides.push_str(&format!(
            r#"<Override PartName="/ppt/slides/slide{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#
        ));
        pres_sld_ids.push_str(&format!(r#"<p:sldId id="{sld_id}" r:id="{rid}"/>"#));
        pres_rels.push_str(&format!(
            r#"<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{n}.xml"/>"#
        ));

        let slide_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
       xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
       xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
       xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart">
  <p:cSld>
    {bg}
    <p:spTree>
      <p:nvGrpSpPr>
        <p:cNvPr id="1" name=""/>
        <p:cNvGrpSpPr/>
        <p:nvPr/>
      </p:nvGrpSpPr>
      <p:grpSpPr/>
      {sp_tree}
    </p:spTree>
  </p:cSld>
</p:sld>"#,
            bg = slide.bg_xml,
            sp_tree = slide.sp_tree_xml
        );
        write_entry(
            &mut zip,
            &format!("ppt/slides/slide{n}.xml"),
            slide_xml.as_bytes(),
        );

        let mut rels_xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rIdLayout" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>"#,
        );
        for (rel_id, rel_type, target) in &slide.extra_rels {
            rels_xml.push_str(&format!(
                r#"<Relationship Id="{rel_id}" Type="{rel_type}" Target="{target}"/>"#
            ));
        }
        rels_xml.push_str("</Relationships>");
        write_entry(
            &mut zip,
            &format!("ppt/slides/_rels/slide{n}.xml.rels"),
            rels_xml.as_bytes(),
        );
    }

    for (part_path, bytes, content_type) in extra_parts {
        if !content_type.is_empty() {
            content_type_overrides.push_str(&format!(
                r#"<Override PartName="/{part_path}" ContentType="{content_type}"/>"#
            ));
        }
        write_entry(&mut zip, part_path, bytes);
    }

    let layout_rid = format!("rId{}", slides.len() + 1);
    let theme_rid = format!("rId{}", slides.len() + 2);
    pres_rels.push_str(&format!(
        r#"<Relationship Id="{layout_rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
  <Relationship Id="{theme_rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#
    ));

    let content_types = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Default Extension="png" ContentType="image/png"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
  {content_type_overrides}
</Types>"#
    );
    write_entry(&mut zip, "[Content_Types].xml", content_types.as_bytes());

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;
    write_entry(&mut zip, "_rels/.rels", root_rels.as_bytes());

    let pres_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
                xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="{layout_rid}"/></p:sldMasterIdLst>
  <p:sldIdLst>{pres_sld_ids}</p:sldIdLst>
  <p:sldSz cx="{slide_cx}" cy="{slide_cy}" type="screen16x9"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#
    );
    write_entry(&mut zip, "ppt/presentation.xml", pres_xml.as_bytes());

    let pres_rels_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  {pres_rels}
</Relationships>"#
    );
    write_entry(
        &mut zip,
        "ppt/_rels/presentation.xml.rels",
        pres_rels_xml.as_bytes(),
    );

    let theme_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="LiteMerge">
  <a:themeElements>
    <a:clrScheme name="Default">
      <a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2>
      <a:accent1><a:srgbClr val="4F81BD"/></a:accent1><a:accent2><a:srgbClr val="C0504D"/></a:accent2>
      <a:accent3><a:srgbClr val="9BBB59"/></a:accent3><a:accent4><a:srgbClr val="8064A2"/></a:accent4>
      <a:accent5><a:srgbClr val="4BACC6"/></a:accent5><a:accent6><a:srgbClr val="F79646"/></a:accent6>
      <a:hlink><a:srgbClr val="0000FF"/></a:hlink><a:folHlink><a:srgbClr val="800080"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Default">
      <a:majorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Default">
      <a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>
      <a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
      <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>
      <a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst>
    </a:fmtScheme>
  </a:themeElements>
</a:theme>"#;
    write_entry(&mut zip, "ppt/theme/theme1.xml", theme_xml.as_bytes());

    let master_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
             xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
             xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"#;
    write_entry(
        &mut zip,
        "ppt/slideMasters/slideMaster1.xml",
        master_xml.as_bytes(),
    );

    let master_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#;
    write_entry(
        &mut zip,
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        master_rels.as_bytes(),
    );

    let layout_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
             xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"
             xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"
             type="blank">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
</p:sldLayout>"#;
    write_entry(
        &mut zip,
        "ppt/slideLayouts/slideLayout1.xml",
        layout_xml.as_bytes(),
    );

    let layout_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#;
    write_entry(
        &mut zip,
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        layout_rels.as_bytes(),
    );

    zip.finish().expect("finish zip");
    cursor.into_inner()
}

fn page_mediabox_ratio(doc: &Document, page_num: u32) -> f64 {
    let page_id = doc.get_pages()[&page_num];
    let dict = doc.get_dictionary(page_id).expect("page dict");
    let mb = dict
        .get_deref(b"MediaBox", doc)
        .expect("MediaBox")
        .as_array()
        .expect("MediaBox array");
    let num = |o: &lopdf::Object| match o {
        lopdf::Object::Real(v) => *v as f64,
        lopdf::Object::Integer(v) => *v as f64,
        _ => panic!("unexpected MediaBox value: {o:?}"),
    };
    let w = (num(&mb[2]) - num(&mb[0])).abs();
    let h = (num(&mb[3]) - num(&mb[1])).abs();
    w / h
}

fn make_sample_pdf(path: &Path, text: &str) {
    use lopdf::content::{Content, Operation};
    use lopdf::{Object, Stream, dictionary};

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let resources_id = doc.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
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
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    doc.save(path).expect("save sample pdf");
}

#[test]
fn test_pptx_simple_text() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("simple.pptx");
    let slides = [SlideSpec::simple(textbox_xml(
        2,
        600_000,
        800_000,
        8_000_000,
        2_000_000,
        &format!(
            "<a:p>{}</a:p>",
            run_xml(
                "Hello Native PPTX",
                "Arial",
                32,
                true,
                false,
                false,
                "112233"
            )
        ),
    ))];
    std::fs::write(&pptx, build_pptx_bytes(12_192_000, 6_858_000, &slides, &[])).unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("simple text should convert");
    assert_eq!(out.page_count, 1);
    let doc = Document::load(&out.pdf_path).unwrap();
    assert_eq!(doc.get_pages().len(), 1);
    let text = doc.extract_text(&[1]).unwrap_or_default();
    assert!(text.contains("Hello"), "extracted text: {text:?}");
}

#[test]
fn test_pptx_image_heavy() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("images.pptx");
    let img_red = make_solid_png(120, 80, 220, 50, 50);
    let img_blue = make_solid_png(120, 80, 40, 100, 230);
    let img_green = make_solid_png(120, 80, 40, 190, 90);

    let pic_xml = |id: u32, rid: &str, x: i64, y: i64| {
        format!(
            r#"<p:pic>
  <p:nvPicPr><p:cNvPr id="{id}" name="Pic {id}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>
  <p:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>
  <p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="3200000" cy="2100000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
</p:pic>"#
        )
    };

    let rel_img = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
    let slides = [
        SlideSpec {
            sp_tree_xml: format!(
                "{}{}",
                pic_xml(2, "rImg1", 500_000, 500_000),
                pic_xml(3, "rImg2", 4_500_000, 500_000)
            ),
            bg_xml: String::new(),
            extra_rels: vec![
                ("rImg1".into(), rel_img.into(), "../media/image1.png".into()),
                ("rImg2".into(), rel_img.into(), "../media/image2.png".into()),
            ],
        },
        SlideSpec {
            sp_tree_xml: format!(
                "{}{}",
                pic_xml(2, "rImg3", 500_000, 1_000_000),
                pic_xml(3, "rImg1", 5_000_000, 1_000_000)
            ),
            bg_xml: String::new(),
            extra_rels: vec![
                ("rImg3".into(), rel_img.into(), "../media/image3.png".into()),
                ("rImg1".into(), rel_img.into(), "../media/image1.png".into()),
            ],
        },
    ];
    let extras = [
        ("ppt/media/image1.png", img_red.as_slice(), "image/png"),
        ("ppt/media/image2.png", img_blue.as_slice(), "image/png"),
        ("ppt/media/image3.png", img_green.as_slice(), "image/png"),
    ];
    std::fs::write(
        &pptx,
        build_pptx_bytes(12_192_000, 6_858_000, &slides, &extras),
    )
    .unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("image-heavy should convert");
    assert_eq!(out.page_count, 2);
    let size = std::fs::metadata(&out.pdf_path).unwrap().len();
    assert!(size > 500, "PDF unexpectedly small: {size} bytes");
}

#[test]
fn test_pptx_multi_slide_order() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("ordered.pptx");
    let slides: Vec<SlideSpec> = (1..=5)
        .map(|i| {
            SlideSpec::simple(textbox_xml(
                2,
                800_000,
                1_200_000,
                9_000_000,
                2_000_000,
                &format!(
                    "<a:p>{}</a:p>",
                    run_xml(
                        &format!("Slide {i} Marker"),
                        "Arial",
                        28,
                        true,
                        false,
                        false,
                        "000000"
                    )
                ),
            ))
        })
        .collect();
    std::fs::write(&pptx, build_pptx_bytes(12_192_000, 6_858_000, &slides, &[])).unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("multi-slide should convert");
    assert_eq!(out.page_count, 5);
    let doc = Document::load(&out.pdf_path).unwrap();
    assert_eq!(doc.get_pages().len(), 5);
    for i in 1..=5u32 {
        let text = doc.extract_text(&[i]).unwrap_or_default();
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            normalized.contains(&format!("Slide {i} Marker")),
            "page {i} missing expected marker, got: {text:?}"
        );
    }
}

#[test]
fn test_pptx_tables_and_charts() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("tables_charts.pptx");

    let table_xml = r#"<p:graphicFrame>
  <p:nvGraphicFramePr><p:cNvPr id="3" name="Table 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
  <p:xfrm><a:off x="600000" y="900000"/><a:ext cx="8000000" cy="3000000"/></p:xfrm>
  <a:graphic>
    <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table">
      <a:tbl>
        <a:tblGrid><a:gridCol w="4000000"/><a:gridCol w="4000000"/></a:tblGrid>
        <a:tr h="700000">
          <a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1800" b="1"/><a:t>Item</a:t></a:r></a:p></a:txBody><a:tcPr><a:solidFill><a:srgbClr val="D9E2F3"/></a:solidFill></a:tcPr></a:tc>
          <a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1800" b="1"/><a:t>Value</a:t></a:r></a:p></a:txBody><a:tcPr><a:solidFill><a:srgbClr val="D9E2F3"/></a:solidFill></a:tcPr></a:tc>
        </a:tr>
        <a:tr h="700000">
          <a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1600"/><a:t>Alpha</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>
          <a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1600"/><a:t>42</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>
        </a:tr>
      </a:tbl>
    </a:graphicData>
  </a:graphic>
</p:graphicFrame>"#;

    let chart_frame_xml = r#"<p:graphicFrame>
  <p:nvGraphicFramePr><p:cNvPr id="4" name="Chart 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
  <p:xfrm><a:off x="800000" y="900000"/><a:ext cx="9000000" cy="4800000"/></p:xfrm>
  <a:graphic>
    <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
      <c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rChart1"/>
    </a:graphicData>
  </a:graphic>
</p:graphicFrame>"#;

    let chart_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
              xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">
  <c:chart>
    <c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Quarterly Sales</a:t></a:r></a:p></c:rich></c:tx></c:title>
    <c:plotArea>
      <c:barChart>
        <c:barDir val="col"/>
        <c:grouping val="clustered"/>
        <c:ser>
          <c:idx val="0"/><c:order val="0"/>
          <c:tx><c:v>2026</c:v></c:tx>
          <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt></c:strLit></c:cat>
          <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>25</c:v></c:pt></c:numLit></c:val>
        </c:ser>
      </c:barChart>
    </c:plotArea>
  </c:chart>
</c:chartSpace>"#;

    let slides = [
        SlideSpec::simple(table_xml.to_string()),
        SlideSpec {
            sp_tree_xml: chart_frame_xml.to_string(),
            bg_xml: String::new(),
            extra_rels: vec![(
                "rChart1".into(),
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart".into(),
                "../charts/chart1.xml".into(),
            )],
        },
    ];
    let extras = [(
        "ppt/charts/chart1.xml",
        chart_xml.as_slice(),
        "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
    )];
    std::fs::write(
        &pptx,
        build_pptx_bytes(12_192_000, 6_858_000, &slides, &extras),
    )
    .unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("tables & charts should convert");
    println!(
        "tables_and_charts warnings ({}): {:?}",
        out.warnings.len(),
        out.warnings
    );
    assert_eq!(out.page_count, 2);
    let doc = Document::load(&out.pdf_path).unwrap();
    assert_eq!(doc.get_pages().len(), 2);
    let p1_text = doc.extract_text(&[1]).unwrap_or_default();
    assert!(p1_text.contains("Alpha"), "table page text: {p1_text:?}");
}

#[test]
fn test_pptx_different_fonts() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("fonts.pptx");
    let fonts = ["Arial", "Times New Roman", "Courier New", "Calibri"];
    let mut paragraphs = String::new();
    for f in fonts {
        paragraphs.push_str(&format!(
            "<a:p>{}</a:p>",
            run_xml(
                &format!("Sample in {f}"),
                f,
                24,
                false,
                false,
                false,
                "111111"
            )
        ));
    }
    let slides = [SlideSpec::simple(textbox_xml(
        2,
        600_000,
        800_000,
        10_000_000,
        4_500_000,
        &paragraphs,
    ))];
    std::fs::write(&pptx, build_pptx_bytes(12_192_000, 6_858_000, &slides, &[])).unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("different fonts should convert");
    println!(
        "different_fonts warnings ({}): {:?}",
        out.warnings.len(),
        out.warnings
    );
    assert_eq!(out.page_count, 1);
    let doc = Document::load(&out.pdf_path).unwrap();
    assert_eq!(doc.get_pages().len(), 1);
}

#[test]
fn test_pptx_different_slide_dimensions() {
    let dir = tempfile::tempdir().unwrap();

    let wide = dir.path().join("wide_16x9.pptx");
    let std43 = dir.path().join("std_4x3.pptx");
    let slide = [SlideSpec::simple(textbox_xml(
        2,
        500_000,
        500_000,
        5_000_000,
        1_500_000,
        &format!(
            "<a:p>{}</a:p>",
            run_xml("Dimension test", "Arial", 24, false, false, false, "000000")
        ),
    ))];

    std::fs::write(&wide, build_pptx_bytes(12_192_000, 6_858_000, &slide, &[])).unwrap();
    std::fs::write(&std43, build_pptx_bytes(9_144_000, 6_858_000, &slide, &[])).unwrap();

    let wide_out = convert_pptx_native(&wide, &dir.path().join("out_wide")).unwrap();
    let std_out = convert_pptx_native(&std43, &dir.path().join("out_4x3")).unwrap();

    let wide_ratio = page_mediabox_ratio(&Document::load(&wide_out.pdf_path).unwrap(), 1);
    let std_ratio = page_mediabox_ratio(&Document::load(&std_out.pdf_path).unwrap(), 1);
    println!("MediaBox ratios: 16:9={wide_ratio:.3}, 4:3={std_ratio:.3}");
    assert!(
        (wide_ratio - 16.0 / 9.0).abs() < 0.05,
        "expected ~1.778, got {wide_ratio}"
    );
    assert!(
        (std_ratio - 4.0 / 3.0).abs() < 0.05,
        "expected ~1.333, got {std_ratio}"
    );
}

#[test]
fn test_pptx_complex_formatting() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("formatted.pptx");

    let paragraphs = format!(
        r#"<a:p>{}{}</a:p>
<a:p><a:pPr marL="342900" indent="-171450"><a:buChar char="•"/></a:pPr>{}</a:p>
<a:p><a:r><a:rPr lang="en-US" sz="1800" u="sng"><a:solidFill><a:srgbClr val="0055CC"/></a:solidFill><a:hlinkClick r:id="rLink1"/></a:rPr><a:t>Visit Example</a:t></a:r></a:p>"#,
        run_xml("Bold Title ", "Arial", 28, true, false, false, "FFFFFF"),
        run_xml("Italic Accent", "Arial", 22, false, true, true, "FFD166"),
        run_xml(
            "Bullet item one",
            "Arial",
            20,
            false,
            false,
            false,
            "F0F0F0"
        ),
    );
    let shape_xml = r#"<p:sp>
  <p:nvSpPr><p:cNvPr id="3" name="Badge"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
  <p:spPr>
    <a:xfrm><a:off x="600000" y="3800000"/><a:ext cx="3600000" cy="1100000"/></a:xfrm>
    <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
    <a:solidFill><a:srgbClr val="2F81F7"/></a:solidFill>
  </p:spPr>
  <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="2000" b="1"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>Callout Box</a:t></a:r></a:p></p:txBody>
</p:sp>"#;

    let slides = [SlideSpec {
        bg_xml:
            r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="18202C"/></a:solidFill></p:bgPr></p:bg>"#
                .into(),
        sp_tree_xml: format!(
            "{}{}",
            textbox_xml(2, 600_000, 600_000, 10_000_000, 2_800_000, &paragraphs),
            shape_xml
        ),
        extra_rels: vec![(
            "rLink1".into(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink".into(),
            "https://example.com".into(),
        )],
    }];
    std::fs::write(&pptx, build_pptx_bytes(12_192_000, 6_858_000, &slides, &[])).unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("complex formatting should convert");
    assert_eq!(out.page_count, 1);
    let doc = Document::load(&out.pdf_path).unwrap();
    let text = doc.extract_text(&[1]).unwrap_or_default();
    assert!(
        text.contains("Bold Title") || text.contains("Callout"),
        "got: {text:?}"
    );
}

#[test]
fn test_pptx_corrupted() {
    let dir = tempfile::tempdir().unwrap();

    // Case 1: garbage bytes
    let garbage = dir.path().join("garbage.pptx");
    std::fs::write(&garbage, b"this is definitely not a zip or pptx file").unwrap();
    let err1 = convert_pptx_native(&garbage, dir.path()).expect_err("garbage should fail");
    assert!(
        matches!(err1, ConversionError::CorruptedOrParseError(_)),
        "unexpected error: {err1:?}"
    );

    // Case 2: valid zip with malformed slide XML
    let bad_xml = dir.path().join("bad_xml.pptx");
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        write_entry(&mut zip, "[Content_Types].xml", b"<broken xml<<<");
        write_entry(&mut zip, "ppt/slides/slide1.xml", b"<p:sld><unclosed>");
        zip.finish().unwrap();
    }
    std::fs::write(&bad_xml, cursor.into_inner()).unwrap();
    let err2 = convert_pptx_native(&bad_xml, dir.path()).expect_err("malformed xml should fail");
    assert!(
        matches!(err2, ConversionError::CorruptedOrParseError(_)),
        "unexpected error: {err2:?}"
    );
}

#[test]
fn test_pptx_password_protected() {
    let dir = tempfile::tempdir().unwrap();
    let encrypted = dir.path().join("protected.pptx");
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend_from_slice(&[0u8; 504]);
    std::fs::write(&encrypted, bytes).unwrap();

    let err = convert_pptx_native(&encrypted, dir.path()).expect_err("encrypted should fail");
    assert!(
        matches!(err, ConversionError::EncryptedFile(_)),
        "expected EncryptedFile, got: {err:?}"
    );
    assert!(err.to_string().to_lowercase().contains("password"));
}

#[test]
fn test_pptx_large_presentation() {
    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("large_35.pptx");
    let slides: Vec<SlideSpec> = (1..=35)
        .map(|i| {
            let text = format!(
                "<a:p>{}</a:p><a:p>{}</a:p>",
                run_xml(
                    &format!("Section {i} Heading"),
                    "Arial",
                    26,
                    true,
                    false,
                    false,
                    "1F2328"
                ),
                run_xml(
                    &format!("Body content paragraph for slide number {i}."),
                    "Arial",
                    16,
                    false,
                    false,
                    false,
                    "444444"
                ),
            );
            SlideSpec::simple(textbox_xml(
                2, 600_000, 700_000, 10_000_000, 4_000_000, &text,
            ))
        })
        .collect();
    std::fs::write(&pptx, build_pptx_bytes(12_192_000, 6_858_000, &slides, &[])).unwrap();

    let out = convert_pptx_native(&pptx, dir.path()).expect("35-slide deck should convert");
    assert_eq!(out.page_count, 35);
    let doc = Document::load(&out.pdf_path).unwrap();
    assert_eq!(doc.get_pages().len(), 35);
}

#[test]
fn test_pipeline_mixed_pdf_and_pptx_merge() {
    let dir = tempfile::tempdir().unwrap();
    let pdf1 = dir.path().join("intro.pdf");
    let pptx = dir.path().join("deck.pptx");
    let pdf2 = dir.path().join("appendix.pdf");
    let out_path = dir.path().join("combined.pdf");

    make_sample_pdf(&pdf1, "Intro PDF Page");
    make_sample_pdf(&pdf2, "Appendix PDF Page");
    let slides = [
        SlideSpec::simple(textbox_xml(
            2,
            600_000,
            800_000,
            8_000_000,
            2_000_000,
            &format!(
                "<a:p>{}</a:p>",
                run_xml("Deck Slide 1", "Arial", 28, true, false, false, "000000")
            ),
        )),
        SlideSpec::simple(textbox_xml(
            2,
            600_000,
            800_000,
            8_000_000,
            2_000_000,
            &format!(
                "<a:p>{}</a:p>",
                run_xml("Deck Slide 2", "Arial", 28, true, false, false, "000000")
            ),
        )),
    ];
    std::fs::write(&pptx, build_pptx_bytes(12_192_000, 6_858_000, &slides, &[])).unwrap();
    let orig_pptx = std::fs::read(&pptx).unwrap();

    let summary = files::run_merge_pipeline(&[pdf1, pptx.clone(), pdf2], &out_path, |_, _| {})
        .expect("mixed PDF+PPTX merge should succeed");
    assert_eq!(summary.total_pages, 4);
    assert_eq!(summary.output_path, out_path);
    assert_eq!(
        Document::load(&summary.output_path)
            .unwrap()
            .get_pages()
            .len(),
        4
    );
    assert_eq!(
        std::fs::read(&pptx).unwrap(),
        orig_pptx,
        "input PPTX must never be modified"
    );

    // Repeating merge auto-numbers output instead of overwriting
    let summary2 =
        files::run_merge_pipeline(&[dir.path().join("intro.pdf"), pptx], &out_path, |_, _| {})
            .expect("second merge should auto-number");
    assert_eq!(summary2.output_path, dir.path().join("combined (1).pdf"));
    assert_eq!(summary2.total_pages, 3);
}

#[test]
fn test_compare_with_libreoffice_if_available() {
    let Some(soffice) = libreoffice::find_libreoffice_executable() else {
        println!("LibreOffice not installed; skipping side-by-side comparison.");
        return;
    };
    println!(
        "Comparing native office2pdf vs LibreOffice ({})",
        soffice.display()
    );

    let dir = tempfile::tempdir().unwrap();
    let pptx = dir.path().join("compare.pptx");
    let img = make_solid_png(100, 60, 47, 129, 247);
    let slide1 = SlideSpec {
        sp_tree_xml: format!(
            r#"{}<p:pic>
  <p:nvPicPr><p:cNvPr id="3" name="Logo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>
  <p:blipFill><a:blip r:embed="rImg1"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>
  <p:spPr><a:xfrm><a:off x="600000" y="2500000"/><a:ext cx="3000000" cy="1800000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
</p:pic>"#,
            textbox_xml(
                2,
                600_000,
                600_000,
                9_000_000,
                1_500_000,
                &format!(
                    "<a:p>{}</a:p>",
                    run_xml(
                        "Comparison Slide 1",
                        "Arial",
                        30,
                        true,
                        false,
                        false,
                        "111111"
                    )
                ),
            )
        ),
        bg_xml: String::new(),
        extra_rels: vec![(
            "rImg1".into(),
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image".into(),
            "../media/logo.png".into(),
        )],
    };
    let slide2 = SlideSpec::simple(textbox_xml(
        2,
        600_000,
        800_000,
        9_000_000,
        2_000_000,
        &format!(
            "<a:p>{}</a:p>",
            run_xml(
                "Comparison Slide 2",
                "Calibri",
                26,
                false,
                false,
                false,
                "222222"
            )
        ),
    ));
    let extras = [("ppt/media/logo.png", img.as_slice(), "image/png")];
    std::fs::write(
        &pptx,
        build_pptx_bytes(12_192_000, 6_858_000, &[slide1, slide2], &extras),
    )
    .unwrap();

    let native_out =
        convert_pptx_native(&pptx, &dir.path().join("native")).expect("native convert");
    let lo_pdf = libreoffice::convert_presentation_to_pdf(&pptx, &dir.path().join("lo"))
        .expect("lo convert");

    let native_doc = Document::load(&native_out.pdf_path).unwrap();
    let lo_doc = Document::load(&lo_pdf).unwrap();
    let native_size = std::fs::metadata(&native_out.pdf_path).unwrap().len();
    let lo_size = std::fs::metadata(&lo_pdf).unwrap().len();
    let native_ratio = page_mediabox_ratio(&native_doc, 1);
    let lo_ratio = page_mediabox_ratio(&lo_doc, 1);

    println!(
        "native: {} pages, {} bytes, ratio={:.3} | LibreOffice: {} pages, {} bytes, ratio={:.3}",
        native_doc.get_pages().len(),
        native_size,
        native_ratio,
        lo_doc.get_pages().len(),
        lo_size,
        lo_ratio
    );
    assert_eq!(native_doc.get_pages().len(), lo_doc.get_pages().len());
    assert!((native_ratio - lo_ratio).abs() < 0.05);
}
