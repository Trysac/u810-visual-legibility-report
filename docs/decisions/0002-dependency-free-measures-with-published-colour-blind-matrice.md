# Dependency-free measures with published colour-blind matrices

Status: accepted (generated, pending human review)

## Context

The report must measure contrast in linear light, simulate colour blindness with a published method, read PNG captures and emit the C5 tool-report.v1 contract, while the request allows no dependencies and requires the logic to live in a library behind a command.

## Decision

Implement PNG decoding and encoding, inflate, SHA-256 and JSON in the crate. Compute WCAG 2 contrast on linear-light relative luminance. Simulate protanopia, deuteranopia and tritanopia with the Machado, Oliveira and Fernandes (2009) matrices at severity 1.0 on linear RGB, and record the method and source_url in legibility.json. The C5 verdict is advisory or not_measured, never fail. JPEG input is skipped with a warning finding because compression adds noise.

## Consequences

No dependency risk and a single auditable code path, but the PNG decoder covers 8-bit non-interlaced images only and ignores alpha, and the writer uses uncompressed deflate, so output images are larger. The clarity index, weights, thresholds and scales are starting values that are not validated.
