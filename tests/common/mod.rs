use pdf_writer::{Content, Finish, Pdf, Rect, Ref};
use std::path::Path;

pub(crate) fn write_pdf(path: &Path, pages: usize) {
    let mut doc = Pdf::new();
    let root = Ref::new(2);
    doc.catalog(Ref::new(1)).pages(root);
    let mut content = Content::new();
    for (x, r, g, b) in [(0., 1., 0., 0.), (48., 0., 1., 0.), (96., 0., 0., 1.)] {
        content
            .set_fill_rgb(r, g, b)
            .rect(x, 0., 48., 72.)
            .fill_nonzero();
    }
    content.set_fill_gray(0.);
    for x in (0..144).step_by(3) {
        content.rect(x as f32, 0., 1., 24.).fill_nonzero();
    }
    let stream = Ref::new(3);
    doc.stream(stream, &content.finish());
    let kids: Vec<_> = (0..pages).map(|i| Ref::new(4 + i as i32)).collect();
    for (i, &id) in kids.iter().enumerate() {
        let mut page = doc.page(id);
        page.parent(root)
            .media_box(Rect::new(0., 0., 144., 72. + i as f32))
            .contents(stream);
        page.resources().finish();
    }
    doc.pages(root).kids(kids).count(pages as i32);
    std::fs::write(path, doc.finish()).unwrap();
}
