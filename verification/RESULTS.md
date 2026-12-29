# Component 7 · Independent paint checks for v2

Version 1 passed its original set of 415 Chromium comparisons again. Expanding the cases and adding two other engines exposed 207 failures in 2,010 measurements. The v2 default resolved 138 and introduced three border differences. The net gain is 135 passes. See [all affected rows](changes.csv).

| Linux reference | v1 | v2 default | v2 with selected border policy | Policy used in last column |
| --- | ---: | ---: | ---: | --- |
| Chromium Headless Shell 156.0.8078.79 | 618 / 670 | 670 / 670 | 670 / 670 | compact |
| Firefox 153.5.1esr headless | 598 / 670 | 642 / 670 | 665 / 670 | balanced |
| WebKit 26.5 via Playwright 1.62.0, build 2336 | 587 / 670 | 626 / 670 | 665 / 670 | square |
| All | 1,803 / 2,010 | 1,938 / 2,010 | 2,000 / 2,010 | |

The default always uses the same rendering policy. The final column is a separate experiment. One optional policy was applied to every fixture for a given reference. No policy switches occur per page or inside the rasterizer. The number of comparisons in which every channel of every pixel matched exactly was 732 for v1, 760 for v2 default and 791 with the selected policies. The pass criterion allows differences. These scores cannot be extrapolated to all CSS, websites or devices.

## Remaining differences

- **Backdrop blur** accounts for all ten failures in the last column. The paired `source-over` and `backdrop` references have identical underlying boxes. In both the Firefox and WebKit headless runs, adding backdrop blur changed zero pixels in every setting. In Chromium it changed between 2,026 and 7,849. The renderer preserves the blur in every mode. This observation applies to the tested software and environment. It does not establish what a browser will show on another OS, a GPU, or a normal interactive window.
- **Border geometry** accounts for 62 additional misses in the default run. Three passed in v1 and now miss by default. They are Firefox 1.5× navy `dotted2`, WebKit 1.25× white `dotted1` and WebKit 2× white `double5`. The selected policies passed these three. The optional styles are approximations. Their measurements are on the same suite used to develop them.
- Shadows, blur and sampling can still vary around boundaries, especially under non-uniform transforms. The library uses an approximate blur. Large filter regions are rejected when they exceed memory or size limits. The release is CPU-only. See [full limits](../README.md#boundaries).

## What was tested

The [83 original cases](../examples/support/cases.json) are byte-for-byte unchanged. The [51 additional cases](../examples/support/extended.json) include thin lines, fractional sizing, multiple shadows, sources outside the viewport, clipped filter chains, alpha blending, nested transforms, shifted repeating gradients, image crops, rounded images and SVG strokes. Each case has independent browser markup and Rust paint commands. The controls are synthetic static fragments. The benchmark does not run a DOM or CSS engine in Component 7.

Each engine rendered the same 134 cases in five settings. White was used at 1×, 1.25× and 2×. Navy was used at 1.5× and 1×, with the case order reversed. Chromium used the device scale factor. Firefox and WebKit used CSS zoom with a correspondingly larger viewport because their screenshot CLIs produced unscaled CSS coordinates. CSS zoom and device scaling can produce different snapping. The runner checks dimensions and the location of a solid swatch before scoring. WebKit here is a Linux reference build, distinct from a Safari desktop test.

The [Rust comparator](../examples/compare.rs) uses 144 × 112 CSS pixel cells, opaque matching backgrounds and every RGB channel. The original rules apply to both versions. Mean absolute channel error must be at most 2 out of 255 and at most 2% of pixels may have any channel off by more than 32. There is no alignment search, cropping of margins or threshold change. The CSV also reports mean error over the union of non-background pixels and the changed pixel count for the paired backdrop check. These extra statistics help expose errors in small objects.

The baseline was built from the unchanged v1 Rust sources verified against the archived v1 ZIP (SHA-256 `3706e98f5eddef5bca1f9960c2af0f92fd4b98f97b5e1dc7a017f090ae9f4a54`). Only the test harness and temporary build package name changed for that baseline. Each browser capture was reused for both versions and both v2 policy runs. Replaying all v2 measurements with the final build reproduced the CSV results byte for byte.

- [Version 1 reports](before/)
- [Version 2 default reports](after/)
- [Version 2 optional policy reports](variants/)
- [Debug](debug-tests.txt) and [release](release-tests.txt) each passed 45 tests. The [built-in checks](self-test.txt) passed 16/16.
- Rust 1.100.1 on Linux x86-64 passed formatting and Clippy with warnings denied. The Windows x64 program and tests cross-compiled. The unsigned Windows executable has not been executed on Windows. See [checksum](windows-sha256.txt), [imports](windows-imports.txt) and [crate tree](windows-crates.txt).

## Run a comparison

Use only the supplied local fixtures. Set `PAINT_CHROMIUM` and `PAINT_FIREFOX` to local executable paths for their respective runs. The WebKit option requires the Playwright CLI with its WebKit browser installed. The app itself needs none of those tools. Keep browser sandboxing enabled on a desktop. The isolated Linux test runner used a Chromium sandbox override for the local fixtures.

```powershell
$env:PAINT_ENGINE = 'chromium'
$env:PAINT_BORDERS = 'compact'
cargo run --locked --release --example compare -- 1 light chromium.csv
$env:PAINT_ENGINE = 'firefox'
$env:PAINT_BORDERS = 'balanced'
cargo run --locked --release --example compare -- 1.5 dark firefox.csv
$env:PAINT_ENGINE = 'webkit'
$env:PAINT_BORDERS = 'square'
cargo run --locked --release --example compare -- 2 light webkit.csv
```

Repeat with the other settings and fresh output names. Use compact for all three engines to reproduce the default column. The runner returns exit code 1 after writing a report if any case misses. Optional `PAINT_CAPTURE` saves the test grid at a path you specify. `PAINT_REPLAY` reads a saved reference instead of launching a browser. Use only the same engine, settings and fixture order for a replay.
