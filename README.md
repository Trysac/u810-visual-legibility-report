# visual-legibility-report

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/Trysac/u810-visual-legibility-report/actions/workflows/ci.yml/badge.svg)](https://github.com/Trysac/u810-visual-legibility-report/actions/workflows/ci.yml)

Command-line report that measures contrast, silhouette separation, colour-blind and text legibility of game screenshots and gives each one an advisory clarity index

## Problem

Describe in two or three sentences the concrete problem this utility solves, who hits it, and what
they do today without it. Replace this paragraph when the first real feature lands.

## Install

```sh
cargo add trysac-visual-legibility-report --git https://github.com/Trysac/u810-visual-legibility-report
```

Requires Rust 1.88 or newer. No dependencies outside the standard library.

## Usage

```rust
use visual_legibility_report::{Error, normalize};

// normalize trims surrounding whitespace and lower-cases the text.
assert_eq!(normalize("  Hello World ").as_deref(), Ok("hello world"));

// Blank input is rejected explicitly instead of returning an empty string.
assert_eq!(visual_legibility_report::normalize("   "), Err(Error::Blank));
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md) and [decisions](docs/decisions/)
- [Testing](docs/TESTING.md) and [security](docs/SECURITY.md)
- [Project record](docs/PROJECT.md) and [stack](docs/STACK.md)
- [Changelog](CHANGELOG.md) and [contributing guide](CONTRIBUTING.md)

## How to verify

Run `make ci` from the repository root. It runs the same gate as the factory and CI, and it must pass before a pull request.

## License

[MIT](LICENSE) (c) 2027 Miguel Gomez
