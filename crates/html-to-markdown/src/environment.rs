//! `Environment`: the options, and the converter of each tag.
//!
//! PHP adds converter objects; the converters of the package are the values
//! of [`BuiltInConverter`] here, and one's own are [`SharedConverter`]s.
//!
//! Upstream: league/html-to-markdown src/Environment.php

use std::collections::BTreeMap;
use std::fmt;
#[expect(
    clippy::disallowed_types,
    reason = "the tags of a converter share it, as in PHP"
)]
use std::sync::Arc;

use php2rs_compatibility_tools::value::{PhpArray, Thrown};

use crate::configuration::Configuration;
use crate::converter::{BuiltInConverter, Converter};
use crate::interfaces::SharedConverter;
use crate::poisoned;

/// `DefaultConverter::DEFAULT_CONVERTER`.
const DEFAULT_CONVERTER: &str = "_default";

/// The converter of a tag.
#[derive(Clone)]
enum Entry {
    BuiltIn(BuiltInConverter),
    /// With the converter of the package which it extends.
    Added(SharedConverter, Option<BuiltInConverter>),
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuiltIn(converter) => converter.fmt(f),
            Self::Added(..) => f.write_str("Added"),
        }
    }
}

/// `Environment`.
#[derive(Debug, Clone)]
pub struct Environment {
    config: Configuration,
    converters: BTreeMap<String, Entry>,
}

impl Environment {
    /// `new Environment($config)`: only `DefaultConverter`, which keeps every
    /// element as HTML, and only these options, without the defaults that
    /// `new HtmlConverter($options)` has.
    #[must_use]
    pub fn new(config: &PhpArray) -> Self {
        Self::with_configuration(Configuration::new(config))
    }

    /// `Environment::createDefaultEnvironment($config)`: the converters of
    /// the package, other than `TableConverter`.
    #[must_use]
    pub fn create_default_environment(config: &PhpArray) -> Self {
        Self::default_with_configuration(Configuration::new(config))
    }

    pub(crate) fn default_with_configuration(config: Configuration) -> Self {
        let mut environment = Self::with_configuration(config);
        for converter in BuiltInConverter::DEFAULT_ENVIRONMENT {
            environment.add_built_in_converter(converter);
        }
        environment
    }

    fn with_configuration(config: Configuration) -> Self {
        let mut environment = Self {
            config,
            converters: BTreeMap::new(),
        };
        environment.add_built_in_converter(BuiltInConverter::Default);
        environment
    }

    /// `getConfig()`.
    #[must_use]
    pub const fn config(&self) -> &Configuration {
        &self.config
    }

    /// `getConfig()`, to change the options.
    pub const fn config_mut(&mut self) -> &mut Configuration {
        &mut self.config
    }

    /// `addConverter($converter)` with a converter of the package: it
    /// converts the tags it supports, in place of the converter they had.
    pub fn add_built_in_converter(&mut self, converter: BuiltInConverter) {
        for tag in converter.supported_tags() {
            self.converters
                .insert((*tag).to_owned(), Entry::BuiltIn(converter));
        }
    }

    /// `addConverter($converter)`: the converter gets the configuration if it
    /// is configuration-aware, then converts the tags it supports, in place
    /// of the converter they had.
    ///
    /// # Errors
    ///
    /// A converter whose lock is poisoned (a panic in an earlier call).
    #[expect(
        clippy::disallowed_types,
        reason = "each tag shares the converter object, as in PHP"
    )]
    pub fn add_converter(&mut self, converter: &SharedConverter) -> Result<(), Thrown> {
        let (tags, parent) = {
            let mut c = converter.lock().map_err(|_| poisoned())?;
            if let Some(aware) = c.as_configuration_aware() {
                aware.set_config(self.config.clone());
            }
            (c.get_supported_tags(), c.extends())
        };
        for tag in tags {
            self.converters
                .insert(tag, Entry::Added(Arc::clone(converter), parent));
        }
        Ok(())
    }

    /// `getConverterByTag($tag)`: the converter of the tag, or that of the
    /// tags which have none.
    #[must_use]
    pub fn get_converter_by_tag(&self, tag: &str) -> Converter<'_> {
        self.converters
            .get(tag)
            .or_else(|| self.converters.get(DEFAULT_CONVERTER))
            .map_or(
                Converter::BuiltIn(BuiltInConverter::Default),
                |entry| match entry {
                    Entry::BuiltIn(converter) => Converter::BuiltIn(*converter),
                    Entry::Added(converter, parent) => Converter::Added(converter, *parent),
                },
            )
    }
}
