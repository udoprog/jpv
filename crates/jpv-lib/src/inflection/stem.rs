//! Reverse inflection (stemming) for Japanese verbs and adjectives.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use fixed_map::Set;

use crate::inflection::conjugate::{reading_permutations, Reading};
use crate::inflection::{Inflection, WordClass};
use crate::jmdict::Entry;
use crate::PartOfSpeech;

/// A candidate dictionary form produced by stemming a surface string.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Stem {
    /// Candidate dictionary form (kanji+okurigana or kana).
    pub dictionary: String,
    /// Exact inflection forms identified.
    pub inflection: Inflection,
    /// Conjugable word class that produced this candidate.
    pub class: WordClass,
}

impl Stem {
    /// Test whether a JMdict [`PartOfSpeech`] is compatible with this stem.
    pub fn matches_pos(&self, pos: PartOfSpeech) -> bool {
        self.class.matches_pos(pos)
    }

    /// Match this stemmed candidate against a JMdict entry, returning every
    /// [`Reading`] whose kanji or reading form and part of speech match.
    pub fn match_entry(&self, entry: &Entry<'_>) -> Vec<Reading> {
        let readings = reading_permutations(entry);
        let mut out = Vec::new();

        for &(kanji, reading, pos) in &readings {
            if let Some(r) = match_permutation(self, kanji, reading, pos) {
                out.push(r);
            }
        }

        out
    }
}

fn match_permutation(
    stem: &Stem,
    kanji: Option<(usize, &str)>,
    reading: (usize, &str),
    pos: Set<PartOfSpeech>,
) -> Option<Reading> {
    if !pos.iter().any(|p| stem.class.matches_pos(p)) {
        return None;
    }

    let (_, kanji_text) = kanji.unwrap_or(reading);
    let (_, reading_text) = reading;

    if stem.class.split(kanji_text, reading_text).is_none() {
        return None;
    }

    if kanji_text != stem.dictionary && reading_text != stem.dictionary {
        return None;
    }

    if let Some((i, _)) = kanji {
        if i >= u8::MAX as usize {
            return None;
        }
    }

    if reading.0 >= u8::MAX as usize {
        return None;
    }

    Some(Reading {
        kanji: kanji.map(|(i, _)| i as u8).unwrap_or(u8::MAX),
        reading: reading.0 as u8,
    })
}

/// Match a collection of stemmed candidates against a JMdict entry, returning
/// unique `(Reading, Inflection)` pairs.
pub fn match_stems<'a>(
    stems: impl IntoIterator<Item = &'a Stem>,
    entry: &Entry<'_>,
) -> Vec<(Reading, Inflection)> {
    let readings = reading_permutations(entry);
    let mut matches = BTreeSet::new();

    for stem in stems {
        for &(kanji, reading, pos) in &readings {
            if let Some(r) = match_permutation(stem, kanji, reading, pos) {
                matches.insert((r, stem.inflection));
            }
        }
    }

    matches.into_iter().collect()
}

/// Stem a surface string and match all candidates against a JMdict entry.
pub fn match_entry(surface: &str, entry: &Entry<'_>) -> Vec<(Reading, Inflection)> {
    let stems = stem(surface);
    match_stems(&stems, entry)
}

/// How to undo one inflection, once its surface ending has been removed.
struct Rule {
    ending: &'static str,
    class: WordClass,
    inflection: Inflection,
}

#[derive(Default)]
struct Rules {
    /// Rules by the surface ending they apply to.
    by_suffix: HashMap<String, Vec<Rule>>,
    /// The length of the longest surface ending.
    max_bytes: usize,
}

static RULES: LazyLock<Rules> = LazyLock::new(build_rules);

fn build_rules() -> Rules {
    let mut rules = Rules::default();

    for &class in WordClass::ALL {
        class.rows(|row| {
            for ending in class.endings() {
                let mut suffix = String::from(ending.head(&row));
                suffix.extend(row.suffix);

                rules.max_bytes = rules.max_bytes.max(suffix.len());
                rules.by_suffix.entry(suffix).or_default().push(Rule {
                    ending: ending.text,
                    class,
                    inflection: row.inflection,
                });
            }
        });
    }

    rules
}

/// Stem a Japanese surface string (kanji+okurigana or kana) into all candidate
/// dictionary forms, along with their exact [`Inflection`] and [`WordClass`].
pub fn stem(surface: &str) -> Vec<Stem> {
    if surface.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let min_start = surface.len().saturating_sub(RULES.max_bytes);

    let splits = surface
        .char_indices()
        .map(|(i, _)| i)
        .chain([surface.len()])
        .filter(|&i| i >= min_start)
        .filter_map(|i| surface.split_at_checked(i));

    for (base, suffix) in splits {
        for rule in RULES.by_suffix.get(suffix).into_iter().flatten() {
            if base.is_empty() && !rule.class.is_ending_word() {
                continue;
            }

            out.push(Stem {
                dictionary: format!("{base}{}", rule.ending),
                inflection: rule.inflection,
                class: rule.class,
            });
        }
    }

    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use fixed_map::Set;

    use crate::inflection::conjugate;
    use crate::jmdict::{Entry, KanjiElement, ReadingElement, Sense};
    use crate::PartOfSpeech;

    use super::{match_entry, stem, WordClass};

    fn make_entry<'a>(kanji: &[&'a str], readings: &[&'a str], pos: &[PartOfSpeech]) -> Entry<'a> {
        let mut pos_set = Set::new();

        for &p in pos {
            pos_set.insert(p);
        }

        Entry {
            sequence: 1,
            kanji_elements: kanji
                .iter()
                .map(|&text| KanjiElement {
                    text,
                    priority: Vec::new(),
                    info: Set::new(),
                })
                .collect(),
            reading_elements: readings
                .iter()
                .map(|&text| ReadingElement {
                    text,
                    no_kanji: false,
                    reading_string: HashSet::new(),
                    priority: Vec::new(),
                    info: Set::new(),
                })
                .collect(),
            senses: vec![Sense {
                pos: pos_set,
                stagk: Vec::new(),
                stagr: Vec::new(),
                xref: Vec::new(),
                antonym: Vec::new(),
                field: Set::new(),
                misc: Set::new(),
                info: None,
                dialect: Set::new(),
                gloss: Vec::new(),
                source_language: Vec::new(),
                examples: Vec::new(),
            }],
        }
    }

    fn assert_round_trip(entry: &Entry<'_>) {
        let conjugated = conjugate(entry);
        assert!(
            !conjugated.is_empty(),
            "expected conjugations for {:?}",
            entry
        );

        let mut total_checked = 0usize;

        for (reading, inflections, _) in &conjugated {
            assert!(
                !inflections.inflections.is_empty(),
                "expected non-empty inflections for {:?}",
                reading
            );

            for (&inflection, pair) in inflections.iter() {
                let kanji_surface = format!("{}{}", pair.text(), pair.suffix());
                let reading_surface = format!("{}{}", pair.reading(), pair.suffix());

                let mut surfaces = BTreeSet::new();
                surfaces.insert(kanji_surface);
                surfaces.insert(reading_surface);

                for surface in surfaces {
                    let matched = match_entry(&surface, entry);
                    assert!(
                        matched.contains(&(*reading, inflection)),
                        "surface `{surface}` did not stem back to ({reading:?}, {inflection:?}); got: {matched:?}"
                    );
                    total_checked += 1;
                }
            }
        }

        assert!(total_checked > 0);
    }

    #[test]
    fn round_trip_ichidan() {
        assert_round_trip(&make_entry(
            &["食べる"],
            &["たべる"],
            &[PartOfSpeech::VerbIchidan],
        ));
        assert_round_trip(&make_entry(&[], &["たべる"], &[PartOfSpeech::VerbIchidan]));
        assert_round_trip(&make_entry(
            &["呉れる"],
            &["くれる"],
            &[PartOfSpeech::VerbIchidanS],
        ));
    }

    #[test]
    fn round_trip_all_godan_classes() {
        let cases: &[(&[&str], &[&str], PartOfSpeech)] = &[
            (&["行く"], &["いく"], PartOfSpeech::VerbGodanKS),
            (&[], &["いく"], PartOfSpeech::VerbGodanKS),
            (&["問う"], &["とう"], PartOfSpeech::VerbGodanUS),
            (&[], &["とう"], PartOfSpeech::VerbGodanUS),
            (&["買う"], &["かう"], PartOfSpeech::VerbGodanU),
            (&["待つ"], &["まつ"], PartOfSpeech::VerbGodanT),
            (&["走る"], &["はしる"], PartOfSpeech::VerbGodanR),
            (&["有る"], &["ある"], PartOfSpeech::VerbGodanRI),
            (&["下さる"], &["くださる"], PartOfSpeech::VerbGodanAru),
            (&["得る"], &["うる"], PartOfSpeech::VerbGodanUru),
            (&["書く"], &["かく"], PartOfSpeech::VerbGodanK),
            (&["泳ぐ"], &["およぐ"], PartOfSpeech::VerbGodanG),
            (&["読む"], &["よむ"], PartOfSpeech::VerbGodanM),
            (&["遊ぶ"], &["あそぶ"], PartOfSpeech::VerbGodanB),
            (&["死ぬ"], &["しぬ"], PartOfSpeech::VerbGodanN),
            (&["話す"], &["はなす"], PartOfSpeech::VerbGodanS),
        ];

        for &(kanji, readings, pos) in cases {
            assert_round_trip(&make_entry(kanji, readings, &[pos]));
            if !kanji.is_empty() {
                assert_round_trip(&make_entry(&[], readings, &[pos]));
            }
        }
    }

    #[test]
    fn round_trip_irregular_verbs() {
        assert_round_trip(&make_entry(
            &[],
            &["する"],
            &[PartOfSpeech::VerbSuruSpecial],
        ));
        assert_round_trip(&make_entry(
            &["為る"],
            &["する"],
            &[PartOfSpeech::VerbSuruSpecial],
        ));
        assert_round_trip(&make_entry(
            &["勉強する"],
            &["べんきょうする"],
            &[PartOfSpeech::VerbSuruIncluded],
        ));
        assert_round_trip(&make_entry(
            &["来る", "來る"],
            &["くる"],
            &[PartOfSpeech::VerbKuru],
        ));
        assert_round_trip(&make_entry(&[], &["くる"], &[PartOfSpeech::VerbKuru]));
        assert_round_trip(&make_entry(
            &["持って来る"],
            &["もってくる"],
            &[PartOfSpeech::VerbKuru],
        ));
    }

    #[test]
    fn round_trip_adjectives() {
        assert_round_trip(&make_entry(
            &["高い"],
            &["たかい"],
            &[PartOfSpeech::AdjectiveI],
        ));
        assert_round_trip(&make_entry(&[], &["たかい"], &[PartOfSpeech::AdjectiveI]));

        assert_round_trip(&make_entry(
            &["良い", "好い"],
            &["いい", "よい"],
            &[PartOfSpeech::AdjectiveIx],
        ));
        assert_round_trip(&make_entry(&[], &["いい"], &[PartOfSpeech::AdjectiveIx]));
        assert_round_trip(&make_entry(&[], &["よい"], &[PartOfSpeech::AdjectiveIx]));
        assert_round_trip(&make_entry(
            &["格好良い"],
            &["かっこういい"],
            &[PartOfSpeech::AdjectiveIx],
        ));

        assert_round_trip(&make_entry(
            &["静か"],
            &["しずか"],
            &[PartOfSpeech::AdjectiveNa],
        ));
        assert_round_trip(&make_entry(&[], &["しずか"], &[PartOfSpeech::AdjectiveNa]));
    }

    #[test]
    fn negative_pos_and_bogus_stems() {
        // Non-matching POS: noun should never match conjugated forms.
        let noun = make_entry(&["食べる"], &["たべる"], &[PartOfSpeech::Noun]);
        assert!(match_entry("食べた", &noun).is_empty());
        assert!(match_entry("食べていた", &noun).is_empty());

        // Wrong verb class: ichidan conjugation on a godan-r verb.
        let godan_r = make_entry(&["走る"], &["はしる"], &[PartOfSpeech::VerbGodanR]);
        assert!(match_entry("走た", &godan_r).is_empty());
        assert!(match_entry("走ない", &godan_r).is_empty());
        assert!(!match_entry("走った", &godan_r).is_empty());

        // Godan-k vs godan-ks (行く): 行いた is not valid for VerbGodanKS.
        let iku = make_entry(&["行く"], &["いく"], &[PartOfSpeech::VerbGodanKS]);
        assert!(match_entry("行いた", &iku).is_empty());
        assert!(!match_entry("行った", &iku).is_empty());

        // Normal godan-k (書く): 書った is not valid for VerbGodanK.
        let kaku = make_entry(&["書く"], &["かく"], &[PartOfSpeech::VerbGodanK]);
        assert!(match_entry("書った", &kaku).is_empty());
        assert!(!match_entry("書いた", &kaku).is_empty());

        // Allowlisted non-matching ending (e.g. 買い増す tagged ichidan).
        let mismatch = make_entry(&["買い増す"], &["かいます"], &[PartOfSpeech::VerbIchidan]);
        assert!(match_entry("買い増した", &mismatch).is_empty());

        // Empty input produces no stems.
        assert!(stem("").is_empty());

        // Bogus empty-stem candidates are not emitted for regular classes.
        let ta_stems = stem("た");
        assert!(!ta_stems.iter().any(|s| s.dictionary == "る"));
        assert!(!ta_stems.iter().any(|s| s.dictionary.is_empty()));
        assert!(!ta_stems
            .iter()
            .any(|s| s.class == WordClass::Ichidan && s.inflection == crate::inflect!(Past)));

        // Bogus kanji-excluded forms do not match.
        let kuru = make_entry(&["来る"], &["くる"], &[PartOfSpeech::VerbKuru]);
        assert!(match_entry("来きた", &kuru).is_empty());

        let ii = make_entry(&["良い"], &["よい"], &[PartOfSpeech::AdjectiveIx]);
        assert!(match_entry("良いかった", &ii).is_empty());
        assert!(match_entry("よい", &ii).is_empty());

        let suru = make_entry(&["為る"], &["する"], &[PartOfSpeech::VerbSuruSpecial]);
        assert!(match_entry("為した", &suru).is_empty());
    }
}
