# Engine evidence, 2027-01-01

- Level: **L2**
- Engine: generated images; no engine is needed
- System: Windows 11
- Tool commit: `924514d9`, or the last commit before it for the cases run earlier that day

The level holds only for this engine and version.

| Case | Expected | Observed |
|---|---|---|
| 12 generated captures ordered from clear to confusing | same order | 66 of 66 pairs agree; index from 70.64 to 31 |
| Two units with almost the same silhouette | reported | `silhouette-close`, value 0 under the limit 0.15 |
| Unit with the colour of the ground | reported | `unit-low-contrast` 1.01 under 3 and `unit-floor-match` 0.0026 under 0.05 |

## Reports

Reports written by the tool in these runs:

- [caps.report.json](caps.report.json)
- [twins.report.json](twins.report.json)
- [camo.report.json](camo.report.json)

## Limits

- A first set of generated captures gave 64 of 66 pairs. Its generator did not guarantee that each image was less clear than the one before, so the generator was changed. The tool and its limits were not. The first set was not measured to prove that cause.
- The index orders captures of one game only. It is advisory.
