//! Converters added to the environment, as
//! `getEnvironment()->addConverter()` adds them: the same converters as
//! `oracle/recorders/html_to_markdown_custom_converters.php`, against what
//! PHP returned (`data/custom_converters.json`).
//!
//! Upstream: none

use std::sync::{Arc, Mutex};

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_thephpleague_html_to_markdown::{
    Configuration, ConfigurationAwareInterface, ConverterInterface, ElementInterface,
    HtmlConverter, PreConverterInterface,
};
use rstest::rstest;
use serde_json::Value as Json;

use crate::{bytes, error_text};

/// The recorded cases.
fn cases() -> Json {
    serde_json::from_str(include_str!("data/custom_converters.json")).unwrap()
}

/// The options: a JSON object of strings and booleans (`[]` when empty).
fn options(json: &Json) -> PhpArray {
    let mut options = PhpArray::new();
    for (key, value) in json.as_object().into_iter().flatten() {
        let value = match value {
            Json::Bool(b) => Value::Bool(*b),
            other => Value::from(other.as_str().unwrap()),
        };
        options.insert(key.as_str(), value);
    }
    options
}

/// A span becomes a line with what each accessor answers.
struct InspectConverter;

fn tag(element: Option<Box<dyn ElementInterface + '_>>) -> String {
    element.map_or_else(|| "-".to_owned(), |e| e.get_tag_name())
}

const fn flag(b: bool) -> &'static str {
    if b { "1" } else { "0" }
}

impl ConverterInterface for InspectConverter {
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown> {
        let children: Vec<String> = element
            .get_children()
            .iter()
            .map(|c| c.get_tag_name())
            .collect();
        let parent = if element.has_parent() {
            tag(element.get_parent())
        } else {
            "-".to_owned()
        };
        let fields = [
            format!("tag={}", element.get_tag_name()),
            format!("value={}", element.get_value()),
            format!("block={}", flag(element.is_block())),
            format!("text={}", flag(element.is_text())),
            format!("ws={}", flag(element.is_whitespace())),
            format!("parent={parent}"),
            format!("next={}", tag(element.get_next_sibling())),
            format!("prev={}", tag(element.get_previous_sibling())),
            format!("nextnode={}", tag(element.get_next())),
            format!(
                "in={}",
                flag(element.is_descendant_of(&["blockquote", "li"]))
            ),
            format!(
                "kids={}:{}",
                flag(element.has_children()),
                children.join(",")
            ),
            format!("pos={}", element.get_sibling_position()),
            format!("level={}", element.get_list_item_level()),
            format!("class={}", element.get_attribute("class")),
            format!("html={}", element.get_children_as_string()),
            format!(
                "prevnode={}",
                element.get_previous_sibling().map_or_else(
                    || "-".to_owned(),
                    |p| format!(
                        "{}/{}/{}/{}",
                        p.get_value(),
                        p.get_children_as_string(),
                        p.get_attribute("title"),
                        flag(p.has_parent())
                    )
                )
            ),
        ];
        Ok(format!("[{}]", fields.join("|")))
    }

    fn get_supported_tags(&self) -> Vec<String> {
        vec!["span".to_owned()]
    }
}

/// A pre-converter that reads the options and numbers the paragraphs in
/// the order `pre_convert()` sees them.
#[derive(Default)]
struct ParagraphConverter {
    config: Option<Configuration>,
    seen: i64,
}

impl ConverterInterface for ParagraphConverter {
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown> {
        let style = self.config.as_ref().map_or(Value::Null, |c| {
            c.get_option("bold_style", Value::from("?"))
        });
        let style = php2rs_thephpleague_html_to_markdown::coerce_to_string(&style)?;
        Ok(format!(
            "\n\n(p{} {style} {})\n\n",
            self.seen,
            element
                .get_value()
                .trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
        ))
    }

    fn get_supported_tags(&self) -> Vec<String> {
        vec!["p".to_owned()]
    }

    fn as_pre_converter(&mut self) -> Option<&mut dyn PreConverterInterface> {
        Some(self)
    }

    fn as_configuration_aware(&mut self) -> Option<&mut dyn ConfigurationAwareInterface> {
        Some(self)
    }
}

impl PreConverterInterface for ParagraphConverter {
    fn pre_convert(&mut self, _element: &dyn ElementInterface) {
        self.seen += 1;
    }
}

impl ConfigurationAwareInterface for ParagraphConverter {
    fn set_config(&mut self, config: Configuration) {
        self.config = Some(config);
    }
}

/// `convert()` throws.
struct FailingConverter;

impl ConverterInterface for FailingConverter {
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown> {
        Err(Thrown::new(
            "InvalidArgumentException",
            format!("No {} here", element.get_tag_name()),
            0,
        ))
    }

    fn get_supported_tags(&self) -> Vec<String> {
        vec!["em".to_owned(), "i".to_owned()]
    }
}

/// Replaces the table converter for cells.
struct CellConverter;

impl ConverterInterface for CellConverter {
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown> {
        Ok(format!(
            "{}({})",
            element.get_tag_name(),
            element
                .get_value()
                .trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
        ))
    }

    fn get_supported_tags(&self) -> Vec<String> {
        vec!["td".to_owned(), "th".to_owned()]
    }
}

#[expect(
    clippy::disallowed_types,
    reason = "the environment shares a converter, as in PHP"
)]
fn shared(converter: impl ConverterInterface + 'static) -> Arc<Mutex<dyn ConverterInterface>> {
    Arc::new(Mutex::new(converter))
}

#[rstest]
#[case::inspect_paragraph("inspect_paragraph")]
#[case::inspect_list("inspect_list")]
#[case::inspect_blockquote("inspect_blockquote")]
#[case::inspect_siblings("inspect_siblings")]
#[case::inspect_previous("inspect_previous")]
#[case::inspect_empty("inspect_empty")]
#[case::paragraph_default("paragraph_default")]
#[case::paragraph_option("paragraph_option")]
#[case::paragraph_strip("paragraph_strip")]
#[case::failing("failing")]
#[case::failing_not_used("failing_not_used")]
#[case::table_cells("table_cells")]
#[case::table_only("table_only")]
#[case::two_converters("two_converters")]
fn custom_converter(#[case] name: &str) {
    let cases = cases();
    let case = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap();
    let mut converter = HtmlConverter::new(&options(&case["options"]));
    for added in case["converters"].as_array().unwrap() {
        match added.as_str().unwrap() {
            "inspect" => converter.add_converter(&shared(InspectConverter)),
            "paragraph" => converter.add_converter(&shared(ParagraphConverter::default())),
            "failing" => converter.add_converter(&shared(FailingConverter)),
            "table" => {
                converter.add_table_converter();
                Ok(())
            }
            "cells" => converter.add_converter(&shared(CellConverter)),
            other => panic!("no converter {other}"),
        }
        .unwrap();
    }
    let expected = case.get("output").map_or_else(
        || String::from_utf8_lossy(&bytes(&case["error"])).into_owned(),
        |o| String::from_utf8_lossy(&bytes(o)).into_owned(),
    );
    let got = match converter.convert(&bytes(&case["html"])) {
        Ok(out) => String::from_utf8_lossy(&out).into_owned(),
        Err(e) => error_text(&e),
    };
    assert_eq!(expected, got);
}
