//! `Element`: what the converters ask about a node. Each converted node has
//! been replaced by a text node with its Markdown.
//!
//! Upstream: league/html-to-markdown src/Element.php src/SiblingPositionCache.php

use std::borrow::Cow;

use php2rs_compatibility_tools::value::html;

use crate::dom::{Dom, Kind, NodeId};
use crate::interfaces::ElementInterface;
use crate::text::trim;

/// A node which is being converted, as `HtmlConverter` made its `Element`:
/// when the parent's children were listed, before the earlier siblings were
/// converted.
#[derive(Debug, Clone, Copy)]
pub struct ElementRef {
    pub id: NodeId,
    /// `previousSiblingCached`: the sibling as it was before it was replaced.
    pub previous: Option<NodeId>,
}

/// A `!` before a link, where nothing but whitespace and then backslashes was
/// output before it, so that any before the parent may count as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExclamationMark {
    /// How many backslashes there are now.
    pub backslashes: usize,
    /// Whether one of them was added.
    pub is_added: bool,
}

/// `isBlock()`'s names.
fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "blockquote"
            | "body"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "html"
            | "li"
            | "p"
            | "ol"
            | "ul"
    )
}

impl Dom {
    /// `new Element($node)`.
    pub fn element(&self, id: NodeId) -> ElementRef {
        ElementRef {
            id,
            previous: self.previous_sibling(id),
        }
    }

    pub fn is_block(&self, id: NodeId) -> bool {
        is_block(self.tag_name(id))
    }

    pub fn is_text(&self, id: NodeId) -> bool {
        self.tag_name(id) == "#text"
    }

    pub fn is_whitespace(&self, id: NodeId) -> bool {
        self.is_text(id) && trim(&self.value(id)).is_empty()
    }

    pub fn tag_name(&self, id: NodeId) -> &str {
        match self.kind(id) {
            Kind::Document => "#document",
            Kind::Element { name, .. } => name,
            Kind::Text(_) => "#text",
            Kind::Cdata(_) => "#cdata-section",
            Kind::Comment(_) => "#comment",
            Kind::ProcessingInstruction { target, .. } => target,
        }
    }

    /// `getParent()->getTagName()`.
    pub fn parent_tag(&self, id: NodeId) -> Option<&str> {
        self.parent(id).map(|parent| self.tag_name(parent))
    }

    /// `getValue()`: `nodeValue`, which is an element's text content.
    pub fn value(&self, id: NodeId) -> Cow<'_, str> {
        match self.kind(id) {
            Kind::Document => Cow::Borrowed(""),
            Kind::Text(text) | Kind::Cdata(text) | Kind::Comment(text) => Cow::Borrowed(text),
            Kind::ProcessingInstruction { data, .. } => Cow::Borrowed(data),
            Kind::Element { .. } => {
                let mut children = self.children(id);
                if let (Some(child), None) = (children.next(), children.next())
                    && let Kind::Text(text) = self.kind(child)
                {
                    return Cow::Borrowed(text);
                }
                let mut out = String::new();
                self.push_text_content(id, &mut out);
                Cow::Owned(out)
            }
        }
    }

    fn push_text_content(&self, id: NodeId, out: &mut String) {
        for child in self.children(id) {
            match self.kind(child) {
                Kind::Text(text) | Kind::Cdata(text) => out.push_str(text),
                Kind::Element { .. } => self.push_text_content(child, out),
                Kind::Document | Kind::Comment(_) | Kind::ProcessingInstruction { .. } => {}
            }
        }
    }

    /// `getPrecedingSiblingValues()`: the current value of each earlier
    /// sibling, nearest first.
    pub fn preceding_sibling_values(&self, id: NodeId) -> impl Iterator<Item = &str> {
        self.preceding_siblings(id)
            .filter_map(|sibling| self.end_of_text(sibling))
    }

    pub fn attributes(&self, id: NodeId) -> &[(String, String)] {
        match self.kind(id) {
            Kind::Element { attributes, .. } => attributes,
            _ => &[],
        }
    }

    /// `getAttribute($name)`: `""` when it is not set.
    pub fn attribute(&self, id: NodeId, name: &str) -> &str {
        self.attributes(id)
            .iter()
            .find(|(n, _)| n == name)
            .map_or("", |(_, value)| value)
    }

    /// `absorb($element)`: moves its children to the end of this one, and
    /// takes it out of the document.
    pub fn absorb(&mut self, id: NodeId, other: NodeId) {
        self.move_children(id, other);
        self.detach(other);
    }

    /// `getChildren()`.
    pub fn child_elements(&self, id: NodeId) -> Vec<ElementRef> {
        self.children(id).map(|child| self.element(child)).collect()
    }

    /// `getLevelsInside($tagNames, $withoutTagNames)`: how many levels up the
    /// outermost ancestor with one of the names is, out of those before any
    /// block, or 0 if there is none, or if one of them has any of the other
    /// names.
    pub fn levels_inside(&self, id: NodeId, names: &[&str], without: &[String]) -> usize {
        let mut levels = 0;
        for (level, ancestor) in self.ancestors(id).enumerate() {
            let name = self.tag_name(ancestor);
            if is_block(name) {
                return levels;
            }
            if without.iter().any(|n| n == name) {
                return 0;
            }
            if names.contains(&name) {
                levels = level + 1;
            }
        }
        levels
    }

    /// `isDescendantOf($tagNames)`.
    pub fn is_descendant_of(&self, id: NodeId, names: &[&str]) -> bool {
        self.ancestors(id)
            .any(|ancestor| names.contains(&self.tag_name(ancestor)))
    }

    /// `setFinalMarkdown($markdown)`: a text node takes the node's place.
    pub fn set_final_markdown(&mut self, id: NodeId, markdown: String) {
        let text = self.create(Kind::Text(markdown));
        self.insert_before(text, id);
        self.detach(id);
    }

    /// `getSiblingPosition()`.
    pub fn sibling_position(&self, id: NodeId) -> i64 {
        let Some(parent) = self.parent(id) else {
            return 0;
        };
        // Siblings are converted in order, so only those since the last one
        // asked about need counting
        let counted = self.counted_children(parent);
        let mut before = 0;
        // Anything other than text is yet to be replaced by its Markdown,
        // which could change whether it counts
        let mut is_settled = true;
        for sibling in self.preceding_siblings(id) {
            if let Some((anchor, position)) = counted.get()
                && anchor == sibling
            {
                before += position;
                break;
            }
            is_settled &= matches!(self.kind(sibling), Kind::Text(_));
            before += i64::from(!self.is_whitespace(sibling));
        }
        if is_settled && let Some(previous) = self.previous_sibling(id) {
            counted.set(Some((previous, before)));
        }
        before + i64::from(!self.is_whitespace(id))
    }

    /// `getListItemLevel()`.
    pub fn list_item_level(&self, id: NodeId) -> usize {
        self.ancestors(id)
            .filter(|&ancestor| self.parent(ancestor).is_some() && self.tag_name(ancestor) == "li")
            .count()
    }

    /// `escapePrecedingExclamationMark($mightNotBeParsed)`: escapes a `!` at
    /// the end of what was output for the nearest earlier sibling with any
    /// output, unless it is escaped already.
    ///
    /// `might_not_be_parsed` is whether this might be where Markdown is not
    /// parsed, so that a backslash could show.
    pub fn escape_preceding_exclamation_mark(
        &mut self,
        id: NodeId,
        might_not_be_parsed: bool,
    ) -> Option<ExclamationMark> {
        let sibling = self
            .preceding_siblings(id)
            .take_while(|&sibling| self.converted_text(sibling).is_some())
            .find(|&sibling| self.converted_text(sibling) != Some(""))?;
        let before = self.converted_text(sibling)?.strip_suffix('!')?;
        let (backslashes, is_at_start) = self.count_backslashes_before(sibling, before);
        let is_added = backslashes % 2 == 0;
        if is_added {
            let escaped = if might_not_be_parsed { "&#33;" } else { "\\!" };
            let text = before.to_owned() + escaped;
            self.set_text(sibling, text);
        }
        (is_at_start && !might_not_be_parsed).then(|| ExclamationMark {
            backslashes: backslashes + usize::from(is_added),
            is_added,
        })
    }

    /// `countPrecedingBackslashes()`: how many backslashes end what was
    /// output for the earlier siblings, and whether nothing but whitespace,
    /// which the parent might trim, was output before them.
    pub fn count_preceding_backslashes(&self, id: NodeId) -> (usize, bool) {
        self.count_backslashes_before(id, "")
    }

    /// Only a whole run of backslashes says whether the last one is itself
    /// escaped, and it can span several siblings.
    fn count_backslashes_before(&self, id: NodeId, markdown: &str) -> (usize, bool) {
        let mut backslashes = 0;
        let mut is_counting = true;
        let mut markdown = markdown;
        let mut node = id;
        loop {
            if is_counting {
                let trimmed = markdown.trim_end_matches('\\');
                backslashes += markdown.len() - trimmed.len();
                markdown = trimmed;
                is_counting = markdown.is_empty();
            }
            if !trim(markdown).is_empty() {
                return (backslashes, false);
            }
            let Some(previous) = self.previous_sibling(node) else {
                return (backslashes, true);
            };
            let Some(text) = self.converted_text(previous) else {
                return (backslashes, false);
            };
            node = previous;
            markdown = text;
        }
    }

    // C14N()

    /// `getChildrenAsString()`: the node in canonical XML, as the only node
    /// of its document.
    pub fn children_as_string(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.push_canonical(id, true, &mut out);
        // Before the root element, each one is on a line of its own
        if matches!(self.kind(id), Kind::ProcessingInstruction { .. }) {
            out.push('\n');
        }
        out
    }

    /// `getWithoutChildrenAsString()`: the same, but an element without its
    /// children.
    pub fn without_children_as_string(&self, id: NodeId) -> String {
        if !matches!(self.kind(id), Kind::Element { .. }) {
            return self.children_as_string(id);
        }
        let mut out = String::new();
        self.push_canonical(id, false, &mut out);
        out
    }

    fn push_canonical(&self, id: NodeId, with_children: bool, out: &mut String) {
        match self.kind(id) {
            Kind::Text(text) | Kind::Cdata(text) => push_escaped(out, text, false),
            Kind::Comment(_) => {}
            Kind::ProcessingInstruction { target, data } => {
                out.push_str("<?");
                out.push_str(target);
                if !data.is_empty() {
                    out.push(' ');
                    out.push_str(&data.replace('\r', "&#xD;"));
                }
                out.push_str("?>");
            }
            Kind::Document => {
                for child in self.children(id) {
                    self.push_canonical(child, with_children, out);
                }
            }
            Kind::Element { name, attributes } => {
                out.push('<');
                out.push_str(name);
                for (name, value) in sorted(attributes) {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    push_escaped(out, value, true);
                    out.push('"');
                }
                out.push('>');
                if with_children {
                    for child in self.children(id) {
                        self.push_canonical(child, true, out);
                    }
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
        }
    }

    /// `html_entity_decode()` of [`Self::children_as_string`] without the
    /// tags of the elements with one of the names. Decoding undoes the
    /// escaping of text and attributes, so only a processing instruction,
    /// which is not escaped, has anything to decode.
    pub fn content_without_tags(&self, id: NodeId, names: &[&str]) -> String {
        let mut out = String::new();
        self.push_content(id, names, &mut out);
        if matches!(self.kind(id), Kind::ProcessingInstruction { .. }) {
            out.push('\n');
        }
        out
    }

    fn push_content(&self, id: NodeId, names: &[&str], out: &mut String) {
        match self.kind(id) {
            Kind::Text(text) | Kind::Cdata(text) => out.push_str(text),
            Kind::Comment(_) => {}
            Kind::ProcessingInstruction { .. } => {
                let mut instruction = String::new();
                self.push_canonical(id, true, &mut instruction);
                out.push_str(&String::from_utf8_lossy(&html::html_entity_decode(
                    instruction.as_bytes(),
                )));
            }
            Kind::Document => {
                for child in self.children(id) {
                    self.push_content(child, names, out);
                }
            }
            Kind::Element { name, attributes } => {
                let has_tags = !names.contains(&name.as_str());
                if has_tags {
                    out.push('<');
                    out.push_str(name);
                    for (name, value) in sorted(attributes) {
                        out.push(' ');
                        out.push_str(name);
                        out.push_str("=\"");
                        out.push_str(value);
                        out.push('"');
                    }
                    out.push('>');
                }
                for child in self.children(id) {
                    self.push_content(child, names, out);
                }
                if has_tags {
                    out.push_str("</");
                    out.push_str(name);
                    out.push('>');
                }
            }
        }
    }
}

/// The attributes in the order of canonical XML.
fn sorted(attributes: &[(String, String)]) -> Vec<&(String, String)> {
    let mut sorted: Vec<_> = attributes.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    sorted
}

/// Text or an attribute value, escaped as canonical XML has it.
fn push_escaped(out: &mut String, text: &str, is_attribute: bool) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\r' => out.push_str("&#xD;"),
            '>' if !is_attribute => out.push_str("&gt;"),
            '"' if is_attribute => out.push_str("&quot;"),
            '\t' if is_attribute => out.push_str("&#x9;"),
            '\n' if is_attribute => out.push_str("&#xA;"),
            c => out.push(c),
        }
    }
}

/// The element a converter of one's own gets.
pub struct Element<'e> {
    dom: &'e Dom,
    element: ElementRef,
}

impl<'e> Element<'e> {
    pub const fn new(dom: &'e Dom, element: ElementRef) -> Self {
        Self { dom, element }
    }

    /// An element that an accessor returns.
    fn boxed(&self, id: NodeId) -> Box<dyn ElementInterface + 'e> {
        Box::new(Element::new(self.dom, self.dom.element(id)))
    }
}

impl ElementInterface for Element<'_> {
    fn is_block(&self) -> bool {
        self.dom.is_block(self.element.id)
    }

    fn is_text(&self) -> bool {
        self.dom.is_text(self.element.id)
    }

    fn is_whitespace(&self) -> bool {
        self.dom.is_whitespace(self.element.id)
    }

    fn get_tag_name(&self) -> String {
        self.dom.tag_name(self.element.id).to_owned()
    }

    fn get_value(&self) -> String {
        self.dom.value(self.element.id).into_owned()
    }

    fn has_parent(&self) -> bool {
        self.dom.parent(self.element.id).is_some()
    }

    fn get_parent(&self) -> Option<Box<dyn ElementInterface + '_>> {
        Some(self.boxed(self.dom.parent(self.element.id)?))
    }

    fn get_next_sibling(&self) -> Option<Box<dyn ElementInterface + '_>> {
        Some(self.boxed(self.dom.next_sibling(self.element.id)?))
    }

    fn get_previous_sibling(&self) -> Option<Box<dyn ElementInterface + '_>> {
        Some(self.boxed(self.element.previous?))
    }

    fn is_descendant_of(&self, tag_names: &[&str]) -> bool {
        self.dom.is_descendant_of(self.element.id, tag_names)
    }

    fn has_children(&self) -> bool {
        self.dom.first_child(self.element.id).is_some()
    }

    fn get_children(&self) -> Vec<Box<dyn ElementInterface + '_>> {
        self.dom
            .children(self.element.id)
            .map(|id| self.boxed(id) as Box<dyn ElementInterface + '_>)
            .collect()
    }

    fn get_next(&self) -> Option<Box<dyn ElementInterface + '_>> {
        Some(self.boxed(self.dom.next_node(self.element.id)?))
    }

    fn get_sibling_position(&self) -> i64 {
        self.dom.sibling_position(self.element.id)
    }

    fn get_children_as_string(&self) -> String {
        self.dom.children_as_string(self.element.id)
    }

    fn set_final_markdown(&mut self, _markdown: &str) {}

    fn get_list_item_level(&self) -> i64 {
        i64::try_from(self.dom.list_item_level(self.element.id)).unwrap_or(i64::MAX)
    }

    fn get_attribute(&self, name: &str) -> String {
        self.dom.attribute(self.element.id, name).to_owned()
    }
}

/// tests/ElementTest.php.
#[cfg(test)]
#[expect(non_snake_case, reason = "the names of the upstream tests")]
mod tests {
    use super::*;

    fn element(dom: &mut Dom, parent: NodeId, name: &str) -> NodeId {
        let id = dom.create(Kind::Element {
            name: name.to_owned(),
            attributes: Vec::new(),
        });
        dom.append(parent, id);
        id
    }

    fn text(dom: &mut Dom, parent: NodeId, text: &str) {
        let id = dom.create(Kind::Text(text.to_owned()));
        dom.append(parent, id);
    }

    /// `<ol> <li>a</li> x <li>b</li><!-- c --><li>c</li> </ol>`
    fn list(dom: &mut Dom) -> NodeId {
        let list = element(dom, 0, "ol");
        text(dom, list, " ");
        for (item, after) in [("a", " x "), ("b", ""), ("c", " ")] {
            let id = element(dom, list, "li");
            text(dom, id, item);
            if after.is_empty() {
                let comment = dom.create(Kind::Comment(" c ".to_owned()));
                dom.append(list, comment);
            } else {
                text(dom, list, after);
            }
        }
        list
    }

    #[test]
    fn testSiblingPositionIgnoresWhitespaceInAnyOrderOfAsking() {
        let mut dom = Dom::new();
        let list = list(&mut dom);
        let children: Vec<NodeId> = dom.children(list).collect();
        assert_eq!(7, children.len());

        let expected = [0, 1, 2, 3, 4, 5, 5];
        for index in [6, 3, 6, 0, 1, 5, 2, 4, 0, 6] {
            assert_eq!(expected[index], dom.sibling_position(children[index]));
        }

        // An earlier sibling which becomes empty no longer counts
        dom.set_final_markdown(children[1], String::new());
        assert_eq!(None, dom.parent(children[1]));
        assert_eq!(1, dom.sibling_position(children[2]));
        assert_eq!(2, dom.sibling_position(children[3]));
        assert_eq!(4, dom.sibling_position(children[6]));

        dom.set_final_markdown(children[3], String::new());
        assert_eq!(2, dom.sibling_position(children[4]));
        assert_eq!(3, dom.sibling_position(children[6]));
    }

    #[test]
    fn testSiblingPositionWithoutAParent() {
        assert_eq!(0, Dom::new().sibling_position(0));
    }

    #[test]
    fn testChildrenAsStringIsCanonicalHtml() {
        let dom = Dom::parse(
            b"<html><body><p title=\"a&quot;b\" id=x class=\"y\">a<br>&amp; <i>b</i><!-- c --></p> text</body></html>",
        )
        .unwrap();
        let paragraph = dom.first_named("p").unwrap();
        let text = dom.next_sibling(paragraph).unwrap();
        let comment = dom.children(paragraph).last().unwrap();

        assert_eq!(
            "<p class=\"y\" id=\"x\" title=\"a&quot;b\">a<br></br>&amp; <i>b</i></p>",
            dom.children_as_string(paragraph)
        );
        assert_eq!(" text", dom.children_as_string(text));
        assert_eq!("", dom.children_as_string(comment));
    }
}
