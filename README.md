<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# thephpleague--html-to-markdown-rs

## Purpose

The main purpose of php2rust is to support the migration of applications
built on PHP's Symfony framework to Rust. The long-term goal is to replace
all non-Rust code in those applications while preserving application behavior.

Dependencies are ported as separate projects to keep the code modular,
reduce complexity, and make each component easier to develop and maintain.

**These ports are migration components, not drop-in replacements for PHP
packages.** They provide building blocks for converting applications to Rust;
they are not intended to be installed in an existing PHP application as
package substitutes. Supported behavior is limited to each project's
documented scope.

An unofficial Rust port of [league/html-to-markdown](https://github.com/thephpleague/html-to-markdown) 5.4.0. The upstream revision is pinned in `parity/packages.tsv`; each crate's README lists its contract, and [docs/differences.md](docs/differences.md) the known differences from PHP.

| Directory | Crate | Ports |
|---|---|---|
| [`crates/html-to-markdown/`](crates/html-to-markdown) | php2rs-thephpleague-html-to-markdown | league/html-to-markdown: BinTest, EnvironmentTest, HtmlConverterTest (2,622 recorded calls, from PHP 8.4.27, `scripts/record.sh`), CoerceTest, ElementTest, RawHtmlTest, the 50 pathological cases, custom converters (14 recorded cases) and deeply nested HTML (63 recorded documents); moved here with its history from twigphp--Twig-rs, which depends on it by git |

`old-names/php2rust-html-to-markdown` is the old name of the crate, for
repositories that still use it.

## Checks

There is no hosted CI. Run every gate locally, from any directory:

```sh
python scripts/port_check.py
```

It runs `cargo +nightly fmt --check` (rustfmt.toml has nightly-only options),
clippy with `-D warnings` (the workspace has no optional features, so
this covers `--all-features`), `cargo test --workspace --all-features`,
the script tests and the sources, parity and classes checks.
It reuses `dev_check.py full`, which runs the same with
the pinned toolchain's `cargo fmt`. Every check runs even after a
failure; the failures are listed at the end.

Not affiliated with or endorsed by The PHP League. See LICENSE and LICENSE-UPSTREAM for copyright and license notices.

