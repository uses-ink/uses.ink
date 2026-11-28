//! Reads variables as text, numbers and typed values, naming the one that failed.

use std::error::Error;
use std::str::FromStr;

use crate::api::{Unready, Vars};

/// Reads the variables of a Worker.
pub(crate) struct Reading<'a, V>(pub(crate) &'a V);

impl<V: Vars> Reading<'_, V> {
    /// The text of `name`, which must be set.
    pub(crate) fn text(&self, name: &'static str) -> Result<String, Unready> {
        self.0.var(name).ok_or(Unready::Missing { name })
    }

    /// The text of `name`, or none when it is not set or is empty.
    pub(crate) fn optional(&self, name: &'static str) -> Option<String> {
        self.0.var(name).map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
    }

    /// The number in `name`, or none when it is not set.
    pub(crate) fn number(&self, name: &'static str) -> Result<Option<u64>, Unready> {
        self.0.var(name).map(|text| text.trim().parse::<u64>().map_err(Unready::invalid(name))).transpose()
    }

    /// The value `name` spells, or none when it is not set.
    pub(crate) fn parsed<T>(&self, name: &'static str) -> Result<Option<T>, Unready>
    where
        T: FromStr,
        T::Err: Error + Send + Sync + 'static,
    {
        self.optional(name).map(|text| text.parse::<T>().map_err(Unready::invalid(name))).transpose()
    }
}
