use std::collections::HashSet;
use std::fmt::{self, Write};

use fixed_map::Set;
use musli::{Decode, Encode};
use serde::{Deserialize, Serialize};

use crate::entities::{Dialect, Field, KanjiInfo, Miscellaneous, PartOfSpeech, ReadingInfo};
use crate::priority::Priority;
use crate::Weight;

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct Entry<'a> {
    pub sequence: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[borrowed_attr(serde(borrow))]
    pub reading_elements: Vec<ReadingElement<'a>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[borrowed_attr(serde(borrow))]
    pub kanji_elements: Vec<KanjiElement<'a>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[borrowed_attr(serde(borrow))]
    pub senses: Vec<Sense<'a>>,
}

impl Entry<'_> {
    /// Return all unique entities associated with an entry.
    pub fn visit_entities(&self, buf: &mut String, mut f: impl FnMut(&str)) {
        for sense in &self.senses {
            for pos in sense.pos.iter() {
                f(pos.ident());

                if let Some(name) = pos.generic() {
                    f(name);
                }
            }

            for misc in sense.misc.iter() {
                f(misc.ident());
            }

            for dialect in sense.dialect.iter() {
                f(dialect.ident());
            }

            for field in sense.field.iter() {
                f(field.ident());
            }
        }

        for reading in &self.reading_elements {
            for priority in reading.priority.iter() {
                buf.clear();
                _ = write!(buf, "{priority}");
                f(buf);
                f(priority.category());
            }

            for info in reading.info.iter() {
                f(info.ident());
            }
        }

        for kanji in &self.kanji_elements {
            for priority in kanji.priority.iter() {
                buf.clear();
                _ = write!(buf, "{priority}");
                f(buf);
                f(priority.category());
            }

            for info in kanji.info.iter() {
                f(info.ident());
            }
        }

        buf.clear();
    }

    /// Keep the senses whose glosses are in `lang`, a JMdict ISO 639-2 code
    /// such as `ger`, followed by every English sense, since only those carry
    /// part of speech, tags and examples. When the entry has nothing in
    /// `lang`, or `lang` is English, only the English senses are kept, and
    /// when it has neither, every sense is.
    pub fn retain_lang(&mut self, lang: &str) {
        let has_lang = lang != DEFAULT_LANGUAGE && self.senses.iter().any(|s| s.is_lang(lang));

        if !has_lang {
            if self.senses.iter().any(|s| s.is_lang(DEFAULT_LANGUAGE)) {
                self.senses.retain(|s| s.is_lang(DEFAULT_LANGUAGE));
            }

            return;
        }

        let senses = core::mem::take(&mut self.senses);
        let (mut chosen, rest): (Vec<_>, Vec<_>) =
            senses.into_iter().partition(|s| s.is_lang(lang));
        chosen.extend(rest.into_iter().filter(|s| s.is_lang(DEFAULT_LANGUAGE)));
        self.senses = chosen;
    }

    /// Entry weight.
    pub fn weight(&self, input: &str, conjugation: bool) -> Weight {
        // Boost based on exact query.
        let mut query = 1.0f32;
        // Store the priority which performs the maximum boost.
        let mut priority = 1.0f32;
        // Perform boost by number of senses, maximum boost at 10 senses.
        // Only English senses count, so that merged glosses in other
        // languages don't change the ranking.
        let senses = self
            .senses
            .iter()
            .filter(|s| s.is_lang(DEFAULT_LANGUAGE))
            .count();
        let sense_count = 1.0 + senses.min(10) as f32 / 10.0;
        // Conjugation boost.
        let conjugation = if conjugation { 1.2 } else { 1.0 };
        // Calculate length boost.
        let length = (input.chars().count().min(10) as f32 / 10.0) * 1.2;

        for element in &self.reading_elements {
            if element.text == input {
                if element.no_kanji || self.kanji_elements.iter().all(|k| k.is_rare()) {
                    query = query.max(3.0);
                } else {
                    query = query.max(2.0);
                }
            }

            for p in &element.priority {
                priority = priority.max(p.weight());
            }
        }

        for element in &self.kanji_elements {
            if element.text == input {
                query = query.max(3.0);
            }

            for p in &element.priority {
                priority = priority.max(p.weight());
            }
        }

        for sense in &self.senses {
            for gloss in &sense.gloss {
                if gloss.is_default_lang() && gloss.text == input {
                    query = query.max(1.5);
                }
            }
        }

        Weight::new(query * priority * sense_count * conjugation * length)
    }
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
#[musli(mode = Binary, packed)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct KanjiElement<'a> {
    pub text: &'a str,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub priority: Vec<Priority>,
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    #[musli(with = crate::musli::set)]
    #[copy]
    pub info: Set<KanjiInfo>,
}

impl KanjiElement<'_> {
    /// Test if kanji is rare.
    pub fn is_rare(&self) -> bool {
        self.info.contains(KanjiInfo::RareKanji)
    }

    /// Test if kanji is search only.
    pub fn is_search_only(&self) -> bool {
        self.info.contains(KanjiInfo::SearchOnlyKanji)
    }

    /// Debug the kanji element, while avoiding formatting elements which are
    /// not defined.
    pub fn debug_sparse(&self) -> impl fmt::Debug + '_ {
        struct DebugSparse<'a>(&'a KanjiElement<'a>);

        impl fmt::Debug for DebugSparse<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut f = f.debug_struct("KanjiElement");

                f.field("text", &self.0.text);

                if !self.0.priority.is_empty() {
                    f.field("priority", &self.0.priority);
                }

                if !self.0.info.is_empty() {
                    f.field("info", &self.0.info);
                }

                f.finish_non_exhaustive()
            }
        }

        DebugSparse(self)
    }
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
#[musli(mode = Binary, packed)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct ReadingElement<'a> {
    pub text: &'a str,
    pub no_kanji: bool,
    #[serde(default, skip_serializing_if = "HashSet::is_empty")]
    pub reading_string: HashSet<&'a str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub priority: Vec<Priority>,
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    #[musli(with = crate::musli::set)]
    #[copy]
    pub info: Set<ReadingInfo>,
}

impl ReadingElement<'_> {
    /// Debug the reading element, while avoiding formatting elements which are
    /// not defined.
    pub fn debug_sparse(&self) -> impl fmt::Debug + '_ {
        struct DebugSparse<'a>(&'a ReadingElement<'a>);

        impl fmt::Debug for DebugSparse<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut f = f.debug_struct("ReadingElement");

                f.field("text", &self.0.text);

                if self.0.no_kanji {
                    f.field("no_kanji", &self.0.no_kanji);
                }

                if !self.0.reading_string.is_empty() {
                    f.field("reading_string", &self.0.reading_string);
                }

                if !self.0.priority.is_empty() {
                    f.field("priority", &self.0.priority);
                }

                if !self.0.info.is_empty() {
                    f.field("info", &self.0.info);
                }

                f.finish_non_exhaustive()
            }
        }

        DebugSparse(self)
    }

    /// Test if kana is search only.
    pub fn is_search_only(&self) -> bool {
        self.info.contains(ReadingInfo::SearchOnlyKana)
    }

    /// Test if this reading applies to the given string.
    pub fn applies_to(&self, text: &str) -> bool {
        if self.no_kanji || self.is_search_only() {
            return false;
        }

        if self.reading_string.is_empty() {
            return true;
        }

        self.reading_string.contains(text)
    }
}

impl OwnedReadingElement {
    /// If the reading element applies to nothing.
    pub fn applies_to_nothing(&self) -> bool {
        self.no_kanji || self.is_search_only()
    }

    /// Test if kana is search only.
    pub fn is_search_only(&self) -> bool {
        self.info.contains(ReadingInfo::SearchOnlyKana)
    }

    /// Test if this reading applies to the given string.
    pub fn applies_to(&self, text: &str) -> bool {
        if self.applies_to_nothing() {
            return false;
        }

        if self.reading_string.is_empty() {
            return true;
        }

        self.reading_string.contains(text)
    }
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct Example<'a> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[borrowed_attr(serde(borrow))]
    pub sentences: Vec<ExampleSentence<'a>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[borrowed_attr(serde(borrow))]
    pub sources: Vec<ExampleSource<'a>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[borrowed_attr(serde(borrow))]
    pub texts: Vec<&'a str>,
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct ExampleSentence<'a> {
    pub text: &'a str,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<&'a str>,
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct ExampleSource<'a> {
    pub text: &'a str,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    #[musli(mode = Text, default, name = "type", skip_encoding_if = Option::is_none)]
    pub ty: Option<&'a str>,
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct Glossary<'a> {
    pub text: &'a str,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    #[musli(mode = Text, default, name = "type", skip_encoding_if = Option::is_none)]
    pub ty: Option<&'a str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(mode = Text, default, skip_encoding_if = Option::is_none)]
    pub lang: Option<&'a str>,
}

const DEFAULT_LANGUAGE: &str = "eng";

impl Glossary<'_> {
    /// Test if the gloss is in the default language (English).
    pub fn is_default_lang(&self) -> bool {
        self.lang.unwrap_or(DEFAULT_LANGUAGE) == DEFAULT_LANGUAGE
    }
}

#[borrowme::borrowme]
#[derive(Default, Clone, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct Sense<'a> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub xref: Vec<&'a str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gloss: Vec<Glossary<'a>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub info: Option<&'a str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stagk: Vec<&'a str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stagr: Vec<&'a str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_language: Vec<SourceLanguage<'a>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub antonym: Vec<&'a str>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<Example<'a>>,
    #[musli(with = crate::musli::set)]
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    #[copy]
    pub pos: Set<PartOfSpeech>,
    #[musli(with = crate::musli::set)]
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    #[copy]
    pub misc: Set<Miscellaneous>,
    #[musli(with = crate::musli::set)]
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    #[copy]
    pub dialect: Set<Dialect>,
    #[musli(with = crate::musli::set)]
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    #[copy]
    pub field: Set<Field>,
}

impl Sense<'_> {
    /// Test if sense applies to the current kanji.
    pub fn applies_to(&self, kanji: Option<&str>, reading: &str) -> bool {
        if let Some(kanji) = kanji {
            if !self.stagk.is_empty() && !self.stagk.contains(&kanji) {
                return false;
            }
        }

        self.stagr.is_empty() || self.stagr.contains(&reading)
    }

    /// Debug the sense element, while avoiding formatting elements which are
    /// not defined.
    pub fn debug_sparse(&self) -> impl fmt::Debug + '_ {
        struct DebugSparse<'a>(&'a Sense<'a>);

        impl fmt::Debug for DebugSparse<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                struct SparseDebug<'a>(&'a [SourceLanguage<'a>]);

                impl fmt::Debug for SparseDebug<'_> {
                    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        let mut f = f.debug_list();

                        for item in self.0 {
                            f.entry(&item.debug_sparse());
                        }

                        f.finish()
                    }
                }

                let mut f = f.debug_struct("Sense");

                if !self.0.pos.is_empty() {
                    f.field("pos", &self.0.pos);
                }

                if !self.0.xref.is_empty() {
                    f.field("xref", &self.0.xref);
                }

                if let Some(field) = self.0.info {
                    f.field("info", &field);
                }

                if !self.0.misc.is_empty() {
                    f.field("misc", &self.0.misc);
                }

                if !self.0.dialect.is_empty() {
                    f.field("dialect", &self.0.dialect);
                }

                if !self.0.stagk.is_empty() {
                    f.field("stagk", &self.0.stagk);
                }

                if !self.0.stagr.is_empty() {
                    f.field("stagr", &self.0.stagr);
                }

                if !self.0.field.is_empty() {
                    f.field("fields", &self.0.field);
                }

                if !self.0.source_language.is_empty() {
                    f.field("source_language", &SparseDebug(&self.0.source_language));
                }

                if !self.0.antonym.is_empty() {
                    f.field("antonym", &self.0.antonym);
                }

                f.finish_non_exhaustive()
            }
        }

        DebugSparse(self)
    }

    pub fn is_lang(&self, arg: &str) -> bool {
        for g in &self.gloss {
            if g.lang.unwrap_or(DEFAULT_LANGUAGE) == arg {
                return true;
            }
        }

        false
    }
}

#[borrowme::borrowme]
#[derive(Clone, Debug, Serialize, Deserialize, Encode, Decode)]
pub struct SourceLanguage<'a> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(mode = Text, default, skip_encoding_if = Option::is_none)]
    pub text: Option<&'a str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(mode = Text, default, skip_encoding_if = Option::is_none)]
    pub lang: Option<&'a str>,
    pub waseigo: bool,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    #[musli(mode = Text, default, name = "type", skip_encoding_if = Option::is_none)]
    pub ty: Option<&'a str>,
}

impl SourceLanguage<'_> {
    /// Debug the source language  element, while avoiding formatting elements
    /// which are not defined.
    pub fn debug_sparse(&self) -> impl fmt::Debug + '_ {
        struct DebugSparse<'a>(&'a SourceLanguage<'a>);

        impl fmt::Debug for DebugSparse<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut f = f.debug_struct("SourceLanguage");

                if let Some(field) = self.0.text {
                    f.field("text", &field);
                }

                if let Some(field) = self.0.lang {
                    f.field("lang", &field);
                }

                f.field("waseigo", &self.0.waseigo);

                if let Some(field) = self.0.ty {
                    f.field("ty", &field);
                }

                f.finish_non_exhaustive()
            }
        }

        DebugSparse(self)
    }
}
