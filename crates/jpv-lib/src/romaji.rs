//! Types to perform romaji - hiragana - katakana conversions.

#[macro_use]
mod table;

#[macro_use]
mod chars;

#[cfg(test)]
mod tests;

use std::array::from_fn;

#[allow(unused)]
macro_rules! hira {
    () => {
        '\u{3041}'..='\u{3096}' | '\u{3099}'..='\u{309f}'
    }
}

#[allow(unused)]
macro_rules! kana {
    () => {
        '\u{30a0}'..='\u{30ff}'
    };
}

/// A transformation to perform.
pub enum Transform {
    /// Transform to hiragana.
    Hiragana,
    /// Transform to katakana.
    Katakana,
    /// Transform to romaji.
    Romaji,
}

/// Split the input into segments which can be converted between scripts.
///
/// A trailing `n` is left alone since it might be the start of a syllable which
/// is still being typed. See [`Analysis::complete`].
pub fn analyze(input: &str) -> Analysis<'_> {
    Analysis {
        input,
        complete: false,
    }
}

/// A string being analyzed.
pub struct Analysis<'a> {
    input: &'a str,
    complete: bool,
}

impl<'a> Analysis<'a> {
    /// Treat the input as complete, so that a trailing `n` is a ん.
    pub fn complete(self) -> Self {
        Self {
            complete: true,
            ..self
        }
    }

    /// Match ん and っ, which unlike everything in the table depend on what
    /// follows them.
    fn contextual(&self) -> Option<(usize, Kind<'a>)> {
        let mut it = self.input.chars();
        let c = it.next()?;
        let rest = it.as_str();
        let next = it.next();

        match c {
            'ん' | 'ン' => {
                let romaji = match first_romaji(rest) {
                    Some(c) if is_vowel_or_y(c) => "n'",
                    _ => "n",
                };

                Some((c.len_utf8(), Kind::N(romaji)))
            }
            'っ' | 'ッ' => {
                let romaji = doubled(first_romaji(rest)?)?;
                Some((c.len_utf8(), Kind::Sokuon(romaji)))
            }
            'n' => {
                let len = match next {
                    None if self.complete => 1,
                    None => return None,
                    Some('\'') => 2,
                    // The second `n` belongs to the next syllable if there is
                    // one, as in `konnichiha`.
                    Some('n') if it.next().is_some_and(is_vowel_or_y) => 1,
                    Some('n') => 2,
                    Some(c) if is_vowel_or_y(c) => return None,
                    Some(_) => 1,
                };

                Some((len, Kind::N(self.input.get(..len)?)))
            }
            c => {
                let romaji = doubled(c)?;

                if next != Some(c) && !(c == 't' && rest.starts_with("ch")) {
                    return None;
                }

                // Only double what is a complete syllable. Every syllable
                // starting with a consonant is at least two letters.
                if syllable_len(rest) < 2 {
                    return None;
                }

                Some((c.len_utf8(), Kind::Sokuon(romaji)))
            }
        }
    }
}

fn is_vowel_or_y(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o' | 'û' | 'ô' | 'y')
}

/// The letter written for a っ in front of a syllable starting with `c`.
fn doubled(c: char) -> Option<&'static str> {
    Some(match c {
        'b' => "b",
        'c' => "t",
        'd' => "d",
        'f' => "f",
        'g' => "g",
        'h' => "h",
        'j' => "j",
        'k' => "k",
        'm' => "m",
        'p' => "p",
        'q' => "q",
        'r' => "r",
        's' => "s",
        't' => "t",
        'v' => "v",
        'w' => "w",
        'y' => "y",
        'z' => "z",
        _ => return None,
    })
}

/// The first letter of the input once romanized.
fn first_romaji(input: &str) -> Option<char> {
    let string = input.get(..syllable_len(input))?;

    let segment = Segment {
        string,
        kind: Kind::Table,
    };

    segment.romanize().chars().next()
}

/// The length in bytes of the table entry which the input starts with, or of its
/// first character if there is none.
fn syllable_len(input: &str) -> usize {
    let mut it = input.chars();
    let chars: [char; 4] = from_fn(|_| it.next().unwrap_or('\0'));

    macro_rules! pattern {
        ([$a:pat, $b:pat, $c:pat, $d:pat]) => {
            [$a, $b, $c, $d]
        };
        ([$a:pat, $b:pat, $c:pat]) => {
            [$a, $b, $c, _]
        };
        ([$a:pat, $b:pat]) => {
            [$a, $b, _, _]
        };
        ([$a:pat]) => {
            [$a, _, _, _]
        };
    }

    macro_rules! implement_match {
        (
            $((
                $n:expr,
                $hira:tt, $kata:tt,
                $(w = $w:tt,)*
            ),)*
            $(
                kana ($kana:tt, $(w = $kw_:expr,)*),
            )*
        ) => {
            match chars {
                $(
                    chars!($hira, pattern) => $hira.len(),
                    chars!($kata, pattern) => $kata.len(),
                    $(chars!($w, pattern) => $w.len(),)*
                )*
                $(chars!($kana, pattern) => $kana.len(),)*
                [a, _, _, _] => a.len_utf8(),
            }
        }
    }

    romaji_table!(implement_match)
}

impl<'a> Iterator for Analysis<'a> {
    type Item = Segment<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.input.is_empty() {
            return None;
        }

        let (len, kind) = match self.contextual() {
            Some(found) => found,
            None => (syllable_len(self.input), Kind::Table),
        };

        let (string, tail) = self.input.split_at_checked(len)?;
        self.input = tail;
        Some(Segment { string, kind })
    }
}

/// A section that can be restructured.
#[derive(Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    string: &'a str,
    kind: Kind<'a>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind<'a> {
    /// Converted by looking it up in the table.
    Table,
    /// A ん, with its romanization.
    N(&'a str),
    /// A っ in front of a consonant, with its romanization.
    Sokuon(&'a str),
}

impl<'a> Segment<'a> {
    /// Convert the analyzed segment into hiragana.
    pub fn hiragana(&self) -> &'a str {
        match self.kind {
            Kind::N(..) => return "ん",
            Kind::Sokuon(..) => return "っ",
            Kind::Table => {}
        }

        macro_rules! implement_match {
            (
                $((
                    $n:expr,
                    $hira:tt, $kata:tt,
                    $(w = $w:expr,)*
                ),)*
                $(kana $kana:tt,)*
            ) => {
                match &self.string[..] {
                    $(
                        $kata => $hira,
                        $($w => $hira,)*
                    )*
                    string => string,
                }
            }
        }

        romaji_table!(implement_match)
    }

    /// Convert the analyzed segment into katakana.
    pub fn katakana(&self) -> &'a str {
        match self.kind {
            Kind::N(..) => return "ン",
            Kind::Sokuon(..) => return "ッ",
            Kind::Table => {}
        }

        macro_rules! implement_match {
            (
                $((
                    $n:expr,
                    $hira:tt, $kata:tt,
                    $(w = $w:expr,)*
                ),)*
                $(kana $kana:tt,)*
            ) => {
                match &self.string[..] {
                    $(
                        $hira => $kata,
                        $($w => $kata,)*
                    )*
                    string => string,
                }
            }
        }

        romaji_table!(implement_match)
    }

    /// Romanize the analyzed segment.
    ///
    /// This is Hepburn with long vowels written as they are in kana, like
    /// `ryouri`, and an apostrophe after ん only where it would otherwise be
    /// read as part of the next syllable, like `kin'en`.
    pub fn romanize(&self) -> &'a str {
        if let Kind::N(romaji) | Kind::Sokuon(romaji) = self.kind {
            return romaji;
        }

        macro_rules! implement_match {
            (
                $((
                    $n:expr,
                    $hira:tt, $kata:tt,
                    w = $w:expr,
                    $(w = $w2:expr,)*
                ),)*
                $(
                    kana ($kana:expr, w = $kw:expr, $(w = $kw_:expr,)*),
                )*
            ) => {
                match &self.string[..] {
                    $(
                        $hira => $w,
                        $kata => $w,
                    )*
                    $($kana => $kw,)*
                    string => string,
                }
            }
        }

        romaji_table!(implement_match)
    }
}

impl PartialEq<str> for Segment<'_> {
    #[inline]
    fn eq(&self, other: &str) -> bool {
        self.string == other
    }
}

impl PartialEq<&str> for Segment<'_> {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        self.string == *other
    }
}
