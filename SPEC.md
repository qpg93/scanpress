# ScanPress — implementation notes

The [README](README.md) defines the CLI behavior. This document describes the rendering and output contracts used by the library and CLI.

## Task lifecycle

1. `prepare_compression_task` resolves paths, validates the input extension and settings, and builds a `CompressionTaskConfig`. Exactly one of `dpi` and `size_limit_bytes` must be set. `--size` uses powers of 1024 and truncates fractional bytes.
2. The CLI plans batch destinations before processing. A directory scan uses a sorted list of regular PDFs. With a directory root and `-o`, each output is relative to that root. Multiple positional files use only their generated filenames under `-o`.
3. `run_compression` and `run_compression_new` validate the final task, including same-file checks. The latter also refuses to replace an existing destination. The CLI uses replacement only for a single positional input with an explicit output file.
4. Open one MuPDF `Document` per input. Reject non-PDF content, password-required files and empty documents. Read the original file size for the result summary.
5. Render at a fixed DPI or search for a complete PDF that meets the size limit. A failed search is an error, not an empty byte vector.
6. Write the completed bytes to a `NamedTempFile` in the destination directory, then publish with `persist` or `persist_noclobber`. Only after publication report completion and return `CompressionResult`.

## Rendering and PDF assembly

`src/compress/renderer.rs` loads one page at a time. `Document` is not `Sync`; do not share it across rendering threads. Scale the visible page bounds from points to pixels by `dpi / 72`, checking the projected dimensions before allocating the RGB pixmap. Reject a render exceeding 100 million pixels or 65,535 pixels on either side.

- **Color:** pass the packed RGB samples directly to `jpeg-encoder` using 4:4:4 sampling. The SIMD feature selects supported CPU paths at runtime.
- **Gray:** render the same RGB pixmap, then compact one luma byte per pixel into the front of its sample buffer. Use rounded BT.601 luma `(299R + 587G + 114B + 500) / 1000`. Encode only that prefix as a single-channel JPEG.

`src/compress/pdf_builder.rs` writes a `pdf-writer` image XObject per page with `/DCTDecode`, eight bits per component, and `/DeviceRGB` or `/DeviceGray` matching the encoded JPEG. Map the unit image to the page's width and height in points, not its rounded pixel dimensions. Keep the original page order. The output contains no reusable text layer, interactive forms, or document structure from the source.

## Size search

`src/compress/searcher.rs` uses inclusive binary search. A trial can finish with PDF bytes, stop early because the assembled pages already exceed the budget, or fail with an error. Do not treat rendering errors as size misses.

1. Search the DPI range at the requested quality. If a fitting candidate's size scaled by the ratio of pixel areas predicts that the upper bound will fit, try that bound early. If the prediction was optimistic, continue searching below it.
2. Check the **finished** byte count against the limit: the page tree, cross-reference table and trailer also consume bytes. Only keep complete, nonempty candidates that fit. JPEG size need not increase monotonically; optimality is approximate, the size bound is exact.
3. If no DPI fits, use the minimum DPI and search qualities below the requested one. The lower bound is 40 when starting at 40 or above, otherwise 1. Do not retry the failed starting quality.
4. If no candidate fits, return `Unable to reach target size` without creating or replacing a PDF.

## Progress and errors

A `ProgressCallback` receives `(current, total, ProgressMsg)`. `Label` updates transient status; `Line` reports trial results. The tracker estimates page renders, removes skipped pages and accounts for extra probes and quality fallback. Its total can change. Completion is reported only on a successful write.

The CLI uses stderr for progress and diagnostics and stdout for result summaries. A batch rejects duplicate planned destinations before processing, continues after individual file failures, prints counts, and exits unsuccessfully if any file failed.

## Verification

`tests/common/mod.rs` generates deterministic colored pages with different dimensions. `tests/pipeline.rs` reopens the resulting PDFs with MuPDF and checks page geometry, channel values, fallback, early termination, failure safety and aliases. `tests/cli.rs` covers argument errors, batch discovery, output layout and exit status. See [AGENTS.md](AGENTS.md) for the exact commands.
