mod common;

use mupdf::pdf::{Encryption, PdfDocument, PdfWriteOptions};
use scanpress::{prepare_compression_task, run_compression, CompressionTaskConfig};
use std::fs;
use tempfile::TempDir;

fn task() -> (TempDir, CompressionTaskConfig) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.pdf");
    common::write_pdf(&path, 2);
    let config = prepare_compression_task(path, Some(72), None, 75, false, None, 72, 72).unwrap();
    (dir, config)
}

#[test]
fn impossible_target_leaves_destination_untouched() {
    let (_dir, mut config) = task();
    config.dpi = None;
    config.size_limit_bytes = Some(1);
    let err = run_compression(&config, None).unwrap_err();
    assert!(err.to_string().contains("Unable to reach target size"));
    assert!(!config.output_path.exists());
    fs::write(&config.output_path, b"original").unwrap();
    config.jpeg_quality = 40;
    assert!(run_compression(&config, None).is_err());
    assert_eq!(fs::read(&config.output_path).unwrap(), b"original");
}

#[test]
fn skips_remaining_pages_once_the_budget_is_exhausted() {
    use std::sync::{Arc, Mutex};
    let (_dir, mut config) = task();
    config.dpi = None;
    config.size_limit_bytes = Some(1);
    config.jpeg_quality = 1;
    let steps = Arc::new(Mutex::new(Vec::new()));
    let log = steps.clone();
    let result = run_compression(
        &config,
        Some(Box::new(move |_, _, msg| {
            if let scanpress::ProgressMsg::Label(label) = msg {
                if label.starts_with("Rendered page") {
                    log.lock().unwrap().push(label.to_owned());
                }
            }
        })),
    );
    assert!(result.is_err());
    assert_eq!(*steps.lock().unwrap(), ["Rendered page 1 / 2"]);
}

#[test]
fn falls_back_to_lower_quality_at_minimum_dpi() {
    let (_dir, mut config) = task();
    config.jpeg_quality = 50;
    let limit = run_compression(&config, None).unwrap().output_size + 20;
    config.jpeg_quality = 100;
    assert!(run_compression(&config, None).unwrap().output_size > limit);
    config.dpi = None;
    config.size_limit_bytes = Some(limit);
    let result = run_compression(&config, None).unwrap();
    assert_eq!(result.selected_dpi, 72);
    assert!((40..100).contains(&result.selected_quality));
    assert!((1..=limit).contains(&result.output_size));
    assert_eq!(
        mupdf::Document::open(config.output_path.as_path())
            .unwrap()
            .page_count()
            .unwrap(),
        2
    );
}

#[test]
fn preserves_page_geometry_and_encodes_rgb_or_single_channel_gray() {
    let (_dir, mut config) = task();
    for gray in [false, true] {
        config.grayscale = gray;
        let result = run_compression(&config, None).unwrap();
        assert!(result.output_size < 16_384);
        let bytes = fs::read(&config.output_path).unwrap();
        let space: &[u8] = if gray { b"/DeviceGray" } else { b"/DeviceRGB" };
        assert!(bytes.windows(space.len()).any(|s| s == space));
        let doc = mupdf::Document::open(config.output_path.as_path()).unwrap();
        assert_eq!(doc.page_count().unwrap(), 2);
        for index in 0..2 {
            let page = doc.load_page(index).unwrap();
            let pixmap = page
                .to_pixmap(
                    &mupdf::Matrix::new_scale(1., 1.),
                    &mupdf::Colorspace::device_rgb(),
                    false,
                    true,
                )
                .unwrap();
            assert_eq!((pixmap.width(), pixmap.height()), (144, 72 + index as u32));
            for (x, color, luma) in [
                (24, [255, 0, 0], 76),
                (72, [0, 255, 0], 150),
                (120, [0, 0, 255], 29),
            ] {
                let offset = 3 * (16 * 144 + x);
                let expected = if gray { [luma; 3] } else { color };
                for (actual, expected) in pixmap.samples()[offset..offset + 3].iter().zip(expected)
                {
                    assert!(actual.abs_diff(expected) <= 4);
                }
            }
        }
    }
}

#[test]
fn oversized_render_is_rejected_before_allocating_pixels() {
    let (_dir, mut config) = task();
    config.dpi = Some(u32::MAX);
    let error = run_compression(&config, None).unwrap_err();
    assert!(error.to_string().contains("lower DPI"));
    assert!(!config.output_path.exists());
}

#[test]
fn rechecks_final_destination_including_hard_links() {
    let (dir, mut config) = task();
    config.output_path = dir.path().join("alias.pdf");
    fs::hard_link(&config.input_path, &config.output_path).unwrap();
    let original = fs::read(&config.input_path).unwrap();
    let error = run_compression(&config, None).unwrap_err();
    assert!(error.to_string().contains("same as input"));
    assert_eq!(fs::read(&config.input_path).unwrap(), original);
}

#[test]
fn password_required_is_an_error_not_a_blank_pdf() {
    let (dir, mut config) = task();
    let pdf = PdfDocument::open(config.input_path.as_path()).unwrap();
    let mut options = PdfWriteOptions::default();
    options
        .set_encryption(Encryption::Aes256)
        .set_user_password("test")
        .set_owner_password("test-owner");
    config.input_path = dir.path().join("locked.pdf");
    pdf.save_with_options(config.input_path.to_str().unwrap(), options)
        .unwrap();
    let err = run_compression(&config, None).unwrap_err();
    assert!(err.to_string().contains("password"));
    assert!(!config.output_path.exists());
}
