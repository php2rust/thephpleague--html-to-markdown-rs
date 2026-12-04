//! tests/HtmlConverterTest.php of league/html-to-markdown 5.1.1, the
//! library behind the `html_to_markdown` filter. A test method that calls
//! `assertHtmlGivesMarkdown()` runs each of its recorded calls, with what
//! `HtmlConverter::convert()` returned in PHP (`data/markdown_extra.json`,
//! "converter"); the others are ported as they are.
//! `testInstatiationWithEnvironment` builds an environment without the
//! default converters, which this port does not offer.
//!
//! Upstream: league/html-to-markdown tests/HtmlConverterTest.php

use php_value::Value;
use twig_markdown_extra::HtmlConverter;

use crate::{array, bytes, data, error_text};

/// Every `assertHtmlGivesMarkdown()` call of the test method: what PHP
/// returned (which is what the test expects) against this port.
fn assert_html_gives_markdown(test: &str) {
    let data = data();
    let records: Vec<_> = data["converter"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["test"] == test)
        .collect();
    assert!(!records.is_empty(), "{test} has no recorded call");
    let mut failures = Vec::new();
    for record in &records {
        let html = bytes(&record["html"]);
        let mut converter = HtmlConverter::new(&array(&record["options"]));
        for class in record["converters"].as_array().unwrap() {
            assert_eq!(
                "League\\HTMLToMarkdown\\Converter\\TableConverter",
                class.as_str().unwrap()
            );
            converter.add_table_converter();
        }
        let expected = record.get("output").map_or_else(
            || String::from_utf8_lossy(&bytes(&record["error"])).into_owned(),
            |o| String::from_utf8_lossy(&bytes(o)).into_owned(),
        );
        assert_eq!(
            expected,
            String::from_utf8_lossy(&bytes(&record["expected"])),
            "PHP passes its own test"
        );
        let got = match converter.convert(&html) {
            Ok(out) => String::from_utf8_lossy(&out).into_owned(),
            Err(e) => error_text(&e),
        };
        if got != expected {
            failures.push(format!(
                "{:?}\n  expected: {expected:?}\n  got:      {got:?}",
                String::from_utf8_lossy(&html)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        records.len(),
        failures.join("\n")
    );
}

#[test]
fn every_call_is_recorded() {
    assert_eq!(199, data()["converter"].as_array().unwrap().len());
}

#[test]
fn testEmptyInput() {
    assert_html_gives_markdown("testEmptyInput");
}

#[test]
fn testPlainText() {
    assert_html_gives_markdown("testPlainText");
}

#[test]
fn testLineBreaks() {
    assert_html_gives_markdown("testLineBreaks");
}

#[test]
fn testHeaders() {
    assert_html_gives_markdown("testHeaders");
}

#[test]
fn testSpans() {
    assert_html_gives_markdown("testSpans");
}

#[test]
fn testConsecutiveSpans() {
    assert_html_gives_markdown("testConsecutiveSpans");
}

#[test]
fn testNesting() {
    assert_html_gives_markdown("testNesting");
}

#[test]
fn testScript() {
    assert_html_gives_markdown("testScript");
}

#[test]
fn testImage() {
    assert_html_gives_markdown("testImage");
}

#[test]
fn testAnchor() {
    assert_html_gives_markdown("testAnchor");
}

#[test]
fn testHorizontalRule() {
    assert_html_gives_markdown("testHorizontalRule");
}

#[test]
fn testLists() {
    assert_html_gives_markdown("testLists");
}

#[test]
fn testNestedLists() {
    assert_html_gives_markdown("testNestedLists");
}

#[test]
fn testComplexNestedLists() {
    assert_html_gives_markdown("testComplexNestedLists");
}

#[test]
fn testListLikeThingsWhichArentLists() {
    assert_html_gives_markdown("testListLikeThingsWhichArentLists");
}

#[test]
fn testTables() {
    assert_html_gives_markdown("testTables");
}

#[test]
fn testCodeSamples() {
    assert_html_gives_markdown("testCodeSamples");
}

#[test]
fn testPreformat() {
    assert_html_gives_markdown("testPreformat");
}

#[test]
fn testBlockquotes() {
    assert_html_gives_markdown("testBlockquotes");
}

#[test]
fn testMalformedHtml() {
    assert_html_gives_markdown("testMalformedHtml");
}

#[test]
fn testHtml5TagsArePreserved() {
    assert_html_gives_markdown("testHtml5TagsArePreserved");
}

#[test]
fn testStripUnmarkdownable() {
    assert_html_gives_markdown("testStripUnmarkdownable");
}

#[test]
fn testStripComments() {
    assert_html_gives_markdown("testStripComments");
}

#[test]
fn testPreserveComments() {
    assert_html_gives_markdown("testPreserveComments");
}

#[test]
fn testPreserveCommentOrder() {
    assert_html_gives_markdown("testPreserveCommentOrder");
}

#[test]
fn testPreserveWhitespace() {
    assert_html_gives_markdown("testPreserveWhitespace");
}

#[test]
fn testDeleteBlankP() {
    assert_html_gives_markdown("testDeleteBlankP");
}

#[test]
fn testDivs() {
    assert_html_gives_markdown("testDivs");
}

#[test]
fn testRemoveNodes() {
    assert_html_gives_markdown("testRemoveNodes");
}

#[test]
fn testHtmlEntities() {
    assert_html_gives_markdown("testHtmlEntities");
}

#[test]
fn testSanitization() {
    assert_html_gives_markdown("testSanitization");
}

#[test]
fn testSetOption() {
    let mut markdown = HtmlConverter::new(&php_value::PhpArray::new());
    markdown
        .config_mut()
        .set_option("strip_tags", Value::Bool(true));
    let result = markdown.convert(b"<span>Strip</span>").unwrap();

    assert_eq!(b"Strip".to_vec(), result);
}

#[test]
fn testInvoke() {
    let mut markdown = HtmlConverter::new(&php_value::PhpArray::new());
    markdown
        .config_mut()
        .set_option("strip_tags", Value::Bool(true));
    let result = markdown.convert(b"<span>Strip</span>").unwrap();

    assert_eq!(b"Strip".to_vec(), result);
}
