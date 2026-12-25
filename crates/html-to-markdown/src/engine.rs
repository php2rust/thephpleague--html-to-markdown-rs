//! One `HtmlConverter::convert()`: `convertChildren()` and what it needs to
//! know about where the element being converted is.
//!
//! The options which PHP sets on the configuration during a conversion
//! (`RawHtml::FLATTENS_TABLE_CELLS` and the like) are fields here, so a
//! converter of one's own does not see them.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::iter;

use php_value::Thrown;

use crate::configuration::Configuration;
use crate::converter::Converter;
use crate::dom::{Dom, Kind, NodeId};
use crate::element::ElementRef;
use crate::preceding_markdown::{self, End};
use crate::text::{is_ascii_space, trim, truthy};
use crate::{Converters, State, raw_html};

#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a property of HtmlConverter, or an option set during a conversion"
)]
pub struct Engine<'a> {
    pub dom: Dom,
    pub config: &'a Configuration,
    pub state: &'a mut State,
    /// The tags of `remove_nodes`.
    pub removed: Vec<String>,
    converters: &'a Converters,
    /// Whether `TableConverter` was added to the environment.
    tables: bool,
    /// `RawHtml::FLATTENS_TABLE_CELLS`: whether table cells have a converter
    /// of their own, which puts each row on one line.
    flattens_table_cells: bool,
    /// `RawHtml::KEEPS_ALL_CODE_AS_HTML`: whether no code can be left as
    /// Markdown anywhere in the document.
    keeps_all_code_as_html: bool,
    /// `LineStart::IS_LEFT_AS_IT_IS`: whether the lines of the element being
    /// converted cannot be escaped as a whole, either because a block-level
    /// element somewhere inside has Markdown of its own, or because it starts
    /// in an HTML block.
    pub is_left_as_it_is: bool,
    /// Whether raw HTML has been output which could make up an HTML block
    /// reaching the element being converted. Markdown is not parsed inside of
    /// one, so nothing there can be protected by Markdown syntax.
    is_after_raw_html: bool,
    /// Whether the element being converted is inside of a table which gets
    /// converted without any HTML being kept in it. Any other table's rows
    /// can end up next to HTML which was output in a different place within
    /// the table.
    is_inside_clean_table: bool,
    /// Whether the element being converted is inside of inline Markdown.
    is_inside_inline_markdown: bool,
    /// Whether a block-level element has been output inside of the parent of
    /// the element being converted, at any depth.
    has_output_block: bool,
    /// Whether anything other than list items has been output directly inside
    /// of the parent of the element being converted, without a blank line
    /// after it. A list item after it can be a part of the same paragraph or
    /// HTML block, even at the start of a line, so it gets a blank line
    /// before it.
    follows_other_list_content: bool,
}

impl<'a> Engine<'a> {
    pub fn new(
        dom: Dom,
        config: &'a Configuration,
        converters: &'a Converters,
        tables: bool,
        state: &'a mut State,
    ) -> Result<Self, Thrown> {
        let removed = config.string("remove_nodes", "")?;
        let mut engine = Self {
            dom,
            config,
            state,
            // No tag name is empty
            removed: removed
                .split(' ')
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect(),
            converters,
            tables,
            flattens_table_cells: false,
            keeps_all_code_as_html: false,
            is_left_as_it_is: false,
            is_after_raw_html: false,
            is_inside_clean_table: false,
            is_inside_inline_markdown: false,
            has_output_block: false,
            follows_other_list_content: false,
        };
        engine.flattens_table_cells = !engine.converter("td").is_default();
        engine.keeps_all_code_as_html = engine.flattens_table_cells
            && engine
                .dom
                .has_malformed_table(config.truthy("preserve_comments"));
        Ok(engine)
    }

    /// `getConverterByTag($tag)`.
    fn converter(&self, tag: &str) -> Converter<'a> {
        let converters = self.converters;
        converters
            .get(tag)
            .map(Converter::Added)
            .or_else(|| Converter::built_in(tag, self.tables))
            .or_else(|| converters.get("_default").map(Converter::Added))
            .unwrap_or(Converter::Default)
    }

    pub fn is_removed(&self, tag: &str) -> bool {
        self.removed.iter().any(|removed| removed == tag)
    }

    /// What a `<br>` becomes.
    pub fn line_break(&self) -> &'static str {
        if self.config.truthy("hard_break") {
            "\n"
        } else {
            "  \n"
        }
    }

    /// `RawHtml::cannotBeFenced()`: whether a fenced code block for the
    /// element being converted would not reliably be recognized as one.
    pub const fn cannot_be_fenced(&self) -> bool {
        self.keeps_all_code_as_html || self.is_inside_inline_markdown
    }

    /// `convertChildren($element)`: converts the children of the node, then
    /// replaces it by a text node with its Markdown.
    pub fn convert_children(&mut self, element: ElementRef) -> Result<(), Thrown> {
        let id = element.id;
        // A pre-converter can take one out of the document, such as by
        // merging it into another
        if self.dom.parent(id).is_none() || self.is_part_of_code(id) {
            return Ok(());
        }
        // Give converter a chance to inspect/modify the DOM before children
        // are converted
        let tag = self.dom.tag_name(id).to_owned();
        let converter = self.converter(&tag);
        self.pre_convert(converter, element)?;

        let was_after_raw_html = self.is_after_raw_html;
        // This has to be worked out first, since it depends on what came
        // before the element
        let mut leading_blank_line = self.leading_blank_line(id, converter);
        let starts_html_block = self.is_kept_as_html(id, converter)
            && (raw_html::is_block_tag(&tag) || self.can_output_line_break(id));
        if starts_html_block {
            self.is_after_raw_html = true;
        } else if self.starts_on_own_line(id, converter) {
            self.is_after_raw_html = false;
        }

        let starts_in_raw_html = self.is_after_raw_html;
        let had_output_block = self.has_output_block;
        self.has_output_block = false;
        self.convert_contents(id, &tag, converter)?;
        let contains_block = self.has_output_block;

        // Escaping would break a block's own Markdown, and would show where
        // Markdown is not parsed
        self.is_left_as_it_is = contains_block || starts_in_raw_html;
        let markdown = self.convert_to_markdown(element, &tag, converter)?;
        self.has_output_block = had_output_block
            || (!markdown.is_empty()
                && (contains_block || (!tag.starts_with('#') && raw_html::is_block_tag(&tag))));

        if self.is_removed(&tag) {
            // Nothing inside of a removed element was output at all
            self.is_after_raw_html = was_after_raw_html;
        } else if starts_html_block {
            // Its closing tag can start one too
            self.is_after_raw_html = true;
        } else if self.ends_on_blank_line(&tag, converter, &markdown) {
            self.is_after_raw_html = false;
        } else if raw_html::starts_block(&markdown) || self.is_table_rows(id, converter) {
            // Anything else output as HTML, such as a comment, as well as
            // table rows which no blank line follows, since whatever comes
            // next would be taken as another row, cells and all
            self.is_after_raw_html = true;
        }

        // After a paragraph, only a number of 1 with something after it can
        // start a list
        if leading_blank_line.is_empty()
            && tag == "ol"
            && !self.is_inside_inline_markdown
            && !converter.is_default()
            && !can_interrupt_paragraph(&markdown)
        {
            leading_blank_line = self.missing_blank_line(id);
            // The first item of a nested list already ends the line before it
            if markdown.starts_with('\n') {
                leading_blank_line = leading_blank_line.strip_prefix('\n').unwrap_or_default();
            }
        }

        // A comment ends its own HTML block, so it only matters to what is on
        // the same line
        if !trim(&markdown).is_empty() && tag != "#comment" {
            self.follows_other_list_content = (tag != "li" || converter.is_default())
                && !self.ends_on_blank_line(&tag, converter, &markdown);
        }

        let markdown = if markdown.is_empty() {
            markdown
        } else if self.is_outside_of_its_container(id, converter) {
            // Otherwise whatever came next could be taken as part of it
            format!("{leading_blank_line}{markdown}\n")
        } else if leading_blank_line.is_empty() {
            markdown
        } else {
            leading_blank_line.to_owned() + &markdown
        };
        self.dom.set_final_markdown(id, markdown);
        Ok(())
    }

    /// Whether the node stays as it is, for the code it is in.
    fn is_part_of_code(&self, id: NodeId) -> bool {
        // HTML inside <code> and <pre> blocks is not converted to Markdown,
        // except for a code tag, which needs to be converted by the
        // CodeConverter
        if self.dom.tag_name(id) != "code" {
            return self.dom.is_descendant_of(id, &["pre", "code"]);
        }
        // Code kept as HTML takes the text of any code inside of it as it is
        self.dom.is_descendant_of(id, &["code"])
            && !self.dom.is_descendant_of(id, &["pre"])
            && self.is_where_markdown_might_not_be_parsed(id)
    }

    /// Converts the children to Markdown.
    fn convert_contents(
        &mut self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
    ) -> Result<(), Thrown> {
        let is_clean_table = tag == "table"
            && !converter.is_default()
            && !self.is_inside_inline_markdown
            && !self.contains_html(id);
        if is_clean_table {
            self.is_inside_clean_table = true;
        }
        let follows_other_list_content = self.follows_other_list_content;
        let is_inside_inline_markdown = self.is_inside_inline_markdown;
        self.follows_other_list_content = false;
        if self.dom.first_child(id).is_some() {
            // Following something else, an item in a list gets a blank line
            let starts_list =
                tag == "li" && follows_other_list_content && raw_html::is_in_list(&self.dom, id);
            self.is_inside_inline_markdown = is_inside_inline_markdown
                || (!starts_list
                    && raw_html::puts_contents_inline(&self.dom, id, self.flattens_table_cells));
            for child in self.dom.child_elements(id) {
                self.convert_children(child)?;
            }
            self.is_inside_inline_markdown = is_inside_inline_markdown;
        }
        self.follows_other_list_content = follows_other_list_content;
        if is_clean_table {
            self.is_inside_clean_table = false;
        }
        Ok(())
    }

    /// `convertToMarkdown($element)`.
    fn convert_to_markdown(
        &mut self,
        element: ElementRef,
        tag: &str,
        converter: Converter<'_>,
    ) -> Result<String, Thrown> {
        if self.is_removed(tag) {
            return Ok(String::new());
        }
        // Whatever converter it has, inline code cannot be left as Markdown
        // where that might not get parsed
        let id = element.id;
        if tag == "code"
            && !self.dom.is_descendant_of(id, &["pre"])
            && self.is_where_markdown_might_not_be_parsed(id)
        {
            return Ok(raw_html::from_code(&raw_html::code(&self.dom, id), "code"));
        }
        self.convert(converter, element)
    }

    fn is_where_markdown_might_not_be_parsed(&self, id: NodeId) -> bool {
        self.is_after_raw_html
            || self.keeps_all_code_as_html
            || (self.flattens_table_cells
                && !self.is_inside_clean_table
                && raw_html::is_inside_table(&self.dom, id))
    }

    /// Whether any HTML would be output among the rows of a table.
    fn contains_html(&self, id: NodeId) -> bool {
        self.dom.children(id).any(|child| {
            let tag = self.dom.tag_name(child);
            // A caption is output apart from the rows, and anything which is
            // not an element could be output as it is
            tag != "#text"
                && (tag.starts_with('#')
                    || matches!(tag, "caption" | "pre" | "table")
                    || self.is_kept_as_html(child, self.converter(tag))
                    || self.contains_html(child))
        })
    }

    fn is_kept_as_html(&self, id: NodeId, converter: Converter<'_>) -> bool {
        let tag = self.dom.tag_name(id);
        if tag.starts_with('#') || self.is_removed(tag) {
            return false;
        }
        match converter {
            Converter::Link => {
                !truthy(self.dom.attribute(id, "href"))
                    && !self.config.truthy("strip_placeholder_links")
            }
            // sanitize() removes these from the start of the output when they
            // have no attributes
            Converter::Default if matches!(tag, "html" | "body") => {
                !self.config.truthy("strip_tags")
                    && (!self.dom.attributes(id).is_empty() || !self.is_root_or_its_body(id))
            }
            Converter::Default | Converter::Div => !self.config.truthy("strip_tags"),
            _ => false,
        }
    }

    fn is_root_or_its_body(&self, id: NodeId) -> bool {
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

    fn end_of_siblings(&self, id: NodeId) -> End {
        preceding_markdown::end_of_siblings(&self.dom, id, &mut 0)
    }

    /// Whether the contents of an element could have a line break in them. A
    /// tag which does not start an HTML block no matter what only starts one
    /// when it is alone on its line.
    fn can_output_line_break(&self, id: NodeId) -> bool {
        self.dom.children(id).any(|child| {
            let tag = self.dom.tag_name(child);
            if matches!(tag, "#text" | "code" | "img") {
                return false;
            }
            let is_inline = matches!(tag, "a" | "b" | "em" | "i" | "strong")
                || (!tag.starts_with('#')
                    && !raw_html::is_block_tag(tag)
                    && self.converter(tag).is_default());
            !is_inline || self.can_output_line_break(child)
        })
    }

    /// Whether the element's Markdown is certain to start on a line of its own
    /// where Markdown is parsed.
    fn starts_on_own_line(&self, id: NodeId, converter: Converter<'_>) -> bool {
        if converter.is_default() || self.is_inside_inline_markdown {
            return false;
        }
        match self.dom.tag_name(id) {
            // These get a blank line put before them
            "blockquote" | "ol" | "pre" | "table" | "ul" => true,
            "li" => {
                raw_html::is_in_list(&self.dom, id)
                    && (self.follows_other_list_content || raw_html::starts_line(&self.dom, id))
            }
            // Which only matters when there is something to reset
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" => {
                self.is_after_raw_html && self.follows_blank_line(id)
            }
            _ => false,
        }
    }

    /// What some elements need before them, which are not recognized unless
    /// they start on their own line, outside of any HTML block.
    fn leading_blank_line(&self, id: NodeId, converter: Converter<'_>) -> &'static str {
        let tag = self.dom.tag_name(id);
        let can_need_one = match tag {
            // These would otherwise be run into the inline Markdown before
            // them, such as an image. On the same line as raw HTML, they
            // cannot be parsed as Markdown either way.
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr" | "p" => !self.is_after_raw_html,
            "blockquote" | "ol" | "pre" | "table" | "ul" => true,
            "li" if self.follows_other_list_content => true,
            _ => self.is_outside_of_its_container(id, converter),
        };
        if !can_need_one || converter.is_default() || self.is_inside_inline_markdown {
            return "";
        }
        // A list inside of another is already put on a line of its own, which
        // is enough to continue the outer one
        if !self.is_after_raw_html && matches!(tag, "ol" | "ul" | "li" | "tr") {
            let is_nested = match self.dom.parent_tag(id) {
                Some("li") => true,
                Some("ol" | "ul") => {
                    !self.follows_other_list_content && raw_html::starts_line(&self.dom, id)
                }
                _ => false,
            };
            if is_nested {
                return "";
            }
        }
        self.missing_blank_line(id)
    }

    fn missing_blank_line(&self, id: NodeId) -> &'static str {
        if self.follows_blank_line(id) {
            ""
        } else if self.end_of_siblings(id).last() == Some(b'\n') {
            "\n"
        } else {
            "\n\n"
        }
    }

    /// Whether it is a table row or list item with no table or list around it
    /// to keep it apart from what is next to it.
    fn is_outside_of_its_container(&self, id: NodeId, converter: Converter<'_>) -> bool {
        !converter.is_default()
            && match self.dom.tag_name(id) {
                "tr" => !self.dom.is_descendant_of(id, &["table"]),
                "li" => !raw_html::is_in_list(&self.dom, id),
                _ => false,
            }
    }

    fn is_table_rows(&self, id: NodeId, converter: Converter<'_>) -> bool {
        !converter.is_default()
            && (self.dom.tag_name(id) == "table" || self.is_outside_of_its_container(id, converter))
    }

    fn follows_blank_line(&self, id: NodeId) -> bool {
        let mut siblings = 0;
        for node in iter::once(id).chain(self.dom.ancestors(id)) {
            // Only those which output nothing before their contents can be
            // looked past
            if node != id {
                let converter = self.converter(self.dom.tag_name(node));
                if self.is_kept_as_html(node, converter)
                    || !matches!(converter, Converter::Default | Converter::Div)
                {
                    return false;
                }
            }
            let end = preceding_markdown::end_of_siblings(&self.dom, node, &mut siblings);
            if !end.is_empty() {
                return end.is_blank_line();
            }
        }
        true
    }

    fn ends_on_blank_line(&self, tag: &str, converter: Converter<'_>, markdown: &str) -> bool {
        matches!(
            tag,
            "blockquote"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "hr"
                | "ol"
                | "p"
                | "pre"
                | "table"
                | "ul"
        ) && !converter.is_default()
            && !self.is_inside_inline_markdown
            && markdown.ends_with("\n\n")
    }
}

/// `~^\s*+1\. \S~`.
fn can_interrupt_paragraph(markdown: &str) -> bool {
    markdown
        .trim_start_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .strip_prefix("1. ")
        .and_then(|item| item.bytes().next())
        .is_some_and(|b| !is_ascii_space(b))
}
