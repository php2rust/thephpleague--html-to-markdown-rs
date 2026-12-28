# php2rust-html-to-markdown

A port of [league/html-to-markdown](https://github.com/thephpleague/html-to-markdown)
5.2.8 (`41e24cb4`), HTML to Markdown (library name
`php2rust_html_to_markdown`). league/html-to-markdown is copyright (c) 2015
Colin O'Dell, originally by Nick Cernis, MIT
([LICENSE-UPSTREAM](../../LICENSE-UPSTREAM)). Unofficial, not affiliated
with or endorsed by The PHP League.

It was written in [twigphp--Twig-rs](https://github.com/php2rust/twigphp--Twig-rs)
for twig/markdown-extra's `html_to_markdown` filter, and moved here with its
history; Twig-rs depends on it by git.

```rust
let mut converter = php2rust_html_to_markdown::HtmlConverter::new(&php_value::PhpArray::new());
let markdown = converter.convert(b"<h1>Title</h1><p>Text</p>")?;
```

## Backends

| PHP library | Rust | Why |
|---|---|---|
| ext-dom's `DOMDocument::loadHTML()` (libxml2) | [php2rust-dom-html](https://github.com/php2rust/compatibility-tools/tree/main/crates/php2rust-dom-html) (php2rust-compatibility-tools; libxml2 2.9.14's HTML parser) | the converters read the tree libxml builds; the Rust HTML parsers (html5ever) build a different one |
| league/html-to-markdown itself | ported here | the Rust HTML-to-Markdown crates (htmd, html2md, html-to-markdown-rs, h2m) each write their own Markdown dialect; none gives league's output. The converters are ported one by one over an arena DOM, built from the tree `DOMDocument::loadHTML()` makes |
| `preg_*` | php2rust-regex (php2rust-compatibility-tools) | PCRE's semantics |
| PHP values and exceptions | php2rust-value (php2rust-compatibility-tools): options are a `PhpArray`, exceptions a `Thrown` with PHP's class and message | shared by every php2rust port, so callers (Twig-rs) pass them through |

## Contract

| Contract | Source | Evidence |
|---|---|---|
| `HtmlConverter`: options, `convert()` (sanitizing, every converter, `TableConverter`), its `InvalidArgumentException`s | `src/*.php`, `src/Converter/*.php` | HtmlConverterTest (157 of 166; 2,622 of 2,622 recorded calls equal), ElementTest (3), RawHtmlTest (7), CoerceTest (2), EnvironmentTest (1) |
| Custom converters: `HtmlConverter::add_converter()` and `add_built_in_converter()` (`getEnvironment()->addConverter()`), an environment without the default converters (`HtmlConverter::without_converters()`, `new Environment($options)`), `ElementInterface`, `ConverterInterface`, `PreConverterInterface`, `ConfigurationAwareInterface` | `src/ElementInterface.php`, `src/Converter/ConverterInterface.php`, `src/PreConverterInterface.php`, `src/ConfigurationAwareInterface.php` | `tests/custom_converter_test.rs`: 14 cases recorded from PHP (`oracle/recorders/html_to_markdown_custom_converters.php`): every element accessor, pre-converters, options, a converter that throws, replaced table cells |
| HTML made to take long: the time and memory for a conversion stay in proportion to the size of the HTML (long runs of siblings, breaks, backslashes, nested blocks) | `tests/pathological/test.php` | `tests/pathological_test.rs`: the 50 cases, at the second of their three sizes; the Markdown has the hash of PHP's (`oracle/recorders/html_to_markdown_pathological.php`) |
| Deeply nested HTML: the Markdown of PHP, where libxml 2.9.14 refuses an element below more than 256 open elements and reads nothing after it. 100,000 open elements give the Markdown of 256, on a 2 MiB stack | `DOMDocument::loadHTML()` in `src/HtmlConverter.php` | `tests/depth_test.rs`: 63 documents recorded from PHP (`oracle/recorders/html_to_markdown_depth.php`): nine kinds of element, 100 to 100,000 open |

The PHP oracle (`scripts/record.sh`, `oracle/recorders/html_to_markdown.php`)
records every `HtmlConverter::convert()` call of HtmlConverterTest, with each data set, into
`tests/data/html_to_markdown.json`; Twig-rs's markdown-extra records the
filter's 91 vectors on top of it.

## Known differences from PHP

| Area | PHP | This port | Why |
|---|---|---|---|
| A `<meta>` charset | libxml decodes the rest of the document with iconv, for the charsets which browsers support | the same, with `encoding_rs` | the Vietnamese windows-1258 keeps its combining marks apart, and some vendor characters of the East Asian charsets differ ([the list](https://github.com/php2rust/compatibility-tools/blob/main/crates/php2rs-compatibility-tools/docs/dom-html.md)) |
| E-mail links | `filter_var($href, FILTER_VALIDATE_EMAIL)` | an RFC 5321 check written from PHP's documentation (`src/email.rs`) | PHP's regular expression is not ported; addresses outside the recorded links may be judged differently |
| A converter that calls `convert()` of its own `HtmlConverter` | works, and knows where in the outer document it is | not possible: `convert()` takes `&mut self`; use a second `HtmlConverter` | [issue 13](https://github.com/php2rust/thephpleague--html-to-markdown-rs/issues/13); five tests of HtmlConverterTest are `n/a` |
| A converter that extends a built-in one | `class MyConverter extends DivConverter` | `ConverterInterface::extends()` names the built-in converter | Rust has no classes to extend; the conversion treats the output like that converter's |
| Invalid UTF-8 returned by a converter | is output as it is | not possible: a converter returns a `String` | one test of HtmlConverterTest is `n/a` |
| The `bin/html-to-markdown` command | a script that converts a file or its input | not ported | the port is a library; the six BinTest tests are `n/a` |
| `suppress_errors` | libxml's errors become PHP warnings when it is `false`; `libxml_use_internal_errors()` is restored | no effect: there are no PHP warnings and no such state | the three `testLibxmlInternalErrors` tests are `n/a` |
| `ConfigurationAwareInterface::setConfig()` | the converter shares the environment's `Configuration` object | the converter gets a copy when it is added | option changes after `add_converter()` are not seen by the converter, nor are the `__INTERNAL_` options which PHP sets during a conversion |
| `setFinalMarkdown()` called by a converter | replaces the node early; the conversion then fails with "Cannot setFinalMarkdown() on a node without a parent" | no effect | the engine keeps the tree; `convert()`'s return value is the node's Markdown |
