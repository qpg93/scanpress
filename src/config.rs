use std::path::{Path, PathBuf};

/// Minimum DPI boundary for the auto-search range.
pub const DEFAULT_MIN_DPI: u32 = 72;
/// Maximum DPI boundary for the auto-search range.
pub const DEFAULT_MAX_DPI: u32 = 300;
/// JPEG quality floor used when the binary search falls back to lowering
/// quality after hitting the minimum DPI.
pub const DEFAULT_MIN_QUALITY: u8 = 40;

/// Captures all parameters needed to drive a single compression run.
///
/// Built by [`prepare_compression_task`] after input validation. Exactly one
/// of `dpi` or `size_limit_bytes` must be `Some`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressionTaskConfig {
    /// Source PDF.
    pub input_path: PathBuf,
    /// Destination PDF.
    pub output_path: PathBuf,
    /// Fixed rendering resolution, or `None` for target-size mode.
    pub dpi: Option<u32>,
    /// Maximum output length in target-size mode.
    pub size_limit_bytes: Option<u64>,
    /// Requested JPEG quality in `1..=100`.
    pub jpeg_quality: u8,
    /// Encode a single grayscale channel instead of RGB.
    pub grayscale: bool,
    /// Inclusive lower bound for target-size searches.
    pub min_dpi: u32,
    /// Inclusive upper bound for target-size searches.
    pub max_dpi: u32,
}

impl CompressionTaskConfig {
    /// Validate the compression settings and the final destination, including file aliases.
    pub fn validate(&self) -> anyhow::Result<()> {
        match (self.dpi, self.size_limit_bytes) {
            (None, None) => anyhow::bail!("Must provide either --dpi or --size."),
            (Some(_), Some(_)) => anyhow::bail!("--dpi and --size are mutually exclusive."),
            (Some(0), _) => anyhow::bail!("DPI must be a positive integer."),
            (_, Some(0)) => anyhow::bail!("Target size must be positive."),
            _ => {}
        }
        validate_dpi_range(self.min_dpi, self.max_dpi)?;
        validate_jpeg_quality(self.jpeg_quality)?;
        if self.output_path.try_exists()? {
            if !self.output_path.is_file() {
                anyhow::bail!(
                    "Output is not a regular file: {}",
                    self.output_path.display()
                );
            }
            if same_file::is_same_file(&self.input_path, &self.output_path)? {
                anyhow::bail!(
                    "Output path cannot be the same as input path. Use a different filename."
                )
            }
        }
        Ok(())
    }
}

/// Result summary for a completed compression run.
///
/// Returned by [`run_compression`](crate::run_compression) and displayed via
/// [`format_result_summary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompressionResult {
    /// Source PDF.
    pub input_path: PathBuf,
    /// Completed PDF.
    pub output_path: PathBuf,
    /// Rendering resolution used for the result.
    pub selected_dpi: u32,
    /// JPEG quality used for the result.
    pub selected_quality: u8,
    /// Requested byte budget, if any.
    pub size_limit_bytes: Option<u64>,
    /// Source length in bytes.
    pub original_size: u64,
    /// Completed file length in bytes.
    pub output_size: u64,
}

impl CompressionResult {
    /// Number of bytes saved (positive) or lost (negative).
    pub fn saved_bytes(&self) -> i64 {
        self.original_size as i64 - self.output_size as i64
    }

    /// Percentage of the original file size that was saved.
    pub fn saved_ratio(&self) -> f64 {
        if self.original_size == 0 {
            0.0
        } else {
            self.saved_bytes() as f64 / self.original_size as f64 * 100.0
        }
    }
}

/// Validate that a JPEG quality value is in the range `1..=100`.
/// Returns the same value on success, or an error if out of range.
pub fn validate_jpeg_quality(value: u8) -> anyhow::Result<u8> {
    if (1..=100).contains(&value) {
        Ok(value)
    } else {
        anyhow::bail!("JPEG quality must be between 1 and 100.")
    }
}

/// Check that a DPI search range is valid — both bounds are positive and
/// `min_dpi <= max_dpi`.
pub fn validate_dpi_range(min_dpi: u32, max_dpi: u32) -> anyhow::Result<()> {
    if min_dpi == 0 || max_dpi == 0 {
        anyhow::bail!("Minimum and maximum DPI must both be positive integers.")
    }

    if min_dpi > max_dpi {
        anyhow::bail!("--min-dpi cannot be greater than --max-dpi.")
    }

    Ok(())
}

/// Parse a human-readable size string (e.g. `"5MB"`, `"800KB"`, `"1.5MB"`,
/// `"1048576B"`) into a byte count. Returns an error for invalid formats.
pub fn parse_size_to_bytes(value: &str) -> anyhow::Result<u64> {
    let cleaned = value.trim().to_uppercase();
    let units = [
        ("GB", 1024_u64.pow(3)),
        ("MB", 1024_u64.pow(2)),
        ("KB", 1024),
        ("B", 1),
    ];

    for (unit, factor) in units {
        if let Some(number_text) = cleaned.strip_suffix(unit) {
            let number_text = number_text.trim();
            if number_text.is_empty() {
                break;
            }

            if let Ok(number) = number_text.parse::<f64>() {
                let bytes_value = number * factor as f64;
                if (1.0..u64::MAX as f64).contains(&bytes_value) {
                    return Ok(bytes_value as u64);
                }
            }
            break;
        }
    }

    anyhow::bail!("Invalid size format. Use e.g. 5MB, 800KB, 1048576B.")
}

/// Build the output PDF path.
///
/// If an explicit output path is given (and non-empty), it is used directly.
/// Otherwise an auto-generated path is produced:
/// - Fixed DPI mode: `{input_stem}.compressed.{dpi}dpi[-gray].pdf`
/// - Target-size mode: `{input_stem}.compressed.target-{size:.2}MB[-gray].pdf`
///
/// The `-gray` suffix is appended only when `grayscale` is true.
pub fn build_output_path(
    input_path: &Path,
    output_path: Option<&str>,
    dpi: Option<u32>,
    size_limit_bytes: Option<u64>,
    grayscale: bool,
) -> anyhow::Result<PathBuf> {
    if let Some(output_path) = output_path.filter(|value| !value.trim().is_empty()) {
        return resolve_path(output_path);
    }

    let gray_suffix = if grayscale { "-gray" } else { "" };

    let mode = if let Some(bytes) = size_limit_bytes {
        format!("target-{:.2}MB", bytes as f64 / 1_048_576.0)
    } else if let Some(dpi) = dpi {
        format!("{dpi}dpi")
    } else {
        anyhow::bail!("No DPI provided — cannot auto-generate output filename.")
    };
    let mut name = input_path
        .file_stem()
        .unwrap_or_else(|| "output".as_ref())
        .to_os_string();
    name.push(format!(".compressed.{mode}{gray_suffix}.pdf"));
    Ok(input_path.with_file_name(name))
}

/// Validate all user-supplied inputs and produce a ready-to-use
/// [`CompressionTaskConfig`].
///
/// Checks:
/// - At least one of `dpi` / `size_text` is provided (mutually exclusive).
/// - DPI is positive (when supplied).
/// - DPI range is valid.
/// - JPEG quality is in `1..=100`.
/// - Output path does not match the input path.
#[expect(clippy::too_many_arguments, reason = "Keep the public API compatible")]
pub fn prepare_compression_task(
    pdf_path: impl AsRef<Path>,
    dpi: Option<u32>,
    size_text: Option<&str>,
    quality: u8,
    grayscale: bool,
    output: Option<&str>,
    min_dpi: u32,
    max_dpi: u32,
) -> anyhow::Result<CompressionTaskConfig> {
    let input_path = resolve_input_pdf_path(pdf_path.as_ref())?;
    let has_size = size_text.is_some_and(|value| !value.trim().is_empty());

    if dpi.is_none() && !has_size {
        anyhow::bail!("Must provide either --dpi or --size.")
    }

    if dpi.is_some() && has_size {
        anyhow::bail!("--dpi and --size are mutually exclusive.")
    }

    let size_limit_bytes = if has_size {
        Some(parse_size_to_bytes(size_text.unwrap())?)
    } else {
        None
    };
    let output_path = build_output_path(&input_path, output, dpi, size_limit_bytes, grayscale)?;

    let config = CompressionTaskConfig {
        input_path,
        output_path,
        dpi,
        size_limit_bytes,
        jpeg_quality: quality,
        grayscale,
        min_dpi,
        max_dpi,
    };
    config.validate()?;
    Ok(config)
}

fn format_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.2} KB", bytes as f64 / 1024.0),
        _ => format!("{:.2} MB", bytes as f64 / 1_048_576.0),
    }
}

/// Format a human-readable compression result summary with input/output
/// paths, selected DPI and JPEG quality, and size comparisons.
pub fn format_result_summary(result: &CompressionResult) -> String {
    let mut lines = vec![
        format!("Input file: {}", result.input_path.display()),
        format!("Output file: {}", result.output_path.display()),
        format!("Actual DPI: {}", result.selected_dpi),
        format!("Actual JPEG quality: {}", result.selected_quality),
    ];

    if let Some(size_limit_bytes) = result.size_limit_bytes {
        lines.push(format!("Target limit: {}", format_size(size_limit_bytes)));
    }

    lines.extend([
        format!("Input size: {}", format_size(result.original_size)),
        format!("Output size: {}", format_size(result.output_size)),
        format!(
            "Size change: {}{} ({:.2}%)",
            if result.output_size > result.original_size {
                "-"
            } else {
                ""
            },
            format_size(result.original_size.abs_diff(result.output_size)),
            result.saved_ratio()
        ),
    ]);

    lines.join("\n")
}

fn resolve_input_pdf_path(pdf_path: &Path) -> anyhow::Result<PathBuf> {
    let input_path = resolve_path(pdf_path)?;
    if !input_path.is_file() {
        anyhow::bail!("Input PDF not found: {}", input_path.display())
    }

    if input_path
        .extension()
        .and_then(|suffix| suffix.to_str())
        .map(|suffix| suffix.eq_ignore_ascii_case("pdf"))
        != Some(true)
    {
        anyhow::bail!("Input file must have a .pdf extension.")
    }

    Ok(input_path)
}

/// Expand a leading `~` and resolve a path relative to the working directory.
pub fn resolve_path(path: impl AsRef<Path>) -> anyhow::Result<PathBuf> {
    let path = path.as_ref();
    if let Ok(rest) = path.strip_prefix("~") {
        let home =
            std::env::home_dir().ok_or_else(|| anyhow::anyhow!("Home directory not found"))?;
        return Ok(home.join(rest));
    }
    Ok(std::path::absolute(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    #[test]
    fn parses_size_units_to_bytes() {
        assert_eq!(parse_size_to_bytes("5MB").unwrap(), 5 * 1024 * 1024);
        assert_eq!(parse_size_to_bytes("800KB").unwrap(), 800 * 1024);
        assert_eq!(parse_size_to_bytes("1048576B").unwrap(), 1_048_576);
        assert_eq!(parse_size_to_bytes("1.5MB").unwrap(), 1_572_864);
    }

    #[test]
    fn rejects_invalid_size_text() {
        assert!(parse_size_to_bytes("").is_err());
        assert!(parse_size_to_bytes("MB").is_err());
        assert!(parse_size_to_bytes("0MB").is_err());
        assert!(parse_size_to_bytes("abc").is_err());
        assert!(parse_size_to_bytes("1e300GB").is_err());
    }

    #[test]
    fn validates_jpeg_quality() {
        assert!(validate_jpeg_quality(0).is_err());
        assert_eq!(validate_jpeg_quality(1).unwrap(), 1);
        assert_eq!(validate_jpeg_quality(75).unwrap(), 75);
        assert_eq!(validate_jpeg_quality(100).unwrap(), 100);
        assert!(validate_jpeg_quality(101).is_err());
    }

    #[test]
    fn validates_dpi_range_order() {
        assert!(validate_dpi_range(72, 300).is_ok());
        assert!(validate_dpi_range(300, 72).is_err());
    }

    #[test]
    fn rejects_zero_dpi_range_values() {
        assert!(validate_dpi_range(0, 300).is_err());
        assert!(validate_dpi_range(72, 0).is_err());
    }

    #[test]
    fn builds_default_output_path_for_target_size() {
        let input = Path::new("/tmp/passport.pdf");
        let output = build_output_path(input, None, None, Some(5 * 1024 * 1024), false).unwrap();
        assert_eq!(
            output,
            Path::new("/tmp/passport.compressed.target-5.00MB.pdf")
        );
    }

    #[test]
    fn builds_default_output_path_for_fixed_dpi() {
        let input = Path::new("/tmp/passport.pdf");
        let output = build_output_path(input, None, Some(200), None, false).unwrap();
        assert_eq!(output, Path::new("/tmp/passport.compressed.200dpi.pdf"));
    }

    #[test]
    fn builds_default_output_path_with_gray_suffix() {
        let input = Path::new("/tmp/passport.pdf");
        let output = build_output_path(input, None, Some(200), None, true).unwrap();
        assert_eq!(
            output,
            Path::new("/tmp/passport.compressed.200dpi-gray.pdf")
        );
    }

    #[test]
    fn rejects_default_output_without_dpi_or_size() {
        let input = Path::new("/tmp/passport.pdf");
        let error = build_output_path(input, None, None, None, false)
            .unwrap_err()
            .to_string();
        assert!(error.contains("No DPI provided"));
    }

    #[test]
    fn prepare_rejects_missing_and_conflicting_output_params() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("passport.pdf");
        fs::write(&input, b"%PDF-1.7\n").unwrap();

        let missing = prepare_compression_task(&input, None, None, 75, false, None, 72, 300)
            .unwrap_err()
            .to_string();
        assert!(missing.contains("Must provide either --dpi or --size"));

        let conflicting =
            prepare_compression_task(&input, Some(200), Some("5MB"), 75, false, None, 72, 300)
                .unwrap_err()
                .to_string();
        assert!(conflicting.contains("mutually exclusive"));
    }

    #[test]
    fn prepare_rejects_output_same_as_input() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("passport.pdf");
        fs::write(&input, b"%PDF-1.7\n").unwrap();

        let error = prepare_compression_task(
            &input,
            Some(200),
            None,
            75,
            false,
            Some(input.to_str().unwrap()),
            72,
            300,
        )
        .unwrap_err()
        .to_string();

        assert!(error.contains("Output path cannot be the same as input path"));
    }

    #[test]
    fn formats_result_summary() {
        let result = CompressionResult {
            input_path: Path::new("/tmp/in.pdf").to_path_buf(),
            output_path: Path::new("/tmp/out.pdf").to_path_buf(),
            selected_dpi: 155,
            selected_quality: 75,
            size_limit_bytes: Some(5 * 1024 * 1024),
            original_size: 12_582_912,
            output_size: 5_201_920,
        };

        let summary = format_result_summary(&result);
        assert_eq!(
            summary,
            "Input file: /tmp/in.pdf\n\
Output file: /tmp/out.pdf\n\
Actual DPI: 155\n\
Actual JPEG quality: 75\n\
Target limit: 5.00 MB\n\
Input size: 12.00 MB\n\
Output size: 4.96 MB\n\
Size change: 7.04 MB (58.66%)"
        );
    }
}
