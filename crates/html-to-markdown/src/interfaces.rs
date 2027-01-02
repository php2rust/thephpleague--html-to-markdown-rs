//! Port of league/html-to-markdown's extension points:
//! ElementInterface.php, Converter/ConverterInterface.php,
//! PreConverterInterface.php and ConfigurationAwareInterface.php.
//!
//! [`crate::HtmlConverter::add_converter`] adds a converter to the
//! environment, as `getEnvironment()->addConverter()` does: it takes the
//! tags it names from the built-in converters (or from a converter added
//! before). A converter gets the element as [`ElementInterface`], whose
//! accessors answer as the PHP element does at that moment of the
//! conversion: its children and earlier siblings are already Markdown
//! text.
//!
//! Differences: `setConfig()` gets a copy of the configuration when the
//! converter is added, where PHP shares the object, so later option changes
//! are not seen. `setFinalMarkdown()` on an element a converter is given
//! has no effect: `HtmlConverter` sets the Markdown that `convert()`
//! returns. In PHP a call from a converter replaces the node early, and
//! the conversion then fails with `Cannot setFinalMarkdown() on a node
//! without a parent`.
//!
//! Upstream: league/html-to-markdown src/ElementInterface.php src/Converter/ConverterInterface.php src/PreConverterInterface.php src/ConfigurationAwareInterface.php

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::Thrown;

use crate::Configuration;
pub use crate::converter::BuiltInConverter;

/// `ElementInterface`: a node of the document being converted.
pub trait ElementInterface {
    /// `isBlock()`.
    fn is_block(&self) -> bool;
    /// `isText()`.
    fn is_text(&self) -> bool;
    /// `isWhitespace()`.
    fn is_whitespace(&self) -> bool;
    /// `getTagName()`: `#text` for a node already converted.
    fn get_tag_name(&self) -> String;
    /// `getValue()`: the node's text content.
    ///
    /// For most elements, this has already been converted to Markdown once
    /// the element's own converter is called. It is the original text,
    /// without any escaping, for text, comments, `<code>`, `<pre>`,
    /// `<script>`, `<style>` and other tags whose contents are not parsed as
    /// HTML, and for any element in a [`PreConverterInterface`].
    fn get_value(&self) -> String;
    /// `hasParent()`.
    fn has_parent(&self) -> bool;
    /// `getParent()`.
    fn get_parent(&self) -> Option<Box<dyn ElementInterface + '_>>;
    /// `getNextSibling()`.
    fn get_next_sibling(&self) -> Option<Box<dyn ElementInterface + '_>>;
    /// `getPreviousSibling()`.
    fn get_previous_sibling(&self) -> Option<Box<dyn ElementInterface + '_>>;
    /// `isDescendantOf($tagNames)`.
    fn is_descendant_of(&self, tag_names: &[&str]) -> bool;
    /// `hasChildren()`.
    fn has_children(&self) -> bool;
    /// `getChildren()`.
    fn get_children(&self) -> Vec<Box<dyn ElementInterface + '_>>;
    /// `getNext()`: the next node in document order.
    fn get_next(&self) -> Option<Box<dyn ElementInterface + '_>>;
    /// `getSiblingPosition()`.
    fn get_sibling_position(&self) -> i64;
    /// `getChildrenAsString()`: the node's canonical markup, its escapes
    /// decoded.
    fn get_children_as_string(&self) -> String;
    /// `setFinalMarkdown($markdown)`.
    fn set_final_markdown(&mut self, markdown: &str);
    /// `getListItemLevel()`.
    fn get_list_item_level(&self) -> i64;
    /// `getAttribute($name)`: `""` when it is not set.
    fn get_attribute(&self, name: &str) -> String;
}

/// What the converter of an element returns for it.
pub enum Conversion {
    /// The element as Markdown.
    Markdown(String),
    /// What the function returns for the Markdown of the converter which this
    /// one extends: `parent::convert($element)`.
    Parent(Box<dyn FnOnce(String) -> Result<String, Thrown>>),
}

/// `ConverterInterface`: turns the elements of some tags into Markdown.
pub trait ConverterInterface: Send {
    /// `convert($element)`: the element as Markdown.
    ///
    /// The result is output as Markdown, so the converter is responsible for
    /// escaping anything it adds, and for keeping the element's contents safe
    /// in it.
    ///
    /// # Errors
    ///
    /// What the converter throws.
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown>;

    /// `convert($element)` of a converter which
    /// [extends](ConverterInterface::extends) one of the package, and which
    /// can call `parent::convert($element)` with [`Conversion::Parent`].
    /// `HtmlConverter` calls this one, which is [`ConverterInterface::convert`]
    /// unless the converter has its own.
    ///
    /// # Errors
    ///
    /// What the converter throws.
    fn convert_extending(&mut self, element: &dyn ElementInterface) -> Result<Conversion, Thrown> {
        self.convert(element).map(Conversion::Markdown)
    }

    /// `getSupportedTags()`.
    fn get_supported_tags(&self) -> Vec<String>;

    /// The built-in converter which the converter extends, as a PHP class
    /// can: `$converter instanceof DivConverter`. The conversion then takes
    /// the converter's output for what that one would have output, and calls
    /// its `preConvert()` unless the converter has its own. `convert()` is not
    /// inherited: see [`ConverterInterface::convert_extending`].
    fn extends(&self) -> Option<BuiltInConverter> {
        None
    }

    /// `$converter instanceof PreConverterInterface`.
    fn as_pre_converter(&mut self) -> Option<&mut dyn PreConverterInterface> {
        None
    }

    /// `$converter instanceof ConfigurationAwareInterface`.
    fn as_configuration_aware(&mut self) -> Option<&mut dyn ConfigurationAwareInterface> {
        None
    }
}

/// `PreConverterInterface`: a converter that sees its element before the
/// element's children are converted.
pub trait PreConverterInterface {
    /// `preConvert($element)`.
    fn pre_convert(&mut self, element: &dyn ElementInterface);
}

/// `ConfigurationAwareInterface`: a converter that reads the options.
pub trait ConfigurationAwareInterface {
    /// `setConfig($config)`.
    fn set_config(&mut self, config: Configuration);
}

/// A converter the environment holds: PHP shares the object between the
/// tags it supports and between copies of the converter.
#[expect(
    clippy::disallowed_types,
    reason = "one converter object serves each tag it supports, as in PHP"
)]
pub type SharedConverter = Arc<Mutex<dyn ConverterInterface>>;
