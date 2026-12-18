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

use php_value::Thrown;

use crate::dom::Kind;
use crate::{Configuration, Engine, NodeId, is_block};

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

/// `ConverterInterface`: turns the elements of some tags into Markdown.
pub trait ConverterInterface: Send {
    /// `convert($element)`.
    ///
    /// # Errors
    ///
    /// What the converter throws.
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown>;

    /// `getSupportedTags()`.
    fn get_supported_tags(&self) -> Vec<String>;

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

/// `Element`: a node of the tree during one conversion.
pub(crate) struct Element<'e, 'a> {
    engine: &'e Engine<'a>,
    id: NodeId,
    /// `previousSiblingCached`: the previous sibling when the element was
    /// made, and whether it was replaced since (PHP then still holds the
    /// old node, out of the tree).
    previous: Option<(NodeId, bool)>,
}

impl<'e, 'a> Element<'e, 'a> {
    /// The element `HtmlConverter` gives to a converter: PHP made it when
    /// the parent's children were listed, before the earlier siblings were
    /// converted.
    pub(crate) fn converting(engine: &'e Engine<'a>, id: NodeId) -> Self {
        let previous = engine
            .previous_sibling(id)
            .map(|p| (p, engine.replaced[p].is_some()));
        Self {
            engine,
            id,
            previous,
        }
    }

    /// An element that an accessor returns: its previous sibling is the
    /// one in the tree now.
    fn boxed(&self, id: NodeId) -> Box<dyn ElementInterface + 'e> {
        Box::new(Element {
            engine: self.engine,
            id,
            previous: self.engine.previous_sibling(id).map(|p| (p, false)),
        })
    }
}

impl ElementInterface for Element<'_, '_> {
    fn is_block(&self) -> bool {
        is_block(self.engine.tag(self.id))
    }

    fn is_text(&self) -> bool {
        self.engine.tag(self.id) == "#text"
    }

    fn is_whitespace(&self) -> bool {
        self.engine.is_whitespace(self.id)
    }

    fn get_tag_name(&self) -> String {
        self.engine.tag(self.id).to_owned()
    }

    fn get_value(&self) -> String {
        self.engine.value(self.id)
    }

    fn has_parent(&self) -> bool {
        self.engine.parent(self.id).is_some()
    }

    fn get_parent(&self) -> Option<Box<dyn ElementInterface + '_>> {
        self.engine.parent(self.id).map(|id| self.boxed(id))
    }

    fn get_next_sibling(&self) -> Option<Box<dyn ElementInterface + '_>> {
        self.engine.next_sibling(self.id).map(|id| self.boxed(id))
    }

    fn get_previous_sibling(&self) -> Option<Box<dyn ElementInterface + '_>> {
        self.previous.map(|(id, detached)| {
            if detached {
                Box::new(Detached {
                    engine: self.engine,
                    id,
                }) as Box<dyn ElementInterface + '_>
            } else {
                self.boxed(id)
            }
        })
    }

    fn is_descendant_of(&self, tag_names: &[&str]) -> bool {
        self.engine.is_descendant_of(self.id, tag_names)
    }

    fn has_children(&self) -> bool {
        !self.engine.children(self.id).is_empty()
    }

    fn get_children(&self) -> Vec<Box<dyn ElementInterface + '_>> {
        self.engine
            .children(self.id)
            .iter()
            .map(|&id| self.boxed(id))
            .collect()
    }

    fn get_next(&self) -> Option<Box<dyn ElementInterface + '_>> {
        self.engine.next(self.id).map(|id| self.boxed(id))
    }

    fn get_sibling_position(&self) -> i64 {
        self.engine.sibling_position(self.id)
    }

    fn get_children_as_string(&self) -> String {
        self.engine.c14n(self.id)
    }

    fn set_final_markdown(&mut self, _markdown: &str) {}

    fn get_list_item_level(&self) -> i64 {
        self.engine.list_item_level(self.id)
    }

    fn get_attribute(&self, name: &str) -> String {
        self.engine.attribute(self.id, name)
    }
}

/// A node that a converted node replaced, as PHP still holds it: out of
/// the tree, with its children converted.
struct Detached<'e, 'a> {
    engine: &'e Engine<'a>,
    id: NodeId,
}

impl Detached<'_, '_> {
    fn element(&self, id: NodeId) -> Box<dyn ElementInterface + '_> {
        Box::new(Element {
            engine: self.engine,
            id,
            previous: self.engine.previous_sibling(id).map(|p| (p, false)),
        })
    }
}

impl ElementInterface for Detached<'_, '_> {
    fn is_block(&self) -> bool {
        is_block(self.engine.original_tag(self.id))
    }

    fn is_text(&self) -> bool {
        self.engine.original_tag(self.id) == "#text"
    }

    fn is_whitespace(&self) -> bool {
        self.is_text() && self.get_value().trim_matches(is_php_space_char).is_empty()
    }

    fn get_tag_name(&self) -> String {
        self.engine.original_tag(self.id).to_owned()
    }

    fn get_value(&self) -> String {
        let mut out = String::new();
        match &self.engine.dom.nodes[self.id].kind {
            Kind::Text(t) | Kind::Comment(t) => out.push_str(t),
            Kind::Document | Kind::Element { .. } => {
                for &child in &self.engine.dom.nodes[self.id].children {
                    self.engine.text_content(child, &mut out);
                }
            }
        }
        out
    }

    fn has_parent(&self) -> bool {
        false
    }

    fn get_parent(&self) -> Option<Box<dyn ElementInterface + '_>> {
        None
    }

    fn get_next_sibling(&self) -> Option<Box<dyn ElementInterface + '_>> {
        None
    }

    fn get_previous_sibling(&self) -> Option<Box<dyn ElementInterface + '_>> {
        None
    }

    fn is_descendant_of(&self, _tag_names: &[&str]) -> bool {
        false
    }

    fn has_children(&self) -> bool {
        !self.engine.dom.nodes[self.id].children.is_empty()
    }

    fn get_children(&self) -> Vec<Box<dyn ElementInterface + '_>> {
        self.engine.dom.nodes[self.id]
            .children
            .iter()
            .map(|&id| self.element(id))
            .collect()
    }

    fn get_next(&self) -> Option<Box<dyn ElementInterface + '_>> {
        self.engine.dom.nodes[self.id]
            .children
            .first()
            .map(|&id| self.element(id))
    }

    fn get_sibling_position(&self) -> i64 {
        0
    }

    /// `C14N()` of a node out of the tree is `""`.
    fn get_children_as_string(&self) -> String {
        String::new()
    }

    fn set_final_markdown(&mut self, _markdown: &str) {}

    fn get_list_item_level(&self) -> i64 {
        0
    }

    fn get_attribute(&self, name: &str) -> String {
        match &self.engine.dom.nodes[self.id].kind {
            Kind::Element { attributes, .. } => attributes
                .iter()
                .find(|(n, _)| n == name)
                .map_or_else(String::new, |(_, v)| v.clone()),
            _ => String::new(),
        }
    }
}

/// `trim()`'s default characters.
const fn is_php_space_char(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\x0B')
}
