//! tests/HtmlConverterTest.php of league/html-to-markdown 5.2.7. A test
//! method runs each of its recorded `HtmlConverter::convert()` calls, with
//! what it returned in PHP (`data/html_to_markdown.json`, "converter"; the
//! recorder checks the assertions of the test itself); the others are ported
//! as they are. The `testLibxmlInternalErrors` tests are about a state that
//! only PHP has.
//!
//! Upstream: league/html-to-markdown tests/HtmlConverterTest.php

use std::sync::{Arc, Mutex};
use std::time::Instant;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_thephpleague_html_to_markdown::{
    ConverterInterface, ElementInterface, Environment, HtmlConverter,
};
use rstest::rstest;

use crate::{array, bytes, data, error_text};

/// The converters of the tests' own.
enum CustomConverter {
    /// `testCustomCodeConverterIsOverriddenInsideOfRawHtml`.
    Code,
    /// `testConverterCanBeReusedAfterAFailedConversion`.
    Blink,
}

impl ConverterInterface for CustomConverter {
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown> {
        match self {
            Self::Code => Ok(format!("`{}`", element.get_value())),
            Self::Blink => Err(Thrown::new("RuntimeException", "Failed", 0)),
        }
    }

    fn get_supported_tags(&self) -> Vec<String> {
        let tag = match self {
            Self::Code => "code",
            Self::Blink => "blink",
        };
        vec![tag.to_owned()]
    }
}

#[expect(
    clippy::disallowed_types,
    reason = "the environment shares a converter, as in PHP"
)]
fn add_converter(converter: &mut HtmlConverter, name: &str) {
    let custom = match name {
        "League\\HTMLToMarkdown\\Converter\\TableConverter" => {
            converter.add_table_converter();
            return;
        }
        "custom code" => CustomConverter::Code,
        "custom blink" => CustomConverter::Blink,
        name => panic!("no converter {name}"),
    };
    let shared: Arc<Mutex<dyn ConverterInterface>> = Arc::new(Mutex::new(custom));
    converter.add_converter(&shared).unwrap();
}

/// Every `convert()` call of the test method: what PHP returned against this
/// port.
fn assert_html_gives_markdown(test: &str) {
    let data = data();
    let records: Vec<_> = data["converter"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["test"] == test)
        .collect();
    assert_ne!(0, records.len(), "{test} has no recorded call");
    let mut failures = Vec::new();
    for record in &records {
        let html = bytes(&record["html"]);
        let mut converter = HtmlConverter::new(&array(&record["options"]));
        for name in record["converters"].as_array().unwrap() {
            add_converter(&mut converter, name.as_str().unwrap());
        }
        let expected = record.get("output").unwrap_or_else(|| &record["error"]);
        let expected = String::from_utf8_lossy(&bytes(expected)).into_owned();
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
    assert_eq!(2053, data()["converter"].as_array().unwrap().len());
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
fn testLongHeaders() {
    assert_html_gives_markdown("testLongHeaders");
}

#[test]
fn testNestedHeaders() {
    assert_html_gives_markdown("testNestedHeaders");
}

#[test]
fn testNestedHeadersInsideOfOtherElements() {
    assert_html_gives_markdown("testNestedHeadersInsideOfOtherElements");
}

#[test]
fn testSpans() {
    assert_html_gives_markdown("testSpans");
}

#[test]
fn testEmphasisWithConsecutiveBreaks() {
    assert_html_gives_markdown("testEmphasisWithConsecutiveBreaks");
}

#[test]
fn testConsecutiveSpans() {
    assert_html_gives_markdown("testConsecutiveSpans");
}

#[test]
fn testEmphasisNextToText() {
    assert_html_gives_markdown("testEmphasisNextToText");
}

#[test]
fn testNesting() {
    assert_html_gives_markdown("testNesting");
}

#[test]
fn testTextStartingItemOrQuote() {
    assert_html_gives_markdown("testTextStartingItemOrQuote");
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
fn testZeroLinkDestination() {
    assert_html_gives_markdown("testZeroLinkDestination");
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
fn testNestedListAfterParagraphHasOneBlankLineBeforeIt() {
    assert_html_gives_markdown("testNestedListAfterParagraphHasOneBlankLineBeforeIt");
}

#[test]
fn testListItemsAreNumberedByWhatWasOutputBeforeThem() {
    assert_html_gives_markdown("testListItemsAreNumberedByWhatWasOutputBeforeThem");
}

#[rstest]
#[case::ordered_list_items(10_000, "<ol>", "<li>x</li>", "</ol>", "\n10000. x")]
#[case::nested_list_items(10_000, "<ul><li><ul>", "<li>x</li>", "</ul></li></ul>", "\n    - x")]
#[case::preformatted_blocks(10_000, "", "<pre><code>x</code></pre>", "", "\n\n```\nx\n```")]
#[case::preserved_tags(30_000, "<p>", "<span>x</span> ", "</p>", " <span>x</span>")]
#[case::code_spans(30_000, "<p>", "<code>x</code> ", "</p>", " `x`")]
#[case::non_breaking_spaces(30_000, "<p>a", "<em>&nbsp;</em>", "b</p>", "\u{A0}b")]
#[case::a_run_of_non_breaking_spaces(
    100_000,
    "<p><em>a",
    "&nbsp;",
    "b</em> c&nbsp;</p>",
    "\u{A0}b* c"
)]
#[case::long_emphasis(1_000_000, "<p><em>&nbsp;", "a", "&nbsp;</em> b</p>", "a*\u{A0} b")]
fn testManySiblingsDoNotTakeDisproportionatelyLong(
    #[case] count: usize,
    #[case] before: &str,
    #[case] repeated: &str,
    #[case] after: &str,
    #[case] expected_end: &str,
) {
    let html = format!("{before}{}{after}", repeated.repeat(count));
    let start = Instant::now();
    let markdown = HtmlConverter::new(&PhpArray::new())
        .convert(html.as_bytes())
        .unwrap();
    let elapsed = start.elapsed();

    assert!(markdown.ends_with(expected_end.as_bytes()));
    assert!(elapsed.as_secs() < 10, "{elapsed:?}");
}

#[test]
fn testListLikeThingsWhichArentLists() {
    assert_html_gives_markdown("testListLikeThingsWhichArentLists");
}

#[test]
fn testZeroTableCaptionAtTop() {
    assert_html_gives_markdown("testZeroTableCaptionAtTop");
}

#[test]
fn testZeroTableCaptionAtBottom() {
    assert_html_gives_markdown("testZeroTableCaptionAtBottom");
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
fn testCodeBlockLanguageClassPrefix() {
    assert_html_gives_markdown("testCodeBlockLanguageClassPrefix");
}

#[test]
fn testPreformat() {
    assert_html_gives_markdown("testPreformat");
}

#[test]
fn testCodeContainingTextWhichLooksLikeItsOwnTags() {
    assert_html_gives_markdown("testCodeContainingTextWhichLooksLikeItsOwnTags");
}

#[test]
fn testCodeContainingTextWhichLooksLikeDocumentTags() {
    assert_html_gives_markdown("testCodeContainingTextWhichLooksLikeDocumentTags");
}

#[test]
fn testNestedCode() {
    assert_html_gives_markdown("testNestedCode");
}

#[test]
fn testCodeSpanContainingBackticks() {
    assert_html_gives_markdown("testCodeSpanContainingBackticks");
}

#[test]
fn testCodeBlockContainingFences() {
    assert_html_gives_markdown("testCodeBlockContainingFences");
}

#[test]
fn testPreformatContainingBackticksIsAlwaysFenced() {
    assert_html_gives_markdown("testPreformatContainingBackticksIsAlwaysFenced");
}

#[test]
fn testPreformatAlwaysStartsOnItsOwnLine() {
    assert_html_gives_markdown("testPreformatAlwaysStartsOnItsOwnLine");
}

#[test]
fn testBlocksAfterInlineContentStartOnTheirOwnLine() {
    assert_html_gives_markdown("testBlocksAfterInlineContentStartOnTheirOwnLine");
}

#[test]
fn testBackticksOutsideOfCodeCannotDelimitIt() {
    assert_html_gives_markdown("testBackticksOutsideOfCodeCannotDelimitIt");
}

#[test]
fn testCodeInsideOfRawHtmlStaysAsHtml() {
    assert_html_gives_markdown("testCodeInsideOfRawHtmlStaysAsHtml");
}

#[test]
fn testAttributesOfRawHtmlStayEncoded() {
    assert_html_gives_markdown("testAttributesOfRawHtmlStayEncoded");
}

#[test]
fn testLinkAndImageAttributesStayInsideOfTheirSyntax() {
    assert_html_gives_markdown("testLinkAndImageAttributesStayInsideOfTheirSyntax");
}

#[test]
fn testCodeDelimitersCannotBeEscaped() {
    assert_html_gives_markdown("testCodeDelimitersCannotBeEscaped");
}

#[test]
fn testConverterCanBeReusedAfterAFailedConversion() {
    assert_html_gives_markdown("testConverterCanBeReusedAfterAFailedConversion");
}

#[test]
fn testBlocksContainingCodeStartOnTheirOwnLine() {
    assert_html_gives_markdown("testBlocksContainingCodeStartOnTheirOwnLine");
}

#[test]
fn testPreformatWhichCannotBeFencedStaysAsHtml() {
    assert_html_gives_markdown("testPreformatWhichCannotBeFencedStaysAsHtml");
}

#[test]
fn testCodeInOrdinaryContentIsNotKeptAsHtml() {
    assert_html_gives_markdown("testCodeInOrdinaryContentIsNotKeptAsHtml");
}

#[test]
fn testCustomCodeConverterIsOverriddenInsideOfRawHtml() {
    assert_html_gives_markdown("testCustomCodeConverterIsOverriddenInsideOfRawHtml");
}

#[test]
fn testCodeSpanCannotBeSplitIntoTableCells() {
    assert_html_gives_markdown("testCodeSpanCannotBeSplitIntoTableCells");
}

#[test]
fn testCodeBlockStaysInsideOfItsListItem() {
    assert_html_gives_markdown("testCodeBlockStaysInsideOfItsListItem");
}

#[test]
fn testLineBreaksInAttributesDoNotStartNewLines() {
    assert_html_gives_markdown("testLineBreaksInAttributesDoNotStartNewLines");
}

#[test]
fn testCodeInATableContainingHtmlStaysAsHtml() {
    assert_html_gives_markdown("testCodeInATableContainingHtmlStaysAsHtml");
}

#[test]
fn testCodeLanguageCannotEndTheInfoString() {
    assert_html_gives_markdown("testCodeLanguageCannotEndTheInfoString");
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
fn testCommentMatchingEncodingHintIsPreserved() {
    assert_html_gives_markdown("testCommentMatchingEncodingHintIsPreserved");
}

#[test]
fn testCommentsWhichBrowsersWouldEndEarlyAreNotPreserved() {
    assert_html_gives_markdown("testCommentsWhichBrowsersWouldEndEarlyAreNotPreserved");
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
fn testLineFeedsSeparateInlineContent() {
    assert_html_gives_markdown("testLineFeedsSeparateInlineContent");
}

/// The upstream test gives `TextConverter` a stub of a text in a paragraph.
#[test]
fn testLeadingNewlineAtTheStartOfACustomTextElement() {
    let markdown = HtmlConverter::new(&PhpArray::new())
        .convert(b"<p>\nworld</p>")
        .unwrap();

    assert_eq!(b"world".to_vec(), markdown);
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
fn testNonBreakingSpaces() {
    assert_html_gives_markdown("testNonBreakingSpaces");
}

#[test]
fn testSetOption() {
    let mut markdown = HtmlConverter::new(&PhpArray::new());
    markdown
        .config_mut()
        .set_option("strip_tags", Value::Bool(true));
    let result = markdown.convert(b"<span>Strip</span>").unwrap();

    assert_eq!(b"Strip".to_vec(), result);
}

#[test]
fn testInvoke() {
    let mut markdown = HtmlConverter::new(&PhpArray::new());
    markdown
        .config_mut()
        .set_option("strip_tags", Value::Bool(true));
    let result = markdown.convert(b"<span>Strip</span>").unwrap();

    assert_eq!(b"Strip".to_vec(), result);
}

#[test]
fn testSanitization() {
    assert_html_gives_markdown("testSanitization");
}

#[test]
fn testTextOfOtherNodesIsNotOutputAsHtml() {
    assert_html_gives_markdown("testTextOfOtherNodesIsNotOutputAsHtml");
}

#[test]
fn testProcessingInstructions() {
    assert_html_gives_markdown("testProcessingInstructions");
}

#[test]
fn testContentsAfterRootElement() {
    assert_html_gives_markdown("testContentsAfterRootElement");
}

#[test]
fn testCodeInBodyAfterOtherContent() {
    assert_html_gives_markdown("testCodeInBodyAfterOtherContent");
}

#[test]
fn testContentsOfStrippedRawTextTags() {
    assert_html_gives_markdown("testContentsOfStrippedRawTextTags");
}

#[test]
fn testTildesInTextDoNotStartCodeBlock() {
    assert_html_gives_markdown("testTildesInTextDoNotStartCodeBlock");
}

#[test]
fn testTildes() {
    assert_html_gives_markdown("testTildes");
}

#[test]
fn testLongRunsOfEmptySiblings() {
    assert_html_gives_markdown("testLongRunsOfEmptySiblings");
}

#[test]
fn testListItemsAfterOtherContentInTheList() {
    assert_html_gives_markdown("testListItemsAfterOtherContentInTheList");
}

#[test]
fn testNestedOrderedListWhichCannotInterruptAParagraph() {
    assert_html_gives_markdown("testNestedOrderedListWhichCannotInterruptAParagraph");
}

#[test]
fn testDeeplyNestedBlockquotes() {
    assert_html_gives_markdown("testDeeplyNestedBlockquotes");
}

#[test]
fn testInlineContentsPastTheNestingLimitAreNotSplitUp() {
    assert_html_gives_markdown("testInlineContentsPastTheNestingLimitAreNotSplitUp");
}

#[test]
fn testCodeInTablesPastTheNestingLimit() {
    assert_html_gives_markdown("testCodeInTablesPastTheNestingLimit");
}

#[test]
fn testDeeplyNestedLists() {
    assert_html_gives_markdown("testDeeplyNestedLists");
}

#[test]
fn testContentsPastTheNestingLimitAreStillEscaped() {
    assert_html_gives_markdown("testContentsPastTheNestingLimitAreStillEscaped");
}

#[test]
fn testLongRunsOfWhitespaceAtTheEndAreTrimmed() {
    assert_html_gives_markdown("testLongRunsOfWhitespaceAtTheEndAreTrimmed");
}

#[test]
fn testCommentsBetweenListItems() {
    assert_html_gives_markdown("testCommentsBetweenListItems");
}

#[test]
fn testInstatiationWithEnvironment() {
    let mut markdown = HtmlConverter::with_environment(Environment::new(&PhpArray::new()));
    for html in ["<h3>Test</h3>", "<h4>Test</h4>"] {
        let result = markdown.convert(html.as_bytes()).unwrap();
        assert_eq!(html, String::from_utf8_lossy(&result));
    }
}
