//! Port of league/html-to-markdown 5.2.7 (`League\HTMLToMarkdown`).
//!
//! `HtmlConverter`, its `Configuration`, `Element` and the converters of
//! the default environment, plus `TableConverter` (what twig/markdown-extra's
//! `html_to_markdown` filter uses). Exceptions are the compatibility tools' [`Thrown`]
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
//! Upstream: league/html-to-markdown src/HtmlConverter.php src/HtmlConverterInterface.php

mod backticks;
mod configuration;
mod converter;
mod dom;
mod element;
mod email;
mod emphasis_neighbors;
mod engine;
mod environment;
pub mod interfaces;
mod line_start;
mod link_syntax;
mod nesting_limit;
mod no_break_spaces;
mod preceding_markdown;
mod raw_html;
mod text;

use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::{PhpArray, Thrown};

pub use self::configuration::{Configuration, coerce_to_string};
pub use self::converter::{BuiltInConverter, Converter};
use self::dom::Dom;
use self::engine::Engine;
pub use self::environment::Environment;
use self::interfaces::SharedConverter;
pub use self::interfaces::{
    ConfigurationAwareInterface, ConverterInterface, ElementInterface, PreConverterInterface,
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
    environment: Environment,
    state: State,
}

impl HtmlConverter {
    /// `new HtmlConverter($options)`: the default environment with these
    /// options over the defaults.
    #[must_use]
    pub fn new(options: &PhpArray) -> Self {
        Self::with_environment(Environment::default_with_configuration(
            Configuration::with_defaults(options),
        ))
    }

    /// `new HtmlConverter($environment)`: the environment as it is, without
    /// the default options.
    #[must_use]
    pub fn with_environment(environment: Environment) -> Self {
        Self {
            environment,
            state: State {
                column_alignments: Some(Vec::new()),
                ..State::default()
            },
        }
    }

    /// `getEnvironment()`.
    #[must_use]
    pub const fn environment(&self) -> &Environment {
        &self.environment
    }

    /// `getEnvironment()`, to add converters or change the options.
    pub const fn environment_mut(&mut self) -> &mut Environment {
        &mut self.environment
    }

    /// `getEnvironment()->addConverter(new TableConverter())`.
    pub fn add_table_converter(&mut self) {
        self.environment
            .add_built_in_converter(BuiltInConverter::Table);
    }

    /// `getEnvironment()->addConverter($converter)`:
    /// [`Environment::add_converter`].
    ///
    /// # Errors
    ///
    /// A converter whose lock is poisoned (a panic in an earlier call).
    pub fn add_converter(&mut self, converter: &SharedConverter) -> Result<(), Thrown> {
        self.environment.add_converter(converter)
    }

    /// `getConfig()`.
    #[must_use]
    pub const fn config(&self) -> &Configuration {
        self.environment.config()
    }

    /// `getConfig()`, to change the options.
    pub const fn config_mut(&mut self) -> &mut Configuration {
        self.environment.config_mut()
    }

    /// `setOptions($options)`: sets each option, and returns the converter.
    pub fn set_options(&mut self, options: &PhpArray) -> &mut Self {
        for (key, value) in options.iter() {
            self.config_mut().set_option(key.clone(), value.clone());
        }
        self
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
        let mut engine = Engine::new(dom, &self.environment, &mut self.state)?;
        engine.convert_children(root)?;
        Ok(sanitize(&engine.dom.markdown()).as_bytes().to_vec())
    }
}

/// `HtmlConverter::sanitize()` on the decoded document.
fn sanitize(markdown: &str) -> &str {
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
    markdown.trim_matches(['\n', '\r', '\0', '\x0B'])
}
