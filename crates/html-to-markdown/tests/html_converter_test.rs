//! tests/HtmlConverterTest.php of league/html-to-markdown 5.4.0. A test
//! method runs each of its recorded `HtmlConverter::convert()` calls, with
//! what it returned in PHP (`data/html_to_markdown.json`, "converter"; the
//! recorder checks the assertions of the test itself); the others are ported
//! as they are. The `testLibxmlInternalErrors` tests are about a state that
//! only PHP has. In five more, a converter calls `convert()` of the
//! `HtmlConverter` it was added to, or returns invalid UTF-8, which the types
//! of this port rule out.
//!
//! Upstream: league/html-to-markdown tests/HtmlConverterTest.php

use std::sync::{Arc, Mutex};
use std::time::Instant;

use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_thephpleague_html_to_markdown::{
    BuiltInConverter, Conversion, ConverterInterface, ElementInterface, Environment, HtmlConverter,
};
use rstest::rstest;
use serde_json::Value as Json;

use crate::{array, bytes, data, error_text};

/// What a converter of the tests' own does.
enum Behaviour {
    Returns(String),
    WrapsIn(String, String),
    Trims,
    Throws(String),
    /// Nothing but what the converter it extends does.
    Inherits,
    /// One of the recorder's `BEHAVIOURS`.
    Named(String),
}

struct CustomConverter {
    tags: Vec<String>,
    parent: Option<BuiltInConverter>,
    behaviour: Behaviour,
}

impl CustomConverter {
    fn new(json: &Json) -> Self {
        let text = |value: &Json| String::from_utf8(bytes(value)).unwrap();
        let wraps_in = |ends: &Json| Behaviour::WrapsIn(text(&ends[0]), text(&ends[1]));
        let named = |name: &Json| Behaviour::Named(name.as_str().unwrap().to_owned());
        let behaviour = (json
            .get("returns")
            .map(|output| Behaviour::Returns(text(output))))
        .or_else(|| json.get("wraps_in").map(wraps_in))
        .or_else(|| json.get("throws").map(|e| Behaviour::Throws(text(e))))
        .or_else(|| json.get("behaviour").map(named))
        .or_else(|| json.get("trims").map(|_| Behaviour::Trims))
        .unwrap_or(Behaviour::Inherits);
        let tags = json["custom"].as_array().unwrap();
        Self {
            tags: tags
                .iter()
                .map(|tag| tag.as_str().unwrap().to_owned())
                .collect(),
            parent: json
                .get("extends")
                .map(|class| built_in(class.as_str().unwrap())),
            behaviour,
        }
    }
}

/// `parent::convert($element)`.
fn parent() -> Conversion {
    Conversion::Parent(Box::new(Ok))
}

/// A converter with one of the recorder's `BEHAVIOURS`.
fn convert_by_name(name: &str, element: &dyn ElementInterface) -> Result<Conversion, Thrown> {
    let value = element.get_value();
    let class = element.get_attribute("class");
    Ok(Conversion::Markdown(match name {
        "value" => value,
        "value of a styled one" if !element.get_attribute("style").is_empty() => value,
        "in equals signs" => format!("=={value}=="),
        "an error or the HTML of an item" if value == "error" => {
            return Err(Thrown::new("LogicException", "", 0));
        }
        "an error or the HTML of an item" if value == "html" => {
            element.get_children_as_string() + "\n"
        }
        "a tab after the marker" => {
            return Ok(Conversion::Parent(Box::new(|markdown| {
                Ok(markdown.replace("- \n", "-\t\n"))
            })));
        }
        "value of a layout table" if class == "layout" => value,
        "value of a table outside of a td"
            if element.is_descendant_of(&["table"]) && !element.is_descendant_of(&["td"]) =>
        {
            value
        }
        "a space for a break" if class == "space" => " ".to_owned(),
        "a fence of tildes" if value.starts_with("```") => value + "\n\n",
        "a fence of tildes" => format!("~~~\n{value}\n~~~\n\n"),
        "the first child in bold" => {
            let first = element.get_children()[0].get_value();
            return Ok(Conversion::Parent(Box::new(move |markdown| {
                Ok(format!("**{}**\n\n{markdown}", first.trim()))
            })));
        }
        "a fence with a class" => format!("````php {{.b}}\n{value}\n````"),
        "another language" => {
            return Ok(Conversion::Parent(Box::new(|markdown| {
                Ok(markdown.replace("```php", "```custom"))
            })));
        }
        "a cell" => format!("| {} ", value.trim_end()),
        "value of an inline div" if class == "inline" => value,
        "value of a styled one"
        | "an error or the HTML of an item"
        | "value of a layout table"
        | "value of a table outside of a td"
        | "a space for a break"
        | "value of an inline div" => return Ok(parent()),
        name => panic!("no converter with {name}"),
    }))
}

impl ConverterInterface for CustomConverter {
    fn convert(&mut self, element: &dyn ElementInterface) -> Result<String, Thrown> {
        match self.convert_extending(element)? {
            Conversion::Markdown(markdown) => Ok(markdown),
            Conversion::Parent(_) => panic!("convert_extending() is there to call"),
        }
    }

    fn convert_extending(&mut self, element: &dyn ElementInterface) -> Result<Conversion, Thrown> {
        match &self.behaviour {
            Behaviour::Returns(output) => Ok(Conversion::Markdown(output.clone())),
            Behaviour::WrapsIn(before, after) => Ok(Conversion::Markdown(format!(
                "{before}{}{after}",
                element.get_value()
            ))),
            Behaviour::Trims => Ok(Conversion::Markdown(
                element
                    .get_value()
                    .trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
                    .to_owned(),
            )),
            Behaviour::Throws(message) => Err(Thrown::new("RuntimeException", message.as_str(), 0)),
            Behaviour::Inherits => Ok(parent()),
            Behaviour::Named(name) => convert_by_name(name, element),
        }
    }

    fn get_supported_tags(&self) -> Vec<String> {
        self.tags.clone()
    }

    fn extends(&self) -> Option<BuiltInConverter> {
        self.parent
    }
}

fn built_in(class: &str) -> BuiltInConverter {
    match class {
        "BlockquoteConverter" => BuiltInConverter::Blockquote,
        "CodeConverter" => BuiltInConverter::Code,
        "DefaultConverter" => BuiltInConverter::Default,
        "DivConverter" => BuiltInConverter::Div,
        "EmphasisConverter" => BuiltInConverter::Emphasis,
        "HardBreakConverter" => BuiltInConverter::HardBreak,
        "HeaderConverter" => BuiltInConverter::Header,
        "LinkConverter" => BuiltInConverter::Link,
        "ListBlockConverter" => BuiltInConverter::ListBlock,
        "ListItemConverter" => BuiltInConverter::ListItem,
        "ParagraphConverter" => BuiltInConverter::Paragraph,
        "PreformattedConverter" => BuiltInConverter::Preformatted,
        "StrikethroughConverter" => BuiltInConverter::Strikethrough,
        "TableConverter" => BuiltInConverter::Table,
        "TextConverter" => BuiltInConverter::Text,
        class => panic!("no converter {class}"),
    }
}

/// The converter of a recorded call.
#[expect(
    clippy::disallowed_types,
    reason = "the environment shares a converter, as in PHP"
)]
fn converter(record: &Json) -> HtmlConverter {
    let options = array(&record["options"]);
    let mut converter = if record["has_default_converters"] == true {
        HtmlConverter::new(&options)
    } else {
        HtmlConverter::with_environment(Environment::new(&options))
    };
    for json in record["converters"].as_array().unwrap() {
        if let Some(class) = json.get("built_in") {
            converter.add_built_in_converter(built_in(class.as_str().unwrap()));
        } else {
            let shared: Arc<Mutex<dyn ConverterInterface>> =
                Arc::new(Mutex::new(CustomConverter::new(json)));
            converter.add_converter(&shared).unwrap();
        }
    }
    converter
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
        let mut converter = converter(record);
        let expected = record.get("output").unwrap_or_else(|| &record["error"]);
        let expected = String::from_utf8_lossy(&bytes(expected)).into_owned();
        let got = match converter.convert(&html) {
            Ok(out) => String::from_utf8_lossy(&out).into_owned(),
            Err(e) => error_text(&e),
        };
        if got != expected {
            failures.push(format!(
                "{:?} {}\n  expected: {expected:?}\n  got:      {got:?}",
                String::from_utf8_lossy(&html),
                record["converters"]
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
    assert_eq!(3721, data()["converter"].as_array().unwrap().len());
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
fn testLoneBreaksInEmphasis() {
    assert_html_gives_markdown("testLoneBreaksInEmphasis");
}

#[test]
fn testLoneBreaksNextToOutputOfOtherConverters() {
    assert_html_gives_markdown("testLoneBreaksNextToOutputOfOtherConverters");
}

#[test]
fn testLoneBreaksInEmphasisWithOtherConverters() {
    assert_html_gives_markdown("testLoneBreaksInEmphasisWithOtherConverters");
}

#[test]
fn testNoAutolinksWhereMarkdownMightNotBeParsed() {
    assert_html_gives_markdown("testNoAutolinksWhereMarkdownMightNotBeParsed");
}

#[test]
fn testAutolinksWhereMarkdownIsParsed() {
    assert_html_gives_markdown("testAutolinksWhereMarkdownIsParsed");
}

#[test]
fn testUrlsWhichCouldBeTakenForAttributesAreNeverAutolinked() {
    assert_html_gives_markdown("testUrlsWhichCouldBeTakenForAttributesAreNeverAutolinked");
}

#[test]
fn testQueryStringsAreStillAutolinked() {
    assert_html_gives_markdown("testQueryStringsAreStillAutolinked");
}

#[test]
fn testRawHtmlContinuesAfterAConverterWhichTrimsItsContents() {
    assert_html_gives_markdown("testRawHtmlContinuesAfterAConverterWhichTrimsItsContents");
}

#[test]
fn testCodeInsideOfAnExtendedDivConverter() {
    assert_html_gives_markdown("testCodeInsideOfAnExtendedDivConverter");
}

#[test]
fn testCodeAfterABlankLineInsideOfACustomConverterForRawHtml() {
    assert_html_gives_markdown("testCodeAfterABlankLineInsideOfACustomConverterForRawHtml");
}

#[test]
fn testCodeStartingWithATagIsStillFenced() {
    assert_html_gives_markdown("testCodeStartingWithATagIsStillFenced");
}

#[test]
fn testTextInsideOfDivWhenOptionsChangeBetweenConversions() {
    assert_html_gives_markdown("testTextInsideOfDivWhenOptionsChangeBetweenConversions");
}

#[test]
fn testContentsOfTagsWithoutAnyDoNotEndRawHtml() {
    assert_html_gives_markdown("testContentsOfTagsWithoutAnyDoNotEndRawHtml");
}

#[test]
fn testInvisibleCharactersDoNotLeaveEmphasisTagsAlone() {
    assert_html_gives_markdown("testInvisibleCharactersDoNotLeaveEmphasisTagsAlone");
}

#[test]
fn testCodeWithLineSeparatorsIsNotTakenForAFence() {
    assert_html_gives_markdown("testCodeWithLineSeparatorsIsNotTakenForAFence");
}

#[test]
fn testTextOnlyTagsAreLeftOutWhenTheirContentsCouldBeParsed() {
    assert_html_gives_markdown("testTextOnlyTagsAreLeftOutWhenTheirContentsCouldBeParsed");
}

#[test]
fn testOtherContentsOfTextOnlyTagsAreKeptAsTheyAre() {
    assert_html_gives_markdown("testOtherContentsOfTextOnlyTagsAreKeptAsTheyAre");
}

#[test]
fn testTextOnlyTagsWhichAreLeftOutKeepBlocksApart() {
    assert_html_gives_markdown("testTextOnlyTagsWhichAreLeftOutKeepBlocksApart");
}

#[test]
fn testCarriageReturnsInRawHtmlDoNotEndListItems() {
    assert_html_gives_markdown("testCarriageReturnsInRawHtmlDoNotEndListItems");
}

#[test]
fn testContentsOfTextOnlyTagsDoNotBreakUpCodeOrComments() {
    assert_html_gives_markdown("testContentsOfTextOnlyTagsDoNotBreakUpCodeOrComments");
}

#[test]
fn testTextOnlyTagsAreLeftOutWhenTheirClosingTagWouldBeEscaped() {
    assert_html_gives_markdown("testTextOnlyTagsAreLeftOutWhenTheirClosingTagWouldBeEscaped");
}

#[test]
fn testCodeAfterUrlIsNotPartOfIt() {
    assert_html_gives_markdown("testCodeAfterUrlIsNotPartOfIt");
}

#[test]
fn testCodeWithALongRunOfBackticksIsKeptAsHtml() {
    assert_html_gives_markdown("testCodeWithALongRunOfBackticksIsKeptAsHtml");
}

#[test]
fn testValidUtf8IsKeptWhateverIsDeclared() {
    assert_html_gives_markdown("testValidUtf8IsKeptWhateverIsDeclared");
}

#[test]
fn testDocumentDoesNotStartWithFrontMatter() {
    assert_html_gives_markdown("testDocumentDoesNotStartWithFrontMatter");
}

#[test]
fn testCommentsHaveNoTagsOrLinksInThem() {
    assert_html_gives_markdown("testCommentsHaveNoTagsOrLinksInThem");
}

#[test]
fn testCodeInALinkIsNotALinkDefinition() {
    assert_html_gives_markdown("testCodeInALinkIsNotALinkDefinition");
}

#[test]
fn testDeclaredEncodingsWhichBrowsersDoNotSupportAreIgnored() {
    assert_html_gives_markdown("testDeclaredEncodingsWhichBrowsersDoNotSupportAreIgnored");
}

#[test]
fn testInvalidBytesInDeclaredEncodingDoNotBecomeTags() {
    assert_html_gives_markdown("testInvalidBytesInDeclaredEncodingDoNotBecomeTags");
}

#[test]
fn testImageTextIsNotTakenForAFootnote() {
    assert_html_gives_markdown("testImageTextIsNotTakenForAFootnote");
}

#[test]
fn testLinkDefinitionsSplitAcrossTextOnlyTagsAreLeftOut() {
    assert_html_gives_markdown("testLinkDefinitionsSplitAcrossTextOnlyTagsAreLeftOut");
}

#[test]
fn testTextOnlyTagsWithMarkdownLinksAreLeftOut() {
    assert_html_gives_markdown("testTextOnlyTagsWithMarkdownLinksAreLeftOut");
}

#[test]
fn testBlankCodeIsKeptAsHtml() {
    assert_html_gives_markdown("testBlankCodeIsKeptAsHtml");
}

#[test]
fn testEmphasisDelimitersInCodeAreEncoded() {
    assert_html_gives_markdown("testEmphasisDelimitersInCodeAreEncoded");
}

#[test]
fn testLinksAreNotFootnotes() {
    assert_html_gives_markdown("testLinksAreNotFootnotes");
}

#[test]
fn testCodeAfterALinkIsStillMarkdown() {
    assert_html_gives_markdown("testCodeAfterALinkIsStillMarkdown");
}

#[test]
fn testAttributesWhichMarkdownDoesNotRecognizeAreLeftOut() {
    assert_html_gives_markdown("testAttributesWhichMarkdownDoesNotRecognizeAreLeftOut");
}

#[test]
fn testTagsWhichMarkdownDoesNotRecognizeAreReplacedByTheirContents() {
    assert_html_gives_markdown("testTagsWhichMarkdownDoesNotRecognizeAreReplacedByTheirContents");
}

#[test]
fn testExclamationMarkBeforeALinkDoesNotMakeItAnImage() {
    assert_html_gives_markdown("testExclamationMarkBeforeALinkDoesNotMakeItAnImage");
}

#[test]
fn testStrippedPlaceholderLinksStayApartFromDelimiters() {
    assert_html_gives_markdown("testStrippedPlaceholderLinksStayApartFromDelimiters");
}

#[test]
fn testCodeAndCommentsStayApartFromBackslashesOfACustomConverter() {
    assert_html_gives_markdown("testCodeAndCommentsStayApartFromBackslashesOfACustomConverter");
}

#[test]
fn testExclamationMarkBeforeAStrippedPlaceholderLinkDoesNotMakeAnImage() {
    assert_html_gives_markdown(
        "testExclamationMarkBeforeAStrippedPlaceholderLinkDoesNotMakeAnImage",
    );
}

#[test]
fn testExclamationMarkBeforeACaptionDoesNotMakeAnImage() {
    assert_html_gives_markdown("testExclamationMarkBeforeACaptionDoesNotMakeAnImage");
}

#[test]
fn testNothingInARemovedElementIsOutput() {
    assert_html_gives_markdown("testNothingInARemovedElementIsOutput");
}

#[test]
fn testCodeInsideOfPreIsNotSeparated() {
    assert_html_gives_markdown("testCodeInsideOfPreIsNotSeparated");
}

#[test]
fn testCarriageReturnsInPreAreOutputAsNewlines() {
    assert_html_gives_markdown("testCarriageReturnsInPreAreOutputAsNewlines");
}

#[test]
fn testCodeBlockIsNotTakenForATable() {
    assert_html_gives_markdown("testCodeBlockIsNotTakenForATable");
}

#[test]
fn testListMarkerAfterLineBreakIsEscapedOnItsOwn() {
    assert_html_gives_markdown("testListMarkerAfterLineBreakIsEscapedOnItsOwn");
}

#[test]
fn testEscapedHtmlStaysEscapedWithoutConvertersForIt() {
    assert_html_gives_markdown("testEscapedHtmlStaysEscapedWithoutConvertersForIt");
}

#[test]
fn testEntitiesInUrlsAreNotDecoded() {
    assert_html_gives_markdown("testEntitiesInUrlsAreNotDecoded");
}

#[test]
fn testInvalidUtf8DoesNotAffectWhatIsAroundIt() {
    assert_html_gives_markdown("testInvalidUtf8DoesNotAffectWhatIsAroundIt");
}

#[test]
fn testDeclaredEncodingAppliesAfterInvalidUtf8() {
    assert_html_gives_markdown("testDeclaredEncodingAppliesAfterInvalidUtf8");
}

#[test]
fn testDeclaredLatin1IsKept() {
    assert_html_gives_markdown("testDeclaredLatin1IsKept");
}

#[test]
fn testInvalidUtf8BeforeAnEncodingIsDeclared() {
    assert_html_gives_markdown("testInvalidUtf8BeforeAnEncodingIsDeclared");
}

#[test]
fn testLeavingOutConvertersKeepsOtherOutputAsItIs() {
    assert_html_gives_markdown("testLeavingOutConvertersKeepsOtherOutputAsItIs");
}

#[test]
fn testDelimitersAreNotTooLongForParsers() {
    assert_html_gives_markdown("testDelimitersAreNotTooLongForParsers");
}

#[test]
fn testContentsOfTextOnlyTagsDoNotAffectTheLinkAroundThem() {
    assert_html_gives_markdown("testContentsOfTextOnlyTagsDoNotAffectTheLinkAroundThem");
}

#[test]
fn testCommentsAreLeftOutWithoutAConverterForThem() {
    assert_html_gives_markdown("testCommentsAreLeftOutWithoutAConverterForThem");
}

#[test]
fn testCodeIsKeptAsHtmlWithoutConvertersForTheBlocksAroundIt() {
    assert_html_gives_markdown("testCodeIsKeptAsHtmlWithoutConvertersForTheBlocksAroundIt");
}

#[test]
fn testTextOnItsOwnLineDoesNotMakeATable() {
    assert_html_gives_markdown("testTextOnItsOwnLineDoesNotMakeATable");
}

#[test]
fn testLineBreakBeforeALotOfWhitespaceIsFound() {
    assert_html_gives_markdown("testLineBreakBeforeALotOfWhitespaceIsFound");
}

#[test]
fn testBlankLineIsKeptAfterDashes() {
    assert_html_gives_markdown("testBlankLineIsKeptAfterDashes");
}

#[test]
fn testTablesAreNotAffectedByOtherDocuments() {
    assert_html_gives_markdown("testTablesAreNotAffectedByOtherDocuments");
}

#[test]
fn testMisplacedTableContentsCannotBeSplitIntoCells() {
    assert_html_gives_markdown("testMisplacedTableContentsCannotBeSplitIntoCells");
}

#[test]
fn testSpacesBeforeANestedListDoNotIndentItsMarker() {
    assert_html_gives_markdown("testSpacesBeforeANestedListDoNotIndentItsMarker");
}

#[test]
fn testInstatiationWithEnvironment() {
    assert_html_gives_markdown("testInstatiationWithEnvironment");
}

#[test]
fn testLineBreaksInHeaders() {
    assert_html_gives_markdown("testLineBreaksInHeaders");
}

#[test]
fn testLoneBreaksInStrikethrough() {
    assert_html_gives_markdown("testLoneBreaksInStrikethrough");
}

#[test]
fn testEmphasisInsideOfTheSameKind() {
    assert_html_gives_markdown("testEmphasisInsideOfTheSameKind");
}

#[test]
fn testEmphasisInsideOfATableInsideOfTheSameKind() {
    assert_html_gives_markdown("testEmphasisInsideOfATableInsideOfTheSameKind");
}

#[test]
fn testNestedEmphasisWithCustomConverters() {
    assert_html_gives_markdown("testNestedEmphasisWithCustomConverters");
}

#[test]
fn testConverterExtendingTheOneForEmphasisLeavesWhatFollowsAlone() {
    assert_html_gives_markdown("testConverterExtendingTheOneForEmphasisLeavesWhatFollowsAlone");
}

#[test]
fn testStrikethrough() {
    assert_html_gives_markdown("testStrikethrough");
}

#[test]
fn testCodeStaysApartFromStrikethroughWhenACustomConverterTrimsIt() {
    assert_html_gives_markdown("testCodeStaysApartFromStrikethroughWhenACustomConverterTrimsIt");
}

#[test]
fn testStrikethroughWithAnotherConverterForSomeTags() {
    assert_html_gives_markdown("testStrikethroughWithAnotherConverterForSomeTags");
}

#[test]
fn testStrikethroughWithAnExtendedConverterForSomeTags() {
    assert_html_gives_markdown("testStrikethroughWithAnExtendedConverterForSomeTags");
}

#[test]
fn testExtendedEmphasisConverterWithMethodsOfItsOwn() {
    assert_html_gives_markdown("testExtendedEmphasisConverterWithMethodsOfItsOwn");
}

#[test]
fn testExtendedStrikethroughConverterForOtherTags() {
    assert_html_gives_markdown("testExtendedStrikethroughConverterForOtherTags");
}

#[test]
fn testNestedStrikethroughWithAnExtendedConverter() {
    assert_html_gives_markdown("testNestedStrikethroughWithAnExtendedConverter");
}

#[test]
fn testStrikethroughDoesNotStartACodeBlock() {
    assert_html_gives_markdown("testStrikethroughDoesNotStartACodeBlock");
}

#[test]
fn testStrikethroughNextToCodeWithoutAConverterForIt() {
    assert_html_gives_markdown("testStrikethroughNextToCodeWithoutAConverterForIt");
}

#[test]
fn testStrikethroughWithAVeryLongUrl() {
    let url = format!("http://example.com{}", "/~a".repeat(1_500_000));
    let mut converter = HtmlConverter::new(&PhpArray::new());
    converter.add_built_in_converter(BuiltInConverter::Strikethrough);

    let markdown = converter
        .convert(format!("<p>{url} ~</p>").as_bytes())
        .unwrap();

    let markdown = String::from_utf8(markdown).unwrap().replace("\\~", "~");
    assert_eq!(format!("{url} ~"), markdown);
}

#[test]
fn testStrikethroughIsNotConvertedByDefault() {
    assert_html_gives_markdown("testStrikethroughIsNotConvertedByDefault");
}

#[test]
fn testStrikethroughInsideOfATable() {
    assert_html_gives_markdown("testStrikethroughInsideOfATable");
}

#[test]
fn testStrikethroughLeavesCodeBlocksOfCustomConvertersAlone() {
    assert_html_gives_markdown("testStrikethroughLeavesCodeBlocksOfCustomConvertersAlone");
}

#[test]
fn testCodeAfterADeletionAroundABlockStaysAsHtml() {
    assert_html_gives_markdown("testCodeAfterADeletionAroundABlockStaysAsHtml");
}

#[test]
fn testTextAfterStrippedLinksWithBlocks() {
    assert_html_gives_markdown("testTextAfterStrippedLinksWithBlocks");
}

#[test]
fn testTextAfterACodeBlockFromACustomConverterIsKept() {
    assert_html_gives_markdown("testTextAfterACodeBlockFromACustomConverterIsKept");
}

#[test]
fn testNumberedLists() {
    assert_html_gives_markdown("testNumberedLists");
}

#[test]
fn testNumberedListsWithCustomItems() {
    assert_html_gives_markdown("testNumberedListsWithCustomItems");
}

#[test]
fn testBulletListAtTheStartOfABulletListItem() {
    assert_html_gives_markdown("testBulletListAtTheStartOfABulletListItem");
}

#[test]
fn testBlocksAfterTextInAListAtTheStartOfAListItem() {
    assert_html_gives_markdown("testBlocksAfterTextInAListAtTheStartOfAListItem");
}

#[test]
fn testSpaceAtTheStartOfABlockInAListAtTheStartOfAListItem() {
    assert_html_gives_markdown("testSpaceAtTheStartOfABlockInAListAtTheStartOfAListItem");
}

#[test]
fn testSeveralListsAtTheStartOfAListItem() {
    assert_html_gives_markdown("testSeveralListsAtTheStartOfAListItem");
}

#[test]
fn testNestedBulletListStartingWithAnEmptyItemHasABlankLineBeforeIt() {
    assert_html_gives_markdown("testNestedBulletListStartingWithAnEmptyItemHasABlankLineBeforeIt");
}

#[test]
fn testNestedBulletListStartingWithAnEmptyItemDirectlyInsideOfAListKeepsItTight() {
    assert_html_gives_markdown(
        "testNestedBulletListStartingWithAnEmptyItemDirectlyInsideOfAListKeepsItTight",
    );
}

#[test]
fn testNestedBulletListWithATabAfterItsFirstMarkerHasABlankLineBeforeIt() {
    assert_html_gives_markdown(
        "testNestedBulletListWithATabAfterItsFirstMarkerHasABlankLineBeforeIt",
    );
}

#[test]
fn testCellsStayInTheirColumnsAroundSpans() {
    assert_html_gives_markdown("testCellsStayInTheirColumnsAroundSpans");
}

#[test]
fn testSpansInTheFirstRow() {
    assert_html_gives_markdown("testSpansInTheFirstRow");
}

#[test]
fn testSpansDoNotReachOtherTablesOrDocuments() {
    assert_html_gives_markdown("testSpansDoNotReachOtherTablesOrDocuments");
}

#[test]
fn testSpansCannotMakeAHugeTable() {
    assert_html_gives_markdown("testSpansCannotMakeAHugeTable");
}

#[test]
fn testSpansInAWideTable() {
    assert_html_gives_markdown("testSpansInAWideTable");
}

#[test]
fn testTableInsideOfATableDoesNotChangeTheOneAroundIt() {
    assert_html_gives_markdown("testTableInsideOfATableDoesNotChangeTheOneAroundIt");
}

#[test]
fn testTableBetweenRowsWithACustomConverter() {
    assert_html_gives_markdown("testTableBetweenRowsWithACustomConverter");
}

#[test]
fn testTableInACellWhichACustomConverterUnwraps() {
    assert_html_gives_markdown("testTableInACellWhichACustomConverterUnwraps");
}

#[test]
fn testCaptionOfATableWhichACustomConverterUnwraps() {
    assert_html_gives_markdown("testCaptionOfATableWhichACustomConverterUnwraps");
}

#[test]
fn testPreservedLineBreaksInTableCells() {
    assert_html_gives_markdown("testPreservedLineBreaksInTableCells");
}

#[test]
fn testLineBreaksInTableCellsByDefault() {
    assert_html_gives_markdown("testLineBreaksInTableCellsByDefault");
}

#[test]
fn testPreservedLineBreaksAroundTableCells() {
    assert_html_gives_markdown("testPreservedLineBreaksAroundTableCells");
}

#[test]
fn testPreservedLineBreaksBetweenListItemsInTableCells() {
    assert_html_gives_markdown("testPreservedLineBreaksBetweenListItemsInTableCells");
}

#[test]
fn testPreservedLineBreaksInTableCellsWithCustomConverters() {
    assert_html_gives_markdown("testPreservedLineBreaksInTableCellsWithCustomConverters");
}

#[test]
fn testTableInACellWithoutAConverter() {
    assert_html_gives_markdown("testTableInACellWithoutAConverter");
}

#[test]
fn testHighlightedCodeUsesTextWithOrWithoutStripTags() {
    assert_html_gives_markdown("testHighlightedCodeUsesTextWithOrWithoutStripTags");
}

#[test]
fn testBlocksInHighlightedCodeShareLineBoundaries() {
    assert_html_gives_markdown("testBlocksInHighlightedCodeShareLineBoundaries");
}

#[test]
fn testNewlineInAHighlightedBlockIsALineOfItsOwn() {
    assert_html_gives_markdown("testNewlineInAHighlightedBlockIsALineOfItsOwn");
}

#[test]
fn testBreakAfterHighlightedBlockStartsAnotherLine() {
    assert_html_gives_markdown("testBreakAfterHighlightedBlockStartsAnotherLine");
}

#[test]
fn testRemovedSiblingsDoNotHideTheCodeLanguage() {
    assert_html_gives_markdown("testRemovedSiblingsDoNotHideTheCodeLanguage");
}

#[test]
fn testRemovedNodesAreExcludedFromCodeText() {
    assert_html_gives_markdown("testRemovedNodesAreExcludedFromCodeText");
}

#[test]
fn testCodeSkipsHiddenContent() {
    assert_html_gives_markdown("testCodeSkipsHiddenContent");
}

#[test]
fn testCustomConvertersDoNotGetWhatIsRemovedNextToCode() {
    assert_html_gives_markdown("testCustomConvertersDoNotGetWhatIsRemovedNextToCode");
}

#[test]
fn testCustomConvertersCanReadCommentsNextToCode() {
    assert_html_gives_markdown("testCustomConvertersCanReadCommentsNextToCode");
}

#[test]
fn testTagsInsideOfCodeDoNotCountAsBlocks() {
    assert_html_gives_markdown("testTagsInsideOfCodeDoNotCountAsBlocks");
}

#[test]
fn testRemovedSiblingsDoNotHideTheLanguageOfCodeKeptAsHtml() {
    assert_html_gives_markdown("testRemovedSiblingsDoNotHideTheLanguageOfCodeKeptAsHtml");
}

#[test]
fn testNestedPreIgnoresOnlyItsFirstLiteralNewline() {
    assert_html_gives_markdown("testNestedPreIgnoresOnlyItsFirstLiteralNewline");
}

#[test]
fn testBreaksInNestedCodeArePreserved() {
    assert_html_gives_markdown("testBreaksInNestedCodeArePreserved");
}

#[test]
fn testHighlightedFenceIsTreatedLikeAnyOther() {
    assert_html_gives_markdown("testHighlightedFenceIsTreatedLikeAnyOther");
}

#[test]
fn testLineBreaksInsideInlineCode() {
    assert_html_gives_markdown("testLineBreaksInsideInlineCode");
}

#[test]
fn testCodeBlockWithAFenceOnALineIsKeptAsHtml() {
    assert_html_gives_markdown("testCodeBlockWithAFenceOnALineIsKeptAsHtml");
}

#[test]
fn testCodeBlockWithBackticksAndOtherTextOnALineIsFenced() {
    assert_html_gives_markdown("testCodeBlockWithBackticksAndOtherTextOnALineIsFenced");
}

#[test]
fn testCodeBlockKeptAsHtmlForAFenceInIt() {
    assert_html_gives_markdown("testCodeBlockKeptAsHtmlForAFenceInIt");
}

#[test]
fn testCodeAfterACodeBlockKeptAsHtmlWhenItsBlankLineIsTrimmed() {
    assert_html_gives_markdown("testCodeAfterACodeBlockKeptAsHtmlWhenItsBlankLineIsTrimmed");
}

#[test]
fn testCodeInsideOfKeptBlocksStaysAsHtml() {
    assert_html_gives_markdown("testCodeInsideOfKeptBlocksStaysAsHtml");
}

#[test]
fn testUnderscoresInUrlsAndEmailAddresses() {
    assert_html_gives_markdown("testUnderscoresInUrlsAndEmailAddresses");
}

#[test]
fn testTextAfterALinkIsNotALinkDefinition() {
    assert_html_gives_markdown("testTextAfterALinkIsNotALinkDefinition");
}

#[test]
fn testCodeIsKeptApartFromEarlierDelimiters() {
    assert_html_gives_markdown("testCodeIsKeptApartFromEarlierDelimiters");
}

#[test]
fn testCodeIsKeptApartFromABacktickInAScript() {
    assert_html_gives_markdown("testCodeIsKeptApartFromABacktickInAScript");
}

#[test]
fn testCodeDoesNotEndTheTextOfALink() {
    assert_html_gives_markdown("testCodeDoesNotEndTheTextOfALink");
}

#[test]
fn testTextInALinkIsNotAnotherLink() {
    assert_html_gives_markdown("testTextInALinkIsNotAnotherLink");
}

#[test]
fn testBracketsInALinkArePaired() {
    assert_html_gives_markdown("testBracketsInALinkArePaired");
}

#[test]
fn testCodeAndTextInALinkInsideOfNestedEmphasis() {
    assert_html_gives_markdown("testCodeAndTextInALinkInsideOfNestedEmphasis");
}

#[test]
fn testCodeWithoutEarlierDelimitersIsStillMarkdown() {
    assert_html_gives_markdown("testCodeWithoutEarlierDelimitersIsStillMarkdown");
}

#[test]
fn testLinkTo0IsNotTreatedAsRawHtml() {
    assert_html_gives_markdown("testLinkTo0IsNotTreatedAsRawHtml");
}

#[test]
fn testPreformattedCodeRespectsACustomCodeConverter() {
    assert_html_gives_markdown("testPreformattedCodeRespectsACustomCodeConverter");
}

#[test]
fn testHighlightedCodeGetsTheSameProtectionAsOtherCode() {
    assert_html_gives_markdown("testHighlightedCodeGetsTheSameProtectionAsOtherCode");
}

#[test]
fn testHighlightedCodeInATableIsConvertedLikeOtherCode() {
    assert_html_gives_markdown("testHighlightedCodeInATableIsConvertedLikeOtherCode");
}

#[test]
fn testCommentsNextToCodeAreIgnored() {
    assert_html_gives_markdown("testCommentsNextToCodeAreIgnored");
}

#[test]
fn testCodeConverterSubclassCanCustomizeTheFence() {
    assert_html_gives_markdown("testCodeConverterSubclassCanCustomizeTheFence");
}

#[test]
fn testConvertedCodeKeepsLeadingBreaksInMixedAndRawContent() {
    assert_html_gives_markdown("testConvertedCodeKeepsLeadingBreaksInMixedAndRawContent");
}

#[test]
fn testCodeWithTooManyBackticksForAFenceWithACustomConverter() {
    assert_html_gives_markdown("testCodeWithTooManyBackticksForAFenceWithACustomConverter");
}

#[test]
fn testLiteralFenceInsideOfCodeIsPartOfIt() {
    assert_html_gives_markdown("testLiteralFenceInsideOfCodeIsPartOfIt");
}

#[test]
fn testEmptyCodeSiblingDoesNotMakeTheNextOneASoleChild() {
    assert_html_gives_markdown("testEmptyCodeSiblingDoesNotMakeTheNextOneASoleChild");
}

#[test]
fn testCustomPreConverterReceivesFencedCode() {
    assert_html_gives_markdown("testCustomPreConverterReceivesFencedCode");
}

#[test]
fn testPreWithoutAConverterWhoseContentsAreRemoved() {
    assert_html_gives_markdown("testPreWithoutAConverterWhoseContentsAreRemoved");
}

#[test]
fn testTextOutsideOfAnyBlockIsNotTakenForAList() {
    assert_html_gives_markdown("testTextOutsideOfAnyBlockIsNotTakenForAList");
}

#[test]
fn testTextAtTheStartOfTheDocumentIsNotTakenForAList() {
    assert_html_gives_markdown("testTextAtTheStartOfTheDocumentIsNotTakenForAList");
}

#[test]
fn testTextInAStrippedTagOutsideOfAnyBlockIsNotTakenForAList() {
    assert_html_gives_markdown("testTextInAStrippedTagOutsideOfAnyBlockIsNotTakenForAList");
}

#[test]
fn testSpacesBetweenTagsAreKept() {
    assert_html_gives_markdown("testSpacesBetweenTagsAreKept");
}

#[test]
fn testCodeLanguagesCanBeReadByEveryParser() {
    assert_html_gives_markdown("testCodeLanguagesCanBeReadByEveryParser");
}

#[test]
fn testTextAfterTheLanguageOfACodeBlock() {
    assert_html_gives_markdown("testTextAfterTheLanguageOfACodeBlock");
}

#[test]
fn testCodeAfterTagsWhichMightStartAnHtmlBlock() {
    assert_html_gives_markdown("testCodeAfterTagsWhichMightStartAnHtmlBlock");
}

#[test]
fn testCodeAfterALinkWithBlocksInItsTextIsNotTakenForItsDestination() {
    assert_html_gives_markdown("testCodeAfterALinkWithBlocksInItsTextIsNotTakenForItsDestination");
}

#[test]
fn testLinksWithBlocksInTheirTextStayLinks() {
    assert_html_gives_markdown("testLinksWithBlocksInTheirTextStayLinks");
}

#[test]
fn testLineBreaksAtTheEdgesOfLinksGoOutsideOfThem() {
    assert_html_gives_markdown("testLineBreaksAtTheEdgesOfLinksGoOutsideOfThem");
}

#[test]
fn testLineBreaksOfOtherConvertersStayInLinks() {
    assert_html_gives_markdown("testLineBreaksOfOtherConvertersStayInLinks");
}

#[test]
fn testKeptBlocksEndBeforeWhatFollows() {
    assert_html_gives_markdown("testKeptBlocksEndBeforeWhatFollows");
}

#[test]
fn testStrippedBlocksKeepTheirTextApart() {
    assert_html_gives_markdown("testStrippedBlocksKeepTheirTextApart");
}

#[test]
fn testStrippedBlocksKeepTheirTextApartFromWhatIsBeforeThem() {
    assert_html_gives_markdown("testStrippedBlocksKeepTheirTextApartFromWhatIsBeforeThem");
}

#[test]
fn testNothingIsPutBeforeABlockWithACustomConverter() {
    assert_html_gives_markdown("testNothingIsPutBeforeABlockWithACustomConverter");
}

#[test]
fn testStrippedTableCellsKeepBlockMarkersLiteral() {
    assert_html_gives_markdown("testStrippedTableCellsKeepBlockMarkersLiteral");
}

#[test]
fn testStrippedBlocksInsideLinks() {
    assert_html_gives_markdown("testStrippedBlocksInsideLinks");
}

#[test]
fn testBlankLinesInsideStrippedBlocksAreKept() {
    assert_html_gives_markdown("testBlankLinesInsideStrippedBlocksAreKept");
}

#[test]
fn testSpaceAfterStrippedBlocksInsideEmphasis() {
    assert_html_gives_markdown("testSpaceAfterStrippedBlocksInsideEmphasis");
}

#[test]
fn testStrippedDivsAtTheEndOfHeadings() {
    assert_html_gives_markdown("testStrippedDivsAtTheEndOfHeadings");
}

#[test]
fn testSpacesFromStrippedBlocksDoNotMakeLinkDefinitions() {
    assert_html_gives_markdown("testSpacesFromStrippedBlocksDoNotMakeLinkDefinitions");
}

#[test]
fn testSpacesAfterStrippedBlocks() {
    assert_html_gives_markdown("testSpacesAfterStrippedBlocks");
}
