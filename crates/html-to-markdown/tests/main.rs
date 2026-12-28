//! The integration tests, one binary (Cargo.toml `autotests = false`);
//! the shared helpers are here.
//!
//! Upstream: none

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    non_snake_case,
    reason = "test code; a panic is a test failure"
)]

mod bin_test;
mod coerce_test;
mod custom_converter_test;
mod depth_test;
mod email_test;
mod environment_test;
mod html_converter_test;
mod pathological_test;

use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Thrown, Value, base64};
use serde_json::Value as Json;

/// The recorded vectors (`oracle/recorders/html_to_markdown.php`).
fn data() -> Json {
    serde_json::from_str(include_str!("data/html_to_markdown.json")).unwrap()
}

/// A base64 string of the recording.
fn bytes(json: &Json) -> Vec<u8> {
    base64::decode(json.as_str().expect("base64").as_bytes())
}

/// The recorder's `typed()` tree as a value.
fn value(json: &Json) -> Value {
    match json[0].as_str().unwrap() {
        "n" => Value::Null,
        "b" => Value::Bool(json[1].as_bool().unwrap()),
        "i" => Value::Int(json[1].as_i64().unwrap()),
        "f" => Value::Float(json[1].as_str().unwrap().parse().unwrap()),
        "s" => Value::String(PhpString::from(bytes(&json[1]))),
        "a" => {
            let mut array = PhpArray::new();
            for pair in json[1].as_array().unwrap() {
                let key = match &pair[0] {
                    Json::Number(n) => Key::Int(n.as_i64().unwrap()),
                    other => Key::Str(PhpString::from(bytes(&other[1]))),
                };
                array.insert(key, value(&pair[1]));
            }
            Value::Array(array)
        }
        tag => panic!("no value for {tag}"),
    }
}

/// The recorded options array.
fn array(json: &Json) -> PhpArray {
    match value(json) {
        Value::Array(a) => a,
        _ => PhpArray::new(),
    }
}

/// "Class: message".
fn error_text(e: &Thrown) -> String {
    format!(
        "{}: {}",
        e.class,
        String::from_utf8_lossy(e.message.as_bytes())
    )
}
