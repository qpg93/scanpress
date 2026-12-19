use super::{estimate_binary_search_attempts, pdf_builder, CompressionProgressTracker};
use crate::config::{CompressionTaskConfig, DEFAULT_MIN_QUALITY};
use anyhow::{ensure, Result};
use mupdf::Document;
use std::ops::RangeInclusive;

enum Search {
    Dpi { pages: u32 },
    Quality,
}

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
            Some(limit),
            tracker,
        )
    };
    if let Some((dpi, bytes)) = search_best(
        config.min_dpi..=config.max_dpi,
        Search::Dpi { pages: page_count },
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
            Search::Quality,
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
    search: Search,
    limit: u64,
    tracker: &mut CompressionProgressTracker,
    mut render: impl FnMut(u32, &mut CompressionProgressTracker) -> Result<Option<Vec<u8>>>,
) -> Result<Option<(u32, Vec<u8>)>> {
    let (mut low, mut high) = range.into_inner();
    let label = match search {
        Search::Dpi { .. } => "DPI",
        Search::Quality => "JPEG quality",
    };
    let mut best = None;
    let mut probe = None;
    while low <= high {
        let value = probe.take().unwrap_or(low + (high - low) / 2);
        tracker.emit(&format!("Trying {label} {value}..."));
        let trial = render(value, tracker)?;
        let fits = trial.filter(|bytes| bytes.len() as u64 <= limit);
        let msg = if let Some(bytes) = &fits {
            ensure!(!bytes.is_empty(), "No valid PDF output was generated.");
            format!(
                "{label} {value} → {} bytes (✓ within {limit} bytes)",
                bytes.len()
            )
        } else {
            format!("{label} {value} → over target ({limit} bytes)")
        };
        tracker.emit(&msg);
        tracker.log(&msg);
        if let Some(bytes) = fits {
            if let Search::Dpi { pages } = search {
                let area_ratio = (f64::from(high) / f64::from(value)).powi(2);
                if best.is_none()
                    && high - value > 1
                    && bytes.len() as f64 * area_ratio <= limit as f64
                {
                    probe = Some(high);
                    tracker.extend_total(pages);
                }
            }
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
            let best = search_best(10..=13, Search::Quality, limit, &mut tracker, |n, _| {
                Ok(Some(vec![0; n as usize]))
            })
            .unwrap();
            assert_eq!(best.map(|(value, _)| value), expected);
        }
    }

    #[test]
    fn probes_upper_bound_and_resumes_search_if_projection_was_low() {
        for (max_size, expected, attempts) in [(8, 20, 2), (12, 19, 5)] {
            let mut tracker = CompressionProgressTracker::new(4, None);
            let mut tried = Vec::new();
            let best = search_best(
                10..=20,
                Search::Dpi { pages: 1 },
                10,
                &mut tracker,
                |n, _| {
                    tried.push(n);
                    Ok(Some(vec![0; if n == 20 { max_size } else { 5 }]))
                },
            )
            .unwrap()
            .unwrap();
            assert_eq!(best.0, expected);
            assert_eq!(&tried[..2], &[15, 20]);
            assert_eq!(tried.len(), attempts);
        }
    }

    #[test]
    fn rejects_empty_render() {
        let mut tracker = CompressionProgressTracker::new(1, None);
        assert!(
            search_best(1..=1, Search::Quality, 1, &mut tracker, |_, _| Ok(Some(
                vec![]
            )))
            .is_err()
        );
    }
}
