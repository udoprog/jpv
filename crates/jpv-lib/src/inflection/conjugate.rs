//! Conjugation of verbs and adjectives, based on their word class.

use fixed_map::Set;
use musli::mode::{Binary, Text};
use musli::{Decode, Encode};
use musli_zerocopy::ZeroCopy;
use serde::{Deserialize, Serialize};

use crate::inflection::{Inflections, WordClass};
use crate::jmdict::Entry;
use crate::kana::Full;
use crate::PartOfSpeech;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    Encode,
    Decode,
    ZeroCopy,
)]
#[repr(u8)]
#[zero_copy(bounds = {T: ZeroCopy})]
#[musli(mode = Binary, bound = {T: Encode<Binary>}, decode_bound<'de, A> = {T: Decode<'de, Binary, A>})]
#[musli(mode = Text, bound = {T: Encode<Text>}, decode_bound<'de, A> = {T: Decode<'de, Text, A>})]
pub enum ReadingOption<T> {
    None,
    Some(T),
}

/// The reading which this set of inflections belong to.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    Encode,
    Decode,
    ZeroCopy,
)]
#[repr(C, packed)]
pub struct Reading {
    /// Index of the kanji that the reading matches, if one is present.
    pub kanji: u8,
    /// Index of the reading used.
    pub reading: u8,
}

/// The kind of word.
pub enum Kind {
    Verb,
    Adjective,
}

/// Conjugate every reading of the given entry which is a verb or an adjective.
pub fn conjugate<'a>(entry: &Entry<'a>) -> Vec<(Reading, Inflections<'a>, Kind)> {
    let mut output = Vec::new();

    for (kanji, reading, pos) in reading_permutations(entry) {
        let (_, kanji_text) = kanji.unwrap_or(reading);
        let (_, reading_text) = reading;

        for class in pos.iter().filter_map(WordClass::from_pos) {
            let Some(base) = class.split(kanji_text, reading_text) else {
                if kanji.is_some() && !matches!(kanji_text, "買い増す" | "弱っちぃ") {
                    tracing::warn!(
                        "Unexpected ending for {class:?}: {kanji_text} / {reading_text}: {entry:?}"
                    );
                }

                continue;
            };

            let mut inflections = Inflections::new(Full::new(kanji_text, reading_text, ""));
            class.rows(|row| inflections.insert(row.inflection, base.inflect(&row)));

            if let Some(kanji) = kanji {
                if kanji.0 >= u8::MAX as usize {
                    log::warn!("Kanji index too large: {}", kanji.0);
                    continue;
                }
            }

            if reading.0 >= u8::MAX as usize {
                log::warn!("Reading index too large: {}", reading.0);
                continue;
            }

            let reading = Reading {
                kanji: kanji.map(|(i, _)| i as u8).unwrap_or(u8::MAX),
                reading: reading.0 as u8,
            };

            output.push((reading, inflections, class.kind()));
        }
    }

    output
}

/// Get all reading permutations.
pub fn reading_permutations<'a>(
    entry: &Entry<'a>,
) -> Vec<(
    Option<(usize, &'a str)>,
    (usize, &'a str),
    Set<PartOfSpeech>,
)> {
    let mut readings = Vec::new();

    for (reading_index, reading) in entry.reading_elements.iter().enumerate() {
        if reading.is_search_only() {
            continue;
        }

        if reading.no_kanji || entry.kanji_elements.is_empty() {
            readings.push((
                None,
                (reading_index, reading.text),
                build_pos(entry, None, reading.text),
            ));
            continue;
        }

        for (kanji_index, kanji) in entry.kanji_elements.iter().enumerate() {
            if kanji.is_search_only() {
                continue;
            }

            if !reading.applies_to(kanji.text) {
                continue;
            }

            readings.push((
                Some((kanji_index, kanji.text)),
                (reading_index, reading.text),
                build_pos(entry, Some(kanji.text), reading.text),
            ));
        }
    }

    readings
}

fn build_pos(entry: &Entry<'_>, kanji: Option<&str>, reading: &str) -> Set<PartOfSpeech> {
    let mut pos = Set::new();

    for sense in &entry.senses {
        if !sense.applies_to(kanji, reading) {
            continue;
        }

        for p in sense.pos.iter() {
            pos.insert(p);
        }
    }

    pos
}
