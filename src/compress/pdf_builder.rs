use super::{renderer, CompressionProgressTracker};
use anyhow::Result;
use mupdf::Document;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};

pub(crate) fn build_pdf_bytes(
    document: &Document,
    page_count: u32,
    dpi: u32,
    quality: u8,
    grayscale: bool,
    limit: Option<u64>,
    tracker: &mut CompressionProgressTracker,
) -> Result<Option<Vec<u8>>> {
    let mut pdf = Pdf::new();
    let mut next_id = Ref::new(1);
    let catalog = next_id.bump();
    let pages = next_id.bump();
    pdf.catalog(catalog).pages(pages);
    let mut kids = Vec::new();
    let name = Name(b"Im");

    for index in 0..page_count {
        let jpeg = renderer::render_page_to_jpeg(document, index as i32, dpi, quality, grayscale)?;
        let (width, height) = (jpeg.page_width_pt, jpeg.page_height_pt);
        let page_id = next_id.bump();
        let image_id = next_id.bump();
        let content_id = next_id.bump();
        kids.push(page_id);

        let mut page = pdf.page(page_id);
        page.parent(pages)
            .media_box(Rect::new(0.0, 0.0, width, height))
            .contents(content_id);
        page.resources().x_objects().pair(name, image_id);
        page.finish();

        let mut image = pdf.image_xobject(image_id, &jpeg.bytes);
        image.filter(Filter::DctDecode);
        image
            .width(i32::from(jpeg.width))
            .height(i32::from(jpeg.height));
        image.bits_per_component(8).interpolate(true);
        if grayscale {
            image.color_space().device_gray();
        } else {
            image.color_space().device_rgb();
        }
        image.finish();

        let mut content = Content::new();
        content.transform([width, 0.0, 0.0, height, 0.0, 0.0]);
        content.x_object(name);
        pdf.stream(content_id, &content.finish());

        tracker.advance(&format!("Rendered page {} / {page_count}", index + 1));
        if limit.is_some_and(|budget| pdf.len() as u64 > budget) {
            tracker.skip(page_count - index - 1);
            return Ok(None);
        }
    }
    pdf.pages(pages).kids(kids).count(page_count as i32);
    Ok(Some(pdf.finish()))
}
