# visual-legibility-report

> **Level: L2.** Tested on 2027-01-01 on generated images, on Windows. Game captures classified by a person are still pending. Cases, results and limits: [evidence/2027-01-01](evidence/2027-01-01/README.md).

Command-line report that measures contrast, silhouette separation, colour-blind and text legibility of game screenshots and gives each one an advisory clarity index. The index orders captures of the same game only.

## Install

Install from the repository until the crate is published:

```sh
cargo install --git https://github.com/Trysac/u810-visual-legibility-report
```

## Usage

```sh
legibility report captures/ --regions zones.json --limits limits.json --out report-dir
```

`zones.json` lists regions of kind `unit`, `path`, `background` and `interface`, each with a `name` and either `rect` (`[x, y, width, height]`) or `mask` (a PNG path relative to `zones.json`). `docs/example-limits.json` is an example limits file with starting values that are not validated. Captures must be PNG; JPEG files are skipped with a `jpeg-input` warning.

The output folder receives `report.json` (C5 `tool-report.v1`), `legibility.json` and, per capture, `greyscale.png` and `confusing_zones.png`. Existing files are replaced only with `--apply`. `--local-set <folder>` reads `ranking.json` (`{"order": [names, clear to confused]}`) and records in `local_set_pairs` how many pairs the index orders the same way.

Captures and masks must be 8-bit, non-interlaced PNG files. Palettes stored at 1, 2 or 4 bits per pixel, which some encoders choose for images with few colours, 16-bit and interlaced files are reported as `unreadable-input` and never measured.

Exit codes: 0 pass or advisory, 1 error findings, 2 usage or configuration, 3 not measured. The verdict is never `fail`: a capture that cannot be read adds an error finding, so the command exits 1 while the verdict stays `advisory`.

## Library

```rust
use visual_legibility_report::{contrast_ratio, parse_hex};

let white = parse_hex("#FFFFFF").unwrap();
let grey = parse_hex("#777777").unwrap();
assert_eq!(format!("{:.2}", contrast_ratio(white, grey)), "4.48");
```

The design is described in `docs/ARCHITECTURE.md`. The weights, thresholds and scales are configurable starting values and are not validated.
