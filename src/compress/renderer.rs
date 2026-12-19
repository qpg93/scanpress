use anyhow::{ensure, Context, Result};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use mupdf::{Colorspace, Document, Matrix};

const MAX_PAGE_PIXELS: u64 = 100_000_000;

pub(crate) struct EncodedJpeg {
    pub bytes: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub page_width_pt: f32,
    pub page_height_pt: f32,
}

fn grayscale_in_place(rgb: &mut [u8]) -> &[u8] {
    let pixels = rgb.len() / 3;
    for i in 0..pixels {
        let r = u32::from(rgb[3 * i]);
        let g = u32::from(rgb[3 * i + 1]);
        let b = u32::from(rgb[3 * i + 2]);
        rgb[i] = ((299 * r + 587 * g + 114 * b + 500) / 1000) as u8;
    }
    &rgb[..pixels]
}

pub(crate) fn render_page_to_jpeg(
    document: &Document,
    page_index: i32,
    dpi: u32,
    quality: u8,
    grayscale: bool,
) -> Result<EncodedJpeg> {
    let number = page_index + 1;
    let page = document
        .load_page(page_index)
        .with_context(|| format!("Failed to load page {number}"))?;
    let bounds = page
        .bounds()
        .with_context(|| format!("Failed to read page {number} dimensions"))?;
    let scale = dpi as f32 / 72.0;
    let matrix = Matrix::new_scale(scale, scale);
    let scaled = bounds.transform(&matrix);
    let width = scaled.x1.ceil() - scaled.x0.floor();
    let height = scaled.y1.ceil() - scaled.y0.floor();
    ensure!(
        (1.0..=65535.0).contains(&width)
            && (1.0..=65535.0).contains(&height)
            && width as u64 * height as u64 <= MAX_PAGE_PIXELS,
        "Page {number} is too large or has invalid dimensions at {dpi} DPI. Try a lower DPI."
    );

    let mut pixmap = page
        .to_pixmap(&matrix, &Colorspace::device_rgb(), false, true)
        .with_context(|| format!("Failed to render page {number}"))?;
    let width = u16::try_from(pixmap.width())?;
    let height = u16::try_from(pixmap.height())?;
    ensure!(
        pixmap.n() == 3 && pixmap.stride() == width as isize * 3,
        "Unexpected RGB layout on page {number}"
    );
    let (samples, color) = if grayscale {
        (grayscale_in_place(pixmap.samples_mut()), ColorType::Luma)
    } else {
        (pixmap.samples(), ColorType::Rgb)
    };
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, quality);
    encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
    encoder
        .encode(samples, width, height, color)
        .with_context(|| format!("Failed to encode page {number}"))?;

    Ok(EncodedJpeg {
        bytes,
        width,
        height,
        page_width_pt: bounds.width(),
        page_height_pt: bounds.height(),
    })
}
