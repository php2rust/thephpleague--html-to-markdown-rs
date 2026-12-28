//! Port of league/html-to-markdown 5.2.8 (`League\HTMLToMarkdown`).
//!
//! `HtmlConverter`, its `Configuration`, `Element` and the converters of
//! the default environment, plus `TableConverter` (what twig/markdown-extra's
//! `html_to_markdown` filter uses). Exceptions are php-value's [`Thrown`]
//! (class and message as PHP throws them).
//!
//! The modules follow the files of the PHP package. As in PHP, the tree is
//! converted in place, children first: each node is replaced by a text node
//! that holds its Markdown, and a converter reads the node's text, its
//! canonical form (`C14N()`) and its neighbours as they are at that moment.
//! The final `saveHTML()` escapes the text and `html_entity_decode()` undoes
//! it, so the Markdown of the root is the document.
//!
//! Converters of one's own are added with [`HtmlConverter::add_converter`]
//! ([`interfaces`]).
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php src/Environment.php src/HtmlConverterInterface.php

mod backticks;
mod configuration;
mod converter;
mod dom;
mod element;
mod email;
mod emphasis_neighbors;
mod encodings;
mod engine;
pub mod interfaces;
mod line_start;
mod link_syntax;
mod nesting_limit;
mod no_break_spaces;
mod preceding_markdown;
mod raw_html;
mod text;

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, LazyLock};

use php_pcre::{Pcre, PcreError};
use php_value::{PhpArray, Thrown};

pub use self::configuration::{Configuration, coerce_to_string};
use self::converter::{Converter, DEFAULT_CONVERTER, DEFAULT_ENVIRONMENT};
use self::dom::Dom;
use self::engine::Engine;
use self::interfaces::SharedConverter;
pub use self::interfaces::{
    BuiltInConverter, ConfigurationAwareInterface, ConverterInterface, ElementInterface,
    PreConverterInterface,
};
use self::text::is_php_space;

/// The state of the converters that keep it between conversions.
#[derive(Debug, Clone, Default)]
struct State {
    /// `ListItemConverter::$listItemStyle`.
    list_item_style: Option<String>,
    /// `TableConverter::$columnAlignments` (`null` is `None`).
    column_alignments: Option<Vec<&'static str>>,
    /// `TableConverter::$caption`.
    caption: Option<String>,
}

/// The converters of the environment, by tag.
#[derive(Clone, Default)]
struct Converters(BTreeMap<String, Entry>);

/// A converter in the environment.
#[derive(Clone)]
enum Entry {
    BuiltIn(BuiltInConverter),
    /// One added with `addConverter()`, and the built-in converter which it
    /// extends.
    Added(SharedConverter, Option<BuiltInConverter>),
}

impl fmt::Debug for Converters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.keys()).finish()
    }
}

impl Converters {
    /// `getConverterByTag($tag)`.
    fn get(&self, tag: &str) -> Converter<'_> {
        match self.0.get(tag).or_else(|| self.0.get(DEFAULT_CONVERTER)) {
            Some(Entry::BuiltIn(converter)) => Converter::BuiltIn(*converter),
            Some(Entry::Added(converter, parent)) => Converter::Added(converter, *parent),
            None => Converter::BuiltIn(BuiltInConverter::Default),
        }
    }

    fn add_built_in(&mut self, converter: BuiltInConverter) {
        for &tag in converter.supported_tags() {
            self.0.insert(tag.to_owned(), Entry::BuiltIn(converter));
        }
    }
}

/// A converter's lock poisoned by a panic in an earlier call.
fn poisoned() -> Thrown {
    Thrown::new(
        "LogicException",
        "A converter panicked in an earlier call",
        0,
    )
}

fn pattern(pattern: &LazyLock<Result<Pcre, PcreError>>) -> Result<&Pcre, Thrown> {
    pattern
        .as_ref()
        .map_err(|e| Thrown::new("LogicException", e.to_string(), 0))
}

/// `HtmlConverter`.
#[derive(Debug, Clone)]
pub struct HtmlConverter {
    config: Configuration,
    converters: Converters,
    state: State,
}

impl HtmlConverter {
    /// `new HtmlConverter($options)`: the default environment with these
    /// options over the defaults.
    #[must_use]
    pub fn new(options: &PhpArray) -> Self {
        let mut converters = Converters::default();
        for &converter in DEFAULT_ENVIRONMENT {
            converters.add_built_in(converter);
        }
        Self::with_environment(Configuration::with_defaults(options), converters)
    }

    /// `new HtmlConverter(new Environment($options))`: an environment with
    /// `DefaultConverter` alone, and only these options, without the
    /// defaults.
    #[must_use]
    pub fn without_converters(options: &PhpArray) -> Self {
        let mut converters = Converters::default();
        converters.add_built_in(BuiltInConverter::Default);
        Self::with_environment(Configuration::new(options), converters)
    }

    fn with_environment(config: Configuration, converters: Converters) -> Self {
        Self {
            config,
            converters,
            state: State {
                column_alignments: Some(Vec::new()),
                ..State::default()
            },
        }
    }

    /// `getEnvironment()->addConverter(new CodeConverter())` and the like.
    pub fn add_built_in_converter(&mut self, converter: BuiltInConverter) {
        self.converters.add_built_in(converter);
    }

    /// `getEnvironment()->addConverter(new TableConverter())`.
    pub fn add_table_converter(&mut self) {
        self.add_built_in_converter(BuiltInConverter::Table);
    }

    /// `getEnvironment()->addConverter($converter)`: the converter gets
    /// the configuration if it is configuration-aware, then converts the
    /// tags it supports, in place of the converter they had.
    ///
    /// # Errors
    ///
    /// A converter whose lock is poisoned (a panic in an earlier call).
    #[expect(
        clippy::disallowed_types,
        reason = "each tag shares the converter object, as in PHP"
    )]
    pub fn add_converter(&mut self, converter: &SharedConverter) -> Result<(), Thrown> {
        let (tags, parent) = {
            let mut c = converter.lock().map_err(|_| poisoned())?;
            if let Some(aware) = c.as_configuration_aware() {
                aware.set_config(self.config.clone());
            }
            (c.get_supported_tags(), c.extends())
        };
        for tag in tags {
            self.converters
                .0
                .insert(tag, Entry::Added(Arc::clone(converter), parent));
        }
        Ok(())
    }

    /// `getConfig()`.
    #[must_use]
    pub const fn config(&self) -> &Configuration {
        &self.config
    }

    /// `getConfig()`, to change the options.
    pub const fn config_mut(&mut self) -> &mut Configuration {
        &mut self.config
    }

    /// `convert($html)`.
    ///
    /// # Errors
    ///
    /// `InvalidArgumentException`s: a document without an `<html>`
    /// element, an option that cannot be a string.
    pub fn convert(&mut self, html: &[u8]) -> Result<Vec<u8>, Thrown> {
        if html.iter().all(|&b| is_php_space(b)) {
            return Ok(Vec::new());
        }
        let dom =
            Dom::parse(html).map_err(|e| Thrown::new("RuntimeException", e.to_string(), 0))?;
        let Some(root) = dom.first_named("html") else {
            return Err(Thrown::new(
                "InvalidArgumentException",
                "Invalid HTML was provided",
                0,
            ));
        };
        let root = dom.element(root);
        let mut engine = Engine::new(dom, &self.config, &self.converters, &mut self.state)?;
        engine.convert_children(root)?;
        Ok(sanitize(&engine.dom.markdown()))
    }
}

/// `HtmlConverter::sanitize()` on the decoded document.
fn sanitize(markdown: &str) -> Vec<u8> {
    let mut markdown = text::trim(markdown);
    // In the order they are expected
    for tag in [
        "<html>", "</html>", "<body>", "</body>", "<head>", "</head>", "&#xD;",
    ] {
        let without = if tag.contains('/') {
            markdown.strip_suffix(tag)
        } else {
            markdown.strip_prefix(tag)
        };
        markdown = without.unwrap_or(markdown);
    }
    let mut markdown = markdown
        .trim_matches(['\n', '\r', '\0', '\x0B'])
        .as_bytes()
        .to_vec();
    if let Some(start) = front_matter_start(&markdown) {
        markdown[start..start + 3].copy_from_slice(b"***");
    }
    markdown
}

/// Where the `---` is which everything up to another one of these, or `...`,
/// would be taken for front matter after, and left out along with the start of
/// any code block which that one is inside of.
///
/// Some parsers ignore a byte order mark before the first, and take any of
/// these bytes for a line break before the other, even as part of a character
/// such as `Å`.
fn front_matter_start(markdown: &[u8]) -> Option<usize> {
    let start = if markdown.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    let line = markdown[start..].strip_prefix(b"---")?;
    let spaces = line
        .iter()
        .take_while(|&&b| matches!(b, b' ' | b'\t'))
        .count();
    let rest = &line[spaces..];
    (rest.starts_with(b"\n")
        && rest.windows(4).any(|end| {
            matches!(end[0], b'\n' | b'\r' | 0x0b | 0x0c | 0x85)
                && matches!(&end[1..], b"---" | b"...")
        }))
    .then_some(start)
}

/// tests/EnvironmentTest.php.
#[cfg(test)]
#[expect(non_snake_case, reason = "the names of the upstream tests")]
mod tests {
    use super::*;

    #[test]
    fn testCreation() {
        let converter = HtmlConverter::new(&PhpArray::new());
        let converters = &converter.converters;
        assert!(converters.get("h3").is(BuiltInConverter::Header));
        assert!(converters.get("img").is(BuiltInConverter::Image));
    }
}
