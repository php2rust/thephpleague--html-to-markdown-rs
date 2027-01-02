//! One `HtmlConverter::convert()`: `convertChildren()` and what it needs to
//! know about where the element being converted is.
//!
//! The options which PHP sets on the configuration during a conversion
//! (`RawHtml::FLATTENS_TABLE_CELLS` and the like) are fields here, so a
//! converter of one's own does not see them.
//!
//! Upstream: league/html-to-markdown src/HtmlConverter.php

mod blocks;
mod delimiters;
mod html;

use std::mem;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::Thrown;

use crate::configuration::Configuration;
use crate::converter::{
    BuiltInConverter, Converter, TableState, emphasis, is_heading, strikethrough,
};
use crate::dom::{Dom, NodeId};
use crate::element::{ElementRef, ExclamationMark};
use crate::environment::Environment;
use crate::preformatted_code::PreformattedCode;
use crate::text::{is_ascii_space, is_space, ltrim, trim};
use crate::{State, code_text, line_start, link_line_breaks, preceding_markdown, raw_html};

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
    /// What the converter for tables kept from before, such as from a part of
    /// one on its own.
    previous_table: Option<TableState>,
    /// Which tags have the converter for strikethrough, and those along with
    /// the ones of emphasis.
    strikethrough_tags: Vec<&'static str>,
    emphasis_tags: Vec<&'static str>,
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
    /// `PrecedingMarkdown::DELIMITERS`: which of `~`, `*` and `_` have been
    /// output, other than in code or a link's URL, since the start of the
    /// paragraph, heading or list item, `]` after a link which might not be
    /// one, and `[` after one at the start of a line. A backtick is one in a
    /// `<script>` or `<style>`, in a list with an empty item.
    pub delimiters: String,
    /// `PreformattedCode::CONTEXT`: the structure of the `<pre>` being
    /// converted, or which the code being converted is in.
    pub pre_context: Option<PreformattedCode>,
    /// `Backticks::HAS_CUSTOM_FENCE`: whether a converter of one's own has
    /// output the fence for the code of the `<pre>` being converted.
    pub has_custom_fence: bool,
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
    /// Whether a tag which only some parsers start an HTML block at has been
    /// output at the start of a line, with no blank line since then. Others
    /// parse Markdown there, so only what is not safe in both has to be kept
    /// as HTML.
    is_after_unknown_tag: bool,
    /// Whether such a tag has been output inside of the parent of the element
    /// being converted, at any depth.
    has_output_unknown_tag: bool,
    /// Whether the element being converted is inside of a block which some
    /// parsers only end at its closing tag, so none of the Markdown in it
    /// would be parsed, even after a blank line.
    is_inside_kept_block: bool,
    /// Whether nothing has started a block of its own since one which was kept
    /// as HTML. There is a blank line in between, but a tag further up could
    /// still be open to some parsers, so code there is kept as HTML.
    is_after_kept_block: bool,
    /// Whether there is any code in the document, which is all that needs
    /// protecting from HTML blocks.
    has_code: bool,
    /// Whether the element being converted is inside of a table which gets
    /// converted without any HTML being kept in it. Any other table's rows
    /// can end up next to HTML which was output in a different place within
    /// the table.
    is_inside_clean_table: bool,
    /// Whether the element being converted is inside of inline Markdown.
    pub is_inside_inline_markdown: bool,
    /// Whether a block-level element has been output inside of the parent of
    /// the element being converted, at any depth.
    has_output_block: bool,
    /// Whether anything other than list items has been output directly inside
    /// of the parent of the element being converted, without a blank line
    /// after it. A list item after it can be a part of the same paragraph or
    /// HTML block, even at the start of a line, so it gets a blank line
    /// before it.
    follows_other_list_content: bool,
    /// Whether a list item with nothing on its first line has been output
    /// since the last paragraph or heading outside of a list, as some parsers
    /// then take that item and the ones after it for a single paragraph.
    follows_empty_list_item: bool,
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

/// What is known about an element before its children are converted.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a local variable of convertChildren()"
)]
struct Start {
    /// A deletion with a block in it, which gets the default converter.
    is_around_block: bool,
    leading_blank_line: &'static str,
    can_start_list: bool,
    starts_html_block: bool,
    starts_in_raw_html: bool,
    starts_after_unknown_tag: bool,
    /// Some parsers leave everything in it as it is, wherever it is on a line.
    is_always_raw: bool,
    might_stay_open: bool,
    is_block: bool,
    has_custom_code: bool,
    /// The language of the code in a `<pre>`, as an attribute.
    code_attributes: String,
    was_after_raw_html: bool,
    was_after_unknown_tag: bool,
    was_after_kept_block: bool,
    had_output_raw_html: bool,
    had_output_unknown_tag: bool,
    had_output_block: bool,
}

/// What the conversion of an element's children says about it.
#[derive(Default)]
struct Contents {
    /// Whether the first output of them starts with a link.
    starts_with_link: Option<bool>,
    exclamation_mark: Option<ExclamationMark>,
    pre_context: Option<PreformattedCode>,
}

/// What a table inside of another one cannot use or change.
struct OuterTable {
    state: TableState,
    /// Whether the rows of the inner one continue those of the outer one.
    is_among_rows: bool,
}

/// An item with nothing on its first line, other than the markers of lists
/// inside of it or a single word.
static EMPTY_ITEM: LazyLock<Result<Pcre, PcreError>> = LazyLock::new(|| {
    Pcre::new(br"~^\s*+(?:(?:(?:[-*+]|\d++\.)[^\S\n]*+)++|\S++[^\S\n]*+)(?:\n|\z)~u")
});

impl<'a> Engine<'a> {
    pub fn new(
        mut dom: Dom,
        environment: &'a Environment,
        state: &'a mut State,
    ) -> Result<Self, Thrown> {
        let config = environment.config();
        let converter = |tag: &str| environment.get_converter_by_tag(tag);
        // No tag name is empty
        let removed: Vec<String> = config
            .string("remove_nodes", "")?
            .split(' ')
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect();
        // Any other converter for a <br> could have output of its own, which
        // belongs where the <br> is
        if converter("a").is(BuiltInConverter::Link)
            && matches!(
                converter("br"),
                Converter::BuiltIn(BuiltInConverter::HardBreak)
            )
        {
            link_line_breaks::move_out_of_links(&mut dom, &removed);
        }
        let strikethrough_tags: Vec<&'static str> = strikethrough::TAGS
            .iter()
            .copied()
            .filter(|tag| converter(tag).is(BuiltInConverter::Strikethrough))
            .collect();
        let emphasis_tags = emphasis::TAGS
            .iter()
            .chain(&strikethrough_tags)
            .copied()
            .collect();
        let has_code = dom
            .descendants()
            .any(|id| matches!(dom.tag_name(id), "code" | "pre"));
        // None of what is kept between the parts of a table ends up in
        // another document
        let previous_table = converter("table")
            .is(BuiltInConverter::Table)
            .then(|| mem::take(&mut state.table));
        let mut engine = Self {
            dom,
            config,
            state,
            removed,
            environment,
            previous_table,
            strikethrough_tags,
            emphasis_tags,
            flattens_table_cells: !converter("td").is_default(),
            keeps_all_code_as_html: false,
            is_left_as_it_is: false,
            might_not_be_parsed: false,
            delimiters: String::new(),
            pre_context: None,
            has_custom_fence: false,
            code_attributes: None,
            is_after_raw_html: false,
            has_output_raw_html: false,
            is_after_unknown_tag: false,
            has_output_unknown_tag: false,
            is_inside_kept_block: false,
            is_after_kept_block: false,
            has_code,
            is_inside_clean_table: false,
            is_inside_inline_markdown: false,
            has_output_block: false,
            follows_other_list_content: false,
            follows_empty_list_item: false,
            output_starts_with_link: None,
            output_has_inner_blank_line: false,
            leading_exclamation_mark: None,
        };
        engine.keeps_all_code_as_html = engine.lacks_block_converters()
            || (engine.flattens_table_cells
                && engine
                    .dom
                    .has_malformed_table(config.truthy("preserve_comments")));
        Ok(engine)
    }

    /// Converts the element which the document is in, and returns the Markdown
    /// of the document.
    pub fn convert_document(mut self, root: ElementRef) -> Result<String, Thrown> {
        let result = self.convert_children(root, None);
        if let Some(table) = self.previous_table.take() {
            self.state.table = table;
        }
        result.map(|()| self.dom.markdown())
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
    pub fn converter(&self, tag: &str) -> Converter<'a> {
        self.environment.get_converter_by_tag(tag)
    }

    /// `getConverter($element)`: strikethrough cannot go around blocks, so a
    /// deletion with any of those in it gets the default converter instead.
    fn converter_of(&self, id: NodeId) -> Converter<'a> {
        if self.is_deletion_around_block(id) {
            Converter::BuiltIn(BuiltInConverter::Default)
        } else {
            self.converter(self.dom.tag_name(id))
        }
    }

    fn is_deletion_around_block(&self, id: NodeId) -> bool {
        let tag = self.dom.tag_name(id);
        self.is_strikethrough(tag) && self.dom.contains_block(id) && !self.is_removed(tag)
    }

    /// `usesDefaultCodeConversion()`.
    fn uses_default_code_conversion(&self) -> bool {
        matches!(
            self.converter("code"),
            Converter::BuiltIn(BuiltInConverter::Code)
        )
    }

    pub fn is_removed(&self, tag: &str) -> bool {
        self.removed.iter().any(|removed| removed == tag)
    }

    /// `StrikethroughConverter::IS_ENABLED`: whether that converter is used,
    /// which makes tildes in text special.
    pub const fn converts_strikethrough(&self) -> bool {
        !self.strikethrough_tags.is_empty()
    }

    pub fn strikethrough_tags(&self) -> &[&'static str] {
        &self.strikethrough_tags
    }

    pub fn is_strikethrough(&self, tag: &str) -> bool {
        self.strikethrough_tags.contains(&tag)
    }

    /// The tags of emphasis, along with those of strikethrough.
    pub fn emphasis_tags(&self) -> &[&'static str] {
        &self.emphasis_tags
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

    /// `convertChildren($element, $preContext)`: converts the children of the
    /// node, then replaces it by a text node with its Markdown.
    fn convert_children(
        &mut self,
        element: ElementRef,
        pre_context: Option<PreformattedCode>,
    ) -> Result<(), Thrown> {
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
        if self.is_part_of_code(id, pre_context) {
            return Ok(());
        }
        // Give converter a chance to inspect/modify the DOM before children
        // are converted
        let tag = self.dom.tag_name(id).to_owned();
        let tag = tag.as_str();
        let is_around_block = self.is_deletion_around_block(id);
        let converter = self.converter_of(id);
        let separator = if self.is_stripped_block(id, converter) {
            self.separate_from_inline_content(id)
        } else {
            None
        };
        let is_padded = separator.is_some() && {
            let value = self.dom.value(id);
            trim(&value).len() != value.len()
        };
        if converter.ignores_children() {
            // They could otherwise change how what comes next is converted,
            // such as by ending a block of raw HTML
            self.dom.remove_children(id);
        }
        self.pre_convert(converter, element)?;
        self.unwrap_nested_emphasis(id, tag, converter);
        if (self.follows_empty_list_item || !self.delimiters.is_empty())
            && self.starts_inline_content(id)
        {
            self.delimiters.clear();
            self.follows_empty_list_item = false;
        }

        let start = self.start_element(id, tag, converter, is_around_block);
        let outer_table = self.start_nested_table(id, tag, converter);
        let mut contents = self.convert_contents(id, tag, converter, &start)?;
        if contents.pre_context.is_none() {
            contents.pre_context = pre_context;
        }
        let contains_block = self.has_output_block;
        // Escaping would break a block's own Markdown, and would show where
        // Markdown is not parsed
        self.is_left_as_it_is = contains_block || start.starts_in_raw_html;
        let mut markdown =
            self.convert_to_markdown(element, tag, converter, &start, contents.pre_context)?;
        if let Some(outer) = outer_table {
            self.end_nested_table(outer);
        }
        if start.is_around_block {
            // The deletion after it would otherwise be taken for part of the
            // same run, as there are no blocks left in it
            self.dom.mark_as_around_block(id, true);
        }
        self.escape_leading_tilde(id, tag, converter, &mut markdown);

        let ends_html_block = self.end_html_block(id, tag, converter, &start, &mut markdown);
        self.add_delimiters(id, converter, &markdown);
        if tag == "li"
            && crate::pattern(&EMPTY_ITEM)?
                .is_match(markdown.as_bytes())
                .unwrap_or(true)
        {
            self.follows_empty_list_item = true;
        }
        // This does not depend on which converter the emphasis or heading has,
        // as breaks inside of it are kept either way
        if emphasis::TAGS.contains(&tag)
            || converter.is(BuiltInConverter::Strikethrough)
            || is_heading(tag)
        {
            markdown = self.without_lone_breaks(id, markdown);
        }
        self.has_output_block = start.had_output_block
            || (!markdown.is_empty()
                && (contains_block || (!tag.starts_with('#') && raw_html::is_block_tag(tag))));
        self.note_raw_html(id, converter, &start, &markdown, ends_html_block);
        self.add_leading_blank_line(id, converter, &start, &mut markdown);
        self.note_kept_tags(tag, converter, &start, &markdown, ends_html_block);

        self.end_element(id, converter, &start, &contents, markdown);
        if let Some(separator) = separator {
            self.remove_needless_separator(separator, is_padded);
        }
        Ok(())
    }

    /// Works out what depends on what came before the element, which its
    /// children would change.
    fn start_element(
        &mut self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
        is_around_block: bool,
    ) -> Start {
        let was_after_raw_html = self.is_after_raw_html;
        let was_after_kept_block = self.is_after_kept_block;
        if self.is_after_kept_block
            && !is_heading(tag)
            && tag != "p"
            && self.starts_on_own_line(id, converter)
        {
            self.is_after_kept_block = false;
        }
        let leading_blank_line = self.leading_blank_line(id, converter);
        let can_start_list = matches!(tag, "ol" | "ul") && !self.cannot_start_line(id);
        let is_kept = self.is_kept_as_html(id, converter);
        // Any other tag only starts one when it is alone on its line
        let starts_html_block =
            is_kept && (raw_html::is_block_tag(tag) || self.can_output_line_break(id));
        if starts_html_block {
            self.is_after_raw_html = true;
        } else if self.starts_on_own_line(id, converter) {
            self.is_after_raw_html = false;
        }

        let might_stay_open = self.might_start_unclosed_block(id, converter);
        let was_after_unknown_tag = self.is_after_unknown_tag;
        let mut is_always_raw = false;
        if self.is_after_unknown_tag {
            let is_after_blank_line = !leading_blank_line.is_empty()
                || (self.starts_on_own_line(id, converter) && self.follows_blank_line(id));
            self.is_after_unknown_tag = !is_after_blank_line || self.might_be_trimmed(id);
        } else if is_kept && !tag.starts_with('#') && raw_html::might_start_block(tag) {
            self.is_after_unknown_tag = self.might_start_line(id);
            is_always_raw = !self.is_after_unknown_tag && matches!(tag, "math" | "svg");
        }
        let starts_after_unknown_tag = self.is_after_unknown_tag;
        self.is_after_unknown_tag |= is_always_raw;
        Start {
            is_around_block,
            leading_blank_line,
            can_start_list,
            starts_html_block,
            starts_in_raw_html: self.is_after_raw_html,
            starts_after_unknown_tag,
            is_always_raw,
            might_stay_open,
            is_block: self.is_output_as_block(id, converter),
            has_custom_code: tag == "pre" && self.has_custom_code(id),
            code_attributes: if tag == "pre" && self.is_inside_kept_block {
                self.language_attribute(id)
            } else {
                String::new()
            },
            was_after_raw_html,
            was_after_unknown_tag,
            was_after_kept_block,
            had_output_raw_html: mem::take(&mut self.has_output_raw_html),
            had_output_unknown_tag: mem::take(&mut self.has_output_unknown_tag),
            had_output_block: mem::take(&mut self.has_output_block),
        }
    }

    /// A table inside of another one cannot use or change what is kept for the
    /// one around it.
    fn start_nested_table(
        &mut self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
    ) -> Option<OuterTable> {
        if tag != "table"
            || !converter.is(BuiltInConverter::Table)
            || !self.dom.is_descendant_of(id, &["table"])
        {
            return None;
        }
        let is_in_flat_cell = self.is_inside_flat_cell(id);
        let is_among_rows = !is_in_flat_cell && self.is_directly_inside_table(id);
        let table = &mut self.state.table;
        let alignments = if is_in_flat_cell {
            None
        } else if is_among_rows {
            // Its rows continue the ones before it, so only the caption is
            // kept apart
            table.column_alignments.clone()
        } else {
            Some(Vec::new())
        };
        let inner = table.nested(alignments);
        Some(OuterTable {
            state: mem::replace(table, inner),
            is_among_rows,
        })
    }

    fn end_nested_table(&mut self, outer: OuterTable) {
        let inner = mem::replace(&mut self.state.table, outer.state);
        let table = &mut self.state.table;
        table.fillers_left = inner.fillers_left;
        if outer.is_among_rows {
            table.column_alignments = inner.column_alignments;
        }
        // A converter of one's own which unwraps the table might not have
        // output its caption
        if let Some(inner) = inner.caption.filter(|caption| !caption.is_empty()) {
            let caption = table.caption.get_or_insert_default();
            if !caption.is_empty() {
                caption.push_str("\n\n");
            }
            caption.push_str(&inner);
        }
    }

    /// `unwrapNestedEmphasis()`: another pair of delimiters inside of the same
    /// kind of emphasis would change what the outer ones mean, such as
    /// `**foo**` for italics inside of italics.
    fn unwrap_nested_emphasis(&mut self, id: NodeId, tag: &str, converter: Converter<'_>) {
        let (class, tags): (_, &[&'static str]) = if converter.is(BuiltInConverter::Strikethrough) {
            (BuiltInConverter::Strikethrough, &self.strikethrough_tags)
        } else {
            let tags: &[&'static str] = match tag {
                "b" | "strong" => &["b", "strong"],
                "em" | "i" => &["em", "i"],
                _ => return,
            };
            (BuiltInConverter::Emphasis, tags)
        };
        // Any other converter could do something else with some of them, such
        // as those with a certain attribute
        let tags: Vec<&'static str> = tags
            .iter()
            .copied()
            .filter(|tag| {
                matches!(self.converter(tag), Converter::BuiltIn(converter) if converter == class)
                    && !self.is_removed(tag)
            })
            .collect();
        if tags.contains(&tag) {
            self.dom.unwrap_descendants(id, &tags);
        }
    }

    /// Whether the node stays as it is, for the code it is in.
    fn is_part_of_code(&self, id: NodeId, pre_context: Option<PreformattedCode>) -> bool {
        // Highlighted code is read from the original document. Explicit
        // removals and converters of one's own for code are kept. The
        // outermost code takes the text of any code inside of it, which would
        // otherwise be escaped again at each level.
        self.dom.is_descendant_of(id, &["pre", "code"])
            && (code_text::tag_name(&self.dom, id) != "code"
                || self.dom.is_descendant_of(id, &["code"])
                || (pre_context.is_none() && self.uses_default_code_conversion()))
    }

    /// Converts the children to Markdown.
    fn convert_contents(
        &mut self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
        start: &Start,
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
            let might_be_trimmed = (start.starts_in_raw_html || start.starts_after_unknown_tag)
                && !converter.is_bundled()
                && !converter.is(BuiltInConverter::Div);
            if might_be_trimmed {
                self.might_not_be_parsed = true;
            }
            // One which extends the converter for emphasis puts its delimiters
            // around whatever is in any other tag as well
            let is_inside_inline_markdown = self.is_inside_inline_markdown;
            self.is_inside_inline_markdown = is_inside_inline_markdown
                || converter.is_emphasis()
                || raw_html::puts_contents_inline(
                    &self.dom,
                    id,
                    self.flattens_table_cells,
                    follows_other_list_content,
                );
            let is_list = matches!(tag, "ol" | "ul") && !converter.is_default();
            let was_inside_kept_block = self.is_inside_kept_block;
            self.is_inside_kept_block = was_inside_kept_block
                || ((start.is_block || raw_html::might_hide_markdown(tag))
                    && self.is_kept_as_html(id, converter));
            if tag == "ol" {
                self.dom.number_list_items(id);
            }
            let children = self.dom.child_elements(id);
            // Converters of one's own expect a code child to be converted
            // first. This is decided once, before an earlier sibling can
            // disappear or be replaced with text.
            if tag == "pre"
                && !(matches!(
                    converter,
                    Converter::BuiltIn(BuiltInConverter::Preformatted)
                ) && self.uses_default_code_conversion())
            {
                contents.pre_context = Some(PreformattedCode::new(&self.dom, id, &self.removed));
            }
            self.dom.mark_as_around_block(id, start.is_around_block);
            for child in children {
                // A converter of one's own would otherwise find the text of
                // what is left out right next to the fence of the code
                if contents.pre_context.is_some_and(|pre| pre.code.is_some())
                    && !self.dom.is_whitespace(child.id)
                    && !matches!(
                        code_text::tag_name(&self.dom, child.id),
                        "code" | "#comment"
                    )
                {
                    self.dom.set_final_markdown(child.id, String::new());
                    continue;
                }
                // An item ends whatever HTML block is in the one before it,
                // but not one which the whole list is in. After an empty one,
                // or in a list which shares its line with a marker, some
                // parsers do not find where the next starts.
                if is_list
                    && self.dom.tag_name(child.id) == "li"
                    && !self.follows_other_list_content
                    && !self.follows_empty_list_item
                    && !self.is_inside_inline_markdown
                {
                    self.is_after_unknown_tag = start.starts_after_unknown_tag;
                }
                self.convert_children(child, contents.pre_context)?;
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
            self.dom.mark_as_around_block(id, false);
            self.is_inside_inline_markdown = is_inside_inline_markdown;
            self.is_inside_kept_block = was_inside_kept_block;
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
        start: &Start,
        pre_context: Option<PreformattedCode>,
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
            && (self.is_inside_kept_block
                || self.is_where_markdown_might_not_be_parsed(id, self.is_after_any_html()))
        {
            let code = code_text::inline(&self.dom, id, &self.removed);
            return Ok(raw_html::from_code(&code, "code"));
        }
        // Tags in code are not raw HTML, so only what came before a <pre>
        // matters to it
        let is_after_html = tag != "pre" && self.is_after_any_html();
        let might_not_be_parsed = self.might_not_be_parsed;
        self.might_not_be_parsed = might_not_be_parsed
            || start.starts_in_raw_html
            || start.starts_after_unknown_tag
            || (self.is_inside_kept_block && matches!(tag, "pre" | "code"))
            || (!tag.starts_with('#')
                && self.is_where_markdown_might_not_be_parsed(id, is_after_html));
        let outer_context = mem::replace(&mut self.pre_context, pre_context);
        let had_custom_fence = mem::replace(&mut self.has_custom_fence, start.has_custom_code);
        let markdown = self.convert(converter, element);
        self.has_custom_fence = had_custom_fence;
        self.pre_context = outer_context;
        self.might_not_be_parsed = might_not_be_parsed;
        let markdown = markdown?;
        // Only literal text is escaped at a new paragraph, before it mixes with
        // Markdown from other converters. Spaces there would hide a marker from
        // being escaped, or add up to the indentation of a code block.
        if converter.is(BuiltInConverter::Text)
            && self.config.truthy("strip_tags")
            && self.follows_blank_line_and_spaces(id)
        {
            return Ok(line_start::escape(markdown.trim_start_matches(' ')));
        }
        Ok(markdown)
    }

    /// A `~` from another converter could otherwise start a code block along
    /// with the delimiters of a deletion inside of it.
    fn escape_leading_tilde(
        &self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
        markdown: &mut String,
    ) {
        if !self.converts_strikethrough()
            || converter.is_bundled()
            || raw_html::is_block_tag(tag)
            || !ltrim(&self.dom.value(id)).starts_with('~')
            || self.dom.is_descendant_of(id, &["pre"])
        {
            return;
        }
        let is_space = |c: char| u8::try_from(c).is_ok_and(is_ascii_space);
        let content = markdown.trim_start_matches(is_space);
        if content.starts_with("~~~") {
            let start = markdown.len() - content.len();
            markdown.replace_range(start..=start, "&#126;");
        }
    }

    /// Ends the line, or the paragraph, after an element kept as HTML whose
    /// block some parsers might not end otherwise. Returns whether that ended
    /// the block.
    fn end_html_block(
        &self,
        id: NodeId,
        tag: &str,
        converter: Converter<'_>,
        start: &Start,
        markdown: &mut String,
    ) -> bool {
        let is_inside_inline_markdown = self.is_inside_inline_markdown;
        // Any code block which cannot be fenced is output as HTML as well
        let might_stay_open = start.might_stay_open
            || (tag == "pre"
                && markdown.starts_with("<pre>")
                && !markdown.ends_with('\n')
                && !self.is_inside_flat_table(id)
                && self.might_start_line(id));
        let mut ends_html_block = false;
        if might_stay_open && !markdown.is_empty() {
            let is_followed = self.is_followed_on_line(id);
            if !start.is_block {
                if self.has_code && (is_followed || markdown.contains('\n')) {
                    markdown.insert_str(0, "<wbr>");
                }
            } else if is_followed && !(is_inside_inline_markdown && self.is_inside_delimiters(id)) {
                // Inside of delimiters, one of those could end the line of a
                // block after this one instead of its tag
                let is_only_line =
                    is_inside_inline_markdown || (tag != "#comment" && self.is_inside_kept_tag(id));
                // Whatever comes after a blank line which is already there is
                // parsed as Markdown
                if !is_only_line || !markdown.ends_with("\n\n") {
                    markdown.truncate(markdown.trim_end_matches('\n').len());
                    markdown.push_str(if is_only_line { "\n" } else { "\n\n" });
                }
                ends_html_block = !is_only_line;
            }
        }

        if tag == "pre"
            && self.is_inside_kept_block
            && !converter.is_default()
            && markdown.starts_with("<pre>")
        {
            markdown.truncate(markdown.trim_end_matches('\n').len());
            let contents = markdown
                .strip_prefix("<pre>")
                .and_then(|contents| contents.strip_suffix("</pre>"))
                .filter(|_| !start.code_attributes.is_empty());
            if let Some(contents) = contents {
                // Only right after the <pre> is a newline discarded
                let contents = contents
                    .strip_prefix("&#10;")
                    .or_else(|| contents.strip_prefix('\n'))
                    .unwrap_or(contents);
                *markdown = format!(
                    "<pre><code{}>{contents}</code></pre>",
                    start.code_attributes
                );
            }
            if !is_inside_inline_markdown {
                markdown.push_str("\n\n");
            }
        }
        if tag == "head"
            && self.has_code
            && markdown.starts_with("<head><")
            && !self.is_removed_head(id)
        {
            markdown.insert("<head>".len(), '\n');
        }
        ends_html_block
    }

    /// Updates what is known about raw HTML from the output for the element.
    fn note_raw_html(
        &mut self,
        id: NodeId,
        converter: Converter<'_>,
        start: &Start,
        markdown: &str,
        ends_html_block: bool,
    ) {
        let ends_on_blank_line = self.ends_on_blank_line(id, converter, markdown);
        if ends_html_block {
            self.is_after_raw_html = false;
        } else if start.starts_html_block {
            // Its closing tag can start one too
            self.is_after_raw_html = true;
        } else if ends_on_blank_line {
            self.is_after_raw_html = false;
        } else if raw_html::starts_block(markdown) || self.is_table_rows(id, converter) {
            // Anything else output as HTML, such as a comment, as well as
            // table rows which no blank line follows, since whatever comes
            // next would be taken as another row, cells and all
            self.is_after_raw_html = true;
        }
        if ends_html_block {
            self.is_after_kept_block = true;
        } else if ends_on_blank_line {
            self.is_after_kept_block = false;
        }
        if start.is_always_raw || ends_html_block || ends_on_blank_line {
            self.is_after_unknown_tag = false;
        }
        if markdown.is_empty() {
            self.is_after_kept_block = start.was_after_kept_block;
        }
        // Nothing inside of a removed element was output at all, and one can
        // also be left out for what it contains
        if self.is_removed(self.dom.tag_name(id))
            || (start.starts_html_block && markdown.is_empty())
        {
            self.is_after_raw_html = start.was_after_raw_html;
        }
    }

    /// Puts what the element needs to start a line of its own before it.
    fn add_leading_blank_line(
        &mut self,
        id: NodeId,
        converter: Converter<'_>,
        start: &Start,
        markdown: &mut String,
    ) {
        let mut blank_line = start.leading_blank_line;
        let mut can_start_list = start.can_start_list && !converter.is_default();
        if self.is_inside_inline_markdown && trim(markdown).is_empty() {
            blank_line = "";
            can_start_list = false;
        } else if self.is_inside_inline_markdown && !blank_line.is_empty() {
            // In a list which comes first in an item, the lines after that are
            // already indented further than its contents
            let content = markdown.trim_start_matches([' ', '\n']).len();
            markdown.drain(..markdown.len() - content);
        }
        if blank_line.is_empty()
            && can_start_list
            && self.needs_blank_line_to_start_list(id, markdown)
        {
            blank_line = self.missing_blank_line(id);
            // The first item of a nested list already ends the line before it
            if markdown.starts_with('\n') {
                blank_line = blank_line.strip_prefix('\n').unwrap_or_default();
            }
        }
        self.follows_other_list_content =
            self.is_followed_as_other_list_content(id, converter, markdown);
        if !markdown.is_empty() {
            markdown.insert_str(0, blank_line);
            // Otherwise whatever came next could be taken as part of it
            if self.is_outside_of_its_container(id, converter) {
                markdown.push('\n');
            }
        }
        // Text is escaped on its own, and is by far the most common node
        if self.dom.tag_name(id) != "#text" && self.needs_separator(id, markdown) {
            markdown.insert(0, ' ');
        }
    }

    /// List items trim the blank line which ended the raw HTML, and any
    /// converter which is not bundled might. Where there was raw HTML in them,
    /// only one after the last tag counts.
    fn note_kept_tags(
        &mut self,
        tag: &str,
        converter: Converter<'_>,
        start: &Start,
        markdown: &str,
        ends_html_block: bool,
    ) {
        let might_trim = tag == "li" || !converter.is_bundled();
        let lacks_blank_line = |contains_tag: bool| {
            let start = if contains_tag {
                markdown.rfind('<').unwrap_or(0)
            } else {
                0
            };
            !markdown[start..].contains("\n\n")
        };
        let contains_raw_html = self.has_output_raw_html;
        if !self.is_after_raw_html && (start.was_after_raw_html || contains_raw_html) && might_trim
        {
            self.is_after_raw_html = lacks_blank_line(contains_raw_html);
        }
        // A code block output as HTML has its own blank line after it, which
        // could get trimmed as well
        let is_html_code_block = tag == "pre" && raw_html::starts_block(ltrim(markdown));
        self.has_output_raw_html = start.had_output_raw_html
            || contains_raw_html
            || ends_html_block
            || is_html_code_block
            || self.is_after_raw_html;

        let contains_unknown_tag = self.has_output_unknown_tag;
        if markdown.is_empty() {
            self.is_after_unknown_tag = start.was_after_unknown_tag;
        } else if !self.is_after_unknown_tag
            && (start.was_after_unknown_tag || contains_unknown_tag)
            && might_trim
        {
            self.is_after_unknown_tag = lacks_blank_line(contains_unknown_tag);
        }
        self.has_output_unknown_tag =
            start.had_output_unknown_tag || contains_unknown_tag || self.is_after_unknown_tag;
    }

    /// Replaces the element by its Markdown.
    ///
    /// A `!` right before a link would make an image out of it. This is
    /// checked here rather than for the link itself, since only now is it
    /// known whether anything output around the link separates the two. A `[`
    /// in text is escaped on its own. One at the start of a table can be from
    /// a caption, which is only output there. One at the start of a stripped
    /// link can be from a link inside of it, if there was whitespace before
    /// that.
    fn end_element(
        &mut self,
        id: NodeId,
        converter: Converter<'_>,
        start: &Start,
        contents: &Contents,
        mut markdown: String,
    ) {
        let starts_with_link = markdown.starts_with('[')
            && (converter.is(BuiltInConverter::Link)
                || converter.is(BuiltInConverter::Table)
                || contents.starts_with_link == Some(true));
        let exclamation_mark = if starts_with_link {
            let might_not_be_parsed =
                self.is_where_markdown_might_not_be_parsed(id, start.was_after_raw_html);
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
    }

    /// Nothing has to be kept apart if there is no output, or if that has a
    /// separator of its own.
    fn remove_needless_separator(&mut self, separator: NodeId, is_padded: bool) {
        let dom = &self.dom;
        let Some(output) = dom
            .parent(separator)
            .and_then(|_| dom.next_sibling(separator))
        else {
            return;
        };
        let markdown = dom.value(output);
        if !trim(&markdown).is_empty() && !markdown.starts_with(&*dom.value(separator)) {
            return;
        }
        // Whitespace in the block was left out because of the separator, but it
        // can still be needed before what comes next
        let is_needed = is_padded
            && markdown.is_empty()
            && dom
                .next_node(output)
                .is_some_and(|next| !dom.is_block(next));
        let replacement = if is_needed { " " } else { "" };
        self.dom
            .set_final_markdown(separator, replacement.to_owned());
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
            (self.converts_strikethrough() && preceding_markdown::ends_in_tilde(&self.dom, id))
                || preceding_markdown::ends_in_delimiter_hazard(&self.dom, id)
        } else {
            preceding_markdown::ends_in_escape(&self.dom, id)
        }
    }

    /// A break kept as HTML would start an HTML block if it ended up on a line
    /// of its own, such as between two lists, and nothing up to the next blank
    /// line would be parsed as Markdown. Whether it does is only known once
    /// everything inside of the emphasis or heading has been converted. The
    /// same goes for one after nothing but the marker of a list item or other
    /// block, which there are many kinds of in different parsers, so any text
    /// with a space after it could be one.
    fn without_lone_breaks(&self, id: NodeId, markdown: String) -> String {
        if !markdown.contains("<br>") || self.keeps_breaks_around(id) {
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
