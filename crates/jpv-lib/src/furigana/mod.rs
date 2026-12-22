#[cfg(test)]
mod tests;

use core::fmt;
use core::ops::Range;

use crate::kana::{is_hiragana, is_katakana};
use crate::morae;

/// A string pair.
#[derive(Debug)]
pub struct Pair<'a> {
    prefix: &'a str,
    suffix: &'a str,
}

impl<'a> Pair<'a> {
    const fn new(prefix: &'a str, suffix: &'a str) -> Self {
        Self { prefix, suffix }
    }
}

impl fmt::Display for Pair<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.prefix, self.suffix)
    }
}

impl PartialEq for Pair<'_> {
    fn eq(&self, other: &Self) -> bool {
        let mn = self.prefix.len().min(other.prefix.len());

        let (a_prefix, a) = self.prefix.split_at(mn);
        let (b_prefix, b) = other.prefix.split_at(mn);

        let (a, b, prefix) = if a.is_empty() {
            (self.suffix, other.suffix, b)
        } else {
            (other.suffix, self.suffix, a)
        };

        a_prefix == b_prefix && a.strip_prefix(prefix) == Some(b)
    }
}

impl Eq for Pair<'_> {}

impl<'a> IntoIterator for Pair<'a> {
    type Item = &'a str;
    type IntoIter = std::array::IntoIter<&'a str, 2>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        [self.prefix, self.suffix].into_iter()
    }
}

/// Text and its reading, which can be split into furigana groups.
#[derive(Clone, Copy)]
pub struct Furigana<'a> {
    kanji: &'a str,
    reading: &'a str,
    suffix: &'a str,
}

impl<'a> Furigana<'a> {
    /// Construct a new furigana wrapper based on an exact combo of kanji and
    /// reading.
    pub const fn new(kanji: &'a str, reading: &'a str, suffix: &'a str) -> Self {
        Self {
            kanji,
            reading,
            suffix,
        }
    }

    /// Construct an iterator over furigana groups.
    pub fn iter(&self) -> impl Iterator<Item = FuriganaGroup<'a>> {
        furigana(self.kanji, self.reading, self.suffix)
    }

    /// Access underlying kanji.
    pub fn kanji(&self) -> Pair<'a> {
        Pair::new(self.kanji, self.suffix)
    }

    /// Access underlying reading.
    pub fn reading(&self) -> Pair<'a> {
        Pair::new(self.reading, self.suffix)
    }
}

pub struct OwnedFurigana {
    kanji: String,
    reading: String,
    suffix: String,
}

impl OwnedFurigana {
    pub(crate) fn new<K, R, S>(kanji: K, reading: R, suffix: S) -> Self
    where
        K: IntoIterator,
        K::Item: AsRef<str>,
        R: IntoIterator,
        R::Item: AsRef<str>,
        S: IntoIterator,
        S::Item: AsRef<str>,
    {
        fn concat<I>(iter: I) -> String
        where
            I: IntoIterator,
            I::Item: AsRef<str>,
        {
            let mut s = String::new();

            for item in iter {
                s.push_str(item.as_ref());
            }

            s
        }

        Self {
            kanji: concat(kanji),
            reading: concat(reading),
            suffix: concat(suffix),
        }
    }

    /// Construct an iterator over furigana groups.
    pub fn iter(&self) -> impl Iterator<Item = FuriganaGroup<'_>> {
        furigana(&self.kanji, &self.reading, &self.suffix)
    }

    /// Access underlying kanji.
    pub fn kanji(&self) -> Pair<'_> {
        Pair::new(&self.kanji, &self.suffix)
    }

    /// Access underlying reading.
    pub fn reading(&self) -> Pair<'_> {
        Pair::new(&self.reading, &self.suffix)
    }

    /// Borrow owned furigana.
    pub fn borrow(&self) -> Furigana<'_> {
        Furigana::new(&self.kanji, &self.reading, &self.suffix)
    }
}

impl fmt::Display for Furigana<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for group in self.iter() {
            match group {
                FuriganaGroup::Kanji(kanji, kana) => {
                    write!(f, "{kanji}[{kana}]")?;
                }
                FuriganaGroup::Kana(kana) => {
                    write!(f, "{kana}")?;
                }
            }
        }

        Ok(())
    }
}

fn is_kana(c: char) -> bool {
    is_hiragana(c) || is_katakana(c)
}

/// Test for marks which lengthen or repeat the kana before them.
fn is_kana_mark(c: char) -> bool {
    matches!(c, 'ー' | 'ヽ' | 'ヾ' | 'ゝ' | 'ゞ')
}

/// A single furigana group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuriganaGroup<'a> {
    /// Kanji with associated kana, such as `私[わたし]`.
    Kanji(&'a str, &'a str),
    /// Literal kana, such as `する`.
    Kana(&'a str),
}

/// Partition a string by kanji and kana.
///
/// The produced iterator will yield the ranges for each kana group inside of a
/// string.
///
/// Marks such as `ー` are kana if the reading is written with them too.
/// Otherwise they have a reading of their own, like the `ゝ` in `すゝめ[すすめ]`.
fn groups<'a>(kanji: &'a str, reading: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let mut it = kanji.chars();
    let mut e = None;
    let mut len = kanji.len();

    core::iter::from_fn(move || loop {
        let Some(c) = it.next_back() else {
            return e.take().map(|s| 0..s);
        };

        let s = len;
        len -= c.len_utf8();

        if is_kana(c) || (is_kana_mark(c) && reading.contains(c)) {
            if e.is_none() {
                e = Some(s);
            }
        } else if let Some(e) = e.take() {
            return Some(s..e);
        }
    })
}

fn reverse_find<'a>(
    kanji: &'a str,
    reading: &'a str,
) -> impl Iterator<Item = (&'a str, usize, Range<usize>)> {
    use memchr::memmem::rfind_iter;

    let mut reading_len = reading.len();
    let mut kanji_len = kanji.len();

    groups(kanji, reading).flat_map(move |g| {
        let kana = kanji.get(g.clone())?;
        let kanji_count = kanji.get(g.end..kanji_len)?.chars().count();

        // The previous kana group, and the number of kanji following it.
        let head = kanji.get(..g.start)?;
        let previous = groups(head, reading).next().unwrap_or(0..0);
        let previous_kana = head.get(previous.clone())?;
        let previous_count = head.get(previous.end..)?.chars().count();

        reading_len = 'out: {
            let mut it = rfind_iter(reading.as_bytes().get(..reading_len)?, kana.as_bytes());

            // Special case: we're matching exact kana.
            if kanji_count == 0 {
                break 'out it.next()?;
            }

            let mut last = None;

            // Whether the last candidate leaves the previous kana to be found.
            let mut last_has_previous = false;

            // Find the largest group that doesn't violate the heuristics that
            // each kanji has at most two morae, and that what is before the
            // kana keeps its reading: the previous kana, and at least one
            // character for each kanji following it.
            for next in it {
                let group = reading.get(next..reading_len)?.strip_prefix(kana)?;
                let mut rest = reading.get(..next)?;
                let mut has_previous = false;

                if !previous_kana.is_empty() {
                    if let Some((_, after)) = rest.rsplit_once(previous_kana) {
                        rest = after;
                        has_previous = true;
                    }
                }

                if last.is_some()
                    && (morae::iter(group).count() > kanji_count * 2
                        || rest.chars().count() < previous_count
                        || (last_has_previous && !has_previous))
                {
                    break;
                }

                last = Some(next);
                last_has_previous = has_previous;
            }

            last?
        };

        kanji_len = g.start;
        Some((kana, reading_len, g))
    })
}

/// Analyze the given inputs as furigana.
fn furigana<'a>(
    kanji: &'a str,
    reading: &'a str,
    mut suffix: &'a str,
) -> impl Iterator<Item = FuriganaGroup<'a>> {
    use core::mem;
    use FuriganaGroup::*;

    let positions = reverse_find(kanji, reading).collect::<Vec<_>>();

    let mut last = (0, 0);
    let mut it = positions.into_iter().rev();
    let mut deferred = None;

    core::iter::from_fn(move || {
        if let Some(group) = deferred.take() {
            return Some(group);
        }

        let (k, r) = last;
        let tail = kanji.get(k..)?;

        let Some((kana, at, g)) = it.next() else {
            if !tail.is_empty() {
                last = (kanji.len(), reading.len());
                return Some(Kanji(tail, reading.get(r..)?));
            }

            if !suffix.is_empty() {
                return Some(Kana(mem::take(&mut suffix)));
            }

            return None;
        };

        let ret = if tail.starts_with(kana) {
            Some(Kana(kana))
        } else {
            deferred = Some(Kana(kana));
            Some(Kanji(kanji.get(k..g.start)?, reading.get(r..at)?))
        };

        last = (g.end, at + kana.len());
        ret
    })
}
