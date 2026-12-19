use super::{estimate_binary_search_attempts, pdf_builder, CompressionProgressTracker};
use crate::config::{CompressionTaskConfig, DEFAULT_MIN_QUALITY};
use anyhow::{ensure, Result};
use mupdf::Document;
use std::ops::RangeInclusive;

pub(crate) fn compress_to_target_size(
    document: &Document,
    page_count: u32,
    config: &CompressionTaskConfig,
    limit: u64,
    tracker: &mut CompressionProgressTracker,
) -> Result<(u32, u8, Vec<u8>)> {
    let render = |dpi, quality, tracker: &mut CompressionProgressTracker| {
        pdf_builder::build_pdf_bytes(
            document,
            page_count,
            dpi,
            quality,
            config.grayscale,
            Some(tracker),
        )
    };
    if let Some((dpi, bytes)) = search_best(
        config.min_dpi..=config.max_dpi,
        "DPI",
        limit,
        tracker,
        |dpi, tracker| render(dpi, config.jpeg_quality, tracker),
    )? {
        return Ok((dpi, config.jpeg_quality, bytes));
    }

    let min_quality = if config.jpeg_quality < DEFAULT_MIN_QUALITY {
        1
    } else {
        DEFAULT_MIN_QUALITY
    };
    if min_quality < config.jpeg_quality {
        let low = u32::from(min_quality);
        let high = u32::from(config.jpeg_quality - 1);
        tracker.extend_total(page_count.saturating_mul(estimate_binary_search_attempts(low, high)));
        tracker.emit("Trying lower JPEG quality...");
        if let Some((quality, bytes)) = search_best(
            low..=high,
            "JPEG quality",
            limit,
            tracker,
            |quality, tracker| render(config.min_dpi, quality as u8, tracker),
        )? {
            return Ok((config.min_dpi, quality as u8, bytes));
        }
    }

    anyhow::bail!(
        "Unable to reach target size of {limit} bytes at minimum DPI {} and JPEG quality {min_quality}.",
        config.min_dpi
    )
}

fn search_best(
    range: RangeInclusive<u32>,
    label: &str,
    limit: u64,
    tracker: &mut CompressionProgressTracker,
    mut render: impl FnMut(u32, &mut CompressionProgressTracker) -> Result<Vec<u8>>,
) -> Result<Option<(u32, Vec<u8>)>> {
    let (mut low, mut high) = range.into_inner();
    let mut best = None;
    while low <= high {
        let value = low + (high - low) / 2;
        tracker.emit(&format!("Trying {label} {value}..."));
        let bytes = render(value, tracker)?;
        ensure!(!bytes.is_empty(), "No valid PDF output was generated.");
        let size = bytes.len() as u64;
        let verdict = if size <= limit {
            "✓ within target".to_string()
        } else {
            format!(
                "{:+.1}% over target",
                (size - limit) as f64 / limit as f64 * 100.0
            )
        };
        let msg = format!("{label} {value} → {size} bytes ({verdict}; limit {limit} bytes)");
        tracker.emit(&msg);
        tracker.log(&msg);
        if size <= limit {
            best = Some((value, bytes));
            if value == high {
                break;
            }
            low = value + 1;
        } else {
            if value == low {
                break;
            }
            high = value - 1;
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_no_match_from_an_exact_fit() {
        let mut tracker = CompressionProgressTracker::new(4, None);
        for (limit, expected) in [(9, None), (10, Some(10)), (12, Some(12)), (13, Some(13))] {
            let best = search_best(10..=13, "DPI", limit, &mut tracker, |n, _| {
                Ok(vec![0; n as usize])
            })
            .unwrap();
            assert_eq!(best.map(|(value, _)| value), expected);
        }
    }

    #[test]
    fn rejects_empty_render() {
        let mut tracker = CompressionProgressTracker::new(1, None);
        assert!(search_best(1..=1, "DPI", 1, &mut tracker, |_, _| Ok(vec![])).is_err());
    }
}
