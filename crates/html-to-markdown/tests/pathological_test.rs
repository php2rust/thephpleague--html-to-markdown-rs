//! The cases of tests/pathological/test.php of league/html-to-markdown
//! 5.4.0: HTML whose conversion once took time or memory out of proportion to
//! its size. Each runs at the second of its three sizes; the Markdown is the
//! one of PHP (`data/pathological.json`,
//! `oracle/recorders/html_to_markdown_pathological.php`).
//!
//! Upstream: league/html-to-markdown tests/pathological/test.php

use std::sync::{Arc, Mutex};
use std::time::Instant;

use php2rs_compatibility_tools::hash::{self, Output};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use php2rs_thephpleague_html_to_markdown::{
    BuiltInConverter, Conversion, ConverterInterface, ElementInterface, HtmlConverter,
};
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

/// A link.
fn a(content: &str) -> String {
    format!("<a href=\"u\">{content}</a>")
}

fn table(rows: &str) -> String {
    format!("<table>{rows}</table>")
}

/// 200 levels, each with `$n` empty elements before it.
fn levels(empty: &str, open: &str, close: &str, n: usize) -> String {
    nest(&(r(empty, n) + open), "", close, 200)
}

/// The elements at the ends of a binary tree of tags with at least `$n`.
fn tree(element: &str, n: usize) -> String {
    let mut tree = element.to_owned();
    let mut i = 1;
    while i < n {
        tree = format!("<u>{tree}</u><u>{tree}</u>");
        i *= 2;
    }
    tree
}

/// A converter of one's own around that of the package for code.
struct WrappedCode;

impl ConverterInterface for WrappedCode {
    fn convert(&mut self, _: &dyn ElementInterface) -> Result<String, Thrown> {
        panic!("convert_extending() is there to call")
    }

    fn convert_extending(&mut self, _: &dyn ElementInterface) -> Result<Conversion, Thrown> {
        Ok(Conversion::Parent(Box::new(Ok)))
    }

    fn get_supported_tags(&self) -> Vec<String> {
        vec!["code".to_owned()]
    }

    fn extends(&self) -> Option<BuiltInConverter> {
        Some(BuiltInConverter::Code)
    }
}

#[expect(
    clippy::disallowed_types,
    reason = "the environment shares a converter, as in PHP"
)]
fn add_wrapped_code(converter: &mut HtmlConverter) {
    let shared: Arc<Mutex<dyn ConverterInterface>> = Arc::new(Mutex::new(WrappedCode));
    converter.add_converter(&shared).unwrap();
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
#[case("Slashes in the URL of a link", |n| {
    let url = format!("https://example.com{}", r("/a", n));
    p(&format!("<a href=\"{url}\">{url}</a>"))
})]
#[case("Exclamation marks before links inside of raw HTML", |n| format!("<div>{}</div>", r("\\<i></i>!<a href=\"https://example.com/\">https://example.com/</a>", n)))]
#[case("Tables inside of nested tables", |n| r("<table>", 150) + &r("<table><span></span></table>", n))]
#[case("Line separators in a style", |n| p(&format!("a <style>{}</style>", r("\u{2028}", n))))]
#[case("Exclamation marks before links, each inside of a removed node", |n| p(&r("<span>!<a href=\"u\">x</a></span>", n)))]
#[case("Exclamation marks before links, each at the start of a stripped tag after whitespace", |n| format!("<div>{}</div>", r("<i> </i><span>!<a href=\"u\">x</a></span>", n)))]
#[case("Stripped placeholder links inside of removed elements", |n| p(&r("<span><a><h3></h3><code>x</code></a></span>", n)))]
#[case("Dashes on a line of their own inside of nested tags", |n| r("<span>", 200) + "a<br>" + &r("<b></b>:", n) + &r("<br>-<u></u>-", n))]
#[case("Removed elements after a large sibling", |n| format!("<div>{}{}</div>", r("x", 100 * n), tree("<s><code>x</code>\n:<hr></s>", n)))]
#[case("Empty lists after a large sibling and other empty lists", |n| format!("<ul><li>{} {}</li></ul>", r("x", 100 * n), tree("<ul><b></b></ul>", n)))]
#[case("Code after more than one of the same large sibling", |n| {
    let mut tree = "<noembed><u></u><code>a</code></noembed>".to_owned();
    while tree.len() < 2 * n {
        tree = format!("<noembed>{tree}{tree}<u></u></noembed>");
    }
    format!("<div>{}{tree}", r(&format!("<u>{}", r("\\", n)), 2))
})]
#[case("Nested code after a URL", |n| "http://".to_owned() + &nest("<code>", "&lt;b&gt;", "</code>", n))]
#[case("Nested code with text at each level", |n| nest("a<code>", "b", "</code>", n))]
#[case("Runs of backticks of many different lengths in code", |n| {
    let mut code = r("` ", n / 4);
    for i in (1..).take_while(|i| i * i < n) {
        code += " ";
        code += &r("`", i);
    }
    format!("<code>{code}</code>")
})]
#[case("Empty lists after a large sibling which grows when escaped", |n: usize| format!("<ul><li>{} {}</li></ul>", r("~", 4 * n), tree("<ul><b></b></ul>", n.div_ceil(180))))]
#[case("Comments in captions after a large sibling", |n| format!("<div>{}\\<b></b>\\{}</div>", r("x", 100 * n), tree("<caption><!--x--></caption>", n)))]
#[case("Tags at the start of lines", |n| p(&(r("<br><label>a</label><b></b>", n) + "<code>x</code>")))]
#[case("Kept blocks before other content", |n| r("<div>a</div> <!-- b --><x-y>c</x-y>", n) + &format!("<div>{}</div><code>f</code>", r("<div>d</div>e", n)))]
#[case("Blocks in the text of a link", |n| a(&r("<h1>a</h1><p>b</p>- c<br><br>", n)))]
#[case("Line breaks at the edges of links", |n| {
    let links = r("<a href=\"u\"><br>a<br></a> <a href=\"u\"><br></a><i><br></i>", n);
    format!("<b>{links}{}</b>", a(&(r("<br> ", n) + "a" + &r(" <br>", n))))
})]
#[case("Empty tags around links with line breaks", |n| {
    let empty = r("<b><i> </i></b><!-- a -->", n);
    let links = r(&a("<br>a<br>"), n);
    p(&nest("<span>", &format!("{empty}{links}{empty}"), "</span>", 50))
})]
#[case("Preserved line breaks in a table cell", |n| table(&format!("<tr><td>{0}{1}{0}</td></tr>", r("<br>", n), r("a<br> <b><br></b><h1>b<br></h1>", n))))]
#[case("Table cells with a rowspan above empty rows", |n| table(&format!("<tr>{}</tr>{}", r("<td rowspan=\"65534\">a</td>", n), r("<tr></tr>", n))))]
#[case("Table cells with a rowspan and colspan", |n| table(&r("<tr><td rowspan=\"0\" colspan=\"1000\">a</td><td colspan=\"9\" rowspan=\"0\">b</td></tr>", n)))]
#[case("Code after tildes and emphasis", |n| p(&("~a <b>b</b> ".to_owned() + &r("<a href=\"u_~\"><code>``</code></a>~<code>~*</code> ", n))))]
#[case("Paragraphs with tildes inside of nested tags", |n| nest("<section>", &r("<b></b><p>~a <i>b</i></p>", n), "</section>", 200))]
#[case("Underscores and URLs in text", |n| p(&r("a_<!---->", n)) + &p(&("_".to_owned() + &r("www.", n))))]
#[case("Brackets in the text of a link", |n| p(&a(&(r("[a](b)![<b>]</b>", n) + &r("[", n)))))]
#[case("Unpaired brackets and code in links", |n| p(&a(&format!("{}{}<code>{}</code>", r("[", n), r("<b>]</b><code>[</code><i>[1]</i>", n), r("[]", n)))))]
#[case("Links after a URL", |n| p(&("https://a.b/".to_owned() + &r("<a href=\"c_d\">e</a>", n))))]
#[case("List items after an empty one and a tilde", |n| format!("<ol><li></li><li>~a</li>{}</ol>", r("<li><code>~</code><p>b</p></li>", n)))]
#[case("Breaks in a heading", |n| format!("<h3>{}b</h3>", r("<br>", n)))]
#[case("Long text in nested deletions", |n| p(&nest("<del>", &r("a<!---->", n), "</del>", 200)))]
#[case("Underscores in one long URL", |n| p(&("https://example.com/".to_owned() + &r("a_b_", n) + &r("a@", n))))]
#[case("URLs in a row without a tilde", |n| p(&(r("(http://a", n) + " ~")))]
#[case("Deletions around empty paragraphs", |n| format!("<del>{}<p>a</p></del>", r("<p></p>", n)))]
#[case("Lines which almost have nothing but a fence on them in a code block", |n| format!("<pre>{0}{1}```{1}x</pre>", r("  ```  x\n", n / 8), r(" ", n)))]
#[case("Lists with their own numbers", |n| r("<ol reversed><li>a</li></ol>", n) + &format!("<ol>{}</ol>", r("<li value=\"5\">a</li>", n)))]
#[case("Code elements in a pre with a custom converter for them", |n| format!("<pre>{}</pre>", r("<code>a</code>", n)))]
#[case("Text after a long run of breaks following a stripped block", |n| {
    let breaks = r(&format!("<span>{}</span>", r("<br>", n / 6)), 90);
    let texts = r(&format!("<u>{}</u>", r("<u> </u>", 30)), n / 120);
    format!("<section>a</section>{breaks}<section>{}</section>", r(&format!("<u>{texts}</u>"), 16))
})]
fn pathological_case(#[case] name: &str, #[case] input: fn(usize) -> String) {
    let data: Json = serde_json::from_str(include_str!("data/pathological.json")).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(74, cases.len());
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
    match case["extension"].as_str() {
        Some("table") => converter.add_table_converter(),
        Some("strikethrough") => {
            converter.add_built_in_converter(BuiltInConverter::Strikethrough);
        }
        Some("wrapped-code") => {
            add_wrapped_code(&mut converter);
        }
        extension => assert_eq!(None, extension),
    }
    let start = Instant::now();
    let markdown = converter.convert(html.as_bytes()).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(case["markdown"], sha1(&markdown));
    assert!(elapsed.as_secs() < 30, "{elapsed:?}");
}
