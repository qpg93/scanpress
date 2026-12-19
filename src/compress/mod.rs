/// PDF assembly and per-page size checks.
pub mod pdf_builder;
/// Sequential MuPDF rendering and JPEG encoding.
pub mod renderer;
/// Target-size DPI and quality selection.
pub mod searcher;

use crate::config::{CompressionResult, CompressionTaskConfig};
use anyhow::{Context, Result};
use mupdf::Document;
use std::fs;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

/// Message variants for the progress callback.
pub enum ProgressMsg<'a> {
    /// Updates the progress bar's current message label.
    Label(&'a str),
    /// Prints a persistent log line (e.g. above the progress bar).
    Line(&'a str),
}

/// Callback type for reporting compression progress.
///
/// # Parameters
/// - `current`: current step (0-indexed).
/// - `total`: total number of steps.
/// - `msg`: the progress message (label update or persistent line).
pub type ProgressCallback = Box<dyn FnMut(u32, u32, ProgressMsg) + Send>;

/// Tracks completed page renders across compression attempts.
pub struct CompressionProgressTracker {
    current: u32,
    total: u32,
    callback: Option<ProgressCallback>,
}

impl CompressionProgressTracker {
    /// Start tracking a run with an estimated number of renders.
    pub fn new(total: u32, callback: Option<ProgressCallback>) -> Self {
        Self {
            current: 0,
            total,
            callback,
        }
    }

    /// Update the current status label.
    pub fn emit(&mut self, message: &str) {
        if let Some(callback) = self.callback.as_deref_mut() {
            callback(self.current, self.total, ProgressMsg::Label(message));
        }
    }

    /// Report a persistent status line.
    pub fn log(&mut self, message: &str) {
        if let Some(callback) = self.callback.as_deref_mut() {
            callback(self.current, self.total, ProgressMsg::Line(message));
        }
    }

    /// Mark a page render as complete and update the label.
    pub fn advance(&mut self, message: &str) {
        self.current = self.current.saturating_add(1).min(self.total);
        self.emit(message);
    }

    fn skip(&mut self, count: u32) {
        self.total = self.total.saturating_sub(count).max(self.current);
    }

    /// Add renders for another search phase.
    pub fn extend_total(&mut self, additional_steps: u32) {
        self.total = self.total.saturating_add(additional_steps);
    }

    /// Report completion even if fewer trials were needed than estimated.
    pub fn finish(&mut self, message: &str) {
        self.current = self.total;
        self.emit(message);
    }
}

fn open_pdf(path: &Path) -> Result<(Document, u32)> {
    let document =
        Document::open(path).with_context(|| format!("Unable to open PDF: {}", path.display()))?;
    anyhow::ensure!(document.is_pdf(), "Input is not a PDF: {}", path.display());
    anyhow::ensure!(
        !document.needs_password()?,
        "PDF requires a password: {}",
        path.display()
    );
    let count = document.page_count().context("Unable to read page count")?;
    anyhow::ensure!(count > 0, "Input PDF has no pages.");
    Ok((document, count as u32))
}

/// Return the page count of a readable, unlocked PDF.
pub fn get_pdf_page_count(input_path: impl AsRef<Path>) -> Result<u32> {
    open_pdf(input_path.as_ref()).map(|(_, count)| count)
}

/// Run the full compression pipeline.
///
/// Opens the input PDF, renders every page as a JPEG at the requested
/// (or auto-selected) DPI, then atomically replaces the destination with the
/// completed PDF. Use [`run_compression_new`] to prohibit replacement.
///
/// In target-size mode the search favors high DPI at the requested JPEG
/// quality. If no trial fits the byte budget, the destination is left alone.
pub fn run_compression(
    task_config: &CompressionTaskConfig,
    progress_callback: Option<ProgressCallback>,
) -> Result<CompressionResult> {
    compress(task_config, progress_callback, true)
}

/// Run compression without replacing an existing output, even if it appears during rendering.
pub fn run_compression_new(
    task_config: &CompressionTaskConfig,
    progress_callback: Option<ProgressCallback>,
) -> Result<CompressionResult> {
    compress(task_config, progress_callback, false)
}

fn compress(
    task_config: &CompressionTaskConfig,
    progress_callback: Option<ProgressCallback>,
    replace: bool,
) -> Result<CompressionResult> {
    task_config.validate()?;
    if !replace && task_config.output_path.try_exists()? {
        anyhow::bail!(
            "Output already exists: {}",
            task_config.output_path.display()
        );
    }
    let original_size = fs::metadata(&task_config.input_path)
        .with_context(|| {
            format!(
                "Failed to read input file size: {}",
                task_config.input_path.display()
            )
        })?
        .len();

    let (document, page_count) = open_pdf(&task_config.input_path)?;

    let total = estimate_progress_total(task_config, page_count);
    let mut tracker = CompressionProgressTracker::new(total, progress_callback);

    tracker.emit("Starting PDF compression...");
    let (selected_dpi, selected_quality, output_bytes) = if let Some(dpi) = task_config.dpi {
        let bytes = pdf_builder::build_pdf_bytes(
            &document,
            page_count,
            dpi,
            task_config.jpeg_quality,
            task_config.grayscale,
            None,
            &mut tracker,
        )?
        .context("Unexpected size limit in fixed DPI mode")?;
        (dpi, task_config.jpeg_quality, bytes)
    } else if let Some(size_limit_bytes) = task_config.size_limit_bytes {
        searcher::compress_to_target_size(
            &document,
            page_count,
            task_config,
            size_limit_bytes,
            &mut tracker,
        )?
    } else {
        anyhow::bail!("Must provide either DPI or target size.")
    };

    write_pdf(&task_config.output_path, &output_bytes, replace).with_context(|| {
        format!(
            "Failed to write output PDF: {}",
            task_config.output_path.display()
        )
    })?;
    tracker.finish("Compression complete");

    Ok(CompressionResult {
        input_path: task_config.input_path.clone(),
        output_path: task_config.output_path.clone(),
        selected_dpi,
        selected_quality,
        size_limit_bytes: task_config.size_limit_bytes,
        original_size,
        output_size: output_bytes.len() as u64,
    })
}

fn write_pdf(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let parent = path.parent().context("Missing output directory")?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    if replace {
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    Ok(())
}

/// Worst-case number of trials for an inclusive binary search.
pub fn estimate_binary_search_attempts(min: u32, max: u32) -> u32 {
    (u64::from(max.saturating_sub(min)) + 1).ilog2() + 1
}

fn estimate_progress_total(task_config: &CompressionTaskConfig, page_count: u32) -> u32 {
    if task_config.dpi.is_some() {
        page_count
    } else {
        page_count.saturating_mul(estimate_binary_search_attempts(
            task_config.min_dpi,
            task_config.max_dpi,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    #[test]
    fn estimates_binary_search_attempts_for_inclusive_ranges() {
        assert_eq!(estimate_binary_search_attempts(72, 300), 8);
        assert_eq!(estimate_binary_search_attempts(40, 75), 6);
        assert_eq!(estimate_binary_search_attempts(10, 10), 1);
        assert_eq!(estimate_binary_search_attempts(10, 11), 2);
        assert_eq!(estimate_binary_search_attempts(10, 13), 3);
    }

    #[test]
    fn progress_tracker_emits_advances_clamps_and_finishes() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ec = events.clone();
        let callback = move |current, total, msg: ProgressMsg| {
            if let ProgressMsg::Label(s) = msg {
                ec.lock().unwrap().push((current, total, s.to_string()));
            }
        };
        let mut tracker = CompressionProgressTracker::new(3, Some(Box::new(callback)));

        tracker.emit("start");
        tracker.advance("first");
        tracker.advance("second");
        tracker.advance("third");
        tracker.advance("too far");
        tracker.finish("done");
        drop(tracker);

        let events = Arc::into_inner(events).unwrap().into_inner().unwrap();
        assert_eq!(
            events,
            vec![
                (0, 3, "start".to_string()),
                (1, 3, "first".to_string()),
                (2, 3, "second".to_string()),
                (3, 3, "third".to_string()),
                (3, 3, "too far".to_string()),
                (3, 3, "done".to_string()),
            ]
        );
    }

    #[test]
    fn progress_tracker_extends_total_before_additional_work() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let ec = events.clone();
        let callback = move |current, total, msg: ProgressMsg| {
            if let ProgressMsg::Label(s) = msg {
                ec.lock().unwrap().push((current, total, s.to_string()));
            }
        };
        let mut tracker = CompressionProgressTracker::new(2, Some(Box::new(callback)));

        tracker.advance("first");
        tracker.advance("second");
        tracker.extend_total(3);
        tracker.emit("fallback");
        tracker.advance("fallback");
        drop(tracker);

        let events = Arc::into_inner(events).unwrap().into_inner().unwrap();
        assert_eq!(
            events,
            vec![
                (1, 2, "first".to_string()),
                (2, 2, "second".to_string()),
                (2, 5, "fallback".to_string()),
                (3, 5, "fallback".to_string()),
            ]
        );
    }

    #[test]
    fn target_size_progress_total_counts_only_guaranteed_dpi_phase() {
        let task_config = CompressionTaskConfig {
            input_path: Path::new("/tmp/input.pdf").to_path_buf(),
            output_path: Path::new("/tmp/output.pdf").to_path_buf(),
            dpi: None,
            size_limit_bytes: Some(1024),
            jpeg_quality: 75,
            grayscale: false,
            min_dpi: 72,
            max_dpi: 300,
        };

        assert_eq!(estimate_progress_total(&task_config, 2), 16);
    }
}
