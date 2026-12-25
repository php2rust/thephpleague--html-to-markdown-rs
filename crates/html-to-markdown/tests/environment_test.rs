//! tests/EnvironmentTest.php of league/html-to-markdown 5.2.7, and the
//! conversions with other environments and options that
//! `oracle/recorders/html_to_markdown_environment.php` recorded from PHP
//! (`data/environment.json`).
//!
//! Upstream: league/html-to-markdown tests/EnvironmentTest.php

use std::sync::mpsc;

use php2rs_compatibility_tools::value::error_handler::{
    E_USER_DEPRECATED, Handler, restore_error_handler, set_error_handler,
};
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_thephpleague_html_to_markdown::{
    BuiltInConverter, Converter, Environment, HtmlConverter,
};
use serde_json::Value as Json;

use crate::{array, bytes, error_text};

#[test]
fn testCreation() {
    let environment = Environment::create_default_environment(&PhpArray::new());
    assert!(matches!(
        environment.get_converter_by_tag("h3"),
        Converter::BuiltIn(BuiltInConverter::Header)
    ));
    assert!(matches!(
        environment.get_converter_by_tag("img"),
        Converter::BuiltIn(BuiltInConverter::Image)
    ));
}

fn built_in(name: &str) -> BuiltInConverter {
    match name {
        "Blockquote" => BuiltInConverter::Blockquote,
        "Code" => BuiltInConverter::Code,
        "Comment" => BuiltInConverter::Comment,
        "Default" => BuiltInConverter::Default,
        "Div" => BuiltInConverter::Div,
        "Emphasis" => BuiltInConverter::Emphasis,
        "HardBreak" => BuiltInConverter::HardBreak,
        "Header" => BuiltInConverter::Header,
        "HorizontalRule" => BuiltInConverter::HorizontalRule,
        "Image" => BuiltInConverter::Image,
        "Link" => BuiltInConverter::Link,
        "ListBlock" => BuiltInConverter::ListBlock,
        "ListItem" => BuiltInConverter::ListItem,
        "Paragraph" => BuiltInConverter::Paragraph,
        "Preformatted" => BuiltInConverter::Preformatted,
        "Table" => BuiltInConverter::Table,
        "Text" => BuiltInConverter::Text,
        name => panic!("no converter {name}"),
    }
}

fn converter(case: &Json) -> HtmlConverter {
    let options = array(&case["options"]);
    let mut environment = match case["environment"].as_str().unwrap() {
        "empty" => Environment::new(&options),
        "default" => Environment::create_default_environment(&options),
        "options" => HtmlConverter::new(&options).environment().clone(),
        name => panic!("no environment {name}"),
    };
    for name in case["converters"].as_array().unwrap() {
        environment.add_built_in_converter(built_in(name.as_str().unwrap()));
    }
    let more = array(&case["more"]);
    match case["change"].as_str().unwrap() {
        "none" => {}
        "merge" => environment.config_mut().merge(&more),
        "replace" => environment.config_mut().replace(&more),
        "setOptions" => {
            let mut converter = HtmlConverter::with_environment(environment);
            converter.set_options(&more);
            return converter;
        }
        name => panic!("no change {name}"),
    }
    HtmlConverter::with_environment(environment)
}

#[test]
fn environments() {
    let data: Json = serde_json::from_str(include_str!("data/environment.json")).unwrap();
    let html: Vec<Vec<u8>> = data["html"].as_array().unwrap().iter().map(bytes).collect();
    let mut failures = Vec::new();
    for case in data["cases"].as_array().unwrap() {
        let (sender, deprecations) = mpsc::channel();
        set_error_handler(
            Some(Handler::new(move |error| {
                sender.send(error.message.to_string()).unwrap();
                Ok(true)
            })),
            E_USER_DEPRECATED,
        );
        let mut converter = converter(case);
        restore_error_handler();
        let expected: Vec<&str> = case["deprecations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message.as_str().unwrap())
            .collect();
        assert_eq!(
            expected,
            deprecations.try_iter().collect::<Vec<_>>(),
            "{}",
            case["name"]
        );
        assert_eq!(
            array(&case["config"]).len(),
            converter.config().options().len(),
            "{}",
            case["name"]
        );
        for (html, expected) in html.iter().zip(case["output"].as_array().unwrap()) {
            let got = converter
                .convert(html)
                .unwrap_or_else(|e| error_text(&e).into_bytes());
            let expected = bytes(expected);
            if expected != got {
                failures.push(format!(
                    "{} {:?}\n  PHP:  {:?}\n  Rust: {:?}",
                    case["name"],
                    String::from_utf8_lossy(html),
                    String::from_utf8_lossy(&expected),
                    String::from_utf8_lossy(&got)
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_null_option_is_the_default() {
    let mut environment = Environment::new(&PhpArray::new());
    environment.config_mut().set_option("a", Value::Null);
    let got = environment.config().get_option("a", Value::Int(1));
    assert!(matches!(got, Value::Int(1)));
}
