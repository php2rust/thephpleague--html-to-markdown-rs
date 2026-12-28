//! One `HtmlConverter::convert()`: `convertChildren()` and what it needs to
//! know about where the element being converted is.
//!
//! The options which PHP sets on the configuration during a conversion
//! (`RawHtml::FLATTENS_TABLE_CELLS` and the like) are fields here, so a
//! converter of one's own does not see them.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

use std::{iter, mem};

use php2rs_compatibility_tools::value::Thrown;

use crate::configuration::Configuration;
use crate::converter::{BuiltInConverter, Converter, emphasis};
use crate::dom::{Dom, Kind, NodeId};
use crate::element::{ElementRef, ExclamationMark};
use crate::environment::Environment;
use crate::preceding_markdown::{self, End};
use crate::text::{is_ascii_space, is_space, ltrim, trim, truthy};
use crate::{State, raw_html};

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
    environment: &'a Environment,
    /// `RawHtml::FLATTENS_TABLE_CELLS`: whether table cells have a converter
    /// of their own, which puts each row on one line.
    pub flattens_table_cells: bool,
    /// `RawHtml::KEEPS_ALL_CODE_AS_HTML`: whether no code can be left as
    /// Markdown anywhere in the document.
    keeps_all_code_as_html: bool,
    /// `LineStart::IS_LEFT_AS_IT_IS`: whether the lines of the element being
    /// converted cannot be escaped as a whole, either because a block-level
    /// element somewhere inside has Markdown of its own, or because it starts
    /// in an HTML block.
    pub is_left_as_it_is: bool,
    /// `RawHtml::MIGHT_NOT_BE_PARSED`: whether the Markdown of the element
    /// being converted might be left as it is, as part of HTML, rather than
    /// parsed. Set for everything which a converter of one's own has inside
    /// of raw HTML.
    pub might_not_be_parsed: bool,
    /// `DefaultConverter::$codeAttributes`: set when the `<code>` converted
    /// last is all there is in a `<pre>`, which is converted right after it.
    pub code_attributes: Option<String>,
    /// Whether raw HTML has been output which could make up an HTML block
    /// reaching the element being converted. Markdown is not parsed inside of
    /// one, so nothing there can be protected by Markdown syntax.
    is_after_raw_html: bool,
    /// Whether raw HTML has been output inside of the parent of the element
    /// being converted, at any depth.
    has_output_raw_html: bool,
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
    /// Whether the Markdown output for the element converted last starts with
    /// a link, or `None` when nothing was output for it.
    output_starts_with_link: Option<bool>,
    /// Whether the last element converted has a blank line after something
    /// else in it, which trimming what it is in would keep.
    output_has_inner_blank_line: bool,
    /// Set where the output for the element converted last starts with a `!`
    /// before a link, with only whitespace and then backslashes before it.
    leading_exclamation_mark: Option<ExclamationMark>,
}

/// What the conversion of an element's children says about it.
#[derive(Default)]
struct Contents {
    /// Whether the first output of them starts with a link.
    starts_with_link: Option<bool>,
    exclamation_mark: Option<ExclamationMark>,
}

impl<'a> Engine<'a> {
    pub fn new(
        dom: Dom,
        environment: &'a Environment,
        state: &'a mut State,
    ) -> Result<Self, Thrown> {
        let config = environment.config();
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
            environment,
            flattens_table_cells: false,
            keeps_all_code_as_html: false,
            is_left_as_it_is: false,
            might_not_be_parsed: false,
            code_attributes: None,
            is_after_raw_html: false,
            has_output_raw_html: false,
            is_inside_clean_table: false,
            is_inside_inline_markdown: false,
            has_output_block: false,
            follows_other_list_content: false,
            output_starts_with_link: None,
            output_has_inner_blank_line: false,
            leading_exclamation_mark: None,
        };
        engine.flattens_table_cells = !engine.converter("td").is_default();
        engine.keeps_all_code_as_html = engine.lacks_block_converters()
            || (engine.flattens_table_cells
                && engine
                    .dom
                    .has_malformed_table(config.truthy("preserve_comments")));
        // None of what is kept between the parts of a table ends up in
        // another document
        if engine.converter("table").is(BuiltInConverter::Table) {
            engine.state.column_alignments = Some(Vec::new());
            engine.state.caption = None;
        }
        Ok(engine)
    }

    /// Whether blocks could be output without what the other converters rely
    /// on: a list item's Markdown inside of a list kept as HTML, or text on a
    /// line of its own which nothing has escaped or put a marker before.
    fn lacks_block_converters(&self) -> bool {
        let is_missing = |tag: &str| self.converter(tag).is_default();
        (!is_missing("li") && (is_missing("ul") || is_missing("ol")))
            || (self.config.truthy("strip_tags")
                && ["blockquote", "h1", "h2", "h3", "h4", "h5", "h6", "li", "p"]
                    .into_iter()
                    .any(is_missing))
    }

    /// `getConverterByTag($tag)`.
    fn converter(&self, tag: &str) -> Converter<'a> {
        self.environment.get_converter_by_tag(tag)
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
        self.keeps_all_code_as_html || self.might_not_be_parsed || self.is_inside_inline_markdown
    }

    /// `convertChildren($element)`: converts the children of the node, then
    /// replaces it by a text node with its Markdown.
    pub fn convert_children(&mut self, element: ElementRef) -> Result<(), Thrown> {
        let id = element.id;
        self.output_starts_with_link = None;
        self.leading_exclamation_mark = None;
        self.output_has_inner_blank_line = false;
        // A pre-converter can take one out of the document, such as by
        // merging it into another
        if self.dom.parent(id).is_none() {
            return Ok(());
        }
        // Whatever is left as it is below does not start with a link either
        self.output_starts_with_link = Some(false);
        if self.is_part_of_code(id) {
            return Ok(());
        }
        // Give converter a chance to inspect/modify the DOM before children
        // are converted
        let tag = self.dom.tag_name(id).to_owned();
        let converter = self.converter(&tag);
        if converter.ignores_children() {
            // They could otherwise change how what comes next is converted,
            // such as by ending a block of raw HTML
            self.dom.remove_children(id);
        }
        self.pre_convert(converter, element)?;

        let was_after_raw_html = self.is_after_raw_html;
        // This has to be worked out first, since it depends on what came
        // before the element
        let leading_blank_line = self.leading_blank_line(id, converter);
        let starts_html_block = self.is_kept_as_html(id, converter)
            && (raw_html::is_block_tag(&tag) || self.can_output_line_break(id));
        if starts_html_block {
            self.is_after_raw_html = true;
        } else if self.starts_on_own_line(id, converter) {
            self.is_after_raw_html = false;
        }

        let starts_in_raw_html = self.is_after_raw_html;
        let had_output_raw_html = mem::take(&mut self.has_output_raw_html);
        let had_output_block = mem::take(&mut self.has_output_block);
        let contents = self.convert_contents(id, &tag, converter)?;
        let contains_block = self.has_output_block;

        // Escaping would break a block's own Markdown, and would show where
        // Markdown is not parsed
        self.is_left_as_it_is = contains_block || starts_in_raw_html;
        let markdown = self.convert_to_markdown(element, &tag, converter, starts_in_raw_html)?;
        // This does not depend on which converter the emphasis has, as breaks
        // inside of it are kept either way
        let mut markdown = if emphasis::TAGS.contains(&tag.as_str()) {
            self.without_lone_breaks(id, markdown)
        } else {
            markdown
        };
        self.has_output_block = had_output_block
            || (!markdown.is_empty()
                && (contains_block || (!tag.starts_with('#') && raw_html::is_block_tag(&tag))));

        if self.is_removed(&tag) || (starts_html_block && markdown.is_empty()) {
            // Nothing inside of a removed element was output at all, and one
            // can also be left out for what it contains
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

        let leading_blank_line =
            self.leading_blank_line_of_list(id, &tag, converter, leading_blank_line, &markdown);
        // A comment ends its own HTML block, so it only matters to what is on
        // the same line
        if !trim(&markdown).is_empty() && tag != "#comment" {
            self.follows_other_list_content = (tag != "li" || converter.is_default())
                && !self.ends_on_blank_line(&tag, converter, &markdown);
        }
        if !markdown.is_empty() {
            markdown.insert_str(0, leading_blank_line);
            // Otherwise whatever came next could be taken as part of it
            if self.is_outside_of_its_container(id, converter) {
                markdown.push('\n');
            }
        }
        // Text is escaped on its own, and is by far the most common node
        if tag != "#text" && self.needs_separator(id, &markdown) {
            markdown.insert(0, ' ');
        }

        // List items trim the blank line which ended the raw HTML, and any
        // converter which is not bundled might. Where there was raw HTML in
        // them, only one after the last tag counts.
        let contains_raw_html = self.has_output_raw_html;
        if !self.is_after_raw_html
            && (was_after_raw_html || contains_raw_html)
            && (tag == "li" || !converter.is_bundled())
        {
            let start = if contains_raw_html {
                markdown.rfind('<').unwrap_or(0)
            } else {
                0
            };
            self.is_after_raw_html = !markdown[start..].contains("\n\n");
        }
        self.has_output_raw_html =
            had_output_raw_html || contains_raw_html || self.is_after_raw_html;

        // A `!` right before a link would make an image out of it. This is
        // checked here rather than for the link itself, since only now is it
        // known whether anything output around the link separates the two. A
        // `[` in text is escaped on its own. One at the start of a table can
        // be from a caption, which is only output there. One at the start of a
        // stripped link can be from a link inside of it, if there was
        // whitespace before that.
        let starts_with_link = markdown.starts_with('[')
            && (converter.is(BuiltInConverter::Link)
                || converter.is(BuiltInConverter::Table)
                || contents.starts_with_link == Some(true));
        let exclamation_mark = if starts_with_link {
            let might_not_be_parsed =
                self.is_where_markdown_might_not_be_parsed(id, was_after_raw_html);
            self.dom
                .escape_preceding_exclamation_mark(id, might_not_be_parsed)
        } else {
            contents
                .exclamation_mark
                .and_then(|mark| self.escape_leading_exclamation_mark(id, &mut markdown, mark))
        };

        self.output_starts_with_link = (!markdown.is_empty()).then_some(starts_with_link);
        self.leading_exclamation_mark = exclamation_mark;
        self.output_has_inner_blank_line = ltrim(&markdown).contains("\n\n");
        self.dom.set_final_markdown(id, markdown);
        Ok(())
    }

    /// After a paragraph, only a number of 1 with something after it can
    /// start a list.
    fn leading_blank_line_of_list(
        &self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
        blank_line: &'static str,
        markdown: &str,
    ) -> &'static str {
        if !blank_line.is_empty()
            || tag != "ol"
            || self.is_inside_inline_markdown
            || converter.is_default()
            || can_interrupt_paragraph(markdown)
        {
            return blank_line;
        }
        let blank_line = self.missing_blank_line(id);
        // The first item of a nested list already ends the line before it
        if markdown.starts_with('\n') {
            blank_line.strip_prefix('\n').unwrap_or_default()
        } else {
            blank_line
        }
    }

    /// Whether a backtick or backslash output before the element would merge
    /// with or escape the start of its code or HTML.
    ///
    /// Converters already keep code and comments apart from those, but
    /// anything around them could have trimmed that away again. For tags kept
    /// as HTML, this is the only check.
    fn needs_separator(&self, id: NodeId, markdown: &str) -> bool {
        // `~^\\*+(?:`|<(?!br>))~`
        let start = markdown.trim_start_matches('\\');
        let starts_with_code = start.starts_with('`');
        let starts_with_html = start.starts_with('<') && !start.starts_with("<br>");
        // Inside of a <pre>, a space would change the code
        if !(starts_with_code || starts_with_html) || self.dom.is_descendant_of(id, &["pre"]) {
            return false;
        }
        if markdown.starts_with('`') {
            preceding_markdown::ends_in_delimiter_hazard(&self.dom, id)
        } else {
            preceding_markdown::ends_in_escape(&self.dom, id)
        }
    }

    /// A break kept as HTML would start an HTML block if it ended up on a line
    /// of its own, such as between two lists, and nothing up to the next blank
    /// line would be parsed as Markdown. Whether it does is only known once
    /// everything inside of the emphasis has been converted. The same goes for
    /// one after nothing but the marker of a list item or other block, which
    /// there are many kinds of in different parsers, so any text with a space
    /// after it could be one.
    fn without_lone_breaks(&self, id: NodeId, markdown: String) -> String {
        if !markdown.contains("<br>") || self.dom.levels_inside(id, emphasis::TAGS, &[]) > 0 {
            return markdown;
        }
        let mut out = String::with_capacity(markdown.len());
        for line in markdown.split_inclusive(['\r', '\n']) {
            match line.split_once("<br>") {
                Some((before, after)) if is_lone_break(before, after) => {
                    out.push_str(before);
                    out.push_str(after);
                }
                _ => out.push_str(line),
            }
        }
        out
    }

    /// `escapeLeadingExclamationMark()`: settles whether a `!` at the start of
    /// an element is escaped, now that it is known what is output right before
    /// it. The result is what the parent needs to do the same.
    fn escape_leading_exclamation_mark(
        &self,
        id: NodeId,
        markdown: &mut String,
        mark: ExclamationMark,
    ) -> Option<ExclamationMark> {
        // Anything else output before them keeps the backslashes before the
        // element apart from the ones inside of it
        let content = ltrim(markdown);
        let start = markdown.len() - content.len();
        let rest = content.trim_start_matches('\\');
        if content.len() - rest.len() != mark.backslashes || !rest.starts_with("![") {
            return None;
        }
        let (count, is_at_start) = self.dom.count_preceding_backslashes(id);
        // As does whitespace, unless it is at the start of the parent as well,
        // which might trim it
        if start > 0 {
            return (is_at_start && count == 0).then_some(mark);
        }
        let mut mark = mark;
        if count % 2 == 1 {
            if mark.is_added {
                markdown.remove(0);
                mark.backslashes -= 1;
            } else {
                markdown.insert(0, '\\');
                mark.backslashes += 1;
            }
            mark.is_added = !mark.is_added;
        }
        mark.backslashes += count;
        is_at_start.then_some(mark)
    }

    /// Whether the node stays as it is, for the code it is in.
    fn is_part_of_code(&self, id: NodeId) -> bool {
        // HTML inside <code> and <pre> blocks is not converted to Markdown,
        // except for a code tag, which needs to be converted by the
        // CodeConverter. The outermost code takes the text of any code inside
        // of it, which would otherwise be escaped again at each level.
        self.dom.is_descendant_of(id, &["pre", "code"])
            && (self.dom.tag_name(id) != "code" || self.dom.is_descendant_of(id, &["code"]))
    }

    /// Converts the children to Markdown.
    fn convert_contents(
        &mut self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
    ) -> Result<Contents, Thrown> {
        let mut contents = Contents::default();
        let is_clean_table = tag == "table"
            && !converter.is_default()
            && !self.is_inside_inline_markdown
            && !self.contains_html(id);
        if is_clean_table {
            self.is_inside_clean_table = true;
        }
        let follows_other_list_content = mem::take(&mut self.follows_other_list_content);
        // Nothing in a removed element is output, and each part of it could
        // otherwise look at everything output before it
        if self.dom.first_child(id).is_some() && !self.is_removed(tag) {
            // Any other converter could trim the blank lines which would end
            // the raw HTML before its contents. One which extends the
            // converter for a <div> usually keeps them, as that one does.
            let might_not_be_parsed = self.might_not_be_parsed;
            let might_be_trimmed = self.is_after_raw_html
                && !converter.is_bundled()
                && !converter.is(BuiltInConverter::Div);
            if might_be_trimmed {
                self.might_not_be_parsed = true;
            }
            let is_inside_inline_markdown = self.is_inside_inline_markdown;
            // Following something else, an item in a list gets a blank line
            let starts_list =
                tag == "li" && follows_other_list_content && raw_html::is_in_list(&self.dom, id);
            self.is_inside_inline_markdown = is_inside_inline_markdown
                || (!starts_list
                    && raw_html::puts_contents_inline(&self.dom, id, self.flattens_table_cells));
            for child in self.dom.child_elements(id) {
                self.convert_children(child)?;
                if might_be_trimmed && self.output_has_inner_blank_line {
                    self.might_not_be_parsed = might_not_be_parsed;
                }
                contents.starts_with_link =
                    contents.starts_with_link.or(self.output_starts_with_link);
                // Only one child can have this set, as nothing but whitespace
                // is output before it
                contents.exclamation_mark =
                    self.leading_exclamation_mark.or(contents.exclamation_mark);
            }
            self.is_inside_inline_markdown = is_inside_inline_markdown;
            self.might_not_be_parsed = might_not_be_parsed;
        }
        self.follows_other_list_content = follows_other_list_content;
        if is_clean_table {
            self.is_inside_clean_table = false;
        }
        Ok(contents)
    }

    /// `convertToMarkdown($element)`.
    fn convert_to_markdown(
        &mut self,
        element: ElementRef,
        tag: &str,
        converter: Converter<'_>,
        starts_in_raw_html: bool,
    ) -> Result<String, Thrown> {
        if self.is_removed(tag) {
            return Ok(String::new());
        }
        // Whatever converter it has, inline code cannot be left as Markdown
        // where that might not get parsed. Without one, it is not converted to
        // Markdown.
        let id = element.id;
        if tag == "code"
            && !converter.is_default()
            && !self.dom.is_descendant_of(id, &["pre"])
            && self.is_where_markdown_might_not_be_parsed(id, self.is_after_raw_html)
        {
            return Ok(raw_html::from_code(&raw_html::code(&self.dom, id), "code"));
        }
        // Tags in code are not raw HTML, so only what came before a <pre>
        // matters to it
        let is_after_raw_html = tag != "pre" && self.is_after_raw_html;
        let might_not_be_parsed = self.might_not_be_parsed;
        self.might_not_be_parsed = might_not_be_parsed
            || starts_in_raw_html
            || (!tag.starts_with('#')
                && self.is_where_markdown_might_not_be_parsed(id, is_after_raw_html));
        let markdown = self.convert(converter, element);
        self.might_not_be_parsed = might_not_be_parsed;
        markdown
    }

    /// `is_after_raw_html` is whether what came right before the element is
    /// raw HTML.
    fn is_where_markdown_might_not_be_parsed(&self, id: NodeId, is_after_raw_html: bool) -> bool {
        is_after_raw_html
            || self.keeps_all_code_as_html
            || self.might_not_be_parsed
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
        if !raw_html::is_valid_tag_name(tag) || self.is_removed(tag) {
            return false;
        }
        if converter.is(BuiltInConverter::Link) {
            return !truthy(self.dom.attribute(id, "href"))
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
            if tag == "#text" {
                // Other text has its line breaks collapsed
                return self.dom.value(child).contains(['\r', '\n'])
                    && self.converter(tag).is_default();
            }
            if matches!(tag, "code" | "img") {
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
                    || !(converter.is_default() || converter.is(BuiltInConverter::Div))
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

/// `~^\s*+1\. {1,2}\S~`.
fn can_interrupt_paragraph(markdown: &str) -> bool {
    markdown
        .trim_start_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space))
        .strip_prefix("1. ")
        .map(|item| item.strip_prefix(' ').unwrap_or(item))
        .and_then(|item| item.bytes().next())
        .is_some_and(|b| !is_ascii_space(b))
}

/// Whether nothing but whitespace, or what could be the marker of a block, is
/// on the line of a break.
///
/// Some parsers allow any whitespace after it, going by what `\s` matches in
/// JavaScript or Python. Control characters count as well, since libxml leaves
/// most of them out of the final output.
fn is_lone_break(before: &str, after: &str) -> bool {
    let is_blank = |c: char| is_space(c) || matches!(c, '\0'..='\x1F' | '\u{FEFF}');
    !before.contains('<')
        && before
            .chars()
            .next_back()
            .is_none_or(|c| c == '>' || is_blank(c))
        && after.chars().all(is_blank)
}
