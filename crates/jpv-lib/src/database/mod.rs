//! Database that can be used as a dictionary.

mod analyze_glossary;
mod stored;
mod string_indexer;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::iter;
use std::path::Path;
use std::sync::Arc;

use because::Context;
use bumpalo::Bump;
use fixed_map::Set;
use musli::storage::Encoding;
use musli::{Decode, Encode};
use musli_zerocopy::{swiss, trie, OwnedBuf, Ref, ZeroCopy};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::data::Data;
use crate::inflection::{self, Inflection};
use crate::jmdict;
use crate::jmnedict;
use crate::kana;
use crate::kanjidic2;
use crate::kradfile;
use crate::reporter::Reporter;
use crate::romaji::{self, Segment};
use crate::search::SearchQuery;
use crate::token::Token;
use crate::{PartOfSpeech, Weight};
use crate::{DATABASE_MAGIC, DATABASE_VERSION};

use self::string_indexer::StringIndexer;

/// Encoding used for storing database.
const ENCODING: Encoding = Encoding::new();

type Result<T, E = Error> = core::result::Result<T, E>;

/// An error raised while interacting with the database.
#[derive(because::Error)]
pub struct Error {
    message: Message,
    source: Option<Box<Cause>>,
}

#[derive(because::Message)]
enum Message {
    #[message("Task shut down")]
    Shutdown,
    #[message("Not valid due to magic mismatch")]
    MagicMismatch,
    #[message("Outdated")]
    Outdated,
    #[message("missing index")]
    MissingIndex,
    #[message("Missing entry at {0}")]
    MissingEntry(u32),
    #[message("Collecting glosses from multilingual JMdict")]
    CollectingGlosses,
    #[message("Parsing JMdict")]
    ParsingJmdict,
    #[message("Parsing JMnedict")]
    ParsingJmnedict,
    #[message("Parsing KANJIDIC2")]
    ParsingKanjidic2,
    #[message("Storing index")]
    Storing,
    #[message("Encoding entry")]
    Encoding,
    #[message("Decoding entry")]
    Decoding,
    #[message("Reading index")]
    Loading,
}

#[derive(Debug, because::Source)]
enum Cause {
    ZeroCopy(musli_zerocopy::Error),
    Storage(musli::storage::Error),
    Jmdict(jmdict::Error),
    Jmnedict(jmnedict::Error),
    Kanjidic2(kanjidic2::Error),
    Nested(Error),
}

fn check_shutdown(shutdown: &Token) -> Result<()> {
    if shutdown.is_set() {
        return Err(Error::from(Message::Shutdown));
    }

    Ok(())
}

/// Used for diagnostics to indicate where a dictionary was loaded from.
#[non_exhaustive]
pub enum Location {
    /// The dictionary was loaded from the given path.
    Path(Box<Path>),
    /// The dictionary was loaded from memory.
    #[allow(unused)]
    Memory(usize),
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Location::Path(path) => path.display().fmt(f),
            Location::Memory(address) => write!(f, "<memory at {address:08x}>"),
        }
    }
}

/// A deserialized database entry.
#[derive(Serialize)]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum Entry<'a> {
    #[serde(rename = "phrase")]
    Phrase(jmdict::Entry<'a>),
    #[serde(rename = "kanji")]
    Kanji(kanjidic2::Character<'a>),
    #[serde(rename = "name")]
    Name(jmnedict::Entry<'a>),
}

#[derive(Debug, Clone, Serialize, Deserialize, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct EntryResultKey {
    pub key: Key,
    pub sources: BTreeSet<Source>,
    pub weight: Weight,
}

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
#[non_exhaustive]
#[serde(tag = "type")]
#[repr(u8)]
pub enum KanjiIndex {
    /// Indexed by entry.
    Entry,
    /// The literal reading.
    Literal,
    /// Kunyomi readings only.
    KunyomiHiragana,
    KunyomiRomanize,
    KunyomiKatakana,
    /// Kunyomi readings including contextual part.
    KunyomiFullHiragana,
    KunyomiFullRomanized,
    KunyomiFullKatakana,
    /// Onyomi readings.
    OnyomiKatakana,
    OnyomiRomanized,
    OnyomiHiragana,
    /// Meaning (or sense).
    Meaning,
    /// Other language.
    Other,
}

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
#[non_exhaustive]
#[serde(tag = "type")]
#[repr(u8)]
pub enum NameIndex {
    /// The literal reading.
    Literal,
    /// Hiragana reading.
    Hiragana,
    /// Katakana reading.
    Katakana,
    /// Romanized.
    Romanized,
}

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
#[non_exhaustive]
#[serde(tag = "type")]
#[repr(u8)]
pub enum PhraseIndex {
    /// Indexed by entry.
    Entry,
    /// Indexed by kanji reading.
    Kanji,
    /// Indexed by half-kanji reading.
    KanjiHalf,
    /// Indexed by hiragana reading.
    Hiragana,
    /// Indexed by katakana reading.
    Katakana,
    /// Indexed by romanized reading.
    Romanized,
    /// Indexed by meaning.
    Meaning,
}

/// Data stored for a given inflection.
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
#[repr(C)]
pub struct InflectionData {
    pub reading: inflection::Reading,
    pub inflection: Inflection,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Encode, Decode,
)]
#[non_exhaustive]
#[serde(tag = "type", rename_all = "kebab-case")]
#[musli(mode = Text, tag = "type", name_all = "kebab-case")]
pub enum Source {
    /// Indexed due to a kanji.
    Kanji { index: KanjiIndex },
    /// Indexed due to a phrase.
    Phrase { index: PhraseIndex },
    /// Matched via inflection stemming.
    Inflection {
        #[serde(flatten)]
        data: InflectionData,
    },
    /// Indexed due to a name.
    Name { index: NameIndex },
}

impl Source {
    /// Test if the source is an inflection.
    pub fn is_inflection(&self) -> bool {
        match self {
            Source::Inflection { .. } => true,
            _ => false,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Encode, Decode,
)]
pub struct Key {
    index: u32,
    offset: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    /// The index the element was fetched from.
    index: u32,
    /// Raw offset inside of the identifier of the entry.
    offset: u32,
    /// What the identifier refers to.
    source: Source,
}

impl Id {
    /// Get a unique key that identifies the entry being pointed to.
    pub fn key(&self) -> Key {
        Key {
            index: self.index,
            offset: self.offset,
        }
    }

    /// Stored source.
    pub fn source(&self) -> &Source {
        &self.source
    }
}

/// Input to build the database.
pub enum Input<'a> {
    /// A JMdict file, optionally with a multilingual JMdict whose non-English
    /// glosses are merged into the matching entries (by sequence).
    Jmdict {
        jmdict: &'a str,
        glosses: Option<&'a str>,
    },
    Kanjidic2(&'a str),
    Jmnedict(&'a str),
    Kradfile(&'a [u8]),
}

impl Input<'_> {
    fn name(&self) -> &'static str {
        match self {
            Input::Jmdict { .. } => "JMdict",
            Input::Kanjidic2(..) => "Kanjidic2",
            Input::Jmnedict(..) => "JMnedict",
            Input::Kradfile(..) => "Kradfile",
        }
    }
}

/// Collect the senses with non-English glosses from a multilingual JMdict,
/// keyed by entry sequence. English glosses are skipped, since they duplicate
/// the ones in the primary JMdict.
///
/// The multilingual file puts each language in its own senses, which don't
/// line up with the English ones, so they are kept as separate glosses-only
/// senses to append.
fn collect_extra_senses<'a>(
    shutdown: &Token,
    input: &'a str,
    arena: &'a Bump,
) -> Result<HashMap<u64, Vec<jmdict::Sense<'a>>>> {
    let mut extra = HashMap::<_, Vec<_>>::new();
    let mut parser = jmdict::Parser::new(input, arena);

    while let Some(entry) = parser.parse().context(Message::CollectingGlosses)? {
        check_shutdown(shutdown)?;

        for sense in entry.senses {
            let gloss = sense
                .gloss
                .into_iter()
                .filter(|g| !g.is_default_lang())
                .collect::<Vec<_>>();

            if gloss.is_empty() {
                continue;
            }

            extra
                .entry(entry.sequence)
                .or_default()
                .push(jmdict::Sense {
                    gloss,
                    ..jmdict::Sense::default()
                });
        }
    }

    Ok(extra)
}

/// A search result, with the best matches first.
///
/// The totals count every match, including those left out by a limit.
pub struct Search<'a> {
    pub phrases: Vec<(EntryResultKey, jmdict::Entry<'a>)>,
    pub names: Vec<(EntryResultKey, jmnedict::Entry<'a>)>,
    pub characters: Vec<kanjidic2::Character<'a>>,
    pub total_phrases: usize,
    pub total_names: usize,
    pub total_characters: usize,
}

/// Distinct entries in the order they were found, with every source which
/// found them.
#[derive(Default)]
struct Matches {
    by_key: HashMap<Key, usize>,
    found: Vec<(Id, BTreeSet<Source>)>,
}

impl Matches {
    fn insert(&mut self, id: Id) {
        let n = *self.by_key.entry(id.key()).or_insert(self.found.len());

        if let Some((_, sources)) = self.found.get_mut(n) {
            sources.insert(id.source);
        } else {
            self.found.push((id, BTreeSet::from([id.source])));
        }
    }
}

/// Collects distinct characters in the order they are found, keeping the
/// first `limit` of them.
struct Characters<'a> {
    db: &'a Database,
    limit: usize,
    looked_up: HashSet<char>,
    decoded: HashSet<Key>,
    literals: HashSet<&'a str>,
    output: Vec<kanjidic2::Character<'a>>,
}

impl<'a> Characters<'a> {
    fn new(db: &'a Database, limit: usize) -> Self {
        Self {
            db,
            limit,
            looked_up: HashSet::new(),
            decoded: HashSet::new(),
            literals: HashSet::new(),
            output: Vec::new(),
        }
    }

    /// Insert every character indexed by `c`.
    fn look_up(&mut self, c: char) -> Result<()> {
        if !maybe_kanji(c) || !self.looked_up.insert(c) {
            return Ok(());
        }

        for (index, d) in self.db.indexes.iter().enumerate() {
            let Some(lookup) = d
                .header
                .lookup
                .get(d.data.as_buf(), c.encode_utf8(&mut [0; 4]))
                .context(Message::Loading)?
            else {
                continue;
            };

            for id in lookup {
                // Many phrases and names can be stored under the same
                // character, and decoding them is slow.
                if matches!(id.source, stored::Source::Kanji { .. }) {
                    self.insert(self.db.convert_id(index, *id)?)?;
                }
            }
        }

        Ok(())
    }

    fn insert(&mut self, id: Id) -> Result<()> {
        if !self.decoded.insert(id.key()) {
            return Ok(());
        }

        let Entry::Kanji(kanji) = self.db.entry_at(id)? else {
            return Ok(());
        };

        if self.literals.insert(kanji.literal) && self.output.len() < self.limit {
            self.output.push(kanji);
        }

        Ok(())
    }
}

fn maybe_kanji(c: char) -> bool {
    !kana::is_katakana(c) && !kana::is_hiragana(c) && !c.is_ascii_alphabetic()
}

/// Build a dictionary from the given jmdict and kanjidic sources.
pub fn build(
    reporter: &dyn Reporter,
    shutdown: &Token,
    name: &str,
    input: Input<'_>,
) -> Result<OwnedBuf> {
    // Outlives everything borrowed from the input.
    let arena = Bump::new();
    let mut buf = OwnedBuf::new();

    let header = buf
        .store_uninit::<stored::GlobalHeader>()
        .context(Message::Storing)?;
    let index = buf
        .store_uninit::<stored::IndexHeader>()
        .context(Message::Storing)?;

    let name = buf.store_unsized(name).context(Message::Storing)?;

    let mut output = Vec::new();
    let mut lookup = Vec::new();

    let mut by_sequence = HashMap::new();
    let mut by_pos = HashMap::<_, HashSet<_>>::new();
    let mut kanji_literals = HashMap::new();
    let mut input_radicals = HashMap::new();
    let mut input_radicals_to_kanji = HashMap::<_, Vec<_>>::new();
    let mut phrases = Vec::new();
    let mut kanji = Vec::new();

    // Non-English senses to merge into JMdict entries, by sequence.
    let mut extra_senses = HashMap::new();

    if let Input::Jmdict {
        glosses: Some(glosses),
        ..
    } = input
    {
        reporter.instrument_start(
            module_path!(),
            &"Collecting glosses from multilingual JMdict",
            None,
        );

        extra_senses = collect_extra_senses(shutdown, glosses, &arena)?;
        reporter.instrument_end(extra_senses.len());
    }

    reporter.instrument_start(
        module_path!(),
        &format_args!("Processing dictionary `{}`", input.name()),
        None,
    );

    let mut count = 0;

    match input {
        Input::Jmdict { jmdict, .. } => {
            let mut jmdict = jmdict::Parser::new(jmdict, &arena);

            while let Some(mut entry) = jmdict.parse().context(Message::ParsingJmdict)? {
                check_shutdown(shutdown)?;

                // Entries only in the multilingual file are dropped, since
                // the source with examples has every entry with an English
                // gloss.
                if let Some(senses) = extra_senses.remove(&entry.sequence) {
                    entry.senses.extend(senses);
                }

                if count % 1000 == 0 {
                    reporter.instrument_progress(1000);
                }

                count += 1;

                output.clear();
                ENCODING
                    .to_writer(&mut output, &entry)
                    .context(Message::Encoding)?;

                let entry_ref = buf.store_slice(&output).context(Message::Storing)?.offset() as u32;
                phrases.push(entry_ref);

                by_sequence.insert(
                    entry.sequence as u32,
                    stored::PhrasePos {
                        offset: entry_ref,
                        reading: PhraseIndex::Entry,
                    },
                );

                for sense in &entry.senses {
                    for pos in &sense.pos {
                        by_pos.entry(pos).or_default().insert(stored::PhrasePos {
                            offset: entry_ref,
                            reading: PhraseIndex::Meaning,
                        });
                    }

                    let id = stored::Id::phrase(entry_ref, PhraseIndex::Meaning);

                    for g in &sense.gloss {
                        if g.ty == Some("expl") {
                            continue;
                        }

                        // Glossary analysis is for English text.
                        if !g.is_default_lang() {
                            continue;
                        }

                        populate_analyzed(g.text, &mut lookup, id);
                    }
                }

                for el in &entry.reading_elements {
                    lookup.push((
                        Cow::Borrowed(el.text),
                        stored::Id::phrase(entry_ref, PhraseIndex::Hiragana),
                    ));

                    let a = stored::Id::phrase(entry_ref, PhraseIndex::Romanized);
                    let b = stored::Id::phrase(entry_ref, PhraseIndex::Katakana);
                    other_readings(&mut lookup, el.text, a, b, |s| s.katakana());
                }

                for el in &entry.kanji_elements {
                    if let Some(s) = full_to_half_string(el.text) {
                        lookup.push((
                            Cow::Owned(s),
                            stored::Id::phrase(entry_ref, PhraseIndex::KanjiHalf),
                        ));
                    }

                    lookup.push((
                        Cow::Borrowed(el.text),
                        stored::Id::phrase(entry_ref, PhraseIndex::Kanji),
                    ));
                }
            }
        }
        Input::Kanjidic2(input) => {
            let mut kanjidic2 = kanjidic2::Parser::new(input, &arena);

            while let Some(c) = kanjidic2.parse().context(Message::ParsingKanjidic2)? {
                check_shutdown(shutdown)?;

                if count % 1000 == 0 {
                    reporter.instrument_progress(1000);
                }

                count += 1;

                output.clear();
                ENCODING
                    .to_writer(&mut output, &c)
                    .context(Message::Encoding)?;

                let kanji_ref = buf.store_slice(&output).context(Message::Storing)?.offset() as u32;
                kanji.push(kanji_ref);

                kanji_literals.insert(c.literal, kanji_ref);

                lookup.push((
                    Cow::Borrowed(c.literal),
                    stored::Id::kanji(kanji_ref, KanjiIndex::Literal),
                ));

                for reading in &c.readings {
                    match reading.ty {
                        "ja_kun" => {
                            // Affixes are marked with `-`, and okurigana is
                            // separated with `.`.
                            let text = reading.text.trim_matches('-');

                            if let Some((prefix, _)) = text.split_once('.') {
                                let a = stored::Id::kanji(kanji_ref, KanjiIndex::KunyomiRomanize);
                                let b = stored::Id::kanji(kanji_ref, KanjiIndex::KunyomiKatakana);
                                other_readings(&mut lookup, prefix, a, b, |s| s.katakana());
                                let id = stored::Id::kanji(kanji_ref, KanjiIndex::KunyomiHiragana);
                                lookup.push((Cow::Borrowed(prefix), id));
                            }

                            let a = stored::Id::kanji(kanji_ref, KanjiIndex::KunyomiFullRomanized);
                            let b = stored::Id::kanji(kanji_ref, KanjiIndex::KunyomiFullKatakana);

                            let full = if text.contains('.') {
                                Cow::Owned(text.replace('.', ""))
                            } else {
                                Cow::Borrowed(text)
                            };

                            other_readings(&mut lookup, &full, a, b, |s| s.katakana());

                            let id = stored::Id::kanji(kanji_ref, KanjiIndex::KunyomiFullHiragana);
                            lookup.push((full, id));
                        }
                        "ja_on" => {
                            let text = reading.text.trim_matches('-');

                            let a = stored::Id::kanji(kanji_ref, KanjiIndex::OnyomiRomanized);
                            let b = stored::Id::kanji(kanji_ref, KanjiIndex::OnyomiHiragana);
                            other_readings(&mut lookup, text, a, b, |s| s.hiragana());
                            let id = stored::Id::kanji(kanji_ref, KanjiIndex::OnyomiKatakana);
                            lookup.push((Cow::Borrowed(text), id));
                        }
                        _ => {
                            let id = stored::Id::kanji(kanji_ref, KanjiIndex::Other);
                            lookup.push((Cow::Borrowed(reading.text), id));
                        }
                    };
                }

                for meaning in &c.meanings {
                    let id = stored::Id::kanji(kanji_ref, KanjiIndex::Meaning);
                    populate_analyzed(meaning.text, &mut lookup, id);
                }
            }
        }
        Input::Jmnedict(input) => {
            let mut jmnedict = jmnedict::Parser::new(input, &arena);

            while let Some(entry) = jmnedict.next().context(Message::ParsingJmnedict)? {
                check_shutdown(shutdown)?;

                if count % 1000 == 0 {
                    reporter.instrument_progress(1000);
                }

                count += 1;

                output.clear();
                ENCODING
                    .to_writer(&mut output, &entry)
                    .context(Message::Encoding)?;

                let name_ref = buf.store_slice(&output).context(Message::Storing)?.offset() as u32;

                for kanji in entry.kanji.iter().copied() {
                    lookup.push((
                        Cow::Borrowed(kanji),
                        stored::Id::name(name_ref, NameIndex::Literal),
                    ));
                }

                for reading in entry.reading {
                    lookup.push((
                        Cow::Borrowed(reading.text),
                        stored::Id::name(name_ref, NameIndex::Hiragana),
                    ));
                    let a = stored::Id::name(name_ref, NameIndex::Romanized);
                    let b = stored::Id::name(name_ref, NameIndex::Katakana);
                    other_readings(&mut lookup, reading.text, a, b, |s| s.katakana());
                }
            }
        }
        Input::Kradfile(data) => {
            let mut parser = kradfile::Parser::new(data);

            while let Some(entry) = parser.parse() {
                check_shutdown(shutdown)?;

                if count % 1000 == 0 {
                    reporter.instrument_progress(1000);
                }

                count += 1;

                output.clear();
                ENCODING
                    .to_writer(&mut output, &entry)
                    .context(Message::Encoding)?;

                let radicals_ref =
                    buf.store_slice(&output).context(Message::Storing)?.offset() as u32;
                input_radicals.insert(entry.kanji, radicals_ref);

                for radical in entry.radicals {
                    input_radicals_to_kanji
                        .entry(radical)
                        .or_default()
                        .push(radicals_ref);
                }
            }
        }
    }

    let phrases = buf.store_slice(&phrases).context(Message::Storing)?;
    let kanji = buf.store_slice(&kanji).context(Message::Storing)?;

    reporter.instrument_end(count);

    lookup.sort_by(|(a, _), (b, _)| b.as_ref().cmp(a.as_ref()));
    tracing::info!("Inserting {} readings", lookup.len());

    let mut readings2 = Vec::with_capacity(lookup.len());
    let by_kanji_literal;
    let radicals;
    let radicals_to_kanji;

    {
        let mut indexer = StringIndexer::new();

        reporter.instrument_start(module_path!(), &"Inserting strings", Some(lookup.len()));

        for (index, (key, id)) in lookup.iter().enumerate() {
            check_shutdown(shutdown)?;

            if index % 100_000 == 0 {
                reporter.instrument_progress(100_000);
            }

            let s = indexer
                .store(&mut buf, key.as_ref())
                .context(Message::Storing)?;
            readings2.push((s, *id));
        }

        reporter.instrument_end(lookup.len());

        by_kanji_literal = {
            let mut output = HashMap::new();

            for (key, value) in kanji_literals {
                let s = indexer
                    .store(&mut buf, key.as_ref())
                    .context(Message::Storing)?;
                output.insert(s, value);
            }

            output
        };

        radicals = {
            let mut output = HashMap::new();

            for (key, value) in &input_radicals {
                let s = indexer.store(&mut buf, key).context(Message::Storing)?;
                output.insert(s, *value);
            }

            output
        };

        radicals_to_kanji = {
            let mut output = HashMap::new();

            for (key, values) in &input_radicals_to_kanji {
                let s = indexer.store(&mut buf, key).context(Message::Storing)?;
                output.insert(s, values);
            }

            output
        };

        tracing::info!(
            "Reused {} string(s) (out of {})",
            indexer.reuse(),
            indexer.total()
        );
    }

    drop(lookup);

    let step_len = readings2.len();

    reporter.instrument_start(module_path!(), &"Building lookup table", Some(step_len));

    let mut lookup = trie::Builder::with_flavor();

    for (index, (key, id)) in readings2.into_iter().rev().enumerate() {
        if index % 100000 == 0 {
            reporter.instrument_progress(100000);
        }

        check_shutdown(shutdown)?;
        lookup.insert(&buf, key, id).context(Message::Storing)?;
    }

    reporter.instrument_end(step_len);

    reporter.instrument_start(module_path!(), &"Saving index", None);

    let lookup = lookup.build(&mut buf).context(Message::Storing)?;

    let by_pos = {
        let mut entries = Vec::new();

        for (key, set) in by_pos.into_iter() {
            check_shutdown(shutdown)?;

            let mut values = Vec::new();

            for v in set {
                values.push(v);
            }

            values.sort();
            let set = buf.store_slice(&values).context(Message::Storing)?;
            entries.push((key, set));
        }

        tracing::info!("Storing by_pos: {}...", entries.len());
        swiss::store_map(&mut buf, entries).context(Message::Storing)?
    };

    let by_kanji_literal = {
        tracing::info!("Storing by_kanji_literal: {}...", by_kanji_literal.len());
        swiss::store_map(&mut buf, by_kanji_literal).context(Message::Storing)?
    };

    let radicals = {
        tracing::info!("Storing radicals: {}...", radicals.len());
        swiss::store_map(&mut buf, radicals).context(Message::Storing)?
    };

    let radicals_to_kanji = {
        tracing::info!("Storing radicals_to_kanji: {}...", radicals_to_kanji.len());

        let mut intermediate = Vec::new();

        for (key, values) in radicals_to_kanji {
            let values = buf.store_slice(values).context(Message::Storing)?;
            intermediate.push((key, values));
        }

        swiss::store_map(&mut buf, intermediate).context(Message::Storing)?
    };

    let by_sequence = {
        tracing::info!("Storing by_sequence: {}...", by_sequence.len());
        swiss::store_map(&mut buf, by_sequence).context(Message::Storing)?
    };

    buf.load_uninit_mut(index)
        .context(Message::Storing)?
        .write(&stored::IndexHeader {
            name,
            lookup,
            by_pos,
            by_kanji_literal,
            radicals,
            radicals_to_kanji,
            by_sequence,
            phrases,
            kanji,
        });

    buf.load_uninit_mut(header)
        .context(Message::Storing)?
        .write(&stored::GlobalHeader {
            magic: DATABASE_MAGIC,
            version: DATABASE_VERSION,
            index: index.assume_init(),
        });

    reporter.instrument_end(0);
    Ok(buf)
}

fn populate_analyzed<'a>(
    text: &'a str,
    lookup: &mut Vec<(Cow<'a, str>, stored::Id)>,
    id: stored::Id,
) {
    fn is_common(phrase: &str) -> bool {
        match phrase {
            "to" | "a" | "in" | "of" | "for" | "so" | "if" | "by" | "but" | "not" | "any"
            | "way" | "into" => true,
            string if string.starts_with("e.g.") => {
                if let Some(rest) = string.strip_prefix("e.g. ") {
                    is_common(rest)
                } else {
                    string == "e.g."
                }
            }
            _ => false,
        }
    }

    for phrase in analyze_glossary::analyze(text) {
        if phrase.chars().count() > 24 {
            continue;
        }

        // Skip overly common prefixes which would mostly just be
        // unhelpful to index.
        if is_common(phrase) {
            continue;
        }

        let lowercase = phrase.to_lowercase();

        let key = if phrase == lowercase {
            Cow::Borrowed(phrase)
        } else {
            Cow::Owned(lowercase)
        };

        lookup.push((key, id));
    }
}

fn full_to_half_char(c: char) -> Option<char> {
    let c = match c {
        '\u{FF01}' => '!',
        '\u{FF02}' => '"',
        '\u{FF03}' => '#',
        '\u{FF04}' => '$',
        '\u{FF05}' => '%',
        '\u{FF06}' => '&',
        '\u{FF07}' => '\'',
        '\u{FF08}' => '(',
        '\u{FF09}' => ')',
        '\u{FF0A}' => '*',
        '\u{FF0B}' => '+',
        '\u{FF0C}' => ',',
        '\u{FF0D}' => '-',
        '\u{FF0E}' => '.',
        '\u{FF0F}' => '/',
        '\u{FF10}'..='\u{FF19}' => ((c as u32 - 0xFF10) as u8 + b'0') as char,
        '\u{FF1A}' => ':',
        '\u{FF1B}' => ';',
        '\u{FF1C}' => '<',
        '\u{FF1D}' => '=',
        '\u{FF1E}' => '>',
        '\u{FF1F}' => '?',
        '\u{FF20}' => '@',
        '\u{FF21}'..='\u{FF3A}' => ((c as u32 - 0xFF21) as u8 + b'A') as char,
        '\u{FF3B}' => '[',
        '\u{FF3C}' => '\\',
        '\u{FF3D}' => ']',
        '\u{FF3E}' => '^',
        '\u{FF3F}' => '_',
        '\u{FF40}' => '`',
        '\u{FF41}'..='\u{FF5A}' => ((c as u32 - 0xFF41) as u8 + b'a') as char,
        '\u{FF5B}' => '{',
        '\u{FF5C}' => '|',
        '\u{FF5D}' => '}',
        '\u{FF5E}' => '~',
        '\u{FF5F}' => '\u{2985}',
        '\u{FF60}' => '\u{2986}',
        '\u{FFE0}' => '\u{00A2}',
        '\u{FFE1}' => '\u{00A3}',
        '\u{FFE2}' => '\u{00AC}',
        '\u{FFE3}' => '\u{00AF}',
        '\u{FFE4}' => '\u{00A6}',
        '\u{FFE5}' => '\u{00A5}',
        '\u{FFE6}' => '\u{20A9}',
        _ => {
            return None;
        }
    };

    Some(c)
}

fn full_to_half_string(input: &str) -> Option<String> {
    let mut output = String::new();

    let mut it = input.char_indices();

    'escape: {
        for (index, c) in it.by_ref() {
            let Some(c) = full_to_half_char(c) else {
                continue;
            };

            output.push_str(&input[..index]);
            output.push(c);
            break 'escape;
        }

        return None;
    }

    for (_, c) in it {
        output.push(full_to_half_char(c).unwrap_or(c));
    }

    Some(output)
}

fn other_readings(
    output: &mut Vec<(Cow<'_, str>, stored::Id)>,
    text: &str,
    a: stored::Id,
    b: stored::Id,
    f: for<'a> fn(&'a Segment<'_>) -> &'a str,
) {
    let mut romanized = String::new();
    let mut other = String::new();

    for part in romaji::analyze(text) {
        romanized += part.romanize();
        other += f(&part);
    }

    output.push((Cow::Owned(romanized), a));
    output.push((Cow::Owned(other), b));
}

/// Convert a complete query into kana, using `f` to pick the script.
fn normalize_to_kana(input: &str, f: for<'a> fn(&'a Segment<'_>) -> &'a str) -> String {
    let input = expand_long_vowels(input).to_ascii_lowercase();
    let mut output = String::with_capacity(input.len());

    for part in romaji::analyze(&input).complete() {
        output.push_str(match f(&part) {
            "-" | "^" if output.chars().next_back().is_some_and(is_kana) => "ー",
            string => string,
        });
    }

    output
}

fn is_kana(c: char) -> bool {
    kana::is_hiragana(c) || kana::is_katakana(c)
}

/// Write out long vowels marked with an accent, as in `ryôri`.
fn expand_long_vowels(input: &str) -> Cow<'_, str> {
    if !input.contains(['ô', 'ō', 'û', 'ū']) {
        return Cow::Borrowed(input);
    }

    Cow::Owned(input.replace(['ô', 'ō'], "ou").replace(['û', 'ū'], "uu"))
}

/// Other spellings to look up for a query containing capitals or romaji.
fn other_spellings(query: &str) -> Vec<String> {
    let mut output = Vec::new();

    // Meanings and romanized readings are indexed in lowercase.
    let lowercase = query.to_lowercase();

    if lowercase != query {
        output.push(lowercase.clone());
    }

    let expanded = expand_long_vowels(&lowercase);

    if !expanded.bytes().any(|b| b.is_ascii_alphabetic()) {
        return output;
    }

    // Every reading is indexed in katakana, including those written in
    // hiragana.
    let katakana = normalize_to_kana(&lowercase, |s| s.katakana());

    if let Cow::Owned(expanded) = expanded {
        output.push(expanded);
    }

    if !katakana.bytes().any(|b| b.is_ascii_alphabetic()) {
        output.push(katakana);
    }

    output
}

/// The source to report for something found through [`other_spellings`].
fn romanized_source(source: Source) -> Source {
    match source {
        Source::Phrase {
            index: PhraseIndex::Hiragana | PhraseIndex::Katakana,
        } => Source::Phrase {
            index: PhraseIndex::Romanized,
        },
        Source::Name {
            index: NameIndex::Hiragana | NameIndex::Katakana,
        } => Source::Name {
            index: NameIndex::Romanized,
        },
        Source::Kanji { index } => Source::Kanji {
            index: match index {
                KanjiIndex::KunyomiHiragana | KanjiIndex::KunyomiKatakana => {
                    KanjiIndex::KunyomiRomanize
                }
                KanjiIndex::KunyomiFullHiragana | KanjiIndex::KunyomiFullKatakana => {
                    KanjiIndex::KunyomiFullRomanized
                }
                KanjiIndex::OnyomiHiragana | KanjiIndex::OnyomiKatakana => {
                    KanjiIndex::OnyomiRomanized
                }
                index => index,
            },
        },
        source => source,
    }
}

/// A loaded index.
pub struct Index {
    header: stored::IndexHeader,
    data: Data,
}

impl Index {
    /// Open an index.
    ///
    /// This fails if the index was built with an incompatible version, or its
    /// header or name can't be read.
    pub fn open(data: Data) -> Result<Self> {
        let buf = data.as_buf();
        let header = buf
            .load(Ref::<stored::GlobalHeader>::zero())
            .context(Message::Loading)?;

        if header.magic != DATABASE_MAGIC {
            return Err(Error::from(Message::MagicMismatch));
        }

        if header.version != DATABASE_VERSION {
            return Err(Error::from(Message::Outdated));
        }

        let header = *buf.load(header.index).context(Message::Loading)?;
        let index = Self { header, data };
        index.name()?;
        Ok(index)
    }

    /// Load the name of the index.
    pub fn name(&self) -> Result<&str> {
        self.data
            .as_buf()
            .load(self.header.name)
            .context(Message::Loading)
    }

    /// Get an entry from the database.
    fn entry_at(&self, id: Id) -> Result<Entry<'_>> {
        let Some(bytes) = self.data.as_buf().get(id.offset as usize..) else {
            return Err(Error::from(Message::MissingEntry(id.offset)));
        };

        Ok(match id.source {
            Source::Kanji { .. } => {
                Entry::Kanji(ENCODING.decode(bytes).context(Message::Decoding)?)
            }
            Source::Name { .. } => Entry::Name(ENCODING.decode(bytes).context(Message::Decoding)?),
            Source::Phrase { .. } | Source::Inflection { .. } => {
                Entry::Phrase(ENCODING.decode(bytes).context(Message::Decoding)?)
            }
        })
    }
}

#[derive(Clone)]
pub struct Database {
    indexes: Arc<[Index]>,
    disabled: Arc<[String]>,
}

impl Database {
    /// Open a sequence of indexes.
    pub fn open<I>(iter: I, config: &Config) -> Result<Self>
    where
        I: IntoIterator<Item = (Data, Location)>,
    {
        let mut indexes = Vec::new();
        let mut disabled = Vec::new();

        for (data, location) in iter {
            let index = match Index::open(data) {
                Ok(index) => index,
                Err(error) => {
                    log::error!("Failed to load index from {location}");
                    log::error!("Caused by: {error:#}");
                    continue;
                }
            };

            if !config.is_enabled(index.name()?) {
                disabled.push(index.name()?.to_owned());
                continue;
            }

            indexes.push(index);
        }

        Ok(Self {
            indexes: indexes.into(),
            disabled: disabled.into(),
        })
    }

    /// Get the identifiers of all installed indexes.
    pub fn installed(&self) -> Result<HashSet<String>> {
        let mut output = HashSet::with_capacity(self.indexes.len());

        for index in self.indexes.iter() {
            output.insert(
                index
                    .data
                    .as_buf()
                    .load(index.header.name)
                    .context(Message::Loading)?
                    .to_owned(),
            );
        }

        output.extend(self.disabled.iter().cloned());
        Ok(output)
    }

    /// Get the ids of the entries with the given sequence.
    pub fn sequence_to_id(&self, sequence: u32) -> Result<Vec<Id>> {
        let mut output = Vec::new();

        for (index, d) in self.indexes.iter().enumerate() {
            let Some(pos) = d
                .header
                .by_sequence
                .get(d.data.as_buf(), &sequence)
                .context(Message::Loading)?
            else {
                continue;
            };

            output.push(self.convert_id(index, stored::Id::phrase(pos.offset, pos.reading))?);
        }

        Ok(output)
    }

    /// Get the entry with the given id.
    pub fn entry_at(&self, id: Id) -> Result<Entry<'_>> {
        let i = self
            .indexes
            .get(id.index as usize)
            .context(Message::MissingIndex)?;
        i.entry_at(id)
    }

    /// Get kanji by character.
    pub fn literal_to_kanji(&self, literal: &str) -> Result<Option<kanjidic2::Character<'_>>> {
        for d in self.indexes.iter() {
            let Some(index) = d
                .header
                .by_kanji_literal
                .get(d.data.as_buf(), literal)
                .context(Message::Loading)?
            else {
                continue;
            };

            let Some(bytes) = d.data.as_buf().get(*index as usize..) else {
                return Err(Error::from(Message::MissingEntry(*index)));
            };

            return Ok(Some(ENCODING.decode(bytes).context(Message::Decoding)?));
        }

        Ok(None)
    }

    /// Get radicals by character.
    pub fn literal_to_radicals(&self, literal: &str) -> Result<Option<kradfile::Entry<'_>>> {
        for d in self.indexes.iter() {
            let Some(index) = d
                .header
                .radicals
                .get(d.data.as_buf(), literal)
                .context(Message::Loading)?
            else {
                continue;
            };

            let Some(bytes) = d.data.as_buf().get(*index as usize..) else {
                return Err(Error::from(Message::MissingEntry(*index)));
            };

            return Ok(Some(ENCODING.decode(bytes).context(Message::Decoding)?));
        }

        Ok(None)
    }

    /// Get the entry with the given sequence.
    pub fn sequence_to_entry(&self, sequence: u32) -> Result<Option<jmdict::Entry<'_>>> {
        for d in self.indexes.iter() {
            let Some(pos) = d
                .header
                .by_sequence
                .get(d.data.as_buf(), &sequence)
                .context(Message::Loading)?
            else {
                continue;
            };

            let Some(bytes) = d.data.as_buf().get(pos.offset as usize..) else {
                return Err(Error::from(Message::MissingEntry(pos.offset)));
            };

            return Ok(Some(ENCODING.decode(bytes).context(Message::Decoding)?));
        }

        Ok(None)
    }

    /// Get indexes by part of speech.
    #[tracing::instrument(skip_all)]
    pub fn by_pos(&self, pos: Set<PartOfSpeech>) -> Result<Vec<Id>> {
        let mut unique = BTreeSet::new();
        let mut output = Vec::new();

        for (index, d) in self.indexes.iter().enumerate() {
            let mut first = true;
            unique.clear();

            for pos in pos.iter() {
                let Some(by_pos) = d
                    .header
                    .by_pos
                    .get(d.data.as_buf(), &pos)
                    .context(Message::Loading)?
                else {
                    unique.clear();
                    break;
                };

                let by_pos = d.data.as_buf().load(*by_pos).context(Message::Loading)?;

                if first {
                    first = false;
                    unique.extend(by_pos.iter().copied());
                } else {
                    let by_pos = by_pos.iter().collect::<HashSet<_>>();
                    unique.retain(|pos| by_pos.contains(pos));
                }
            }

            for pos in &unique {
                tracing::trace!(?pos);
                output.push(self.convert_id(index, stored::Id::phrase(pos.offset, pos.reading))?);
            }
        }

        tracing::trace!(output = output.len());
        Ok(output)
    }

    /// Get the ids of every phrase and kanji.
    #[tracing::instrument(skip_all)]
    pub fn all(&self) -> Result<Vec<Id>> {
        let mut output = Vec::new();

        for (index, d) in self.indexes.iter().enumerate() {
            for result in d.header.phrases.iter() {
                let id = *d.data.as_buf().load(result).context(Message::Loading)?;
                let id = stored::Id::phrase(id, PhraseIndex::Entry);
                output.push(self.convert_id(index, id)?);
            }

            for result in d.header.kanji.iter() {
                let id = *d.data.as_buf().load(result).context(Message::Loading)?;
                let id = stored::Id::kanji(id, KanjiIndex::Entry);
                output.push(self.convert_id(index, id)?);
            }
        }

        Ok(output)
    }

    /// Perform a free text lookup.
    #[tracing::instrument(skip_all)]
    pub fn lookup(&self, query: &str) -> Result<Vec<Id>> {
        let mut output = Vec::new();

        if query.is_empty() {
            return Ok(output);
        }

        if query.chars().all(|c| matches!(c, '*' | '＊')) {
            for (index, d) in self.indexes.iter().enumerate() {
                for result in d.header.phrases.iter() {
                    let id = *d.data.as_buf().load(result).context(Message::Loading)?;
                    let id = stored::Id::phrase(id, PhraseIndex::Entry);
                    output.push(self.convert_id(index, id)?);
                }
            }

            return Ok(output);
        }

        let mut seen = HashSet::new();

        self.lookup_spelling(query, |id| {
            if seen.insert(id) {
                output.push(id);
            }
        })?;

        for spelling in other_spellings(query) {
            self.lookup_spelling(&spelling, |mut id| {
                id.source = romanized_source(id.source);

                if seen.insert(id) {
                    output.push(id);
                }
            })?;
        }

        if !query.contains(['*', '＊']) {
            self.visit_inflections(query, |index, offset, _entry, reading, inflection| {
                output.push(Id {
                    index: index as u32,
                    offset,
                    source: Source::Inflection {
                        data: InflectionData {
                            reading,
                            inflection,
                        },
                    },
                });
            })?;
        }

        Ok(output)
    }

    /// Look up exactly what is given, apart from expanding wildcards.
    fn lookup_spelling<F>(&self, query: &str, mut f: F) -> Result<()>
    where
        F: FnMut(Id),
    {
        let Some((prefix, suffix)) = query.split_once(['*', '＊']) else {
            for (n, d) in self.indexes.iter().enumerate() {
                if let Some(lookup) = d
                    .header
                    .lookup
                    .get(d.data.as_buf(), query)
                    .context(Message::Loading)?
                {
                    for id in lookup {
                        f(self.convert_id(n, *id)?);
                    }
                }
            }

            return Ok(());
        };

        // The tail is empty if the query ends with a wildcard.
        let (middle, tail) = suffix.rsplit_once(['*', '＊']).unwrap_or(("", suffix));

        let middle = middle
            .split(['*', '＊'])
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();

        for (n, d) in self.indexes.iter().enumerate() {
            'outer: for id in d.header.lookup.iter_in(d.data.as_buf(), prefix) {
                let (string, id) = id.context(Message::Loading)?;

                let Some(mut rest) = string.strip_prefix(prefix.as_bytes()) else {
                    continue;
                };

                for part in &middle {
                    let Some(next) = memchr::memmem::find(rest, part.as_bytes()) else {
                        continue 'outer;
                    };

                    rest = rest.get(next + part.len()..).unwrap_or_default();
                }

                if !rest.ends_with(tail.as_bytes()) {
                    continue;
                }

                f(self.convert_id(n, *id)?);
            }
        }

        Ok(())
    }

    #[tracing::instrument(skip_all)]
    fn convert_id(&self, index: usize, id: stored::Id) -> Result<Id> {
        Ok(Id {
            index: index as u32,
            offset: id.offset,
            source: self.convert_source(index, id.source)?,
        })
    }

    #[tracing::instrument(skip_all)]
    fn convert_source(&self, _index: usize, source: stored::Source) -> Result<Source> {
        Ok(match source {
            stored::Source::Kanji { index } => Source::Kanji { index },
            stored::Source::Phrase { index } => Source::Phrase { index },
            stored::Source::Name { index } => Source::Name { index },
        })
    }

    fn visit_inflections<F>(&self, query: &str, mut f: F) -> Result<()>
    where
        F: FnMut(usize, u32, &jmdict::Entry<'_>, inflection::Reading, Inflection),
    {
        if query.is_empty() {
            return Ok(());
        }

        let normalized = normalize_to_kana(query, |s| s.hiragana());

        if normalized.is_empty() || normalized.chars().any(|c| c.is_ascii_alphabetic()) {
            return Ok(());
        }

        let mut stems = inflection::stem(&normalized);
        stems.retain(|stem| !(stem.inflection.is_empty() && stem.dictionary == normalized));

        if normalized != query && !query.chars().any(|c| c.is_ascii_alphabetic()) {
            for stem in inflection::stem(query) {
                if stem.inflection.is_empty() && stem.dictionary == query {
                    continue;
                }

                stems.push(stem);
            }
        }

        if stems.is_empty() {
            return Ok(());
        }

        let mut by_dictionary = BTreeMap::<&str, Vec<&inflection::Stem>>::new();

        for stem in &stems {
            by_dictionary
                .entry(stem.dictionary.as_str())
                .or_default()
                .push(stem);
        }

        let mut candidates = BTreeMap::<(usize, u32), Vec<&inflection::Stem>>::new();

        for (dict, dict_stems) in by_dictionary {
            for (index, d) in self.indexes.iter().enumerate() {
                let Some(lookup) = d
                    .header
                    .lookup
                    .get(d.data.as_buf(), dict)
                    .context(Message::Loading)?
                else {
                    continue;
                };

                for stored_id in lookup {
                    if !matches!(
                        stored_id.source,
                        stored::Source::Phrase {
                            index: PhraseIndex::Kanji | PhraseIndex::Hiragana
                        }
                    ) {
                        continue;
                    }

                    candidates
                        .entry((index, stored_id.offset))
                        .or_default()
                        .extend_from_slice(&dict_stems);
                }
            }
        }

        for ((index, offset), entry_stems) in candidates {
            let d = &self.indexes[index];
            let Some(bytes) = d.data.as_buf().get(offset as usize..) else {
                return Err(Error::from(Message::MissingEntry(offset)));
            };
            let entry: jmdict::Entry<'_> = ENCODING.decode(bytes).context(Message::Decoding)?;

            for (reading, inflection) in inflection::match_stems(entry_stems, &entry) {
                f(index, offset, &entry, reading, inflection);
            }
        }

        Ok(())
    }

    /// Perform the given search.
    pub fn search(&self, input: &str) -> Result<Search<'_>> {
        self.search_best(input, usize::MAX)
    }

    /// Perform the given search, returning at most `limit` each of the best
    /// phrases, names and characters.
    #[tracing::instrument(skip_all)]
    pub fn search_best(&self, input: &str, limit: usize) -> Result<Search<'_>> {
        let query = crate::search::parse(input);
        let mut characters = Characters::new(self, limit);
        let mut ids = Vec::new();

        for (n, phrase) in query.phrases.iter().enumerate() {
            for c in phrase.chars() {
                characters.look_up(c)?;
            }

            let current = self.lookup(phrase)?;

            if n == 0 {
                ids = current;
                continue;
            }

            let current = current.iter().map(Id::key).collect::<HashSet<_>>();
            ids.retain(|id| current.contains(&id.key()));
        }

        let mut phrases = Matches::default();
        let mut names = Matches::default();

        for id in ids {
            match id.source {
                Source::Kanji { .. } => characters.insert(id)?,
                Source::Phrase { .. } | Source::Inflection { .. } => phrases.insert(id),
                Source::Name { .. } => names.insert(id),
            }
        }

        let (phrases, total_phrases) = self.rank(&query, phrases, limit, &mut characters)?;
        let (names, total_names) = self.rank(&query, names, limit, &mut characters)?;

        let phrases = phrases.into_iter().filter_map(|(data, entry)| match entry {
            Entry::Phrase(entry) => Some((data, entry)),
            _ => None,
        });

        let names = names.into_iter().filter_map(|(data, entry)| match entry {
            Entry::Name(entry) => Some((data, entry)),
            _ => None,
        });

        Ok(Search {
            phrases: phrases.collect(),
            names: names.collect(),
            total_phrases,
            total_names,
            total_characters: characters.literals.len(),
            characters: characters.output,
        })
    }

    /// Order matches by weight, and return the `limit` best ones with how many
    /// there are in total.
    ///
    /// The weight depends on the content of an entry, so each is decoded, but
    /// only the ones returned are kept in memory.
    fn rank<'this>(
        &'this self,
        query: &SearchQuery<'_>,
        matches: Matches,
        limit: usize,
        characters: &mut Characters<'this>,
    ) -> Result<(Vec<(EntryResultKey, Entry<'this>)>, usize)> {
        let mut ranked = Vec::with_capacity(matches.found.len());
        // Where each character is first used once the entries are ordered.
        let mut first_use = HashMap::<char, (Reverse<Weight>, usize, usize)>::new();
        let mut missing = HashSet::new();
        let mut buf = String::new();

        for (id, sources) in matches.found {
            let entry = self.entry_at(id)?;

            if !query.entities.is_empty() {
                missing.clear();
                missing.extend(query.entities.iter().copied());

                match &entry {
                    Entry::Phrase(entry) => entry.visit_entities(&mut buf, |entity| {
                        missing.remove(entity);
                    }),
                    Entry::Name(entry) => entry.visit_entities(|entity| {
                        missing.remove(entity);
                    }),
                    Entry::Kanji(..) => {}
                }

                if !missing.is_empty() {
                    continue;
                }
            }

            let inflection = sources.iter().any(Source::is_inflection);

            let weight = query
                .phrases
                .iter()
                .map(|phrase| match &entry {
                    Entry::Phrase(entry) => entry.weight(phrase, inflection),
                    Entry::Name(entry) => entry.weight(phrase),
                    Entry::Kanji(entry) => entry.weight(phrase),
                })
                .sum::<Weight>();

            let order = ranked.len();
            let mut uses = 0usize..;

            let mut visit = |text: &str| {
                for (c, n) in text.chars().filter(|&c| maybe_kanji(c)).zip(&mut uses) {
                    let at = (Reverse(weight), order, n);
                    let first = first_use.entry(c).or_insert(at);
                    *first = at.min(*first);
                }
            };

            match &entry {
                Entry::Phrase(entry) => entry.kanji_elements.iter().for_each(|k| visit(k.text)),
                Entry::Name(entry) => entry.kanji.iter().for_each(|k| visit(k)),
                Entry::Kanji(..) => {}
            }

            let data = EntryResultKey {
                key: id.key(),
                sources,
                weight,
            };

            ranked.push((id, data));
        }

        let mut first_use = first_use.into_iter().collect::<Vec<_>>();
        first_use.sort_unstable_by_key(|&(_, at)| at);

        for (c, _) in first_use {
            characters.look_up(c)?;
        }

        let total = ranked.len();
        ranked.sort_by_key(|(_, data)| Reverse(data.weight));
        ranked.truncate(limit);

        let best = ranked
            .into_iter()
            .map(|(id, data)| Ok((data, self.entry_at(id)?)))
            .collect::<Result<_>>()?;

        Ok((best, total))
    }

    /// Analyze the given string, looking it up in the database and returning
    /// all prefix matching entries and their texts.
    pub fn analyze<'q>(&self, q: &'q str, start: usize) -> Result<Vec<(Weight, &'q str)>> {
        let Some(suffix) = q.get(start..) else {
            return Ok(Vec::new());
        };

        let mut results = HashMap::<_, Weight>::new();

        let mut it = suffix.chars();

        while !it.as_str().is_empty() {
            let prefix = it.as_str();

            let spellings = other_spellings(prefix);

            for spelling in iter::once(prefix).chain(spellings.iter().map(String::as_str)) {
                for (index, d) in self.indexes.iter().enumerate() {
                    let Some(values) = d
                        .header
                        .lookup
                        .get(d.data.as_buf(), spelling)
                        .context(Message::Loading)?
                    else {
                        continue;
                    };

                    for stored_id in values {
                        let id = self.convert_id(index, *stored_id)?;

                        let weight = match d.entry_at(id)? {
                            Entry::Phrase(e) => e.weight(prefix, id.source.is_inflection()),
                            Entry::Name(e) => e.weight(prefix).boost(0.5),
                            Entry::Kanji(e) => e.weight(prefix).boost(0.5),
                        };

                        let best = results.entry(prefix).or_insert(weight);
                        *best = best.best(weight);
                    }
                }
            }

            self.visit_inflections(prefix, |_index, _offset, entry, _reading, _inflection| {
                let weight = entry.weight(prefix, true);
                let best = results.entry(prefix).or_insert(weight);
                *best = best.best(weight);
            })?;

            it.next_back();
        }

        // Weights can collide between different prefixes, so collect into a
        // vector instead of keying by weight.
        let mut inputs = results
            .into_iter()
            .map(|(string, weight)| (weight, string))
            .collect::<Vec<_>>();

        inputs.sort_by_key(|&(weight, string)| Reverse((weight, string.len())));
        Ok(inputs)
    }
}
