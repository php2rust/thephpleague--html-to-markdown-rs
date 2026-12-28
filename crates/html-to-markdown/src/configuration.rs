//! The options: `Configuration`, its defaults and `Coerce`.
//!
//! Upstream: league/html-to-markdown src/Configuration.php src/Coerce.php src/HtmlConverter.php

use php_value::{Key, PhpArray, PhpString, Thrown, Value, ops};

/// `HtmlConverter`'s default options, in PHP's order.
fn defaults() -> PhpArray {
    let mut options = PhpArray::new();
    let string = |s: &str| Value::String(PhpString::from(s));
    options.insert("header_style", string("setext"));
    options.insert("suppress_errors", Value::Bool(true));
    options.insert("strip_tags", Value::Bool(false));
    options.insert("strip_placeholder_links", Value::Bool(false));
    options.insert("bold_style", string("**"));
    options.insert("italic_style", string("*"));
    options.insert("remove_nodes", string(""));
    options.insert("hard_break", Value::Bool(false));
    options.insert("list_item_style", string("-"));
    options.insert("preserve_comments", Value::Bool(false));
    options.insert("use_autolinks", Value::Bool(true));
    options.insert("table_pipe_escape", string("\\|"));
    options.insert("table_caption_side", string("top"));
    options
}

/// `array_replace_recursive($base, $replacements)`.
fn replace_recursive(base: &mut PhpArray, replacements: &PhpArray) {
    for (key, value) in replacements.iter() {
        match (base.get_mut(key), value) {
            (Some(Value::Array(inner)), Value::Array(more)) => replace_recursive(inner, more),
            _ => base.insert(key.clone(), value.clone()),
        }
    }
}

/// `Configuration`: the options.
#[derive(Debug, Clone)]
pub struct Configuration {
    config: PhpArray,
}

impl Configuration {
    /// `new Configuration($config)`.
    pub(crate) fn new(options: &PhpArray) -> Self {
        Self {
            config: options.clone(),
        }
    }

    /// The defaults with these options over them.
    pub(crate) fn with_defaults(options: &PhpArray) -> Self {
        let mut config = defaults();
        replace_recursive(&mut config, options);
        Self { config }
    }

    /// `getOption($key, $default)`: the option, or `$default` when it is
    /// not set or null.
    #[must_use]
    pub fn get_option(&self, key: &str, default: Value) -> Value {
        match self.config.get(&Key::from(key)) {
            Some(Value::Null) | None => default,
            Some(value) => value.clone(),
        }
    }

    /// `setOption($key, $value)`.
    pub fn set_option(&mut self, key: &str, value: Value) {
        self.config.insert(key, value);
    }

    pub(crate) fn truthy(&self, key: &str) -> bool {
        self.config
            .get(&Key::from(key))
            .is_some_and(Value::is_truthy)
    }

    /// `getOption($key, $default) === $expected`.
    pub(crate) fn is(&self, key: &str, default: &str, expected: &str) -> bool {
        matches!(self.get_option(key, Value::from(default)), Value::String(s) if s.as_bytes() == expected.as_bytes())
    }

    /// `Coerce::toString()` of the option.
    pub(crate) fn string(&self, key: &str, default: &str) -> Result<String, Thrown> {
        coerce_to_string(&self.get_option(key, Value::from(default)))
    }
}

/// `Coerce::toString()`.
///
/// # Errors
///
/// An `InvalidArgumentException` for an array or an object without
/// `__toString()`.
pub fn coerce_to_string(value: &Value) -> Result<String, Thrown> {
    let bytes = match value {
        Value::Array(_) | Value::Resource(_) => None,
        Value::Object(o) if !o.is_stringable() => None,
        other => Some(ops::to_string(other)?),
    };
    bytes
        .map(|s| String::from_utf8_lossy(s.as_bytes()).into_owned())
        .ok_or_else(|| {
            Thrown::new(
                "InvalidArgumentException",
                "Cannot coerce this value to string",
                0,
            )
        })
}
