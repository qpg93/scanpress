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
