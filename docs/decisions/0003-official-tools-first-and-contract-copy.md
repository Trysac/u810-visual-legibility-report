# Official tools first and contract copy

Status: accepted

## Context

Checked on 2026-12-31: WCAG 2.2 (https://www.w3.org/TR/WCAG22/) gives contrast thresholds of 4.5:1 for text and 3:1 for large text and non-text elements. It is a standard, not a tool. No engine feature that measures map, shadow and colour readability on captures appeared in the pages opened; the search was not exhaustive.

## Decision

Build the measurement on captures and take the contrast formula from WCAG. The file `docs/schemas/c5-tool-report.v1.schema.json` is an exact copy of the shared C5 `tool-report.v1` contract, SHA-256 `f02112787ac614e62a795cd60e159a6399c6a4866e74eb1d4458455fc00cd3a2`.

## Consequences

If an engine ships an equivalent measure, this tool should be reviewed. A change in the contract means a new copy and a new hash here.
