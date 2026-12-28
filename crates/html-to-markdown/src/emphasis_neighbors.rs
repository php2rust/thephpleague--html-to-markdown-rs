//! Port of `EmphasisNeighbors`: what is output on either side of an
//! emphasis, which decides whether its delimiters are recognized.
//!
//! Upstream: league/html-to-markdown src/EmphasisNeighbors.php

use std::iter;
use std::sync::LazyLock;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use php2rs_compatibility_tools::value::Thrown;

use crate::converter::comment;
use crate::converter::emphasis::{self, TAGS};
use crate::dom::{Dom, NodeId};
use crate::engine::Engine;
use crate::text::is_space;
use crate::{pattern, raw_html};

/// How far is looked for any output before it is taken to be next to
/// nothing, with each sibling as one step.
const MAX_STEPS: usize = 100;

/// How many steps each level takes, the emphasis's own included, as nested
/// emphasis goes up through every level.
const STEPS_PER_LEVEL: usize = 10;

static PUNCTUATION: LazyLock<Result<Pcre, PcreError>> =
    LazyLock::new(|| Pcre::new(b"~^[\\p{P}\\p{S}]$~u"));

/// What is next to a position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Neighbor {
    /// The edge of a block, or nothing within reach.
    Edge,
    Character(char),
}

impl From<Option<char>> for Neighbor {
    fn from(c: Option<char>) -> Self {
        c.map_or(Self::Edge, Self::Character)
    }
}

fn is_punctuation(c: char) -> Result<bool, Thrown> {
    if c.is_ascii() {
        return Ok(c.is_ascii_punctuation());
    }
    let mut buffer = [0; 4];
    pattern(&PUNCTUATION)?
        .is_match(c.encode_utf8(&mut buffer).as_bytes())
        .map_err(|e| Thrown::new("LogicException", e.0, 0))
}

fn is_boundary(neighbor: Neighbor) -> Result<bool, Thrown> {
    match neighbor {
        Neighbor::Edge => Ok(true),
        Neighbor::Character(c) => Ok(is_space(c) || is_punctuation(c)?),
    }
}

pub struct EmphasisNeighbors<'e, 'a> {
    engine: &'e Engine<'a>,
    dom: &'e Dom,
    delimiter: char,
    steps: usize,
}

impl<'e, 'a> EmphasisNeighbors<'e, 'a> {
    /// `allowDelimiters()`: whether delimiters around the given content would
    /// be recognized. With punctuation at the inner side of them, such as in
    /// `**Note:**text`, they are only recognized next to whitespace or
    /// punctuation. Underscores always are.
    pub fn allow_delimiters(
        engine: &'e Engine<'a>,
        id: NodeId,
        (leading, content, trailing): (&str, &str, &str),
        style: &str,
    ) -> Result<bool, Thrown> {
        let Some(delimiter) = style.chars().next().filter(|c| matches!(c, '*' | '_')) else {
            return Ok(true);
        };
        // Nested emphasis has its delimiters in the same run, while any in
        // text are escaped
        let first = content.trim_start_matches(delimiter).chars().next();
        let last = content.trim_end_matches(delimiter).chars().next_back();
        let is_inner_punctuation = |c: Option<char>| match c {
            _ if delimiter == '_' => Ok(true),
            Some(c) => is_punctuation(c),
            None => Ok(false),
        };
        let mut neighbors = Self {
            engine,
            dom: &engine.dom,
            delimiter,
            steps: 0,
        };
        if leading.is_empty()
            && is_inner_punctuation(first)?
            && !is_boundary(neighbors.character_before(id)?)?
        {
            return Ok(false);
        }
        neighbors.steps = 0;
        Ok(!trailing.is_empty()
            || !is_inner_punctuation(last)?
            || is_boundary(neighbors.character_after(id)?)?)
    }

    /// Everything before the element has already been converted.
    fn character_before(&mut self, id: NodeId) -> Result<Neighbor, Thrown> {
        let dom = self.dom;
        for node in iter::once(id).chain(dom.ancestors(id)) {
            self.steps += STEPS_PER_LEVEL;
            if self.steps > MAX_STEPS {
                break;
            }
            for value in dom.preceding_sibling_values(node) {
                if let Some(last) = value.trim_end_matches(self.delimiter).chars().next_back() {
                    return Ok(Neighbor::Character(last));
                }
                self.steps += 1;
                if self.steps > MAX_STEPS {
                    return Ok(Neighbor::Edge);
                }
            }
            if let Some(character) = self.character_at_edge(dom.parent(node))? {
                return Ok(character);
            }
        }
        Ok(Neighbor::Edge)
    }

    /// Nothing after the element has been converted yet.
    fn character_after(&mut self, id: NodeId) -> Result<Neighbor, Thrown> {
        let dom = self.dom;
        for node in iter::once(id).chain(dom.ancestors(id)) {
            self.steps += STEPS_PER_LEVEL;
            if self.steps > MAX_STEPS {
                break;
            }
            for sibling in dom.following_siblings(node) {
                if let Some(character) = self.first_character(sibling)? {
                    return Ok(character);
                }
            }
            if let Some(character) = self.character_at_edge(dom.parent(node))? {
                return Ok(character);
            }
        }
        Ok(Neighbor::Edge)
    }

    /// What an element outputs next to its contents, or `None` if what is
    /// outside of it is next to them.
    fn character_at_edge(&self, parent: Option<NodeId>) -> Result<Option<Neighbor>, Thrown> {
        match parent {
            Some(parent) if !self.dom.is_block(parent) => self.delimiter_of(parent),
            _ => Ok(Some(Neighbor::Edge)),
        }
    }

    /// What an element starts with, or `None` if it has no output.
    fn first_character(&mut self, id: NodeId) -> Result<Option<Neighbor>, Thrown> {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return Ok(Some(Neighbor::Edge));
        }
        let dom = self.dom;
        let tag = dom.tag_name(id);
        if tag == "#text" {
            return Ok(dom.value(id).chars().next().map(Neighbor::Character));
        }
        if self.engine.is_removed(tag) {
            return Ok(None);
        }
        if tag == "#comment" {
            return Ok(comment::is_kept(&dom.value(id), self.engine.config)
                .then_some(Neighbor::Character('<')));
        }
        if tag == "br" || dom.is_block(id) {
            return Ok(Some(Neighbor::Character(' ')));
        }
        if tag == "code" && self.is_empty_code(id) {
            return Ok(None);
        }
        let own = self.delimiter_of(id)?;
        if own.is_some() && !TAGS.contains(&tag) {
            return Ok(own);
        }
        let mut inner = None;
        for child in dom.children(id) {
            inner = self.first_character(child)?;
            if inner.is_some() {
                break;
            }
        }
        // Emphasis has no delimiters without any content, and they go after
        // any whitespace it starts with
        Ok(match inner {
            None => None,
            Some(Neighbor::Character(c)) if is_space(c) => inner,
            Some(_) => own.or(inner),
        })
    }

    /// Whether a code span has no output, which it has with anything other
    /// than line breaks, comments and nested code.
    fn is_empty_code(&self, id: NodeId) -> bool {
        let is_empty = |s: &str| s.trim_matches(['\r', '\n']).is_empty();
        // Most have text in them, which is cheaper to look for than writing
        // all of it out
        is_empty(&self.dom.value(id)) && is_empty(&raw_html::code(self.dom, id))
    }

    /// Punctuation which an inline element adds around its contents, or
    /// `None` if it adds nothing of its own, or delimiters which would be in
    /// the same run.
    fn delimiter_of(&self, id: NodeId) -> Result<Option<Neighbor>, Thrown> {
        let tag = self.dom.tag_name(id);
        if TAGS.contains(&tag) {
            let style = emphasis::style(self.engine.config, tag)?;
            return Ok(style
                .chars()
                .next()
                .filter(|&c| c != self.delimiter)
                .map(Neighbor::Character));
        }
        Ok(match tag {
            // A link without a destination is either kept as HTML or
            // replaced by its contents
            "a" if self.dom.attribute(id, "href").is_empty()
                && self.engine.config.truthy("strip_placeholder_links") =>
            {
                None
            }
            "a" | "code" | "img" => Some(Neighbor::Character('[')),
            // Anything else is kept as HTML if it can be, as this is not used
            // along with strip_tags
            _ => raw_html::is_valid_tag_name(tag).then_some(Neighbor::Character('<')),
        })
    }
}
