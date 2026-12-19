# ScanPress

Rust 2021 library and CLI for local, lossy compression of scanned PDFs. Read `README.md` for the user contract and `SPEC.md` for the pipeline. Keep both in sync when changing flags, defaults, output policy or the compression algorithm.

## Build and test

Use stable Rust, Make, a C/C++ compiler and libclang. Linux builds also need `pkg-config` and `libfontconfig-dev`. MuPDF is compiled from bundled sources; keep `target/` between runs.

- Build: `cargo build --locked` or `cargo build --locked --release`.
- Copy the executable to `./scanpress`: `./build.sh debug` or `./build.sh release`. Only `--clean` removes the local build cache.
- Format: `cargo fmt` and `cargo fmt --check`.
- Lint: `cargo clippy --locked --all-targets -- -D warnings`.
- Public API docs: `RUSTDOCFLAGS='-D warnings -D missing-docs' cargo doc --locked --no-deps --lib`.
- Default suite: `cargo test --locked`. Run this before pushing; `--lib` alone misses CLI and end-to-end regressions.
- Focused tests: `cargo test --locked --lib`, `cargo test --locked --test cli`, `cargo test --locked --test pipeline`, `cargo test --locked --test compression`.
- For rendering or encoder changes also run `cargo test --locked --release --test pipeline`.

The default tests run without external documents. Generate small fixtures with `tests/common/mod.rs` and use temporary directories. The ignored legacy cases in `tests/compression.rs` depend on private files under `tests/fixtures/`. Do not commit scans, generated PDFs, local binaries or build output.

## Project map

- `src/lib.rs` — public exports.
- `src/bin/scanpress.rs` — clap arguments, directory discovery, batch planning, progress display, summaries and exit codes.
- `src/config.rs` — size parsing, path resolution, validation, `CompressionTaskConfig` and `CompressionResult`.
- `src/compress/mod.rs` — document checks, progress callbacks, mode dispatch and safe file publication.
- `src/compress/renderer.rs` — MuPDF page rendering and `jpeg-encoder` encoding.
- `src/compress/pdf_builder.rs` — `pdf-writer` page/image objects, original point dimensions and early budget checks.
- `src/compress/searcher.rs` — DPI search, upper-bound probe and JPEG quality fallback.
- `.github/workflows/` — CI on pushes and PRs to `main`; release artifacts and checksums on `v*` tags. Match the Cargo version to the tag. For a packaging-only retry, dispatch `release.yml` on `main` with the existing `tag`; do not move a published tag. Keep the Linux build on a compatible glibc baseline. macOS uses Core Text, not Homebrew fontconfig.

## Invariants

- Exactly one of fixed DPI or a positive byte budget. Revalidate the final destination after any batch path changes. Never replace an input, even through a hard link or symlink.
- Use `run_compression_new` for generated names and batches. Only an explicit single-file `-o` opts into `run_compression` replacement. Publish via a temporary file in the destination directory.
- Render pages sequentially: MuPDF's `Document` is not `Sync`. Check dimensions before allocation. Do not clone the full RGB pixmap for JPEG encoding.
- Grayscale starts with RGB. Compact rounded BT.601 luma in place and encode one channel. Match the JPEG to `/DeviceGray` or `/DeviceRGB`; do not patch serialized PDF bytes.
- A size miss is distinct from a render error. Never publish an empty or partial PDF. Verify the final serialized length against the exact byte limit, not a rounded MB value or an estimate.
- Preserve page order and dimensions. Keep stdout for summaries and stderr for progress/errors. A partial batch failure must produce a nonzero exit status.
- Compare performance with release builds on the same inputs and toolchain. Record binary bytes, elapsed time, peak memory, selected DPI/quality and output bytes. Avoid trading away readability just to improve timings.

## Style

- No comments in code unless documenting public API. Public API items must have `///` doc comments.
- CLI help text and error messages are in English.
- Keep `Cargo.lock` committed. Make dependency changes deliberately and check the release size when changing native features.
