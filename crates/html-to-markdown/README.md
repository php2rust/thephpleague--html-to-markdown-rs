<a href="https://php2rust.io"><img src="https://raw.githubusercontent.com/php2rust/.github/main/php2rust.svg" alt="php2rust — PHP to Rust" width="360" height="88"></a>

[Website](https://php2rust.io) · [All projects](https://github.com/php2rust)

_php2rust is an independent project. It is not affiliated with, or endorsed by, the authors of the original PHP software._

# php2rs-thephpleague-html-to-markdown

An unofficial Rust port of
[league/html-to-markdown](https://github.com/thephpleague/html-to-markdown)
5.4.0: HTML to Markdown, as a library and a command.

[Documentation](https://docs.rs/php2rs-thephpleague-html-to-markdown) ·
[Source](https://github.com/php2rust/thephpleague--html-to-markdown-rs/tree/main/crates/html-to-markdown) ·
[Original PHP package](https://github.com/thephpleague/html-to-markdown)

```toml
[dependencies]
php2rs-thephpleague-html-to-markdown = "0.1.0"
php2rs-compatibility-tools = "0.1.0"
```

```rust
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_thephpleague_html_to_markdown::HtmlConverter;

let mut options = PhpArray::new();
options.insert("header_style", Value::from("atx"));

let mut converter = HtmlConverter::new(&options);
let markdown = converter.convert(b"<h1>Title</h1><p>Some <em>text</em></p>")?;
assert_eq!(markdown, b"# Title\n\nSome *text*");
```

Not affiliated with or endorsed by The PHP League. MIT, as the original: see
LICENSE and LICENSE-UPSTREAM for the licenses and copyright notices.

The command of the package is there too: `html-to-markdown input.html`, or
with the HTML on its standard input.

## Backends

| PHP library | Rust | Why |
|---|---|---|
| ext-dom's `DOMDocument::loadHTML()` (libxml2) | [php2rs-compatibility-tools](https://github.com/php2rust/compatibility-tools), feature `dom-html` (libxml2 2.9.14's HTML parser) | the converters read the tree libxml builds; the Rust HTML parsers (html5ever) build a different one |
| league/html-to-markdown itself | ported here | the Rust HTML-to-Markdown crates (htmd, html2md, html-to-markdown-rs, h2m) each write their own Markdown dialect; none gives league's output. The converters are ported one by one over an arena DOM, built from the tree `DOMDocument::loadHTML()` makes |
| `preg_*` | php2rs-compatibility-tools, feature `regex` | PCRE's semantics |
| PHP values and exceptions | php2rs-compatibility-tools, feature `value`: options are a `PhpArray`, exceptions a `Thrown` with PHP's class and message | shared by every php2rust port, so callers (Twig-rs) pass them through |

## Contract

| Contract | Source | Evidence |
|---|---|---|
| `HtmlConverter`: options, `convert()` (sanitizing, every converter, `TableConverter`, `StrikethroughConverter`), its `InvalidArgumentException`s | `src/*.php`, `src/Converter/*.php` | HtmlConverterTest (265 of 280; 3,721 of 3,721 recorded calls equal), ElementTest (3), RawHtmlTest (7), CoerceTest (2) |
| Custom converters: `HtmlConverter::add_converter()` and `add_built_in_converter()` (`getEnvironment()->addConverter()`), a converter that extends one of the package (`ConverterInterface::extends()`, and `convert_extending()` for `parent::convert()`), `ElementInterface`, `ConverterInterface`, `PreConverterInterface`, `ConfigurationAwareInterface` | `src/ElementInterface.php`, `src/Converter/ConverterInterface.php`, `src/PreConverterInterface.php`, `src/ConfigurationAwareInterface.php` | `tests/custom_converter_test.rs`: 14 cases recorded from PHP (`oracle/recorders/html_to_markdown_custom_converters.php`): every element accessor, pre-converters, options, a converter that throws, replaced table cells |
| `Environment` and `Configuration`: environments of one's own, `merge()`, `replace()`, `setOptions()`, the deprecated options | `src/Environment.php`, `src/Configuration.php` | EnvironmentTest (1), `tests/environment_test.rs`: 66 environments recorded from PHP (`oracle/recorders/html_to_markdown_environment.php`) |
| The command `html-to-markdown` | `bin/html-to-markdown` | BinTest (8) |
| `FILTER_VALIDATE_EMAIL`, for links to email addresses | `src/Converter/LinkConverter.php` | `tests/email_test.rs`: 1,974 addresses recorded from PHP (`oracle/recorders/html_to_markdown_email.php`) |
| HTML made to take long: the time and memory for a conversion stay in proportion to the size of the HTML (long runs of siblings, breaks, backslashes, nested blocks) | `tests/pathological/test.php` | `tests/pathological_test.rs`: the 74 cases, at the second of their three sizes; the Markdown has the hash of PHP's (`oracle/recorders/html_to_markdown_pathological.php`) |
| Deeply nested HTML: the Markdown of PHP, where libxml 2.9.14 refuses an element below more than 256 open elements and reads nothing after it. 100,000 open elements give the Markdown of 256, on a 2 MiB stack | `DOMDocument::loadHTML()` in `src/HtmlConverter.php` | `tests/depth_test.rs`: 63 documents recorded from PHP (`oracle/recorders/html_to_markdown_depth.php`): nine kinds of element, 100 to 100,000 open |

The PHP oracle (`scripts/record.sh`, `oracle/recorders/html_to_markdown.php`)
records every `HtmlConverter::convert()` call of HtmlConverterTest, with each data set, into
`tests/data/html_to_markdown.json`; Twig-rs's markdown-extra records the
filter's 91 vectors on top of it.

## Known differences from PHP

They are listed in [docs/differences.md](https://github.com/php2rust/thephpleague--html-to-markdown-rs/blob/main/docs/differences.md).
