//! Which elements are kept as HTML, and where that would keep the Markdown
//! next to or inside of them from being parsed.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};

use super::Engine;
use crate::converter::{BuiltInConverter, Converter, comment, emphasis};
use crate::dom::{Kind, NodeId};
use crate::preceding_markdown::{self, End};
use crate::preformatted_code::PreformattedCode;
use crate::raw_html;
use crate::text::trim;

static LANGUAGE: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(br"/(?:^|\s)(language-[\w+#.-]++)(?:\s|\z)/"));

impl Engine<'_> {
    /// Whether any kind of HTML has been output which could still be open to
    /// some parser.
    pub(super) const fn is_after_any_html(&self) -> bool {
        self.is_after_raw_html || self.is_after_unknown_tag || self.is_after_kept_block
    }

    /// `is_after_raw_html` is whether what came right before the element is
    /// raw HTML.
    pub(super) fn is_where_markdown_might_not_be_parsed(
        &self,
        id: NodeId,
        is_after_raw_html: bool,
    ) -> bool {
        is_after_raw_html
            || self.keeps_all_code_as_html
            || self.might_not_be_parsed
            || (self.flattens_table_cells
                && !self.is_inside_clean_table
                && raw_html::is_inside_table(&self.dom, id))
    }

    /// Whether any HTML would be output among the rows of a table.
    pub(super) fn contains_html(&self, id: NodeId) -> bool {
        self.dom.children(id).any(|child| {
            let tag = self.dom.tag_name(child);
            // A caption is output apart from the rows, and anything which is
            // not an element could be output as it is
            if tag == "#text" {
                return false;
            }
            if tag.starts_with('#') || matches!(tag, "caption" | "pre" | "table") {
                return true;
            }
            // None of the tags inside of it are output
            if tag == "code" && self.uses_default_code_conversion() {
                return false;
            }
            self.is_kept_as_html(child, self.converter_of(child)) || self.contains_html(child)
        })
    }

    pub(super) fn is_kept_as_html(&self, id: NodeId, converter: Converter<'_>) -> bool {
        let tag = self.dom.tag_name(id);
        if !raw_html::is_valid_tag_name(tag) || self.is_removed(tag) {
            return false;
        }
        if converter.is(BuiltInConverter::Link) {
            return self.dom.attribute(id, "href").is_empty()
                && !self.config.truthy("strip_placeholder_links");
        }
        if !(converter.is_default() || converter.is(BuiltInConverter::Div))
            || self.config.truthy("strip_tags")
        {
            return false;
        }
        // sanitize() removes these from the start of the output when they
        // have no attributes
        !matches!(tag, "html" | "body")
            || !self.dom.attributes(id).is_empty()
            || !self.is_root_or_its_body(id)
    }

    pub(super) fn is_root_or_its_body(&self, id: NodeId) -> bool {
        let Some(parent) = self.dom.parent(id) else {
            return false;
        };
        if self.dom.tag_name(id) == "html" {
            return matches!(self.dom.kind(parent), Kind::Document);
        }
        // After anything other than a tag, such as </head>, the body's own
        // tag could be at the start of a line
        self.dom.tag_name(parent) == "html"
            && matches!(self.end_of_siblings(id).last(), None | Some(b'>'))
    }

    pub(super) fn end_of_siblings(&self, id: NodeId) -> End {
        preceding_markdown::end_of_siblings(&self.dom, id, &mut 0)
    }

    /// Whether the contents of an element could have a line break in them. A
    /// tag which does not start an HTML block no matter what only starts one
    /// when it is alone on its line.
    pub(super) fn can_output_line_break(&self, id: NodeId) -> bool {
        self.dom.children(id).any(|child| {
            let tag = self.dom.tag_name(child);
            if tag == "#text" {
                // Other text has its line breaks collapsed
                return self.dom.value(child).contains(['\r', '\n'])
                    && self.converter(tag).is_default();
            }
            if matches!(tag, "code" | "img") {
                return false;
            }
            let is_inline = tag == "a"
                || self.emphasis_tags().contains(&tag)
                || (!tag.starts_with('#')
                    && !raw_html::is_block_tag(tag)
                    && self.converter(tag).is_default());
            !is_inline || self.can_output_line_break(child)
        })
    }

    /// Whether some parsers could take everything after the element for a part
    /// of the HTML block which its tag starts, as they only end one at a line
    /// which ends with the closing tag, rather than at a blank line.
    pub(super) fn might_start_unclosed_block(&self, id: NodeId, converter: Converter<'_>) -> bool {
        let tag = self.dom.tag_name(id);
        let is_kept = if tag.starts_with('#') {
            converter.is(BuiltInConverter::Comment)
                && comment::is_kept(&self.dom.value(id), self.config)
        } else {
            raw_html::might_start_block(tag)
                && !raw_html::is_void_tag(tag)
                && self.is_kept_as_html(id, converter)
                && !self.is_removed_head(id)
        };
        is_kept && !self.is_inside_flat_table(id) && self.might_start_line(id)
    }

    pub(super) fn is_inside_flat_table(&self, id: NodeId) -> bool {
        self.flattens_table_cells && raw_html::is_inside_table(&self.dom, id)
    }

    /// `isBlock()`: whether the element is output as a block, rather than as a
    /// part of the paragraph around it.
    pub(super) fn is_output_as_block(&self, id: NodeId, converter: Converter<'_>) -> bool {
        match self.dom.tag_name(id) {
            // Directly inside of a block
            "#comment" => {
                !self.is_inside_inline_markdown
                    && self.dom.parent_tag(id).is_none_or(raw_html::is_block_tag)
            }
            "html" | "head" | "body" => false,
            tag => {
                raw_html::is_block_tag(tag)
                    || (self.is_kept_as_html(id, converter) && self.outputs_block_inside(id))
            }
        }
    }

    /// `containsBlock()`.
    fn outputs_block_inside(&self, id: NodeId) -> bool {
        self.dom.children(id).any(|child| {
            let tag = self.dom.tag_name(child);
            // None of the tags inside of code are output
            tag != "#text"
                && !(tag == "code" && self.uses_default_code_conversion())
                && (raw_html::is_block_tag(tag) || self.outputs_block_inside(child))
        })
    }

    /// The class of a code block's language as an attribute, which its
    /// contents no longer have once converted.
    pub(super) fn language_attribute(&self, pre: NodeId) -> String {
        let Some(code) = self.only_code(pre) else {
            return String::new();
        };
        let class = self.dom.attribute(code, "class");
        LANGUAGE
            .as_ref()
            .ok()
            .and_then(|language| language.captures_from(class.as_bytes(), 0).ok()?)
            .and_then(|groups| groups.get(1).copied().flatten())
            .map_or_else(String::new, |(start, end)| {
                format!(" class=\"{}\"", &class[start..end])
            })
    }

    /// Whether a converter of one's own outputs the fence of a code block,
    /// which could have more than a language after it.
    pub(super) fn has_custom_code(&self, pre: NodeId) -> bool {
        self.only_code(pre).is_some() && !self.converter("code").is_bundled()
    }

    fn only_code(&self, pre: NodeId) -> Option<NodeId> {
        PreformattedCode::new(&self.dom, pre, &self.removed).code
    }

    /// Whether anything could be output between the element and the end of its
    /// line, including the end of what it is in.
    pub(super) fn is_followed_on_line(&self, id: NodeId) -> bool {
        let dom = &self.dom;
        let mut node = id;
        loop {
            let next = dom
                .following_siblings(node)
                .find(|&next| !dom.is_whitespace(next));
            if let Some(next) = next {
                return dom.tag_name(next) != "br"
                    || self.is_inside_inline_markdown
                    || dom.tag_name(id) == "#comment";
            }
            let Some(parent) = dom.parent(node) else {
                return false;
            };
            let tag = dom.tag_name(parent);
            let converter = self.converter(tag);
            if !raw_html::is_block_tag(tag) || self.is_kept_as_html(parent, converter) {
                return true;
            }
            // Without a tag of its own, nothing ends the line after what is in
            // it
            if !converter.is_default() {
                return false;
            }
            node = parent;
        }
    }

    /// Whether `sanitize()` removes the opening tag, which only happens at the
    /// start of the output.
    pub(super) fn is_removed_head(&self, id: NodeId) -> bool {
        self.dom.tag_name(id) == "head"
            && self.dom.attributes(id).is_empty()
            && self.dom.parent(id).is_some_and(|parent| {
                !self.is_kept_as_html(parent, self.converter("html"))
                    && self.end_of_siblings(id).is_empty()
            })
    }

    pub(super) fn is_inside_delimiters(&self, id: NodeId) -> bool {
        self.dom.ancestors(id).any(|node| {
            let converter = self.converter_of(node);
            converter.is_emphasis() || converter.is(BuiltInConverter::Link)
        })
    }

    pub(super) fn is_inside_kept_tag(&self, id: NodeId) -> bool {
        self.dom.ancestors(id).any(|node| {
            !matches!(self.dom.tag_name(node), "html" | "body")
                && self.is_kept_as_html(node, self.converter_of(node))
        })
    }

    /// Whether the element's own tag could be the first thing on its line, or
    /// come right after the marker of a block.
    pub(super) fn might_start_line(&self, id: NodeId) -> bool {
        let mut siblings = 0;
        let mut node = id;
        loop {
            if let Some(is_first) =
                preceding_markdown::is_first_on_line(&self.dom, node, &mut siblings)
            {
                return is_first;
            }
            let Some(parent) = self.dom.parent(node) else {
                return true;
            };
            let tag = self.dom.tag_name(parent);
            if tag == "head" {
                // Its own tag is removed from the start of the output, or put
                // on a line of its own
                return true;
            }
            let converter = self.converter_of(parent);
            if self.is_kept_as_html(parent, converter)
                || (converter.is(BuiltInConverter::Link)
                    && !self.dom.attribute(parent, "href").is_empty())
            {
                return false;
            }
            match converter {
                Converter::BuiltIn(BuiltInConverter::Emphasis) => {
                    // A style which cannot be a string is an error once the
                    // element itself is converted
                    if emphasis::style(self.config, tag).is_ok_and(|style| !trim(&style).is_empty())
                    {
                        return false;
                    }
                }
                Converter::BuiltIn(BuiltInConverter::Header) => return self.is_setext(parent),
                _ if raw_html::is_block_tag(tag) && !matches!(tag, "html" | "body") => {
                    return true;
                }
                _ => {}
            }
            node = parent;
        }
    }
}
