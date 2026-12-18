//! Port of league/html-to-markdown 5.1.1 (`League\HTMLToMarkdown`).
//!
//! `HtmlConverter`, its `Configuration`, `Element` and the converters of
//! the default environment, plus `TableConverter` (what twig/markdown-extra's
//! `html_to_markdown` filter uses). Exceptions are php-value's [`Thrown`]
//! (class and message as PHP throws them).
//!
//! PHP converts the DOM tree in place, replacing each node by a text node
//! that holds its Markdown, children first; a converter reads the node's
//! text (`nodeValue`), its canonical form (`C14N()`) and its neighbours as
//! they are at that moment. Here the tree is not changed: each node keeps
//! the Markdown it was replaced by ([`Engine::replaced`]), and the
//! accessors answer as the PHP tree would (an earlier sibling is already
//! text, a later one is not, `getPreviousSibling()` is the node the
//! sibling was before it was replaced). The final `saveHTML()` escapes the
//! text and `html_entity_decode()` undoes it, so the Markdown of the root
//! is the document; `C14N()` followed by `html_entity_decode()` is the
//! node's markup with its text and attribute values as they are.
//!
//! Converters of one's own are added with [`HtmlConverter::add_converter`]
//! ([`interfaces`]).
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php src/Configuration.php src/Coerce.php src/Element.php src/Environment.php src/Converter/BlockquoteConverter.php src/Converter/CodeConverter.php src/Converter/CommentConverter.php src/Converter/DefaultConverter.php src/Converter/DivConverter.php src/Converter/EmphasisConverter.php src/Converter/HardBreakConverter.php src/Converter/HeaderConverter.php src/Converter/HorizontalRuleConverter.php src/Converter/ImageConverter.php src/Converter/LinkConverter.php src/Converter/ListBlockConverter.php src/Converter/ListItemConverter.php src/Converter/ParagraphConverter.php src/Converter/PreformattedConverter.php src/Converter/TableConverter.php src/Converter/TextConverter.php src/HtmlConverterInterface.php

mod dom;
mod email;
pub mod interfaces;

use std::fmt;
use std::sync::{Arc, LazyLock};

use php_pcre::{Pcre, PcreError};
use php_value::{Key, PhpArray, PhpString, Thrown, Value, ops};

use self::dom::{Dom, Kind, NodeId, is_php_space};
pub use self::interfaces::{
    ConfigurationAwareInterface, ConverterInterface, ElementInterface, PreConverterInterface,
};
use self::interfaces::{Element, SharedConverter};

/// `HtmlConverter`'s default options, in PHP's order.
fn defaults() -> PhpArray {
    let mut options = PhpArray::new();
    let string = |s: &str| Value::String(PhpString::from(s));
    options.insert("header_style", string("setext"));
    options.insert("suppress_errors", Value::Bool(true));
    options.insert("strip_tags", Value::Bool(false));
    options.insert("strip_placeholder_links", Value::Bool(false));
    options.insert("bold_style", string("**"));
    options.insert("italic_style", string("*"));
    options.insert("remove_nodes", string(""));
    options.insert("hard_break", Value::Bool(false));
    options.insert("list_item_style", string("-"));
    options.insert("preserve_comments", Value::Bool(false));
    options.insert("use_autolinks", Value::Bool(true));
    options.insert("table_pipe_escape", string("\\|"));
    options.insert("table_caption_side", string("top"));
    options
}

/// `array_replace_recursive($base, $replacements)`.
fn replace_recursive(base: &mut PhpArray, replacements: &PhpArray) {
    for (key, value) in replacements.iter() {
        match (base.get_mut(key), value) {
            (Some(Value::Array(inner)), Value::Array(more)) => replace_recursive(inner, more),
            _ => base.insert(key.clone(), value.clone()),
        }
    }
}

/// `Configuration`: the options.
#[derive(Debug, Clone)]
pub struct Configuration {
    config: PhpArray,
}

impl Configuration {
    /// `getOption($key, $default)`: the option, or `$default` when it is
    /// not set or null.
    #[must_use]
    pub fn get_option(&self, key: &str, default: Value) -> Value {
        match self.config.get(&Key::from(key)) {
            Some(Value::Null) | None => default,
            Some(value) => value.clone(),
        }
    }

    /// `setOption($key, $value)`.
    pub fn set_option(&mut self, key: &str, value: Value) {
        self.config.insert(key, value);
    }

    fn truthy(&self, key: &str) -> bool {
        self.get_option(key, Value::Null).is_truthy()
    }

    fn string(&self, key: &str, default: &str) -> Result<String, Thrown> {
        coerce_to_string(&self.get_option(key, Value::from(default)))
    }
}

/// `Coerce::toString()`.
///
/// # Errors
///
/// An `InvalidArgumentException` for an array or an object without
/// `__toString()`.
pub fn coerce_to_string(value: &Value) -> Result<String, Thrown> {
    let bytes = match value {
        Value::Array(_) | Value::Resource(_) => None,
        Value::Object(o) if !o.is_stringable() => None,
        other => Some(ops::to_string(other)?),
    };
    bytes
        .map(|s| String::from_utf8_lossy(s.as_bytes()).into_owned())
        .ok_or_else(|| {
            Thrown::new(
                "InvalidArgumentException",
                "Cannot coerce this value to string",
                0,
            )
        })
}

/// `(string) $value`, for the options PHP concatenates.
fn php_string(value: &Value) -> Result<String, Thrown> {
    Ok(String::from_utf8_lossy(ops::to_string(value)?.as_bytes()).into_owned())
}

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

/// The converters added with `addConverter()`, by tag.
#[derive(Clone, Default)]
struct Converters(Vec<(String, SharedConverter)>);

impl fmt::Debug for Converters {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(tag, _)| tag))
            .finish()
    }
}

impl Converters {
    /// `getConverterByTag($tag)` among the added converters.
    fn get(&self, tag: &str) -> Option<&SharedConverter> {
        self.0.iter().find(|(t, _)| t == tag).map(|(_, c)| c)
    }
}

/// `HtmlConverter`.
#[derive(Debug, Clone)]
pub struct HtmlConverter {
    config: Configuration,
    /// Whether `TableConverter` was added to the environment.
    tables: bool,
    /// The converters added with [`HtmlConverter::add_converter`].
    converters: Converters,
    state: State,
}

impl HtmlConverter {
    /// `new HtmlConverter($options)`: the default environment with these
    /// options over the defaults.
    #[must_use]
    pub fn new(options: &PhpArray) -> Self {
        let mut config = defaults();
        replace_recursive(&mut config, options);
        Self {
            config: Configuration { config },
            tables: false,
            converters: Converters::default(),
            state: State {
                column_alignments: Some(Vec::new()),
                ..State::default()
            },
        }
    }

    /// `getEnvironment()->addConverter(new TableConverter())`.
    pub fn add_table_converter(&mut self) {
        self.tables = true;
        self.converters
            .0
            .retain(|(tag, _)| !TABLE_TAGS.contains(&tag.as_str()));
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
        let tags = {
            let mut c = converter.lock().map_err(|_| poisoned())?;
            if let Some(aware) = c.as_configuration_aware() {
                aware.set_config(self.config.clone());
            }
            c.get_supported_tags()
        };
        for tag in tags {
            match self.converters.0.iter_mut().find(|(t, _)| *t == tag) {
                Some((_, slot)) => *slot = Arc::clone(converter),
                None => self.converters.0.push((tag, Arc::clone(converter))),
            }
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
        let Some(root) = dom.html else {
            return Err(Thrown::new(
                "InvalidArgumentException",
                "Invalid HTML was provided",
                0,
            ));
        };
        let mut engine = Engine {
            replaced: vec![None; dom.nodes.len()],
            dom: &dom,
            config: &self.config,
            tables: self.tables,
            converters: &self.converters,
            state: &mut self.state,
        };
        engine.convert_children(root)?;
        let markdown = engine.replaced[root].take().unwrap_or_default();
        Ok(sanitize(&markdown).into_bytes())
    }
}

/// `HtmlConverter::sanitize()` on `html_entity_decode($document->saveHTML())`,
/// which is the root's Markdown after the document type and the encoding
/// processing instruction `createDOMDocument()` adds.
fn sanitize(markdown: &str) -> String {
    let document = format!(
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.0 Transitional//EN\" \"http://www.w3.org/TR/REC-html40/loose.dtd\">\n<?xml encoding=\"UTF-8\">{markdown}\n"
    );
    let document = strip_doctypes(&document);
    let mut markdown = php_trim(&document, is_php_space).to_owned();
    for tag in [
        "<?xml encoding=\"UTF-8\">",
        "<html>",
        "</html>",
        "<body>",
        "</body>",
        "<head>",
        "</head>",
        "&#xD;",
    ] {
        if tag.contains('/') {
            // strpos() finds the first one
            if markdown.len() >= tag.len() && markdown.find(tag) == Some(markdown.len() - tag.len())
            {
                markdown.truncate(markdown.len() - tag.len());
            }
        } else if markdown.starts_with(tag) {
            markdown.drain(..tag.len());
        }
    }
    php_trim(&markdown, |b| matches!(b, b'\n' | b'\r' | b'\0' | 0x0b)).to_owned()
}

/// `preg_replace('/<!DOCTYPE [^>]+>/', '', $s)`.
fn strip_doctypes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find("<!DOCTYPE ") {
        let after = &rest[pos + 10..];
        match after.find('>') {
            Some(end) if end > 0 => {
                out.push_str(&rest[..pos]);
                rest = &after[end + 1..];
            }
            _ => {
                out.push_str(&rest[..=pos]);
                rest = &rest[pos + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// `trim($s, $chars)`.
fn php_trim(s: &str, strip: impl Fn(u8) -> bool + Copy) -> &str {
    php_rtrim(php_ltrim(s, strip), strip)
}

fn php_ltrim(s: &str, strip: impl Fn(u8) -> bool) -> &str {
    let start = s.bytes().position(|b| !strip(b)).unwrap_or(s.len());
    &s[start..]
}

fn php_rtrim(s: &str, strip: impl Fn(u8) -> bool) -> &str {
    let end = s.bytes().rposition(|b| !strip(b)).map_or(0, |p| p + 1);
    &s[..end]
}

/// PHP's truthiness of a string.
fn truthy(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

/// `preg_split('/\r\n|\r|\n/', $s)`.
fn split_lines(s: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                lines.push(&s[start..i]);
                i += if bytes.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = i;
            }
            b'\n' => {
                lines.push(&s[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    lines.push(&s[start..]);
    lines
}

fn pattern(pattern: &LazyLock<Result<Pcre, PcreError>>) -> Result<&Pcre, Thrown> {
    pattern
        .as_ref()
        .map_err(|e| Thrown::new("LogicException", e.to_string(), 0))
}

fn match_error(e: &php_pcre::MatchError) -> Thrown {
    Thrown::new("LogicException", e.0.clone(), 0)
}

static WHITESPACE: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| Pcre::new(b"~\\s+~u"));
static PRE_TAG: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| Pcre::new(b"/<pre\\b[^>]*>/"));
static CODE_TAG: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(b"/<code\\b[^>]*>/"));
static CODE_BLOCK: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| Pcre::new(b"/[^\\s]` `/"));

/// The element names `Element::isBlock()` knows.
/// A text node in canonical XML: `&`, `<`, `>` and CR escaped when
/// `escape` is set.
fn push_c14n_text(out: &mut String, text: &str, escape: bool) {
    if !escape {
        out.push_str(text);
        return;
    }
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "blockquote"
            | "body"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "html"
            | "li"
            | "p"
            | "ol"
            | "ul"
    )
}

/// The tags `TableConverter` handles.
const TABLE_TAGS: &[&str] = &[
    "table", "tr", "th", "td", "thead", "tbody", "tfoot", "colgroup", "col", "caption",
];

/// One `convert()` call: the tree and the Markdown that replaced its
/// nodes.
struct Engine<'a> {
    dom: &'a Dom,
    /// The text node each converted node was replaced by.
    replaced: Vec<Option<String>>,
    config: &'a Configuration,
    tables: bool,
    converters: &'a Converters,
    state: &'a mut State,
}

/// A converter's lock poisoned by a panic in an earlier call.
fn poisoned() -> Thrown {
    Thrown::new(
        "LogicException",
        "A converter panicked in an earlier call",
        0,
    )
}

impl Engine<'_> {
    // Element

    /// `getTagName()` of the node now in this place.
    fn tag(&self, id: NodeId) -> &str {
        if self.replaced[id].is_some() {
            return "#text";
        }
        self.original_tag(id)
    }

    /// `getTagName()` of the node as it was parsed.
    fn original_tag(&self, id: NodeId) -> &str {
        match &self.dom.nodes[id].kind {
            Kind::Document => "#document",
            Kind::Element { name, .. } => name,
            Kind::Text(_) => "#text",
            Kind::Comment(_) => "#comment",
        }
    }

    fn children(&self, id: NodeId) -> &[NodeId] {
        if self.replaced[id].is_some() {
            return &[];
        }
        &self.dom.nodes[id].children
    }

    fn parent(&self, id: NodeId) -> Option<NodeId> {
        self.dom.nodes[id].parent
    }

    /// `getValue()`: `nodeValue` (an element's text content).
    fn value(&self, id: NodeId) -> String {
        let mut out = String::new();
        match &self.dom.nodes[id].kind {
            Kind::Text(t) | Kind::Comment(t) if self.replaced[id].is_none() => out.push_str(t),
            _ => self.text_content(id, &mut out),
        }
        out
    }

    fn text_content(&self, id: NodeId, out: &mut String) {
        if let Some(text) = &self.replaced[id] {
            out.push_str(text);
            return;
        }
        match &self.dom.nodes[id].kind {
            Kind::Text(t) => out.push_str(t),
            Kind::Comment(_) => {}
            Kind::Document | Kind::Element { .. } => {
                for &child in &self.dom.nodes[id].children {
                    self.text_content(child, out);
                }
            }
        }
    }

    /// `getAttribute($name)`.
    fn attribute(&self, id: NodeId, name: &str) -> String {
        match &self.dom.nodes[id].kind {
            Kind::Element { attributes, .. } if self.replaced[id].is_none() => attributes
                .iter()
                .find(|(n, _)| n == name)
                .map_or_else(String::new, |(_, v)| v.clone()),
            _ => String::new(),
        }
    }

    /// `getNextSibling()`.
    fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.parent(id)?;
        let siblings = &self.dom.nodes[parent].children;
        let pos = siblings.iter().position(|&c| c == id)?;
        siblings.get(pos + 1).copied()
    }

    /// `getPreviousSibling()`: the node as it was before it was replaced.
    fn previous_sibling(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.parent(id)?;
        let siblings = &self.dom.nodes[parent].children;
        let pos = siblings.iter().position(|&c| c == id)?;
        pos.checked_sub(1).map(|p| siblings[p])
    }

    /// `getNext()`: the next node in document order.
    fn next(&self, id: NodeId) -> Option<NodeId> {
        self.next_node(id, true)
    }

    fn next_node(&self, id: NodeId, check_children: bool) -> Option<NodeId> {
        if check_children && let Some(&first) = self.children(id).first() {
            return Some(first);
        }
        if let Some(next) = self.next_sibling(id) {
            return Some(next);
        }
        self.parent(id).and_then(|p| self.next_node(p, false))
    }

    /// `isDescendantOf($tagNames)`.
    fn is_descendant_of(&self, id: NodeId, names: &[&str]) -> bool {
        let mut p = self.parent(id);
        while let Some(parent) = p {
            if names.contains(&self.tag(parent)) {
                return true;
            }
            p = self.parent(parent);
        }
        false
    }

    /// `isWhitespace()` of the node now in this place.
    fn is_whitespace(&self, id: NodeId) -> bool {
        self.tag(id) == "#text" && php_trim(&self.value(id), is_php_space).is_empty()
    }

    /// `getSiblingPosition()`.
    fn sibling_position(&self, id: NodeId) -> i64 {
        let mut position = 0;
        let Some(parent) = self.parent(id) else {
            return position;
        };
        for &current in self.children(parent) {
            if !self.is_whitespace(current) {
                position += 1;
            }
            if current == id {
                break;
            }
        }
        position
    }

    /// `getListItemLevel()`.
    fn list_item_level(&self, id: NodeId) -> i64 {
        let mut level = 0;
        let mut parent = self.parent(id);
        while let Some(p) = parent
            && self.parent(p).is_some()
        {
            if self.tag(p) == "li" {
                level += 1;
            }
            parent = self.parent(p);
        }
        level
    }

    /// `html_entity_decode($element->getChildrenAsString())`: the node's
    /// canonical markup (`C14N()`), its escapes decoded.
    fn children_as_string(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.canonical(id, &mut out, false);
        out
    }

    /// `C14N()` of the node, escaped as libxml escapes canonical XML.
    fn c14n(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.canonical(id, &mut out, true);
        out
    }

    fn canonical(&self, id: NodeId, out: &mut String, escape: bool) {
        if let Some(text) = &self.replaced[id] {
            push_c14n_text(out, text, escape);
            return;
        }
        match &self.dom.nodes[id].kind {
            Kind::Text(t) => push_c14n_text(out, t, escape),
            Kind::Comment(_) => {}
            Kind::Document => {
                for &child in &self.dom.nodes[id].children {
                    self.canonical(child, out, escape);
                }
            }
            Kind::Element { name, attributes } => {
                out.push('<');
                out.push_str(name);
                let mut sorted: Vec<&(String, String)> = attributes.iter().collect();
                sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
                for (n, v) in sorted {
                    out.push(' ');
                    out.push_str(n);
                    out.push_str("=\"");
                    if escape {
                        for c in v.chars() {
                            match c {
                                '&' => out.push_str("&amp;"),
                                '<' => out.push_str("&lt;"),
                                '"' => out.push_str("&quot;"),
                                '\t' => out.push_str("&#x9;"),
                                '\n' => out.push_str("&#xA;"),
                                '\r' => out.push_str("&#xD;"),
                                c => out.push(c),
                            }
                        }
                    } else {
                        out.push_str(v);
                    }
                    out.push('"');
                }
                out.push('>');
                for &child in &self.dom.nodes[id].children {
                    self.canonical(child, out, escape);
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
        }
    }

    // HtmlConverter

    /// `convertChildren()`.
    fn convert_children(&mut self, id: NodeId) -> Result<(), Thrown> {
        let tag = self.tag(id).to_owned();
        if tag != "code" && self.is_descendant_of(id, &["pre", "code"]) {
            return Ok(());
        }
        if let Some(converter) = self.converters.get(&tag) {
            let mut converter = converter.lock().map_err(|_| poisoned())?;
            if let Some(pre) = converter.as_pre_converter() {
                pre.pre_convert(&Element::converting(self, id));
            }
        } else if self.tables && TABLE_TAGS.contains(&tag.as_str()) {
            self.table_pre_convert(id, &tag);
        }
        let children = self.children(id).to_vec();
        for child in children {
            self.convert_children(child)?;
        }
        let markdown = self.convert_to_markdown(id)?;
        self.replaced[id] = Some(markdown);
        Ok(())
    }

    /// `convertToMarkdown()`.
    fn convert_to_markdown(&mut self, id: NodeId) -> Result<String, Thrown> {
        let tag = self.tag(id).to_owned();
        let remove = coerce_to_string(&self.config.get_option("remove_nodes", Value::Null))?;
        if remove.split(' ').any(|t| t == tag) {
            return Ok(String::new());
        }
        if let Some(converter) = self.converters.get(&tag) {
            let mut converter = converter.lock().map_err(|_| poisoned())?;
            return converter.convert(&Element::converting(self, id));
        }
        match tag.as_str() {
            "blockquote" => Ok(self.blockquote(id)),
            "code" => self.code(id),
            "#comment" => Ok(self.comment(id)),
            "div" => Ok(self.div(id)),
            "em" | "i" | "strong" | "b" => self.emphasis(id, &tag),
            "br" => Ok(self.hard_break(id)),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Ok(self.header(id, &tag)),
            "hr" => Ok("---\n\n".to_owned()),
            "img" => Ok(self.image(id)),
            "a" => Ok(self.link(id)),
            "ol" | "ul" => Ok(self.value(id) + "\n"),
            "li" => self.list_item(id),
            "p" => Ok(self.paragraph(id)),
            "pre" => Ok(self.preformatted(id)),
            "#text" => self.text(id),
            t if self.tables && TABLE_TAGS.contains(&t) => self.table(id, t),
            _ => Ok(self.default(id, &tag)),
        }
    }

    // Converters

    /// `BlockquoteConverter`.
    fn blockquote(&self, id: NodeId) -> String {
        let value = self.value(id);
        let content = php_trim(&value, is_php_space);
        let lines = split_lines(content);
        let mut markdown = String::new();
        for (i, line) in lines.iter().enumerate() {
            markdown.push_str("> ");
            markdown.push_str(line);
            markdown.push('\n');
            if i + 1 == lines.len() {
                markdown.push('\n');
            }
        }
        markdown
    }

    /// `CodeConverter`.
    fn code(&self, id: NodeId) -> Result<String, Thrown> {
        let mut language = String::new();
        let classes = self.attribute(id, "class");
        if truthy(&classes) {
            for class in classes.split(' ') {
                if class.contains("language-") {
                    language = class.replace("language-", "");
                    break;
                }
            }
        }
        let code = self.children_as_string(id);
        let code = pattern(&CODE_TAG)?
            .replace(code.as_bytes(), b"")
            .map_err(|e| match_error(&e))?;
        let code = String::from_utf8_lossy(&code).replace("</code>", "");
        let block = self.parent(id).is_some_and(|p| self.tag(p) == "pre")
            || pattern(&CODE_BLOCK)?
                .is_match(code.as_bytes())
                .map_err(|e| match_error(&e))?;
        Ok(if block {
            format!("```{language}\n{code}\n```")
        } else {
            format!("`{}`", split_lines(&code).concat())
        })
    }

    /// `CommentConverter`.
    fn comment(&self, id: NodeId) -> String {
        let value = self.value(id);
        let preserve = match self.config.get_option("preserve_comments", Value::Null) {
            Value::Bool(true) => true,
            Value::Array(list) => {
                let trimmed = php_trim(&value, is_php_space);
                list.values()
                    .any(|v| matches!(v, Value::String(s) if s.as_bytes() == trimmed.as_bytes()))
            }
            _ => false,
        };
        if preserve {
            format!("<!--{value}-->")
        } else {
            String::new()
        }
    }

    /// `DefaultConverter`.
    fn default(&self, id: NodeId, tag: &str) -> String {
        if self.config.truthy("strip_tags") {
            return self.value(id);
        }
        let mut markdown = self.children_as_string(id);
        if tag == "table" {
            markdown.push_str("\n\n");
        }
        markdown
    }

    /// `DivConverter`.
    fn div(&self, id: NodeId) -> String {
        if self.config.truthy("strip_tags") {
            return self.value(id) + "\n\n";
        }
        self.children_as_string(id)
    }

    /// `EmphasisConverter::getNormTag()`.
    fn norm_tag(&self, element: Option<NodeId>, original: bool) -> &'static str {
        let Some(id) = element else {
            return "";
        };
        let tag = if original {
            self.original_tag(id)
        } else {
            self.tag(id)
        };
        match tag {
            "i" | "em" => "em",
            "b" | "strong" => "strong",
            _ => "",
        }
    }

    /// `EmphasisConverter`.
    fn emphasis(&self, id: NodeId, tag: &str) -> Result<String, Thrown> {
        let tag = if matches!(tag, "i" | "em") {
            "em"
        } else {
            "strong"
        };
        let value = self.value(id);
        let trimmed = php_trim(&value, is_php_space);
        if !truthy(trimmed) {
            return Ok(value);
        }
        let style = php_string(&self.config.get_option(
            if tag == "em" {
                "italic_style"
            } else {
                "bold_style"
            },
            Value::Null,
        ))?;
        let prefix = if php_ltrim(&value, is_php_space) == value {
            ""
        } else {
            " "
        };
        let suffix = if php_rtrim(&value, is_php_space) == value {
            ""
        } else {
            " "
        };
        let pre = if self.norm_tag(self.previous_sibling(id), true) == tag {
            ""
        } else {
            &style
        };
        let post = if self.norm_tag(self.next_sibling(id), false) == tag {
            ""
        } else {
            &style
        };
        Ok(format!("{prefix}{pre}{trimmed}{post}{suffix}"))
    }

    /// `HardBreakConverter`.
    fn hard_break(&self, id: NodeId) -> String {
        let mut markdown = if self.config.truthy("hard_break") {
            "\n".to_owned()
        } else {
            "  \n".to_owned()
        };
        if let Some(next) = self.next(id) {
            let value = self.value(next);
            if truthy(&value)
                && ["- ", "* ", "+ "]
                    .iter()
                    .any(|m| value.as_bytes().starts_with(m.as_bytes()))
                && self.parent(id).is_some_and(|p| self.tag(p) == "li")
            {
                markdown.push('\\');
            }
        }
        markdown
    }

    /// `HeaderConverter`.
    fn header(&self, id: NodeId, tag: &str) -> String {
        let level = usize::from(tag.as_bytes()[1] - b'0');
        let style = self
            .config
            .get_option("header_style", Value::from("setext"));
        let value = self.value(id);
        if value.is_empty() {
            return "\n".to_owned();
        }
        let setext = matches!(&style, Value::String(s) if s.as_bytes() == b"setext");
        if level <= 2 && !self.is_descendant_of(id, &["blockquote"]) && setext {
            let underline = if level == 1 { "=" } else { "-" };
            return format!("{value}\n{}\n\n", underline.repeat(value.chars().count()));
        }
        format!("{} {value}\n\n", "#".repeat(level))
    }

    /// `ImageConverter`.
    fn image(&self, id: NodeId) -> String {
        let src = self.attribute(id, "src");
        let alt = self.attribute(id, "alt");
        let title = self.attribute(id, "title");
        if title.is_empty() {
            format!("![{alt}]({src})")
        } else {
            format!("![{alt}]({src} \"{title}\")")
        }
    }

    /// `LinkConverter`.
    fn link(&self, id: NodeId) -> String {
        let mut href = self.attribute(id, "href");
        let title = self.attribute(id, "title");
        let value = self.value(id);
        let text = php_trim(&value, |b| {
            matches!(b, b'\t' | b'\n' | b'\r' | b'\0' | 0x0b)
        });
        let markdown = if !title.is_empty() {
            format!("[{text}]({href} \"{title}\")")
        } else if href == text && self.is_valid_autolink(&href) {
            format!("<{href}>")
        } else if href.strip_prefix("mailto:") == Some(text) && email::is_valid(text) {
            format!("<{text}>")
        } else {
            if href.contains(' ') {
                href = format!("<{href}>");
            }
            format!("[{text}]({href})")
        };
        if truthy(&href) {
            markdown
        } else if self.config.truthy("strip_placeholder_links") {
            text.to_owned()
        } else {
            self.children_as_string(id)
        }
    }

    /// `preg_match('/^[A-Za-z][A-Za-z0-9.+-]{1,31}:[^<>\x00-\x20]*/i', $href)`.
    fn is_valid_autolink(&self, href: &str) -> bool {
        if !self.config.truthy("use_autolinks") {
            return false;
        }
        let bytes = href.as_bytes();
        if !bytes.first().is_some_and(u8::is_ascii_alphabetic) {
            return false;
        }
        let run = bytes[1..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-'))
            .count();
        (1..=31).contains(&run) && bytes.get(1 + run) == Some(&b':')
    }

    /// `ListItemConverter`.
    fn list_item(&mut self, id: NodeId) -> Result<String, Thrown> {
        let list_type = self.parent(id).map_or("ul", |p| self.tag(p)).to_owned();
        let level = self.list_item_level(id);
        let value = self.value(id);
        let value = php_trim(&value, is_php_space)
            .split('\n')
            .collect::<Vec<_>>()
            .join("\n    ");
        let value = php_trim(&value, is_php_space);
        let prefix = if level > 0 && self.sibling_position(id) == 1 {
            "\n"
        } else {
            ""
        };
        if list_type == "ul" {
            let style = self.config.string("list_item_style", "-")?;
            let alternate = self.config.string("list_item_style_alternate", "")?;
            let current = self
                .state
                .list_item_style
                .get_or_insert_with(|| {
                    if truthy(&alternate) {
                        alternate.clone()
                    } else {
                        style.clone()
                    }
                })
                .clone();
            if truthy(&alternate) && level == 0 && self.sibling_position(id) == 1 {
                self.state.list_item_style = Some(if current == style { alternate } else { style });
            }
            let current = self.state.list_item_style.clone().unwrap_or_default();
            return Ok(format!("{prefix}{current} {value}\n"));
        }
        let start = if list_type == "ol" {
            self.parent(id)
                .map_or(0, |p| intval(&self.attribute(p, "start")))
        } else {
            0
        };
        let number = if start == 0 {
            self.sibling_position(id)
        } else {
            start.saturating_add(self.sibling_position(id) - 1)
        };
        Ok(format!("{prefix}{number}. {value}\n"))
    }

    /// `ParagraphConverter`.
    fn paragraph(&self, id: NodeId) -> String {
        let value = self.value(id);
        let mut markdown = String::new();
        for line in split_lines(&value) {
            markdown.push_str(&escape_special_characters(line));
            markdown.push('\n');
        }
        if php_trim(&markdown, is_php_space).is_empty() {
            String::new()
        } else {
            php_rtrim(&markdown, is_php_space).to_owned() + "\n\n"
        }
    }

    /// `PreformattedConverter`.
    fn preformatted(&self, id: NodeId) -> String {
        let content = self.children_as_string(id);
        let content = pattern(&PRE_TAG)
            .ok()
            .and_then(|p| p.replace(content.as_bytes(), b"").ok())
            .map_or(content, |c| String::from_utf8_lossy(&c).into_owned());
        let mut content = content.replace("</pre>", "");
        let trimmed = php_trim(&content, is_php_space);
        if trimmed.find('`') == Some(0) && trimmed.rfind('`') == Some(trimmed.len() - 1) {
            return content + "\n\n";
        }
        if content.is_empty() {
            return "```\n```\n\n".to_owned();
        }
        content = split_lines(&content).join("\n");
        if !content.ends_with('\n') {
            content.push('\n');
        }
        format!("```\n{content}```\n\n")
    }

    /// `TextConverter`.
    fn text(&self, id: NodeId) -> Result<String, Thrown> {
        let value = self.value(id);
        let markdown = value.trim_start_matches('\n');
        let markdown = pattern(&WHITESPACE)?
            .replace(markdown.as_bytes(), b" ")
            .map_err(|e| match_error(&e))?;
        let markdown = String::from_utf8_lossy(&markdown);
        let mut escaped = String::with_capacity(markdown.len());
        if self.parent(id).is_some_and(|p| self.tag(p) != "div") {
            for c in markdown.chars() {
                if matches!(c, '*' | '_' | '[' | ']' | '\\') {
                    escaped.push('\\');
                }
                escaped.push(c);
            }
        } else {
            escaped.push_str(&markdown);
        }
        if escaped.starts_with('#') {
            escaped.insert(0, '\\');
        }
        if escaped == " " {
            let next = self.next(id);
            if next.is_none_or(|n| is_block(self.tag(n))) {
                escaped.clear();
            }
        }
        // htmlspecialchars($markdown, ENT_NOQUOTES, 'UTF-8')
        Ok(escaped
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;"))
    }

    /// `TableConverter::preConvert()`: text between the table elements
    /// other than cells and captions is removed.
    fn table_pre_convert(&mut self, id: NodeId, tag: &str) {
        if matches!(tag, "th" | "td" | "caption") {
            return;
        }
        for child in self.children(id).to_vec() {
            if self.tag(child) == "#text" {
                self.replaced[child] = Some(String::new());
            }
        }
    }

    /// `TableConverter::convert()`.
    fn table(&mut self, id: NodeId, tag: &str) -> Result<String, Thrown> {
        let mut value = self.value(id);
        Ok(match tag {
            "table" => {
                self.state.column_alignments = Some(Vec::new());
                if let Some(caption) = self.state.caption.clone()
                    && truthy(&caption)
                {
                    match self.config.get_option("table_caption_side", Value::Null) {
                        Value::String(s) if s.as_bytes() == b"top" => {
                            value = format!("{caption}\n{value}");
                        }
                        Value::String(s) if s.as_bytes() == b"bottom" => value.push_str(&caption),
                        _ => {}
                    }
                    self.state.caption = None;
                }
                value + "\n"
            }
            "caption" => {
                self.state.caption = Some(php_trim(&value, is_php_space).to_owned());
                String::new()
            }
            "tr" => {
                value.push_str("|\n");
                if let Some(alignments) = self.state.column_alignments.take() {
                    value.push('|');
                    value.push_str(&alignments.join("|"));
                    value.push_str("|\n");
                }
                value
            }
            "th" | "td" => {
                let align = self.attribute(id, "align");
                if let Some(alignments) = &mut self.state.column_alignments {
                    alignments.push(match align.as_str() {
                        "left" => ":--",
                        "right" => "--:",
                        "center" => ":-:",
                        _ => "---",
                    });
                }
                let escape = coerce_to_string(
                    &self
                        .config
                        .get_option("table_pipe_escape", Value::from("\\|")),
                )?;
                let value = value.replace('\n', " ").replace('|', &escape);
                format!("| {} ", php_trim(&value, is_php_space))
            }
            _ => value,
        })
    }
}

/// `intval($string)`.
fn intval(s: &str) -> i64 {
    let bytes = s.as_bytes();
    let mut i = bytes
        .iter()
        .position(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c))
        .unwrap_or(bytes.len());
    let negative = match bytes.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut n: i64 = 0;
    for &b in bytes[i..].iter().take_while(|b| b.is_ascii_digit()) {
        let digit = i64::from(b - b'0');
        n = n
            .checked_mul(10)
            .and_then(|n| {
                if negative {
                    n.checked_sub(digit)
                } else {
                    n.checked_add(digit)
                }
            })
            .unwrap_or(if negative { i64::MIN } else { i64::MAX });
    }
    n
}

/// `ParagraphConverter::escapeSpecialCharacters()`.
fn escape_special_characters(line: &str) -> String {
    // escapeFirstCharacters()
    let trimmed = php_ltrim(line, is_php_space);
    let mut line = if [">", "- ", "+ ", "--", "~~~", "---", "- - -"]
        .iter()
        .any(|m| trimmed.starts_with(m))
    {
        format!("\\{trimmed}")
    } else {
        line.to_owned()
    };
    // escapeOtherCharacters()
    if let Some(pos) = line.find("<!--") {
        line.insert(pos, '\\');
    }
    // escapeOtherCharactersRegex(): /^[0-9]+(?=(\)|\.)( |$))/
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &line.as_bytes()[digits..];
    if digits > 0
        && matches!(rest.first(), Some(b')' | b'.'))
        && matches!(rest.get(1), None | Some(b' '))
    {
        line.insert(digits, '\\');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intval_reads_the_leading_number() {
        assert_eq!(intval(" 3x"), 3);
        assert_eq!(intval("-2"), -2);
        assert_eq!(intval("x"), 0);
        assert_eq!(intval("99999999999999999999"), i64::MAX);
    }

    #[test]
    fn splits_lines_as_preg_split() {
        assert_eq!(split_lines("a\r\nb\rc\nd"), ["a", "b", "c", "d"]);
        assert_eq!(split_lines(""), [""]);
    }

    #[test]
    fn strips_doctypes() {
        assert_eq!(
            strip_doctypes("a<!DOCTYPE x>b<!DOCTYPE >c"),
            "ab<!DOCTYPE >c"
        );
    }
}
