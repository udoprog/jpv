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

    stem.class.split(kanji_text, reading_text)?;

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
    use std::collections::{BTreeSet, HashMap, HashSet};

    use fixed_map::Set;

    use crate::inflection::conjugate;
    use crate::jmdict::{Entry, KanjiElement, ReadingElement, Sense};
    use crate::PartOfSpeech;

    use crate::inflection::{Inflection, WordClass};

    use super::{match_entry, stem};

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

    fn all_entries() -> Vec<(WordClass, Entry<'static>)> {
        let words: &[(&str, &str, PartOfSpeech)] = &[
            ("食べる", "たべる", PartOfSpeech::VerbIchidan),
            ("呉れる", "くれる", PartOfSpeech::VerbIchidanS),
            ("行く", "いく", PartOfSpeech::VerbGodanKS),
            ("問う", "とう", PartOfSpeech::VerbGodanUS),
            ("買う", "かう", PartOfSpeech::VerbGodanU),
            ("待つ", "まつ", PartOfSpeech::VerbGodanT),
            ("走る", "はしる", PartOfSpeech::VerbGodanR),
            ("有る", "ある", PartOfSpeech::VerbGodanRI),
            ("下さる", "くださる", PartOfSpeech::VerbGodanAru),
            ("書く", "かく", PartOfSpeech::VerbGodanK),
            ("泳ぐ", "およぐ", PartOfSpeech::VerbGodanG),
            ("読む", "よむ", PartOfSpeech::VerbGodanM),
            ("遊ぶ", "あそぶ", PartOfSpeech::VerbGodanB),
            ("死ぬ", "しぬ", PartOfSpeech::VerbGodanN),
            ("話す", "はなす", PartOfSpeech::VerbGodanS),
            ("為る", "する", PartOfSpeech::VerbSuruIncluded),
            ("来る", "くる", PartOfSpeech::VerbKuru),
            ("高い", "たかい", PartOfSpeech::AdjectiveI),
            ("良い", "よい", PartOfSpeech::AdjectiveIx),
            ("静か", "しずか", PartOfSpeech::AdjectiveNa),
        ];

        words
            .iter()
            .map(|&(kanji, reading, pos)| {
                let class = WordClass::from_pos(pos).unwrap();
                (class, make_entry(&[kanji], &[reading], &[pos]))
            })
            .collect()
    }

    /// An inflection names a single form, so a class can't have two of them.
    #[test]
    fn inflections_are_unambiguous() {
        for &class in WordClass::ALL {
            let mut seen = HashMap::new();

            class.rows(|row| {
                let surface = format!("{}{}", row.head, row.suffix.concat());
                let old = seen.insert(row.inflection, surface.clone());

                assert!(
                    old.is_none(),
                    "{class:?} has {old:?} and {surface:?} for {:?}",
                    row.inflection
                );
            });
        }
    }

    #[test]
    fn expected_surfaces() {
        let cases: &[(WordClass, &[(&str, &str, Inflection)])] = &[
            (
                WordClass::Ichidan,
                &[
                    ("食べる", "たべる", inflect!()),
                    ("食べます", "たべます", inflect!(Honorific)),
                    ("食べない", "たべない", inflect!(Negative)),
                    ("食べた", "たべた", inflect!(Past)),
                    ("食べなかった", "たべなかった", inflect!(Past, Negative)),
                    (
                        "食べませんでした",
                        "たべませんでした",
                        inflect!(Past, Negative, Honorific),
                    ),
                    ("食べ", "たべ", inflect!(Stem)),
                    ("食べて", "たべて", inflect!(Te)),
                    ("食べなくて", "たべなくて", inflect!(Te, Negative)),
                    ("食べろ", "たべろ", inflect!(Command)),
                    ("食べよ", "たべよ", inflect!(Command, CommandYo)),
                    ("食べれば", "たべれば", inflect!(Hypothetical)),
                    (
                        "食べなければ",
                        "たべなければ",
                        inflect!(Hypothetical, Negative),
                    ),
                    ("食べりゃ", "たべりゃ", inflect!(Hypothetical, Conversation)),
                    (
                        "食べなけりゃ",
                        "たべなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    (
                        "食べなきゃ",
                        "たべなきゃ",
                        inflect!(Hypothetical, Negative, Kya),
                    ),
                    ("食べたら", "たべたら", inflect!(Conditional)),
                    ("食べよう", "たべよう", inflect!(Volitional)),
                    (
                        "食べただろう",
                        "たべただろう",
                        inflect!(Volitional, Past, Darou),
                    ),
                    ("食べられる", "たべられる", inflect!(Passive)),
                    ("食べられて", "たべられて", inflect!(Passive, Te)),
                    (
                        "食べられなかった",
                        "たべられなかった",
                        inflect!(Passive, Past, Negative),
                    ),
                    (
                        "食べられませんでした",
                        "たべられませんでした",
                        inflect!(Passive, Past, Negative, Honorific),
                    ),
                    (
                        "食べられている",
                        "たべられている",
                        inflect!(Passive, Te, TeIru),
                    ),
                    (
                        "食べられてる",
                        "たべられてる",
                        inflect!(Passive, Te, TeIru, Short),
                    ),
                    ("食べられる", "たべられる", inflect!(Potential)),
                    (
                        "食べられなければ",
                        "たべられなければ",
                        inflect!(Potential, Hypothetical, Negative),
                    ),
                    ("食べれる", "たべれる", inflect!(Potential, Short)),
                    (
                        "食べれない",
                        "たべれない",
                        inflect!(Potential, Short, Negative),
                    ),
                    ("食べさせる", "たべさせる", inflect!(Causative)),
                    ("食べさせた", "たべさせた", inflect!(Causative, Past)),
                    ("食べさせて", "たべさせて", inflect!(Causative, Te)),
                    (
                        "食べさせられる",
                        "たべさせられる",
                        inflect!(Causative, Passive),
                    ),
                    (
                        "食べさせられた",
                        "たべさせられた",
                        inflect!(Causative, Passive, Past),
                    ),
                    ("食べたい", "たべたい", inflect!(Tai)),
                    (
                        "食べたくなかった",
                        "たべたくなかった",
                        inflect!(Tai, Past, Negative),
                    ),
                    ("食べたくて", "たべたくて", inflect!(Tai, Te)),
                    ("食べたければ", "たべたければ", inflect!(Tai, Hypothetical)),
                    (
                        "食べやすくなかった",
                        "たべやすくなかった",
                        inflect!(EasyTo, Past, Negative),
                    ),
                    (
                        "食べにくくなかった",
                        "たべにくくなかった",
                        inflect!(HardTo, Past, Negative),
                    ),
                    ("食べたがる", "たべたがる", inflect!(TaGaRu)),
                    ("食べている", "たべている", inflect!(Te, TeIru)),
                    ("食べてる", "たべてる", inflect!(Te, TeIru, Short)),
                    (
                        "食べてない",
                        "たべてない",
                        inflect!(Te, TeIru, Short, Negative),
                    ),
                    ("食べていた", "たべていた", inflect!(Te, TeIru, Past)),
                    ("食べてある", "たべてある", inflect!(Te, TeAru)),
                    ("食べてない", "たべてない", inflect!(Te, TeAru, Negative)),
                    ("食べていく", "たべていく", inflect!(Te, TeIku)),
                    ("食べてく", "たべてく", inflect!(Te, TeIku, Short)),
                    ("食べておく", "たべておく", inflect!(Te, TeOku)),
                    ("食べとく", "たべとく", inflect!(Te, TeOku, Short)),
                    ("食べといた", "たべといた", inflect!(Te, TeOku, Short, Past)),
                    ("食べてくる", "たべてくる", inflect!(Te, TeKuru)),
                    ("食べてきた", "たべてきた", inflect!(Te, TeKuru, Past)),
                    (
                        "食べてこない",
                        "たべてこない",
                        inflect!(Te, TeKuru, Negative),
                    ),
                    (
                        "食べてしまった",
                        "たべてしまった",
                        inflect!(Te, TeShimau, Past),
                    ),
                    ("食べちゃう", "たべちゃう", inflect!(Chau)),
                    ("食べちゃった", "たべちゃった", inflect!(Chau, Past)),
                ],
            ),
            (
                WordClass::IchidanS,
                &[
                    ("呉れる", "くれる", inflect!()),
                    ("呉れ", "くれ", inflect!(Command)),
                    ("呉れよ", "くれよ", inflect!(Command, CommandYo)),
                    ("呉れた", "くれた", inflect!(Past)),
                    ("呉れない", "くれない", inflect!(Negative)),
                    ("呉れます", "くれます", inflect!(Honorific)),
                    ("呉れれば", "くれれば", inflect!(Hypothetical)),
                    ("呉れちゃう", "くれちゃう", inflect!(Chau)),
                ],
            ),
            (
                WordClass::GodanKS,
                &[
                    ("行く", "いく", inflect!()),
                    ("行った", "いった", inflect!(Past)),
                    ("行って", "いって", inflect!(Te)),
                    ("行かない", "いかない", inflect!(Negative)),
                    ("行きます", "いきます", inflect!(Honorific)),
                    ("行け", "いけ", inflect!(Command)),
                    ("行けば", "いけば", inflect!(Hypothetical)),
                    ("行きゃ", "いきゃ", inflect!(Hypothetical, Conversation)),
                    (
                        "行かなけりゃ",
                        "いかなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("行ける", "いける", inflect!(Potential)),
                    ("行こう", "いこう", inflect!(Volitional)),
                    ("行っちゃう", "いっちゃう", inflect!(Chau)),
                    ("行ったら", "いったら", inflect!(Conditional)),
                ],
            ),
            (
                WordClass::GodanUS,
                &[
                    ("問う", "とう", inflect!()),
                    ("問うた", "とうた", inflect!(Past)),
                    ("問うて", "とうて", inflect!(Te)),
                    ("問わない", "とわない", inflect!(Negative)),
                    ("問います", "といます", inflect!(Honorific)),
                    ("問うたら", "とうたら", inflect!(Conditional)),
                    ("問うちゃう", "とうちゃう", inflect!(Chau)),
                    ("問うとく", "とうとく", inflect!(Te, TeOku, Short)),
                ],
            ),
            (
                WordClass::GodanU,
                &[
                    ("買う", "かう", inflect!()),
                    ("買った", "かった", inflect!(Past)),
                    ("買って", "かって", inflect!(Te)),
                    ("買わない", "かわない", inflect!(Negative)),
                    ("買います", "かいます", inflect!(Honorific)),
                    ("買え", "かえ", inflect!(Command)),
                    ("買えば", "かえば", inflect!(Hypothetical)),
                    (
                        "買わなけりゃ",
                        "かわなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("買おう", "かおう", inflect!(Volitional)),
                    ("買える", "かえる", inflect!(Potential)),
                    ("買われる", "かわれる", inflect!(Passive)),
                    ("買わせる", "かわせる", inflect!(Causative)),
                    (
                        "買わされる",
                        "かわされる",
                        inflect!(Causative, Passive, Short),
                    ),
                    ("買っちゃう", "かっちゃう", inflect!(Chau)),
                    ("買っとく", "かっとく", inflect!(Te, TeOku, Short)),
                ],
            ),
            (
                WordClass::GodanT,
                &[
                    ("待つ", "まつ", inflect!()),
                    ("待った", "まった", inflect!(Past)),
                    ("待たない", "またない", inflect!(Negative)),
                    ("待ちます", "まちます", inflect!(Honorific)),
                    ("待て", "まて", inflect!(Command)),
                    ("待てば", "まてば", inflect!(Hypothetical)),
                    (
                        "待たなけりゃ",
                        "またなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("待とう", "まとう", inflect!(Volitional)),
                    ("待てる", "まてる", inflect!(Potential)),
                    (
                        "待たされた",
                        "またされた",
                        inflect!(Causative, Passive, Short, Past),
                    ),
                    ("待っちゃう", "まっちゃう", inflect!(Chau)),
                ],
            ),
            (
                WordClass::GodanR,
                &[
                    ("走る", "はしる", inflect!()),
                    ("走った", "はしった", inflect!(Past)),
                    ("走って", "はしって", inflect!(Te)),
                    ("走らない", "はしらない", inflect!(Negative)),
                    ("走ります", "はしります", inflect!(Honorific)),
                    ("走れ", "はしれ", inflect!(Command)),
                    ("走れば", "はしれば", inflect!(Hypothetical)),
                    ("走りゃ", "はしりゃ", inflect!(Hypothetical, Conversation)),
                    (
                        "走らなけりゃ",
                        "はしらなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("走ろう", "はしろう", inflect!(Volitional)),
                    ("走れる", "はしれる", inflect!(Potential)),
                    ("走れない", "はしれない", inflect!(Potential, Negative)),
                    ("走られる", "はしられる", inflect!(Passive)),
                    (
                        "走られなかった",
                        "はしられなかった",
                        inflect!(Passive, Past, Negative),
                    ),
                    ("走らせる", "はしらせる", inflect!(Causative)),
                    ("走らせた", "はしらせた", inflect!(Causative, Past)),
                    (
                        "走らせられる",
                        "はしらせられる",
                        inflect!(Causative, Passive),
                    ),
                    ("走っちゃう", "はしっちゃう", inflect!(Chau)),
                    (
                        "走りたくなかった",
                        "はしりたくなかった",
                        inflect!(Tai, Past, Negative),
                    ),
                ],
            ),
            (
                WordClass::GodanAru,
                &[
                    ("下さる", "くださる", inflect!()),
                    ("下さった", "くださった", inflect!(Past)),
                    ("下さって", "くださって", inflect!(Te)),
                    ("下さらない", "くださらない", inflect!(Negative)),
                    ("下さいます", "くださいます", inflect!(Honorific)),
                    ("下さいました", "くださいました", inflect!(Honorific, Past)),
                    (
                        "下さいません",
                        "くださいません",
                        inflect!(Honorific, Negative),
                    ),
                    ("下さい", "ください", inflect!(Command)),
                    ("下さいよ", "くださいよ", inflect!(Command, CommandYo)),
                    ("下されば", "くだされば", inflect!(Hypothetical)),
                    ("下さりたい", "くださりたい", inflect!(Tai)),
                ],
            ),
            (
                WordClass::GodanK,
                &[
                    ("書く", "かく", inflect!()),
                    ("書いた", "かいた", inflect!(Past)),
                    ("書いて", "かいて", inflect!(Te)),
                    ("書かない", "かかない", inflect!(Negative)),
                    ("書きます", "かきます", inflect!(Honorific)),
                    ("書け", "かけ", inflect!(Command)),
                    ("書けば", "かけば", inflect!(Hypothetical)),
                    ("書きゃ", "かきゃ", inflect!(Hypothetical, Conversation)),
                    (
                        "書かなけりゃ",
                        "かかなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("書こう", "かこう", inflect!(Volitional)),
                    ("書ける", "かける", inflect!(Potential)),
                    ("書けて", "かけて", inflect!(Potential, Te)),
                    (
                        "書けなかった",
                        "かけなかった",
                        inflect!(Potential, Past, Negative),
                    ),
                    ("書かれている", "かかれている", inflect!(Passive, Te, TeIru)),
                    (
                        "書かれてる",
                        "かかれてる",
                        inflect!(Passive, Te, TeIru, Short),
                    ),
                    ("書いてある", "かいてある", inflect!(Te, TeAru)),
                    ("書いちゃう", "かいちゃう", inflect!(Chau)),
                    ("書いとく", "かいとく", inflect!(Te, TeOku, Short)),
                ],
            ),
            (
                WordClass::GodanG,
                &[
                    ("泳ぐ", "およぐ", inflect!()),
                    ("泳いだ", "およいだ", inflect!(Past)),
                    ("泳いで", "およいで", inflect!(Te)),
                    ("泳がない", "およがない", inflect!(Negative)),
                    ("泳ぎます", "およぎます", inflect!(Honorific)),
                    ("泳げ", "およげ", inflect!(Command)),
                    ("泳げば", "およげば", inflect!(Hypothetical)),
                    (
                        "泳がなけりゃ",
                        "およがなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("泳ごう", "およごう", inflect!(Volitional)),
                    ("泳げる", "およげる", inflect!(Potential)),
                    ("泳いじゃう", "およいじゃう", inflect!(Chau)),
                    ("泳いどく", "およいどく", inflect!(Te, TeOku, Short)),
                    ("泳いでいる", "およいでいる", inflect!(Te, TeIru)),
                    ("泳いだら", "およいだら", inflect!(Conditional)),
                ],
            ),
            (
                WordClass::GodanM,
                &[
                    ("読む", "よむ", inflect!()),
                    ("読んだ", "よんだ", inflect!(Past)),
                    ("読んで", "よんで", inflect!(Te)),
                    ("読まない", "よまない", inflect!(Negative)),
                    ("読みます", "よみます", inflect!(Honorific)),
                    ("読め", "よめ", inflect!(Command)),
                    ("読めば", "よめば", inflect!(Hypothetical)),
                    (
                        "読まなけりゃ",
                        "よまなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("読もう", "よもう", inflect!(Volitional)),
                    ("読める", "よめる", inflect!(Potential)),
                    ("読まれる", "よまれる", inflect!(Passive)),
                    ("読ませる", "よませる", inflect!(Causative)),
                    ("読んじゃう", "よんじゃう", inflect!(Chau)),
                    ("読んどく", "よんどく", inflect!(Te, TeOku, Short)),
                    ("読んだら", "よんだら", inflect!(Conditional)),
                ],
            ),
            (
                WordClass::GodanB,
                &[
                    ("遊ぶ", "あそぶ", inflect!()),
                    ("遊んだ", "あそんだ", inflect!(Past)),
                    ("遊んで", "あそんで", inflect!(Te)),
                    ("遊ばない", "あそばない", inflect!(Negative)),
                    ("遊びます", "あそびます", inflect!(Honorific)),
                    ("遊べ", "あそべ", inflect!(Command)),
                    ("遊べば", "あそべば", inflect!(Hypothetical)),
                    (
                        "遊ばなけりゃ",
                        "あそばなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("遊ぼう", "あそぼう", inflect!(Volitional)),
                    ("遊べる", "あそべる", inflect!(Potential)),
                    ("遊んじゃう", "あそんじゃう", inflect!(Chau)),
                ],
            ),
            (
                WordClass::GodanN,
                &[
                    ("死ぬ", "しぬ", inflect!()),
                    ("死んだ", "しんだ", inflect!(Past)),
                    ("死んで", "しんで", inflect!(Te)),
                    ("死なない", "しなない", inflect!(Negative)),
                    ("死にます", "しにます", inflect!(Honorific)),
                    ("死ね", "しね", inflect!(Command)),
                    ("死ねば", "しねば", inflect!(Hypothetical)),
                    (
                        "死ななけりゃ",
                        "しななけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("死のう", "しのう", inflect!(Volitional)),
                    ("死ねる", "しねる", inflect!(Potential)),
                    ("死んじゃう", "しんじゃう", inflect!(Chau)),
                ],
            ),
            (
                WordClass::GodanS,
                &[
                    ("話す", "はなす", inflect!()),
                    ("話した", "はなした", inflect!(Past)),
                    ("話して", "はなして", inflect!(Te)),
                    ("話さない", "はなさない", inflect!(Negative)),
                    ("話します", "はなします", inflect!(Honorific)),
                    ("話せ", "はなせ", inflect!(Command)),
                    ("話せば", "はなせば", inflect!(Hypothetical)),
                    (
                        "話さなけりゃ",
                        "はなさなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("話そう", "はなそう", inflect!(Volitional)),
                    ("話せる", "はなせる", inflect!(Potential)),
                    ("話させる", "はなさせる", inflect!(Causative)),
                    (
                        "話させられる",
                        "はなさせられる",
                        inflect!(Causative, Passive),
                    ),
                    ("話しちゃう", "はなしちゃう", inflect!(Chau)),
                    ("話しとく", "はなしとく", inflect!(Te, TeOku, Short)),
                ],
            ),
            (
                WordClass::GodanRI,
                &[
                    ("有る", "ある", inflect!()),
                    ("有ります", "あります", inflect!(Honorific)),
                    ("有った", "あった", inflect!(Past)),
                    ("有って", "あって", inflect!(Te)),
                    ("ない", "ない", inflect!(Negative)),
                    ("なかった", "なかった", inflect!(Past, Negative)),
                    ("なければ", "なければ", inflect!(Hypothetical, Negative)),
                    ("なくて", "なくて", inflect!(Te, Negative)),
                    ("有りません", "ありません", inflect!(Negative, Honorific)),
                    ("有れば", "あれば", inflect!(Hypothetical)),
                    ("有ろう", "あろう", inflect!(Volitional)),
                    ("有ったら", "あったら", inflect!(Conditional)),
                ],
            ),
            (
                WordClass::Suru,
                &[
                    ("為る", "する", inflect!()),
                    ("為ます", "します", inflect!(Honorific)),
                    ("為た", "した", inflect!(Past)),
                    ("為て", "して", inflect!(Te)),
                    ("為ない", "しない", inflect!(Negative)),
                    ("為ろ", "しろ", inflect!(Command)),
                    ("為れば", "すれば", inflect!(Hypothetical)),
                    (
                        "為なけりゃ",
                        "しなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("為よう", "しよう", inflect!(Volitional)),
                    ("できる", "できる", inflect!(Potential)),
                    (
                        "できなかった",
                        "できなかった",
                        inflect!(Potential, Past, Negative),
                    ),
                    ("為れる", "される", inflect!(Passive)),
                    (
                        "為れなかった",
                        "されなかった",
                        inflect!(Passive, Past, Negative),
                    ),
                    ("為せる", "させる", inflect!(Causative)),
                    ("為せた", "させた", inflect!(Causative, Past)),
                    ("為せられる", "させられる", inflect!(Causative, Passive)),
                    ("為ちゃう", "しちゃう", inflect!(Chau)),
                    ("為とく", "しとく", inflect!(Te, TeOku, Short)),
                ],
            ),
            (
                WordClass::Kuru,
                &[
                    ("来る", "くる", inflect!()),
                    ("来ます", "きます", inflect!(Honorific)),
                    ("来た", "きた", inflect!(Past)),
                    ("来て", "きて", inflect!(Te)),
                    ("来ない", "こない", inflect!(Negative)),
                    ("来い", "こい", inflect!(Command)),
                    ("来れば", "くれば", inflect!(Hypothetical)),
                    (
                        "来なけりゃ",
                        "こなけりゃ",
                        inflect!(Hypothetical, Negative, Conversation),
                    ),
                    ("来よう", "こよう", inflect!(Volitional)),
                    ("来られる", "こられる", inflect!(Potential)),
                    ("来られない", "こられない", inflect!(Potential, Negative)),
                    ("来れる", "これる", inflect!(Potential, Short)),
                    ("来られた", "こられた", inflect!(Passive, Past)),
                    ("来させた", "こさせた", inflect!(Causative, Past)),
                    ("来させられる", "こさせられる", inflect!(Causative, Passive)),
                    ("来ちゃう", "きちゃう", inflect!(Chau)),
                    ("来ちゃった", "きちゃった", inflect!(Chau, Past)),
                    ("来たい", "きたい", inflect!(Tai)),
                    ("来ている", "きている", inflect!(Te, TeIru)),
                ],
            ),
            (
                WordClass::AdjectiveI,
                &[
                    ("高い", "たかい", inflect!()),
                    ("高いです", "たかいです", inflect!(Honorific)),
                    ("高かった", "たかかった", inflect!(Past)),
                    ("高かったです", "たかかったです", inflect!(Past, Honorific)),
                    ("高くない", "たかくない", inflect!(Negative)),
                    ("高くなかった", "たかくなかった", inflect!(Past, Negative)),
                    (
                        "高くなかったです",
                        "たかくなかったです",
                        inflect!(Past, Negative, Honorific),
                    ),
                    ("高く", "たかく", inflect!(Stem)),
                    ("高くて", "たかくて", inflect!(Te)),
                    ("高ければ", "たかければ", inflect!(Hypothetical)),
                    (
                        "高くなければ",
                        "たかくなければ",
                        inflect!(Hypothetical, Negative),
                    ),
                    ("高かったら", "たかかったら", inflect!(Conditional)),
                    ("高かろう", "たかかろう", inflect!(Volitional)),
                    ("高いだろう", "たかいだろう", inflect!(Volitional, Darou)),
                    ("高そう", "たかそう", inflect!(LooksLike)),
                ],
            ),
            (
                WordClass::AdjectiveIx,
                &[
                    ("良い", "いい", inflect!()),
                    ("良かった", "よかった", inflect!(Past)),
                    ("良くない", "よくない", inflect!(Negative)),
                    ("良くなかった", "よくなかった", inflect!(Past, Negative)),
                    (
                        "良くなかったです",
                        "よくなかったです",
                        inflect!(Past, Negative, Honorific),
                    ),
                    ("良く", "よく", inflect!(Stem)),
                    ("良くて", "よくて", inflect!(Te)),
                    ("良ければ", "よければ", inflect!(Hypothetical)),
                    ("良かったら", "よかったら", inflect!(Conditional)),
                    ("良かろう", "よかろう", inflect!(Volitional)),
                    ("良さそう", "よさそう", inflect!(LooksLike)),
                ],
            ),
            (
                WordClass::AdjectiveNa,
                &[
                    ("静かだ", "しずかだ", inflect!()),
                    ("静かです", "しずかです", inflect!(Honorific)),
                    ("静かだった", "しずかだった", inflect!(Past)),
                    ("静かでした", "しずかでした", inflect!(Past, Honorific)),
                    ("静かではない", "しずかではない", inflect!(Negative)),
                    ("静かじゃない", "しずかじゃない", inflect!(Negative, Short)),
                    (
                        "静かじゃなかった",
                        "しずかじゃなかった",
                        inflect!(Past, Negative, Short),
                    ),
                    (
                        "静かじゃありません",
                        "しずかじゃありません",
                        inflect!(Negative, Honorific, Short),
                    ),
                    (
                        "静かではありませんでした",
                        "しずかではありませんでした",
                        inflect!(Past, Negative, Honorific),
                    ),
                    ("静かに", "しずかに", inflect!(Stem)),
                    ("静かで", "しずかで", inflect!(Te)),
                    ("静かなら", "しずかなら", inflect!(Hypothetical)),
                    ("静かだったら", "しずかだったら", inflect!(Conditional)),
                    ("静かだろう", "しずかだろう", inflect!(Volitional, Darou)),
                ],
            ),
        ];

        let entries = all_entries();

        for &class in WordClass::ALL {
            assert!(entries.iter().any(|(c, _)| *c == class), "{class:?}");
            assert!(cases.iter().any(|(c, _)| *c == class), "{class:?}");
        }

        for (class, expected) in cases {
            let (_, entry) = entries.iter().find(|(c, _)| c == class).unwrap();
            let conjugated = conjugate(entry);
            let (reading, inflections, _) = &conjugated[0];

            for &(text, kana, inflection) in *expected {
                let actual = inflections
                    .get(inflection)
                    .unwrap_or_else(|| panic!("{class:?} has no {inflection:?}"));

                assert_eq!(
                    (
                        format!("{}{}", actual.text(), actual.suffix()),
                        format!("{}{}", actual.reading(), actual.suffix())
                    ),
                    (text.to_owned(), kana.to_owned()),
                    "{class:?} {inflection:?}"
                );

                for surface in [text, kana] {
                    assert!(
                        match_entry(surface, entry).contains(&(*reading, inflection)),
                        "{surface} is not found as {inflection:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn wrong_surfaces() {
        let cases: &[(WordClass, &[&str])] = &[
            (
                WordClass::Ichidan,
                &["食べば", "食べっちゃう", "食べたなかった"],
            ),
            (WordClass::IchidanS, &["くれろ"]),
            (WordClass::GodanR, &["走なけりゃ", "走ります下さい"]),
            (WordClass::GodanK, &["書なけきゃ", "書けきゃ"]),
            (WordClass::GodanU, &["買なけやぁ"]),
            (
                WordClass::GodanRI,
                &["有らない", "あらなかった", "あらなければ", "有ない"],
            ),
            (
                WordClass::GodanAru,
                &["下さります", "下され", "くださりません"],
            ),
            (WordClass::Suru, &["為きる", "為しちゃう"]),
            (WordClass::Kuru, &["来っちゃう", "来きちゃう"]),
            (
                WordClass::AdjectiveI,
                &["高なかった", "高いよう", "高なかったです"],
            ),
            (
                WordClass::AdjectiveIx,
                &["良なかった", "いくない", "いいよう", "よそう"],
            ),
        ];

        let entries = all_entries();

        for (class, surfaces) in cases {
            let (_, entry) = entries.iter().find(|(c, _)| c == class).unwrap();

            for surface in *surfaces {
                let found = match_entry(surface, entry);
                assert!(found.is_empty(), "{surface} is found as {found:?}");
            }
        }
    }
}
