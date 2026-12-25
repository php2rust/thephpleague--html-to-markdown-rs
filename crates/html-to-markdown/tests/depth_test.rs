//! `HtmlConverter::convert()` of deeply nested HTML, against PHP
//! (`data/depth.json`, `oracle/recorders/html_to_markdown_depth.php`):
//! libxml 2.9.14 refuses an element below more than 256 open elements, so
//! the Markdown of 100,000 open elements is the Markdown of 256. The
//! conversion runs on the stack of a request's thread (2 MiB): the tree
//! is never deeper than libxml makes it.
//!
//! Upstream: none

use std::thread;

use php2rs_compatibility_tools::value::PhpArray;
use php2rs_thephpleague_html_to_markdown::HtmlConverter;
use serde_json::Value as Json;

use crate::{bytes, error_text};

/// The stack of a thread that Rust starts with no size given.
const THREAD_STACK: usize = 2 * 1024 * 1024;

fn data() -> Json {
    serde_json::from_str(include_str!("data/depth.json")).unwrap()
}

/// `str_repeat($open, $count) . $inside . str_repeat($close, $count)`.
fn document(case: &Json) -> Vec<u8> {
    let text = |key: &str| case[key].as_str().unwrap();
    let count = usize::try_from(case["count"].as_u64().unwrap()).unwrap();
    let mut html = text("open").repeat(count);
    html.push_str(text("inside"));
    html.push_str(&text("close").repeat(count));
    html.into_bytes()
}

/// The cases that differ from PHP, as "name count: what differs".
fn differences(data: &Json) -> Vec<String> {
    let mut failures = Vec::new();
    for case in data["cases"].as_array().unwrap() {
        let expected = bytes(&case["markdown"]);
        let got = match HtmlConverter::new(&PhpArray::new()).convert(&document(case)) {
            Ok(markdown) => markdown,
            Err(e) => error_text(&e).into_bytes(),
        };
        if got != expected {
            failures.push(format!(
                "{} {}: {} bytes expected, {} bytes got",
                case["name"].as_str().unwrap(),
                case["count"],
                expected.len(),
                got.len()
            ));
        }
    }
    failures
}

#[test]
fn deeply_nested_html_gives_the_markdown_of_php() {
    let handle = thread::Builder::new()
        .stack_size(THREAD_STACK)
        .spawn(|| differences(&data()))
        .unwrap();
    assert_eq!(Vec::<String>::new(), handle.join().unwrap());
}

#[test]
fn the_recording_is_from_libxml_2_9_14_and_has_every_depth() {
    let data = data();
    assert_eq!("2.9.14", data["libxml"].as_str().unwrap());
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(63, cases.len());
    assert_eq!(9, cases.iter().filter(|c| c["count"] == 100_000).count());
}
