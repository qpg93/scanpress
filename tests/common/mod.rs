use printpdf::lopdf::{dictionary, Document, Stream};
use std::path::Path;

pub(crate) fn write_pdf(path: &Path, pages: usize) {
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let mut kids = Vec::new();
    for i in 0..pages {
        let mut content = String::from(
            "1 0 0 rg 0 0 48 72 re f 0 1 0 rg 48 0 48 72 re f 0 0 1 rg 96 0 48 72 re f\n",
        );
        for x in (0..144).step_by(3) {
            content.push_str(&format!("0 g {x} 0 1 24 re f\n"));
        }
        let stream = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let height = 72 + i as i64;
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => root, "Resources" => dictionary! {},
            "MediaBox" => vec![0.into(), 0.into(), 144.into(), height.into()],
            "Contents" => stream,
        });
        kids.push(page.into());
    }
    doc.objects.insert(
        root,
        dictionary! {
            "Type" => "Pages", "Count" => pages as i64, "Kids" => kids,
        }
        .into(),
    );
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => root});
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}
