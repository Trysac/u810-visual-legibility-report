# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Add the results of the engine run of 2027-01-01 in `evidence/`, and state the tested level and engine in the README.
- Add the `legibility report` command and library: WCAG 2 linear-light contrast, silhouette separation, Machado 2009 colour-blind simulation, text contrast, an advisory clarity index and a C5 tool-report.v1 report.
- Initial project structure from the factory utility template.

### Fixed

- An option is never taken as the value of another option.
- The C5 schema is an exact copy of the shared contract.
- Document the PNG formats that can be read.
