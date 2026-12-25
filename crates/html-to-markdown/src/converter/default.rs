//! Port of `DefaultConverter` and `DivConverter`.
//!
//! Upstream: league/html-to-markdown src/Converter/DefaultConverter.php src/Converter/DivConverter.php

use php2rs_compatibility_tools::value::Thrown;

use crate::dom::NodeId;
use crate::element::ElementRef;
use crate::engine::Engine;
use crate::raw_html;

impl Engine<'_> {
    pub(super) fn default(&self, element: ElementRef) -> Result<String, Thrown> {
        let id = element.id;
        let tag = self.dom.tag_name(id);
        // Without strip_tags, tags that do not have Markdown equivalents are
        // preserved, such as <span> nodes on their own
        if self.config.truthy("strip_tags") {
            // The contents of tags such as <style> are text which has not
            // been escaped, unlike the Markdown inside of others
            if tag == "#cdata-section" {
                return self.text(element);
            }
            return Ok(self.dom.value(id).into_owned());
        }
        let mut markdown = raw_html::from_element(&self.dom, id);
        // Tables are only handled here if TableConverter is not used
        if tag == "table" {
            markdown.push_str("\n\n");
        }
        Ok(markdown)
    }

    pub(super) fn div(&self, id: NodeId) -> String {
        if self.config.truthy("strip_tags") {
            return self.dom.value(id).into_owned() + "\n\n";
        }
        raw_html::from_element(&self.dom, id)
    }
}
