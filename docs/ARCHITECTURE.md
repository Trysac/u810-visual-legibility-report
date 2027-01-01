# Architecture

`visual-legibility-report` is a pure library behind the `legibility` command. It has no dependencies.

## Modules

| Module | Role |
|---|---|
| `png` | PNG decoder (8-bit, non-interlaced, inflate included) and a PNG writer using stored deflate blocks |
| `json` | JSON parser (4 MiB, depth 32) and serializer |
| `sha256` | Digests for the `inputs` and `config_sha256` fields |
| `analysis` | Regions, limits, colour maths, measures of one capture, clarity index |
| `run` | Batch run: C5 report, `legibility.json`, images, exit code |
| `cli` | Argument parsing and file access of the command |

## Measures

- Contrast is the WCAG 2 ratio `(L1 + 0.05) / (L2 + 0.05)` on relative luminance computed in linear light. Region colours are averaged in linear light, never on sRGB values.
- Silhouette: the pixels of a unit region that differ from the mean background colour (linear distance above 0.05) form a mask. The mask is scaled by nearest sample from the region bounding box to `silhouette_size` squared cells. The difference of two units is the share of differing cells.
- Colour-blind simulation uses the Machado, Oliveira and Fernandes (2009) matrices at severity 1.0, applied to linear RGB.
- Text contrast: the most common 4-bit colour of an `interface` region is its background. Pixels at least half as far from it (in luminance) as the farthest pixel are the text.
- Path cleanliness is `1 - sd/0.25` of the linear luminance of the path pixels, clamped to 0..1. The constants 0.05 and 0.25 are fixed starting values.
- The clarity index is `100 * weighted mean` of contrast, silhouette separation and path cleanliness. Weights and scales come from the limits file (`docs/example-limits.json` is an example, not validated). It orders captures of the same game only.

## Reports

The C5 `tool-report.v1` report is checked in tests against the shape of `docs/schemas/c5-tool-report.v1.schema.json`. The verdict is `advisory` when something was measured and `not_measured` otherwise; it is never `fail`. A missing limit is a `no-limit` finding with severity `error`. Extra values (method, source URL, colour space, per-capture measures) are written to `legibility.json`.

## Limits

Images up to 4,194,304 pixels and 64 MiB, at most 1000 captures and 1000 regions, JSON up to 4 MiB. JPEG input is skipped with a `jpeg-input` warning. Existing files in the output folder are replaced only with `--apply`.
