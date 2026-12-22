use std::cmp::Ordering;
use std::iter::Sum;

use musli::{Decode, Encode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Encode, Decode)]
pub enum Key {
    Phrase(u64),
    Name(u64),
    Kanji(u32),
}

/// How well an entry matches, where a larger weight is a better match.
///
/// Sort by [`Reverse`][std::cmp::Reverse] to get the best match first.
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct Weight(f32);

impl Weight {
    /// Construct a new weight.
    pub fn new(weight: f32) -> Self {
        Self(weight)
    }

    /// Boost the weight with the given factor.
    pub fn boost(self, factor: f32) -> Self {
        Self(self.0 * factor)
    }

    /// The better of two weights.
    pub fn best(self, other: Self) -> Self {
        self.max(other)
    }
}

impl Sum for Weight {
    fn sum<I>(iter: I) -> Self
    where
        I: Iterator<Item = Self>,
    {
        Self(iter.map(|weight| weight.0).sum())
    }
}

impl PartialEq for Weight {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Weight {}

impl PartialOrd for Weight {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Weight {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}
