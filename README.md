# ScanPress

ScanPress is a local command-line tool for shrinking scanned PDFs on Linux and macOS. Choose a resolution or a maximum file size. It renders each page, encodes it as a JPEG, and writes a new PDF with the same page order and physical dimensions.

**Keep the original.** The result contains images, not searchable text, vector objects, editable forms, signatures, or annotation data. Password-required PDFs are rejected. A file that is already compact can grow, especially at high DPI.

## Quick start

Download the binary for your OS and CPU from [Releases](https://github.com/qpg93/scanpress/releases), rename it to `scanpress`, and make it executable with `chmod +x scanpress`. Alternatively, [build from source](#build-from-source).

```bash
./scanpress scan.pdf --dpi 200
./scanpress scan.pdf --size 5MB --gray -o upload.pdf
./scanpress scan.pdf --size 800KB --min-dpi 100 --max-dpi 250 --quality 80
./scanpress --help
```

For general reading, start at **200 DPI** and the default JPEG quality of **75**. For an upload limit, use `--size`. Inspect small text, stamps, and photographs before submitting the result. Use `--gray` only if color is unimportant.

## Compression options

Specify exactly one of `--dpi` and `--size`.

| Option | Behavior |
| --- | --- |
| `--dpi N` | Render once at a fixed positive resolution. No size limit. |
| `--size SIZE` | Search for a PDF at or below the given byte budget. Accepts `B`, `KB`, `MB`, `GB` and decimals such as `1.5MB`. Units use powers of 1024. |
| `--quality N` | JPEG quality from 1 to 100, default 75. In size mode this is the starting quality. |
| `--gray` | Encode one grayscale channel instead of RGB. |
| `--min-dpi N`, `--max-dpi N` | Inclusive search bounds for size mode, default 72–300. |
| `-o PATH`, `--output PATH` | File for one positional input; directory for multiple inputs or `--dir`. |

`--size` favors higher DPI at the requested quality. If no trial fits, ScanPress fixes the DPI at the minimum and lowers quality down to 40 (or 1 if you started below 40). A successful result never exceeds the budget. If no trial fits, ScanPress returns an error and leaves the destination untouched. JPEG sizes are not strictly monotonic, so the search does not guarantee the absolute highest possible DPI.

For services that define 5 MB as exactly 5,000,000 bytes, use `--size 5000000B`. If memory is tight, reduce `--dpi` or `--max-dpi`. A single render is limited to 100 million pixels and 65,535 pixels per side.

## Batch processing

```bash
./scanpress a.pdf b.pdf --size 5MB -o ./uploads
./scanpress --dir ./scans --dpi 200
./scanpress --dir ./scans --recursive --size 2MB --gray -o ./uploads
```

- Each file gets its own size budget. `--dir` cannot be combined with positional inputs. It always uses batch mode, even for one file.
- `--recursive` preserves the input directory layout under `-o`. For instance, `scans/2025/a.pdf` becomes `uploads/2025/a.compressed.target-2.00MB-gray.pdf` in the last example.
- Directory scans skip symlinks, names matching ScanPress's generated output patterns, and a nested output directory. Pass a generated PDF explicitly to process it again.
- Multiple positional inputs share a flat output directory when `-o` is given. Duplicate output paths are rejected before processing. Use distinct names or `--dir --recursive` instead.
- Per-file errors do not stop later files. The final summary shows successes and failures. **Any failure produces a nonzero exit status.** Summaries go to stdout; progress, trial results, and errors go to stderr.

## Output safety and naming

Without `-o`, results are written next to each input. For `scan.pdf`, examples are `scan.compressed.200dpi.pdf` and `scan.compressed.target-5.00MB-gray.pdf`. Target names use MB rounded to two decimals and do not include JPEG quality.

**Batch outputs and automatically named outputs never replace existing files.** For one positional input, an explicit `-o file.pdf` allows replacing that file, but never the input itself. Use a different output path to keep both versions. The parent directory must exist for a single file; batch output directories are created as needed.

ScanPress writes a temporary file in the destination directory before publishing the completed PDF. The summary reports the actual DPI, quality, original and output sizes, and bytes saved. A negative change means the output grew.

## Build from source

Use stable Rust via [rustup](https://rustup.rs/), a C/C++ toolchain, Make, and libclang. The `mupdf` crate builds bundled MuPDF sources; a separate MuPDF installation is not required. On Linux the executable also uses system fontconfig.

```bash
# Debian / Ubuntu
sudo apt-get install build-essential pkg-config clang libclang-dev libfontconfig-dev

# macOS: install Xcode Command Line Tools (font-kit uses Core Text)
xcode-select --install
```

```bash
./build.sh release          # optimized executable at ./scanpress
./build.sh debug            # development executable at ./scanpress
./build.sh release --clean  # remove the local target/ after copying
cargo build --release --locked  # executable at target/release/scanpress
```

The first build compiles native code and can take several minutes. Keep `target/` for faster rebuilds. Use a release build for actual compression or timing comparisons. Windows is not currently supported.

## Performance snapshot

One Linux x86-64 comparison against `2dab79c`, built with the same Rust toolchain and `cargo build --release --locked`. The executable went from **10,276,592 to 6,974,760 bytes** (32% smaller). The input was a synthetic three-page A4 scan with 200 DPI RGB images, text, and colored shapes. Times are medians of three runs per command, not general speed guarantees.

| Options | Before | After | Selected DPI, before → after |
| --- | ---: | ---: | ---: |
| `--dpi 200` | 0.574 s | 0.361 s | 200 → 200 |
| `--dpi 200 --gray` | 0.574 s | 0.257 s | 200 → 200 |
| `--size 5MB` | 9.348 s | 1.614 s | 300 → 300 |
| `--size 1MB` | 1.940 s | 1.623 s | 84 → 127 |

The writer embeds JPEGs directly without a print-oriented color profile. Size trials stop as soon as the partial PDF is over budget. When the maximum DPI looks affordable, ScanPress tests it early and verifies the actual output length. The benefit depends on page content and the budget.

## Testing and contributing

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --release --test pipeline
```

The default suite generates small PDFs locally, including color, grayscale, multi-page, and password-protected cases. Legacy tests marked `#[ignore]` require private local fixtures and are not part of CI. Do not commit personal scans. See [AGENTS.md](AGENTS.md) for development conventions and [SPEC.md](SPEC.md) for pipeline details.

## License

[GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later).
