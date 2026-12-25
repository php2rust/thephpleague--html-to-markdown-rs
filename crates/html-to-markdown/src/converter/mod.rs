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
            Self::Emphasis => &["em", "i", "strong", "b"],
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
    /// One of one's own.
    Added(&'a SharedConverter),
}

impl Converter<'_> {
    /// `$converter instanceof DefaultConverter`.
    #[must_use]
    pub const fn is_default(self) -> bool {
        matches!(self, Self::BuiltIn(BuiltInConverter::Default))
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
            Converter::Added(converter) => {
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
        let id = element.id;
        match converter {
            Converter::BuiltIn(BuiltInConverter::Blockquote) => Ok(self.blockquote(id)),
            Converter::BuiltIn(BuiltInConverter::Code) => Ok(self.code(id)),
            Converter::BuiltIn(BuiltInConverter::Comment) => Ok(self.comment(id)),
            Converter::BuiltIn(BuiltInConverter::Default) => self.default(element),
            Converter::BuiltIn(BuiltInConverter::Div) => Ok(self.div(id)),
            Converter::BuiltIn(BuiltInConverter::Emphasis) => self.emphasis(id),
            Converter::BuiltIn(BuiltInConverter::HardBreak) => Ok(self.hard_break(id)),
            Converter::BuiltIn(BuiltInConverter::Header) => Ok(self.header(id)),
            Converter::BuiltIn(BuiltInConverter::HorizontalRule) => Ok("---\n\n".to_owned()),
            Converter::BuiltIn(BuiltInConverter::Image) => Ok(self.image(id)),
            Converter::BuiltIn(BuiltInConverter::Link) => Ok(self.link(id)),
            Converter::BuiltIn(BuiltInConverter::ListBlock) => {
                Ok(self.dom.value(id).into_owned() + "\n")
            }
            Converter::BuiltIn(BuiltInConverter::ListItem) => self.list_item(id),
            Converter::BuiltIn(BuiltInConverter::Paragraph) => Ok(self.paragraph(id)),
            Converter::BuiltIn(BuiltInConverter::Preformatted) => Ok(self.preformatted(id)),
            Converter::BuiltIn(BuiltInConverter::Table) => self.table(id),
            Converter::BuiltIn(BuiltInConverter::Text) => self.text(element),
            Converter::Added(converter) => converter
                .lock()
                .map_err(|_| poisoned())?
                .convert(&Element::new(&self.dom, element)),
        }
    }
}
