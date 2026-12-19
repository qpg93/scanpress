mod common;

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;

fn cmd() -> Command {
    Command::cargo_bin("scanpress").unwrap()
}

fn fake_pdf(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, b"%PDF-1.4\n").unwrap();
    path
}

#[test]
fn help_includes_all_flags() {
    cmd()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--dpi"))
        .stdout(predicate::str::contains("--size"))
        .stdout(predicate::str::contains("--quality"))
        .stdout(predicate::str::contains("--gray"))
        .stdout(predicate::str::contains("--min-dpi"))
        .stdout(predicate::str::contains("--max-dpi"))
        .stdout(predicate::str::contains("--output"))
        .stdout(predicate::str::contains("--dir"))
        .stdout(predicate::str::contains("--recursive"));
}

#[test]
fn rejects_neither_dpi_nor_size() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .assert()
        .failure()
        .stderr(predicate::str::contains("--dpi").or(predicate::str::contains("--size")));
}

#[test]
fn rejects_dpi_and_size_together() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .arg("--size")
        .arg("5MB")
        .assert()
        .failure()
        .stderr(predicate::str::contains("mutually exclusive"));
}

#[test]
fn rejects_missing_input_file() {
    cmd()
        .arg("/tmp/nonexistent_xyz_test_12345.pdf")
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Input PDF not found"));
}

#[test]
fn rejects_non_pdf_extension() {
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("test.txt");
    std::fs::write(&txt, "not a pdf").unwrap();
    cmd()
        .arg(txt.to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure()
        .stderr(predicate::str::contains(".pdf"));
}

#[test]
fn rejects_zero_dpi() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--dpi")
        .arg("0")
        .assert()
        .failure()
        .stderr(predicate::str::contains("must be a positive integer"));
}

#[test]
fn rejects_invalid_size_format() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--size")
        .arg("abc")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Invalid size format"));
}

#[test]
fn rejects_quality_below_range() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .arg("--quality")
        .arg("0")
        .assert()
        .failure()
        .stderr(predicate::str::contains("JPEG quality"));
}

#[test]
fn rejects_quality_above_range() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .arg("--quality")
        .arg("101")
        .assert()
        .failure()
        .stderr(predicate::str::contains("JPEG quality"));
}

#[test]
fn rejects_min_dpi_greater_than_max_dpi() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--size")
        .arg("5MB")
        .arg("--min-dpi")
        .arg("300")
        .arg("--max-dpi")
        .arg("72")
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be greater than"));
}

#[test]
fn rejects_output_same_as_input() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .arg("--output")
        .arg(pdf.to_str().unwrap())
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Output path cannot be the same as input path",
        ));
}

#[test]
fn version_flag_works() {
    cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")))
        .stdout(predicate::str::contains("scanpress"));
}

#[test]
fn rejects_both_dir_and_positional_pdfs() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--dir")
        .arg(dir.path().to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure();
}

#[test]
fn dir_requires_existing_directory() {
    cmd()
        .arg("--dir")
        .arg("/tmp/nonexistent_xyz_dir_12345")
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Directory not found"));
}

#[test]
fn recursive_requires_dir() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = fake_pdf(dir.path(), "test.pdf");
    cmd()
        .arg(pdf.to_str().unwrap())
        .arg("--recursive")
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure();
}

#[test]
fn rejects_no_files_and_no_dir() {
    cmd().arg("--dpi").arg("200").assert().failure();
}

#[test]
fn batch_processes_multiple_positional_pdfs() {
    let dir = tempfile::tempdir().unwrap();
    fake_pdf(dir.path(), "a.pdf");
    fake_pdf(dir.path(), "b.pdf");
    fake_pdf(dir.path(), "c.pdf");

    cmd()
        .arg(dir.path().join("a.pdf").to_str().unwrap())
        .arg(dir.path().join("b.pdf").to_str().unwrap())
        .arg(dir.path().join("c.pdf").to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure()
        .stdout(predicate::str::contains("0 succeeded, 3 failed"))
        .stderr(predicate::str::contains("Unable to open PDF"));
}

#[test]
fn batch_keeps_processing_after_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    fake_pdf(dir.path(), "a.pdf");
    common::write_pdf(&dir.path().join("b.pdf"), 1);

    cmd()
        .arg("--dir")
        .arg(dir.path().to_str().unwrap())
        .arg("--dpi")
        .arg("200")
        .assert()
        .failure()
        .stdout(predicate::str::contains("1 succeeded, 1 failed"))
        .stderr(predicate::str::contains("Unable to open PDF"));
    assert!(dir.path().join("b.compressed.200dpi.pdf").is_file());
}

#[test]
fn recursive_batch_preserves_subdirectories_and_refuses_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    for name in ["a", "b"] {
        let sub = dir.path().join(name);
        fs::create_dir(&sub).unwrap();
        common::write_pdf(&sub.join("doc.pdf"), 1);
    }
    let mut command = cmd();
    command
        .arg("--dir")
        .arg(dir.path())
        .args(["--recursive", "--dpi", "72", "-o"])
        .arg(&out);
    command
        .assert()
        .success()
        .stdout(predicate::str::contains("2 succeeded, 0 failed"));
    for name in ["a", "b"] {
        assert!(out.join(name).join("doc.compressed.72dpi.pdf").is_file());
    }
    command
        .assert()
        .failure()
        .stdout(predicate::str::contains("0 succeeded, 2 failed"))
        .stderr(predicate::str::contains("already exists"));
}

#[test]
fn positional_batch_rejects_collisions_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let mut command = cmd();
    for name in ["a", "b"] {
        let sub = dir.path().join(name);
        fs::create_dir(&sub).unwrap();
        let path = sub.join("doc.pdf");
        common::write_pdf(&path, 1);
        command.arg(path);
    }
    command
        .args(["--dpi", "72", "-o"])
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("Multiple inputs"));
    assert!(!out.exists());
}

#[test]
fn batch_reports_unusable_output_directory() {
    let dir = tempfile::tempdir().unwrap();
    common::write_pdf(&dir.path().join("doc.pdf"), 1);
    let out = dir.path().join("not-a-directory");
    fs::write(&out, "original").unwrap();
    cmd()
        .arg("--dir")
        .arg(dir.path())
        .args(["--dpi", "72", "-o"])
        .arg(&out)
        .assert()
        .failure()
        .stderr(predicate::str::contains("Cannot create output directory"));
    assert_eq!(fs::read_to_string(out).unwrap(), "original");
}

#[test]
fn only_explicit_single_file_output_allows_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("doc.pdf");
    common::write_pdf(&input, 1);
    let out = dir.path().join("doc.compressed.72dpi.pdf");
    fs::write(&out, "original").unwrap();
    cmd().arg(&input).args(["--dpi", "72"]).assert().failure();
    assert_eq!(fs::read(&out).unwrap(), b"original");
    cmd()
        .arg(&input)
        .args(["--dpi", "72", "-o"])
        .arg(&out)
        .assert()
        .success();
    assert!(fs::read(out).unwrap().starts_with(b"%PDF"));
}
