use anyhow::{ensure, Context, Result};
use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use scanpress::{
    config::resolve_path, format_result_summary, prepare_compression_task, run_compression,
    run_compression_new, CompressionTaskConfig, ProgressCallback, ProgressMsg, DEFAULT_MAX_DPI,
    DEFAULT_MIN_DPI,
};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Debug, Parser)]
#[command(name = "scanpress", version = concat!(env!("CARGO_PKG_VERSION"), " (", env!("CARGO_PKG_AUTHORS"), ")"))]
#[command(about = "Compress scanned PDFs — reduce file size while preserving readability.")]
struct Args {
    /// Input PDF file(s); pass multiple files for batch processing
    #[arg(required_unless_present = "dir")]
    pdf: Vec<PathBuf>,

    /// Directory containing PDF files to process
    #[arg(long, conflicts_with = "pdf")]
    dir: Option<PathBuf>,

    /// Scan subdirectories; preserve their layout under the output directory
    #[arg(long, requires = "dir")]
    recursive: bool,

    /// DPI for re-rendering pages, e.g. 150, 200, 300
    #[arg(long)]
    dpi: Option<u32>,

    /// Target output size, e.g. 5MB, 800KB; the tool auto-selects a suitable DPI
    #[arg(long)]
    size: Option<String>,

    /// JPEG quality, range 1–100
    #[arg(long, default_value_t = 75)]
    quality: u8,

    /// Convert to grayscale (usually yields smaller files)
    #[arg(long)]
    gray: bool,

    /// Output file (replaces an existing file), or a directory in batch mode.
    /// Batch and auto-generated outputs never replace existing files.
    #[arg(short, long)]
    output: Option<String>,

    /// Minimum DPI to consider during auto-compression
    #[arg(long, default_value_t = DEFAULT_MIN_DPI)]
    min_dpi: u32,

    /// Maximum DPI to consider during auto-compression
    #[arg(long, default_value_t = DEFAULT_MAX_DPI)]
    max_dpi: u32,
}

impl Args {
    fn task(&self, input: &Path, output: Option<&str>) -> Result<CompressionTaskConfig> {
        prepare_compression_task(
            input,
            self.dpi,
            self.size.as_deref(),
            self.quality,
            self.gray,
            output,
            self.min_dpi,
            self.max_dpi,
        )
    }
}

fn main() -> Result<ExitCode> {
    let args = Args::parse();
    let output = args.output.as_deref().filter(|s| !s.trim().is_empty());
    ensure!(
        args.dpi.is_some() || args.size.is_some(),
        "Must provide either --dpi or --size."
    );
    ensure!(
        args.dpi.is_none() || args.size.is_none(),
        "--dpi and --size are mutually exclusive."
    );
    if let [input] = args.pdf.as_slice() {
        let task = args.task(input, output)?;
        compress(&task, output.is_some(), "")?;
        return Ok(ExitCode::SUCCESS);
    }

    let out_dir = output.map(resolve_path).transpose()?;
    if let Some(dir) = &args.dir {
        let root = resolve_path(dir)?;
        ensure!(root.is_dir(), "Directory not found: {}", root.display());
        let root = root.canonicalize()?;
        let files = collect_pdfs(&root, args.recursive, out_dir.as_deref())?;
        run_batch(&args, &files, Some(&root), out_dir.as_deref())
    } else {
        run_batch(&args, &args.pdf, None, out_dir.as_deref())
    }
}

fn compress(task: &CompressionTaskConfig, replace: bool, prefix: &str) -> Result<()> {
    let bar = ProgressBar::new(0);
    if !bar.is_hidden() {
        bar.set_style(ProgressStyle::with_template(
            "[{bar:40}] {percent:>3}% | {elapsed_precise} | {prefix}{msg}",
        )?);
        bar.set_prefix(prefix.to_owned());
        bar.enable_steady_tick(Duration::from_millis(100));
    }
    let display = bar.clone();
    let progress: ProgressCallback = Box::new(move |current, total, msg| match msg {
        ProgressMsg::Label(label) if !display.is_hidden() => {
            display.set_length(u64::from(total));
            display.set_position(u64::from(current));
            display.set_message(label.to_owned());
        }
        ProgressMsg::Label(_) => {}
        ProgressMsg::Line(line) => display.suspend(|| eprintln!("{line}")),
    });
    let result = if replace {
        run_compression(task, Some(progress))
    } else {
        run_compression_new(task, Some(progress))
    };
    bar.finish_and_clear();
    println!("{}", format_result_summary(&result?));
    Ok(())
}

fn run_batch(
    args: &Args,
    files: &[PathBuf],
    root: Option<&Path>,
    out_dir: Option<&Path>,
) -> Result<ExitCode> {
    let mut outputs = HashSet::new();
    let mut tasks = Vec::with_capacity(files.len());
    for file in files {
        let mut task = args.task(file, None);
        if let Ok(config) = &mut task {
            if let Some(dir) = out_dir {
                let relative = match root {
                    Some(root) => config.output_path.strip_prefix(root)?,
                    None => Path::new(
                        config
                            .output_path
                            .file_name()
                            .context("Missing output filename")?,
                    ),
                };
                config.output_path = dir.join(relative);
            }
            ensure!(
                outputs.insert(config.output_path.clone()),
                "Multiple inputs would write to {}",
                config.output_path.display()
            );
        }
        tasks.push(task);
    }

    let total = files.len();
    let mut failed = 0;
    for (index, (file, task)) in files.iter().zip(tasks).enumerate() {
        let prefix = format!("[{}/{total}] {}", index + 1, file.display());
        let result = task.and_then(|task| {
            if out_dir.is_some() {
                let parent = task
                    .output_path
                    .parent()
                    .context("Missing output directory")?;
                fs::create_dir_all(parent).with_context(|| {
                    format!("Cannot create output directory: {}", parent.display())
                })?;
            }
            compress(&task, false, &format!("{prefix} | "))
        });
        if let Err(error) = result {
            eprintln!("{prefix} — Error: {error:#}");
            failed += 1;
        } else {
            println!();
        }
    }
    println!(
        "Batch complete: {} succeeded, {failed} failed ({total} total)",
        total - failed
    );
    Ok(if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn generated_pdf(path: &Path) -> bool {
    let Some((_, suffix)) = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once(".compressed."))
    else {
        return false;
    };
    let suffix = suffix.strip_suffix("-gray").unwrap_or(suffix);
    suffix
        .strip_suffix("dpi")
        .is_some_and(|dpi| dpi.parse::<u32>().is_ok())
        || suffix
            .strip_prefix("target-")
            .and_then(|s| s.strip_suffix("MB"))
            .is_some_and(|size| size.parse::<f64>().is_ok())
}

fn collect_pdfs(root: &Path, recursive: bool, out_dir: Option<&Path>) -> Result<Vec<PathBuf>> {
    let exclude = out_dir
        .filter(|dir| dir.exists())
        .map(Path::canonicalize)
        .transpose()?;
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("Cannot read {}", dir.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() && recursive && Some(&path) != exclude.as_ref() {
                pending.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                && !generated_pdf(&path)
            {
                files.push(path);
            }
        }
    }
    files.sort();
    ensure!(
        !files.is_empty(),
        "No PDF files found in {}",
        root.display()
    );
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_only_source_pdfs_in_sorted_order() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sub = root.join("sub");
        let out = root.join("out");
        fs::create_dir(&sub).unwrap();
        fs::create_dir(&out).unwrap();
        for file in [
            "a.PDF",
            "note.txt",
            "sub/b.pdf",
            "out/skip.pdf",
            "a.compressed.200dpi-gray.pdf",
            "a.compressed.target-1.00MB.pdf",
        ] {
            fs::write(root.join(file), b"test").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, sub.join("loop")).unwrap();
        assert_eq!(
            collect_pdfs(&root, false, None).unwrap(),
            [root.join("a.PDF")]
        );
        assert_eq!(
            collect_pdfs(&root, true, Some(&out)).unwrap(),
            [root.join("a.PDF"), sub.join("b.pdf")]
        );
    }

    #[test]
    fn rejects_empty_directory() {
        let dir = tempfile::tempdir().unwrap();
        let err = collect_pdfs(dir.path(), false, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("No PDF files found"));
    }

    #[test]
    fn resolves_paths_without_creating_directories() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(resolve_path("~").unwrap(), home);
        assert_eq!(resolve_path("~/documents").unwrap(), home.join("documents"));
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("output");
        assert_eq!(resolve_path(&output).unwrap(), output);
        assert!(!output.exists());
    }
}
