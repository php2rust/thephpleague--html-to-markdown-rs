//! The converters of the default environment, and `TableConverter`: each
//! turns the elements of some tags into Markdown.
//!
//! Upstream: league/html-to-markdown src/Converter/ListBlockConverter.php src/Converter/HorizontalRuleConverter.php src/Environment.php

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

use php_value::Thrown;

use crate::element::{Element, ElementRef};
use crate::engine::Engine;
use crate::interfaces::SharedConverter;
use crate::poisoned;

/// The converter of a tag: `getConverterByTag($tag)`.
#[derive(Clone, Copy)]
pub enum Converter<'a> {
    Blockquote,
    Code,
    Comment,
    Default,
    Div,
    Emphasis,
    HardBreak,
    Header,
    HorizontalRule,
    Image,
    Link,
    ListBlock,
    ListItem,
    Paragraph,
    Preformatted,
    Table,
    Text,
    /// One added with `addConverter()`.
    Added(&'a SharedConverter),
}

impl Converter<'_> {
    /// The converter of the default environment, with `TableConverter` when
    /// `tables` is set; there is none for the tags left to
    /// `DefaultConverter`.
    pub fn built_in(tag: &str, tables: bool) -> Option<Self> {
        Some(match tag {
            "blockquote" => Self::Blockquote,
            "code" => Self::Code,
            "#comment" => Self::Comment,
            "div" => Self::Div,
            "em" | "i" | "strong" | "b" => Self::Emphasis,
            "br" => Self::HardBreak,
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Self::Header,
            "hr" => Self::HorizontalRule,
            "img" => Self::Image,
            "a" => Self::Link,
            "ol" | "ul" => Self::ListBlock,
            "li" => Self::ListItem,
            "p" => Self::Paragraph,
            "pre" => Self::Preformatted,
            "#text" => Self::Text,
            tag if tables && table::TAGS.contains(&tag) => Self::Table,
            _ => return None,
        })
    }

    /// `$converter instanceof DefaultConverter`.
    pub const fn is_default(self) -> bool {
        matches!(self, Self::Default)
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
            Converter::Emphasis => self.emphasis_pre_convert(element),
            Converter::Table => self.table_pre_convert(element),
            Converter::Added(converter) => {
                let mut converter = converter.lock().map_err(|_| poisoned())?;
                if let Some(pre_converter) = converter.as_pre_converter() {
                    pre_converter.pre_convert(&Element::new(&self.dom, element));
                }
            }
            _ => {}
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
            Converter::Blockquote => Ok(self.blockquote(id)),
            Converter::Code => Ok(self.code(id)),
            Converter::Comment => Ok(self.comment(id)),
            Converter::Default => self.default(element),
            Converter::Div => Ok(self.div(id)),
            Converter::Emphasis => self.emphasis(id),
            Converter::HardBreak => Ok(self.hard_break(id)),
            Converter::Header => Ok(self.header(id)),
            Converter::HorizontalRule => Ok("---\n\n".to_owned()),
            Converter::Image => Ok(self.image(id)),
            Converter::Link => Ok(self.link(id)),
            Converter::ListBlock => Ok(self.dom.value(id).into_owned() + "\n"),
            Converter::ListItem => self.list_item(id),
            Converter::Paragraph => Ok(self.paragraph(id)),
            Converter::Preformatted => Ok(self.preformatted(id)),
            Converter::Table => self.table(id),
            Converter::Text => self.text(element),
            Converter::Added(converter) => converter
                .lock()
                .map_err(|_| poisoned())?
                .convert(&Element::new(&self.dom, element)),
        }
    }
}
