use core::fmt;
use std::array;
use std::hash::{Hash, Hasher};

/// A concatenation of multiple borrowed strings with fixed size storage.
#[derive(Clone, Copy)]
pub struct Concat<'a, const N: usize> {
    storage: [&'a str; N],
}

impl<const N: usize> Default for Concat<'_, N> {
    #[inline]
    fn default() -> Self {
        Self { storage: [""; N] }
    }
}

impl<'a, const N: usize> Concat<'a, N> {
    /// Concatenate the given strings.
    ///
    /// Passing more than `N` strings is a compile error.
    pub fn new<const M: usize>(strings: [&'a str; M]) -> Self {
        const { assert!(M <= N, "More strings than there is storage for") };

        let mut this = Self::default();

        for (to, string) in this.storage.iter_mut().zip(strings) {
            *to = string;
        }

        this
    }

    /// Iterate over characters in the composite word.
    pub fn chars(&self) -> impl Iterator<Item = char> + '_ {
        self.storage.iter().flat_map(|s| s.chars())
    }

    /// Test if concat is empty.
    pub fn is_empty(&self) -> bool {
        self.storage.iter().all(|s| s.is_empty())
    }
}

impl<'a, const A: usize, const B: usize> PartialEq<Concat<'a, A>> for Concat<'_, B> {
    fn eq(&self, other: &Concat<'a, A>) -> bool {
        let a = self.chars();
        let b = other.chars();
        a.eq(b)
    }
}

impl<const N: usize> Eq for Concat<'_, N> {}

impl<const N: usize> Hash for Concat<'_, N> {
    fn hash<H>(&self, state: &mut H)
    where
        H: Hasher,
    {
        for c in self.chars() {
            c.hash(state);
        }
    }
}

impl<const N: usize> fmt::Display for Concat<'_, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for string in &self.storage {
            string.fmt(f)?;
        }

        Ok(())
    }
}

impl<const N: usize> fmt::Debug for Concat<'_, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for string in &self.storage {
            string.fmt(f)?;
        }

        Ok(())
    }
}

impl<'a, const N: usize> IntoIterator for Concat<'a, N> {
    type Item = &'a str;
    type IntoIter = array::IntoIter<&'a str, N>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.storage.into_iter()
    }
}
