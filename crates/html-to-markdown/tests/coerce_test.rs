//! tests/CoerceTest.php of league/html-to-markdown 5.2.7. Names and
//! assertions are PHPUnit's; the test's own object (`__toString()` gives
//! "some object") is a `StringableObject` here, and the `STDOUT`
//! case needs a stream resource, which this port's values do not open.
//!
//! Upstream: league/html-to-markdown tests/CoerceTest.php

#[expect(
    clippy::disallowed_types,
    reason = "the compatibility tools' Object is Arc<dyn PhpObject>: PHP object handles are shared"
)]
use std::sync::Arc;

use php2rs_compatibility_tools::value::object::{StdClass, StringableObject};
use php2rs_compatibility_tools::value::{PhpArray, Value};
use php2rs_thephpleague_html_to_markdown::coerce_to_string;

use crate::error_text;

#[test]
fn testToString() {
    let cases = [
        (Value::from("foo"), "foo"),
        (Value::Int(1), "1"),
        (Value::Float(1.1), "1.1"),
        (Value::Bool(true), "1"),
        (Value::Bool(false), ""),
        (Value::Null, ""),
        (
            StringableObject::object("Stringable@anonymous", "some object"),
            "some object",
        ),
    ];
    for (val, expected) in cases {
        assert_eq!(expected, coerce_to_string(&val).unwrap());
    }
}

#[test]
#[expect(
    clippy::disallowed_types,
    reason = "the compatibility tools' Object is Arc<dyn PhpObject>: PHP object handles are shared"
)]
fn testToStringThrowsOnUncoercableValue() {
    let object = Value::Object(Arc::new(StdClass::from_array(PhpArray::new())));
    for val in [object, Value::Array(PhpArray::new())] {
        let error = coerce_to_string(&val).unwrap_err();

        assert_eq!(
            "InvalidArgumentException: Cannot coerce this value to string",
            error_text(&error)
        );
    }
}
