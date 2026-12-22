use std::collections::{btree_map, BTreeMap};

use musli_zerocopy::{Error, OwnedBuf, Ref};

/// Index a collection of strings, re-using storage for any subsequent
/// sub-strings which are already registered.
///
/// This achieves optimal string-reuse only if a collection of strings are
/// provided in descending byte sorted order.
///
/// Since strings are compared lexicographically by their byte order by default,
/// all you need to do is reverse sort a collection of strings:
///
/// ```
/// let mut strings: Vec<&str> = Vec::new();
/// strings.sort_by(|a, b| a.cmp(b).reverse());
/// ```
pub struct StringIndexer<'a> {
    existing: BTreeMap<&'a str, usize>,
    reuse: usize,
    total: usize,
}

impl<'a> StringIndexer<'a> {
    pub fn new() -> Self {
        Self {
            existing: BTreeMap::new(),
            reuse: 0,
            total: 0,
        }
    }

    /// Get the number of re-used strings in the collection.
    pub fn reuse(&self) -> usize {
        self.reuse
    }

    /// Get the number of total strings in the collection.
    pub fn total(&self) -> usize {
        self.total
    }

    /// Find the offset of a stored string which starts with the input.
    fn find(&self, input: &str) -> Option<usize> {
        let (&key, &offset) = self.existing.range(input..).next()?;
        key.starts_with(input).then_some(offset)
    }

    /// Store the given string while possibly re-using storage for it, returning
    /// the string reference it belongs to.
    pub(crate) fn store(&mut self, buf: &mut OwnedBuf, input: &'a str) -> Result<Ref<str>, Error> {
        self.total = self.total.saturating_add(1);

        if let Some(offset) = self.find(input) {
            self.reuse = self.reuse.saturating_add(1);
            return Ok(Ref::try_with_metadata(offset, input.len())?);
        }

        let r = buf.store_unsized(input)?;
        let start = r.offset();

        if let btree_map::Entry::Vacant(e) = self.existing.entry(input) {
            e.insert(start);
        }

        let mut it = input.char_indices();

        while it.next().is_some() {
            if self.find(it.as_str()).is_some() {
                continue;
            }

            let offset = start.saturating_add(it.offset());
            self.existing.insert(it.as_str(), offset);
        }

        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_storage() -> Result<(), Error> {
        let mut buf = OwnedBuf::new();
        let mut indexer = StringIndexer::new();

        let strings = ["食べる", "食べ", "食", "べる", "る", "ab", "a", "b", ""];

        for string in strings {
            let r = indexer.store(&mut buf, string)?;
            assert_eq!(buf.load(r)?, string);
        }

        assert_eq!(indexer.total(), 9);
        assert_eq!(indexer.reuse(), 7);
        Ok(())
    }
}
