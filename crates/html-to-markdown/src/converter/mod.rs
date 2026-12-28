//! The converters of the package, and which of them a tag has: each
//! turns the elements of some tags into Markdown.
//!
//! Upstream: league/html-to-markdown src/Converter/ListBlockConverter.php src/Converter/HorizontalRuleConverter.php

mod blockquote;
mod code;
pub mod comment;
mod default;
pub mod emphasis;
mod hard_break;
mod header;
mod image;
mod link;
mod list_item;
mod paragraph;
mod preformatted;
pub mod table;
mod text;

use php2rs_compatibility_tools::value::Thrown;

use crate::element::{Element, ElementRef};
use crate::engine::Engine;
use crate::interfaces::SharedConverter;
use crate::poisoned;

/// A converter of the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltInConverter {
    /// `BlockquoteConverter`.
    Blockquote,
    /// `CodeConverter`.
    Code,
    /// `CommentConverter`.
    Comment,
    /// `DefaultConverter`, for the tags which have no other one.
    Default,
    /// `DivConverter`.
    Div,
    /// `EmphasisConverter`.
    Emphasis,
    /// `HardBreakConverter`.
    HardBreak,
    /// `HeaderConverter`.
    Header,
    /// `HorizontalRuleConverter`.
    HorizontalRule,
    /// `ImageConverter`.
    Image,
    /// `LinkConverter`.
    Link,
    /// `ListBlockConverter`.
    ListBlock,
    /// `ListItemConverter`.
    ListItem,
    /// `ParagraphConverter`.
    Paragraph,
    /// `PreformattedConverter`.
    Preformatted,
    /// `TableConverter`, which the default environment does not have.
    Table,
    /// `TextConverter`.
    Text,
}

impl BuiltInConverter {
    /// The converters that `createDefaultEnvironment()` adds, in its order.
    pub(crate) const DEFAULT_ENVIRONMENT: [Self; 15] = [
        Self::Blockquote,
        Self::Code,
        Self::Comment,
        Self::Div,
        Self::Emphasis,
        Self::HardBreak,
        Self::Header,
        Self::HorizontalRule,
        Self::Image,
        Self::Link,
        Self::ListBlock,
        Self::ListItem,
        Self::Paragraph,
        Self::Preformatted,
        Self::Text,
    ];

    /// `getSupportedTags()`.
    #[must_use]
    pub const fn supported_tags(self) -> &'static [&'static str] {
        match self {
            Self::Blockquote => &["blockquote"],
            Self::Code => &["code"],
            Self::Comment => &["#comment"],
            Self::Default => &["_default"],
            Self::Div => &["div"],
            Self::Emphasis => emphasis::TAGS,
            Self::HardBreak => &["br"],
            Self::Header => &["h1", "h2", "h3", "h4", "h5", "h6"],
            Self::HorizontalRule => &["hr"],
            Self::Image => &["img"],
            Self::Link => &["a"],
            Self::ListBlock => &["ol", "ul"],
            Self::ListItem => &["li"],
            Self::Paragraph => &["p"],
            Self::Preformatted => &["pre"],
            Self::Table => table::TAGS,
            Self::Text => &["#text"],
        }
    }
}

/// The converter of a tag: what `getConverterByTag($tag)` returns.
#[derive(Clone, Copy)]
pub enum Converter<'a> {
    /// One of the package.
    BuiltIn(BuiltInConverter),
    /// One of one's own, and the converter of the package which it extends
    /// ([`ConverterInterface::extends`](crate::ConverterInterface::extends)).
    Added(&'a SharedConverter, Option<BuiltInConverter>),
}

impl Converter<'_> {
    /// `$converter instanceof $class`.
    #[must_use]
    pub fn is(self, class: BuiltInConverter) -> bool {
        match self {
            Self::BuiltIn(converter) => converter == class,
            Self::Added(_, parent) => parent == Some(class),
        }
    }

    /// `$converter instanceof DefaultConverter`.
    #[must_use]
    pub fn is_default(self) -> bool {
        self.is(BuiltInConverter::Default)
    }

    /// `isBundled($converter)`.
    pub(crate) const fn is_bundled(self) -> bool {
        matches!(self, Self::BuiltIn(_))
    }

    /// Whether the converter's elements have no children in HTML. libxml
    /// leaves out the prefix of a tag such as `<x:br>`, which can have some.
    pub(crate) const fn ignores_children(self) -> bool {
        matches!(
            self,
            Self::BuiltIn(
                BuiltInConverter::HardBreak
                    | BuiltInConverter::HorizontalRule
                    | BuiltInConverter::Image
            )
        )
    }
}

impl Engine<'_> {
    /// `$converter->preConvert($element)`, for a `PreConverterInterface`.
    pub fn pre_convert(
        &mut self,
        converter: Converter<'_>,
        element: ElementRef,
    ) -> Result<(), Thrown> {
        match converter {
            Converter::BuiltIn(BuiltInConverter::Emphasis) => self.emphasis_pre_convert(element),
            Converter::BuiltIn(BuiltInConverter::Table) => self.table_pre_convert(element),
            Converter::Added(converter, _) => {
                let mut converter = converter.lock().map_err(|_| poisoned())?;
                if let Some(pre_converter) = converter.as_pre_converter() {
                    pre_converter.pre_convert(&Element::new(&self.dom, element));
                }
            }
            Converter::BuiltIn(_) => {}
        }
        Ok(())
    }

    /// `$converter->convert($element)`.
    pub fn convert(
        &mut self,
        converter: Converter<'_>,
        element: ElementRef,
    ) -> Result<String, Thrown> {
        let converter = match converter {
            Converter::BuiltIn(converter) => converter,
            Converter::Added(converter, _) => {
                return converter
                    .lock()
                    .map_err(|_| poisoned())?
                    .convert(&Element::new(&self.dom, element));
            }
        };
        let id = element.id;
        match converter {
            BuiltInConverter::Blockquote => Ok(self.blockquote(id)),
            BuiltInConverter::Code => self.code(id),
            BuiltInConverter::Comment => Ok(self.comment(id)),
            BuiltInConverter::Default => self.default(element),
            BuiltInConverter::Div => Ok(self.div(id)),
            BuiltInConverter::Emphasis => self.emphasis(id),
            BuiltInConverter::HardBreak => Ok(self.hard_break(id)),
            BuiltInConverter::Header => Ok(self.header(id)),
            BuiltInConverter::HorizontalRule => Ok("---\n\n".to_owned()),
            BuiltInConverter::Image => Ok(self.image(id)),
            BuiltInConverter::Link => Ok(self.link(id)),
            BuiltInConverter::ListBlock => Ok(self.dom.value(id).into_owned() + "\n"),
            BuiltInConverter::ListItem => self.list_item(id),
            BuiltInConverter::Paragraph => Ok(self.paragraph(id)),
            BuiltInConverter::Preformatted => Ok(self.preformatted(id)),
            BuiltInConverter::Table => self.table(id),
            BuiltInConverter::Text => self.text(element),
        }
    }
}
