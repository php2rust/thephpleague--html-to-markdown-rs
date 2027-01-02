//! Port of `LinkLineBreaks`: moves line breaks at the start or end of links
//! out of them, as they would be trimmed along with the whitespace there.
//!
//! Upstream: league/html-to-markdown src/LinkLineBreaks.php

use std::iter;

use crate::dom::{Dom, Kind, NodeId};
use crate::raw_html;

/// Which end of a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Start,
    End,
}

impl End {
    fn neighbor(self, dom: &Dom, id: NodeId) -> Option<NodeId> {
        match self {
            Self::Start => dom.previous_sibling(id),
            Self::End => dom.next_sibling(id),
        }
    }
}

/// `moveOutOfLinks($document, $tagsToRemove)`. This has to be done before
/// anything is converted, as what is around a break depends on it.
pub fn move_out_of_links(dom: &mut Dom, removed: &[String]) {
    if removed.iter().any(|tag| tag == "a" || tag == "br") {
        return;
    }
    let links: Vec<NodeId> = dom
        .descendants()
        .filter(|&id| {
            dom.tag_name(id) == "a"
                && !dom.attribute(id, "href").is_empty()
                && dom.children(id).any(|child| dom.tag_name(child) == "br")
                && !dom.is_descendant_of(id, &["pre", "code"])
        })
        .collect();
    for link in links {
        // With nothing else in the link, this takes all of them
        if let Some(line_break) = take_from_edge(dom, link, End::End)
            && let Some((_, next)) = find_neighbor(dom, link, End::End, removed)
        {
            // After any comments, as one at the start of a line would start an
            // HTML block
            dom.insert_before(line_break, next);
        }
        if let Some(line_break) = take_from_edge(dom, link, End::Start)
            && let Some((node, _)) = find_neighbor(dom, link, End::Start, removed)
        {
            dom.insert_before(line_break, node);
        }
    }
}

/// Removes all line breaks at one end of the link along with the whitespace
/// around them, and returns one of them, as more than one in a row would end
/// the paragraph.
fn take_from_edge(dom: &mut Dom, link: NodeId, end: End) -> Option<NodeId> {
    let (first, inwards) = match end {
        End::Start => (dom.first_child(link), End::End),
        End::End => (dom.last_child(link), End::Start),
    };
    let mut line_break = None;
    let mut nodes = Vec::new();
    for node in iter::successors(first, |&node| inwards.neighbor(dom, node)) {
        if dom.tag_name(node) == "br" {
            line_break = Some(node);
        } else if matches!(dom.kind(node), Kind::Comment(_)) {
            continue;
        } else if !dom.is_whitespace(node) {
            break;
        }
        nodes.push(node);
    }
    line_break?;
    for node in nodes {
        dom.detach(node);
    }
    line_break
}

/// Finds what a line break at one end of the link would separate it from,
/// which can be outside of the inline tags around it: the outermost of those
/// tags or the link itself, and what is next to that. There is nothing at the
/// edge of a block, or next to a block or another line break, where it would
/// do nothing.
fn find_neighbor(
    dom: &Dom,
    link: NodeId,
    end: End,
    removed: &[String],
) -> Option<(NodeId, NodeId)> {
    for node in iter::once(link).chain(dom.ancestors(link)) {
        let tag = dom.tag_name(node);
        if raw_html::is_block_tag(tag) || removed.iter().any(|name| name == tag) {
            return None;
        }
        let sibling = iter::successors(end.neighbor(dom, node), |&node| end.neighbor(dom, node))
            .find(|&sibling| !is_invisible(dom, sibling, removed, false));
        if let Some(sibling) = sibling {
            // Tags with nothing but line breaks in them count as one as well
            let does_nothing = is_invisible(dom, sibling, removed, true)
                || raw_html::is_block_tag(dom.tag_name(sibling));
            return (!does_nothing).then_some((node, sibling));
        }
    }
    None
}

fn is_invisible(dom: &Dom, id: NodeId, removed: &[String], allows_breaks: bool) -> bool {
    let tag = dom.tag_name(id);
    if matches!(dom.kind(id), Kind::Comment(_))
        || dom.is_whitespace(id)
        || (allows_breaks && tag == "br")
        || removed.iter().any(|name| name == tag)
    {
        return true;
    }
    match tag {
        "code" => dom.first_child(id).is_none(),
        "b" | "del" | "em" | "i" | "s" | "span" | "strong" | "u" => dom
            .children(id)
            .all(|child| is_invisible(dom, child, removed, allows_breaks)),
        _ => false,
    }
}
