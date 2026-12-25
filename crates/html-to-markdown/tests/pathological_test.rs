//! The cases of tests/pathological/test.php of league/html-to-markdown
//! 5.2.7: HTML whose conversion once took time or memory out of proportion to
//! its size. Each runs at the second of its three sizes; the Markdown is the
//! one of PHP (`data/pathological.json`,
//! `oracle/recorders/html_to_markdown_pathological.php`).
//!
//! Upstream: league/html-to-markdown tests/pathological/test.php

use std::time::Instant;

use php2rs_compatibility_tools::hash::{self, Output};
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_thephpleague_html_to_markdown::HtmlConverter;
use rstest::rstest;
use serde_json::Value as Json;

/// `str_repeat($s, $n)`.
fn r(s: &str, n: usize) -> String {
    s.repeat(n)
}

/// `$n` nested elements around the content.
fn nest(open: &str, content: &str, close: &str, n: usize) -> String {
    r(open, n) + content + &r(close, n)
}

/// A paragraph.
fn p(content: &str) -> String {
    format!("<p>{content}</p>")
}

/// 200 levels, each with `$n` empty elements before it.
fn levels(empty: &str, open: &str, close: &str, n: usize) -> String {
    nest(&(r(empty, n) + open), "", close, 200)
}

fn sha1(data: &[u8]) -> String {
    let hash = hash::hash(b"sha1", data, Output::Hex).unwrap();
    String::from_utf8(hash.as_bytes().to_vec()).unwrap()
}

#[rstest]
#[case("Backslashes before a code span", |n| p(&(r("\\<!---->", n) + "<code>x</code>")))]
#[case("Large sibling before a list item", |n| format!("<ul>{}<li>{}</li></ul>", r("x", 20 * n), r("<p>a</p>", n)))]
#[case("Misplaced table cells", |n| r("<td>a</td><th>b</th>", n))]
#[case("Comments before the root element", |n| r("<!--x-->", n) + "<p>a</p>")]
#[case("Processing instructions", |n| p(&r("<?pi x?>", n)))]
#[case("Processing instructions around the root element", |n| nest("<?pi x?>", "<html><body><p>a</p></body></html>", "<?pi x?>", n))]
#[case("Repeated root elements", |n| r("<html><body><p>a</p></body></html>", n))]
#[case("Repeated bodies", |n| format!("<html>{}</html>", r("<body><p>a</p></body>", n)))]
#[case("Tildes in text", |n| p(&(r("~<!---->", n) + &r("~", n) + "a" + &r("- ", n))))]
#[case("Contents of stripped tags", |n| format!("<div>{}</div>", r("<style><</style>", n)))]
#[case("Runs of emphasis broken up by removed ones", |n| p(&r("<strong>a</strong><b>b</b><strong></strong>", n)))]
#[case("Code in emphasis removed from a run", |n| p(&r("<strong>a</strong><b><code>x</code></b>", n)))]
#[case("Whitespace in a preserved comment", |n| p(&format!("a<!--{}x-->", r(" ", n))))]
#[case("Backslashes before a pipe in a table cell, without the PCRE JIT", |n| format!("<table><tr><td>{}x|</td></tr></table>", r("\\", n)))]
#[case("Breaks in emphasis", |n| p(&format!("<b>{}b</b>", r("a<br><br>", n))))]
#[case("Breaks in emphasis, each inside of a stripped tag", |n| p(&format!("<b>a{}b</b>", r("<span><br><br></span>", n))))]
#[case("Breaks in emphasis, each inside of a removed node", |n| p(&format!("<b>{}{}</b>", r("x", 20 * n), r("<span><br></span>", n))))]
#[case("Breaks in emphasis after empty siblings at every level", |n| {
    let content = nest(&(r("<span></span>", 99) + "<span>"), "<br><br>a", "</span>", 200);
    r(&p(&format!("<b>{content}</b>")), n / 200)
})]
#[case("Removed code spans", |n| p(&r("<b><code>x</code></b>", n)))]
#[case("Comments in captions", |n| format!("<table>{}<tr><td>a</td></tr></table>", r("<caption><!--x--></caption>", n)))]
#[case("Empty paragraphs at every level of stripped tags", |n| levels("<p></p>", "<section>", "</section>", n))]
#[case("Empty lists at every level", |n| levels("<ul><p></p></ul>", "<div>", "</div>", n))]
#[case("Empty lists at every level of a list item", |n| format!("<ul><li>{}</li></ul>", levels("<ul><p></p></ul>", "<div>", "</div>", n)))]
#[case("Empty lists after a large sibling in a list item", |n| format!("<ul><li><b>{}</b><div>{}</div></li></ul>", r("<br>", 4 * n), r("<ul><p></p></ul>", n)))]
#[case("Whitespace between list items", |n| format!("<ol><li>a</li>{}{}</ol>", r(" <!---->", n), r("<li></li> <!---->", n)))]
#[case("Breaks at the end of emphasis, without the PCRE JIT", |n| p(&format!("<b>a{}</b>", r("<br> ", n))))]
#[case("Nested headings", |n| r(&nest("<h1>", "a", "</h1>", 200), n / 200))]
#[case("Long text in nested headings", |n| nest("<h1>", &r("a", 5 * n), "</h1>", 200))]
#[case("Headings nested through table cells", |n| r(&nest("<h1><td>", "a", "</td></h1>", 100), n / 200))]
#[case("Lines in nested blockquotes", |n| nest("<blockquote>", &format!("<pre>a{}b</pre>", r("\n", n)), "</blockquote>", 240))]
#[case("Lines in nested blockquotes, without the PCRE JIT", |n| nest("<blockquote>", &(r("a<br>", n) + "b"), "</blockquote>", 240))]
#[case("Lines in nested lists", |n| nest("<ul><li>", &(r("a<br>", n) + "b"), "</li></ul>", 120))]
#[case("Lines in nested lists with long markers", |n| nest("<ol start=\"999999999\"><li>a", &format!("<pre>a{}b</pre>", r("\n", n)), "</li></ol>", 120))]
#[case("No-break spaces at the end of nested blockquotes", |n| nest("<blockquote>", &format!("a{}", r("\u{A0}", n)), "</blockquote>", 240))]
fn pathological_case(#[case] name: &str, #[case] input: fn(usize) -> String) {
    let data: Json = serde_json::from_str(include_str!("data/pathological.json")).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(34, cases.len());
    let case = cases.iter().find(|c| c["name"] == name).unwrap();
    let html = input(usize::try_from(case["size"].as_u64().unwrap()).unwrap());
    assert_eq!(case["html"], sha1(html.as_bytes()), "the HTML is PHP's");

    let mut options = PhpArray::new();
    for (key, value) in case["options"].as_object().unwrap() {
        let value = value
            .as_str()
            .map_or_else(|| Value::Bool(value.as_bool().unwrap()), Value::from);
        options.insert(key.as_str(), value);
    }
    let mut converter = HtmlConverter::new(&options);
    if case["table"] == true {
        converter.add_table_converter();
    }
    let start = Instant::now();
    let markdown = converter.convert(html.as_bytes()).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(case["markdown"], sha1(&markdown));
    assert!(elapsed.as_secs() < 30, "{elapsed:?}");
}
