//! Port of `DefaultConverter` and `DivConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/DefaultConverter.php src/Converter/DivConverter.php

use php2rs_compatibility_tools::value::Thrown;

use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::engine::Engine;
use crate::raw_html;
use crate::text::{is_ascii_space, is_letter_or_number};

impl Engine<'_> {
    pub(super) fn default(&mut self, element: ElementRef) -> Result<String, Thrown> {
        let id = element.id;
        match self.dom.tag_name(id) {
            // Without converters of their own, none of these would have been
            // escaped
            "#text" => return escape_text(&self.dom.value(id)),
            "#comment" => return Ok(self.comment(id)),
            "code" | "pre" => return self.default_code(element),
            _ => {}
        }
        // Without strip_tags, tags that do not have Markdown equivalents are
        // preserved, such as <span> nodes on their own
        let tag = self.dom.tag_name(id);
        if self.config.truthy("strip_tags") {
            // The contents of tags such as <style> are text which has not
            // been escaped, unlike the Markdown inside of others
            if tag == "#cdata-section" {
                return self.text(element);
            }
            return Ok(self.dom.value(id).into_owned());
        }
        let keeps_comments = self.config.truthy("preserve_comments");
        let mut markdown = raw_html::from_element(&self.dom, id, keeps_comments);
        // Tables are only handled here if TableConverter is not used
        if tag == "table" {
            markdown.push_str("\n\n");
        }
        Ok(markdown)
    }

    fn default_code(&mut self, element: ElementRef) -> Result<String, Thrown> {
        let id = element.id;
        let is_pre = self.dom.tag_name(id) == "pre";
        let code_attributes = self.code_attributes.take();
        if self.dom.is_descendant_of(id, &["code", "pre"]) {
            if !is_pre && self.is_only_content_of_pre(element) {
                self.code_attributes = Some(raw_html::attributes(&self.dom, id));
            }
            // Whatever that is converted to takes care of all of its contents
            return Ok(self.dom.value(id).into_owned());
        }
        if !self.config.truthy("strip_tags") {
            let code_attributes = code_attributes.as_deref().filter(|_| is_pre);
            return Ok(raw_html::from_code_element(&self.dom, id, code_attributes));
        }
        // The code inside of it could already be a code block
        let value = self.dom.value(id);
        let is_block = value
            .trim_start_matches(|c| u8::try_from(c).is_ok_and(is_ascii_space))
            .starts_with("```");
        if !is_pre || !is_block {
            return escape_text(&value);
        }
        // Only a converter for <pre> would have been given a line of its own
        let markdown = self.preformatted(id);
        Ok(if markdown.starts_with('`') {
            "\n\n".to_owned() + &markdown
        } else {
            markdown
        })
    }

    fn is_only_content_of_pre(&self, element: ElementRef) -> bool {
        let dom = &self.dom;
        dom.parent_tag(element.id) == Some("pre")
            && element.previous.is_none_or(|previous| {
                dom.is_whitespace(previous) && dom.previous_sibling(previous).is_none()
            })
            && dom
                .next_sibling(element.id)
                .is_none_or(|next| dom.is_whitespace(next) && dom.next_sibling(next).is_none())
    }

    pub(super) fn div(&self, id: NodeId) -> String {
        if self.config.truthy("strip_tags") {
            return self.dom.value(id).into_owned() + "\n\n";
        }
        raw_html::from_element(&self.dom, id, false)
    }
}

/// `escapeText($text)`: unlike the converter for text, this leaves whitespace
/// as it is, and only uses entities, as the text might be anywhere in raw
/// HTML.
fn escape_text(text: &str) -> Result<String, Thrown> {
    // Markdown also ends a line at a carriage return
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    let mut previous = None;
    // Whether nothing but whitespace is before this on its line
    let mut starts_line = true;
    while let Some(c) = rest.chars().next() {
        if c == '_' {
            let after = rest.trim_start_matches('_');
            let run = &rest[..rest.len() - after.len()];
            // Between letters, these cannot make emphasis, and entities would
            // break up an autolink in GFM
            let is_inside_word = is_word(previous)? && is_word(after.chars().next())?;
            out.push_str(&if is_inside_word {
                run.to_owned()
            } else {
                "&#95;".repeat(run.len())
            });
            previous = Some(c);
            starts_line = false;
            rest = after;
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '*' => out.push_str("&#42;"),
            '[' => out.push_str("&#91;"),
            '\\' => out.push_str("&#92;"),
            ']' => out.push_str("&#93;"),
            '^' => out.push_str("&#94;"),
            '`' => out.push_str("&#96;"),
            '|' => out.push_str("&#124;"),
            '~' => out.push_str("&#126;"),
            // At the start of a line, these could make something other than
            // text of it, or of the line before it
            '-' if starts_line => out.push_str("&#45;"),
            '+' if starts_line => out.push_str("&#43;"),
            '#' if starts_line => out.push_str("&#35;"),
            ':' if starts_line => out.push_str("&#58;"),
            '=' if starts_line => out.push_str("&#61;"),
            c => out.push(c),
        }
        starts_line = c == '\n' || (starts_line && u8::try_from(c).is_ok_and(is_ascii_space));
        previous = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    Ok(out)
}

fn is_word(c: Option<char>) -> Result<bool, Thrown> {
    c.map_or(Ok(false), is_letter_or_number)
}
