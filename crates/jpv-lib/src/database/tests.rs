use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use terrarium::Filesystem;

use crate::config::Config;
use crate::data::open_from_args;
use crate::dirs::Dirs;
use crate::entities::NameType;
use crate::inflection::{Inflection, Reading};
use crate::reporter::EmptyReporter;
use crate::token::Token;
use crate::PartOfSpeech;

use super::{
    build, full_to_half_string, Database, Entry, Id, InflectionData, Input, Location, PhraseIndex,
    Search, Source,
};

const KANJIDIC2: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<kanjidic2>
<header>
<file_version>4</file_version>
<database_version>test</database_version>
<date_of_creation>test</date_of_creation>
</header>
<character>
<literal>亜</literal>
<codepoint>
<cp_value cp_type="ucs">4e9c</cp_value>
</codepoint>
<radical>
<rad_value rad_type="classical">7</rad_value>
</radical>
<misc>
<grade>8</grade>
<stroke_count>7</stroke_count>
</misc>
<dic_number>
<dic_ref dr_type="nelson_c">43</dic_ref>
</dic_number>
<query_code>
<q_code qc_type="skip">4-7-1</q_code>
</query_code>
<reading_meaning>
<rmgroup>
<reading r_type="ja_on">ア</reading>
<meaning>Asia</meaning>
<meaning m_lang="fr">Asie</meaning>
</rmgroup>
</reading_meaning>
</character>
</kanjidic2>
"#;

/// Index entries with absent optional fields must decode back from a stored
/// index.
#[test]
fn kanjidic2_round_trip() -> Result<()> {
    let (_temp, db) = open(Input::Kanjidic2(KANJIDIC2))?;

    let c = db.literal_to_kanji("亜")?.expect("missing character");
    assert_eq!(c.literal, "亜");
    assert_eq!(c.misc.grade, Some(8));
    assert_eq!(c.misc.freq, None);
    assert_eq!(c.misc.jlpt, None);
    assert_eq!(c.dictionary_references[0].volume, None);
    assert_eq!(c.query_codes[0].skip_misclass, None);
    assert_eq!(c.meanings[0].lang, None);
    assert_eq!(c.meanings[1].lang, Some("fr"));
    assert_eq!(c.readings[0].text, "ア");
    Ok(())
}

const JMDICT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1358280</ent_seq>
<k_ele><keb>食べる</keb></k_ele>
<r_ele><reb>たべる</reb></r_ele>
<sense><pos>&v1;</pos><gloss>to eat</gloss></sense>
</entry>
<entry>
<ent_seq>1578850</ent_seq>
<k_ele><keb>行く</keb></k_ele>
<r_ele><reb>いく</reb></r_ele>
<sense><pos>&v5k-s;</pos><gloss>to go</gloss></sense>
</entry>
<entry>
<ent_seq>1398780</ent_seq>
<k_ele><keb>走る</keb></k_ele>
<r_ele><reb>はしる</reb></r_ele>
<sense><pos>&v5r;</pos><gloss>to run</gloss></sense>
</entry>
<entry>
<ent_seq>1547720</ent_seq>
<k_ele><keb>来る</keb></k_ele>
<r_ele><reb>くる</reb></r_ele>
<sense><pos>&vk;</pos><gloss>to come</gloss></sense>
</entry>
<entry>
<ent_seq>1157170</ent_seq>
<r_ele><reb>する</reb></r_ele>
<sense><pos>&vs-i;</pos><gloss>to do</gloss></sense>
</entry>
<entry>
<ent_seq>1289400</ent_seq>
<k_ele><keb>高い</keb></k_ele>
<r_ele><reb>たかい</reb></r_ele>
<sense><pos>&adj-i;</pos><gloss>high</gloss></sense>
</entry>
<entry>
<ent_seq>2820690</ent_seq>
<k_ele><keb>良い</keb></k_ele>
<r_ele><reb>いい</reb></r_ele>
<sense><pos>&adj-ix;</pos><gloss>good</gloss></sense>
</entry>
<entry>
<ent_seq>1375710</ent_seq>
<k_ele><keb>静か</keb></k_ele>
<r_ele><reb>しずか</reb></r_ele>
<sense><pos>&adj-na;</pos><gloss>quiet</gloss></sense>
</entry>
<entry>
<ent_seq>1006680</ent_seq>
<r_ele><reb>サボる</reb></r_ele>
<sense><pos>&v5r;</pos><gloss>to skip class</gloss></sense>
</entry>
<entry>
<ent_seq>1467640</ent_seq>
<k_ele><keb>猫</keb></k_ele>
<r_ele><reb>ねこ</reb></r_ele>
<sense><pos>&n;</pos><gloss>cat</gloss></sense>
</entry>
</JMdict>
"#;

/// Full width text is indexed in half width too.
#[test]
fn full_width_to_half_width() {
    let full = (0xFF01..=0xFF5E).filter_map(char::from_u32);
    let half = (0x21..=0x7E).filter_map(char::from_u32);

    assert_eq!(
        full_to_half_string(&full.collect::<String>()),
        Some(half.collect())
    );

    assert_eq!(
        full_to_half_string("食ＣＤ￥盤").as_deref(),
        Some("食CD¥盤")
    );
    assert_eq!(full_to_half_string("食べるCD"), None);
}

struct TempIndex(PathBuf);

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn open_jmdict() -> Result<(TempIndex, Database)> {
    open_jmdict_with(JMDICT, None)
}

fn open_jmdict_with(jmdict: &str, glosses: Option<&str>) -> Result<(TempIndex, Database)> {
    open(Input::Jmdict { jmdict, glosses })
}

fn open(input: Input<'_>) -> Result<(TempIndex, Database)> {
    let ([temp], db) = open_all([input])?;
    Ok((temp, db))
}

fn open_all<const N: usize>(inputs: [Input<'_>; N]) -> Result<([TempIndex; N], Database)> {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    let temp = inputs.each_ref().map(|_| {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("jpv-lib-test-{}-{id}.index", std::process::id());
        TempIndex(std::env::temp_dir().join(name))
    });

    let mut indexes = Vec::new();

    for (input, TempIndex(path)) in inputs.into_iter().zip(&temp) {
        // Only indexes named in the default configuration are enabled.
        let name = match &input {
            Input::Kanjidic2(..) => "kanjidic2",
            _ => "jmdict",
        };

        let buf = build(&EmptyReporter, &Token::default(), name, input)?;
        fs::write(path, buf.as_slice())?;
        let data = crate::data::open(path)?;
        indexes.push((data, Location::Path(path.as_path().into())));
    }

    let db = Database::open(indexes, &Config::default())?;
    Ok((temp, db))
}

fn inflection_source(reading: Reading, inflection: Inflection) -> Source {
    Source::Inflection {
        data: InflectionData {
            reading,
            inflection,
        },
    }
}

#[test]
fn search_dictionary_forms_stay_phrase_sources() -> Result<()> {
    let (_temp, db) = open_jmdict()?;

    for (query, expected_seq, expected_index) in [
        ("食べる", 1358280, PhraseIndex::Kanji),
        ("たべる", 1358280, PhraseIndex::Hiragana),
        ("タベル", 1358280, PhraseIndex::Katakana),
        ("taberu", 1358280, PhraseIndex::Romanized),
        ("高い", 1289400, PhraseIndex::Kanji),
        ("静か", 1375710, PhraseIndex::Kanji),
    ] {
        let result = db.search(query)?;
        assert_eq!(result.phrases.len(), 1, "query: {query}");
        let (key, entry) = &result.phrases[0];
        assert_eq!(entry.sequence, expected_seq, "query: {query}");
        assert!(
            key.sources.contains(&Source::Phrase {
                index: expected_index,
            }),
            "expected Phrase({expected_index:?}) for {query}, got {:?}",
            key.sources
        );
        assert!(
            !key.sources.iter().any(Source::is_inflection),
            "unexpected inflection source for dictionary form {query}: {:?}",
            key.sources
        );
    }

    Ok(())
}

#[test]
fn search_stemmed_inflections() -> Result<()> {
    let (_temp, db) = open_jmdict()?;
    let reading_0_0 = Reading {
        kanji: 0,
        reading: 0,
    };
    let kana_only = Reading {
        kanji: u8::MAX,
        reading: 0,
    };

    let cases: &[(&str, u64, Reading, Inflection)] = &[
        // Kanji + okurigana verbs
        ("食べた", 1358280, reading_0_0, inflect!(Past)),
        (
            "食べていた",
            1358280,
            reading_0_0,
            inflect!(Te, TeIru, Past),
        ),
        ("行った", 1578850, reading_0_0, inflect!(Past)),
        (
            "走らなかった",
            1398780,
            reading_0_0,
            inflect!(Negative, Past),
        ),
        ("来た", 1547720, reading_0_0, inflect!(Past)),
        // Hiragana verbs
        ("たべた", 1358280, reading_0_0, inflect!(Past)),
        (
            "たべていた",
            1358280,
            reading_0_0,
            inflect!(Te, TeIru, Past),
        ),
        ("いった", 1578850, reading_0_0, inflect!(Past)),
        ("きた", 1547720, reading_0_0, inflect!(Past)),
        ("した", 1157170, kana_only, inflect!(Past)),
        // Katakana & romaji verbs
        ("タベタ", 1358280, reading_0_0, inflect!(Past)),
        ("イッタ", 1578850, reading_0_0, inflect!(Past)),
        ("tabeta", 1358280, reading_0_0, inflect!(Past)),
        ("itta", 1578850, reading_0_0, inflect!(Past)),
        // Katakana-only verb
        ("サボった", 1006680, kana_only, inflect!(Past)),
        // Adjectives (i, ix, na)
        ("高かった", 1289400, reading_0_0, inflect!(Past)),
        ("たかかった", 1289400, reading_0_0, inflect!(Past)),
        ("タカカッタ", 1289400, reading_0_0, inflect!(Past)),
        ("takakatta", 1289400, reading_0_0, inflect!(Past)),
        ("よかった", 2820690, reading_0_0, inflect!(Past)),
        ("yokatta", 2820690, reading_0_0, inflect!(Past)),
        ("静かだった", 1375710, reading_0_0, inflect!(Past)),
        ("静かだ", 1375710, reading_0_0, Inflection::default()),
    ];

    for &(query, expected_seq, expected_reading, expected_inflection) in cases {
        let result = db.search(query)?;
        let expected_source = inflection_source(expected_reading, expected_inflection);
        let found = result
            .phrases
            .iter()
            .find(|(_, entry)| entry.sequence == expected_seq);
        let Some((key, _)) = found else {
            panic!("expected sequence {expected_seq} for query {query}");
        };
        assert!(
            key.sources.contains(&expected_source),
            "expected {expected_source:?} for {query}, got {:?}",
            key.sources
        );
    }

    // Invalid conjugations and non-conjugable nouns must not match.
    for invalid in ["行いた", "走た", "猫た"] {
        let result = db.search(invalid)?;
        assert!(
            result.phrases.is_empty(),
            "expected no matches for {invalid}, got {}",
            result.phrases.len()
        );
    }

    Ok(())
}

#[test]
fn analyze_matches_dictionary_and_inflected_prefixes() -> Result<()> {
    let (_temp, db) = open_jmdict()?;

    let verb = db.analyze("食べていたよ", 0)?;
    let verb_texts: Vec<&str> = verb.iter().map(|&(_, text)| text).collect();
    assert!(
        verb_texts.contains(&"食べていた"),
        "expected 食べていた in {verb_texts:?}"
    );
    assert!(
        verb_texts.contains(&"食べて"),
        "expected 食べて in {verb_texts:?}"
    );

    let dict = db.analyze("食べるよ", 0)?;
    let dict_texts: Vec<&str> = dict.iter().map(|&(_, text)| text).collect();
    assert!(
        dict_texts.contains(&"食べる"),
        "expected 食べる in {dict_texts:?}"
    );

    let adj = db.analyze("高かったよ", 0)?;
    let adj_texts: Vec<&str> = adj.iter().map(|&(_, text)| text).collect();
    assert!(
        adj_texts.contains(&"高かった"),
        "expected 高かった in {adj_texts:?}"
    );

    let na_adj = db.analyze("静かだったよ", 0)?;
    let na_texts: Vec<&str> = na_adj.iter().map(|&(_, text)| text).collect();
    assert!(
        na_texts.contains(&"静かだった"),
        "expected 静かだった in {na_texts:?}"
    );
    assert!(na_texts.contains(&"静か"), "expected 静か in {na_texts:?}");

    Ok(())
}

/// The English-only JMdict with examples, as in `JMdict_e_examp`.
const JMDICT_EXAMP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1467640</ent_seq>
<k_ele><keb>猫</keb></k_ele>
<r_ele><reb>ねこ</reb></r_ele>
<sense><pos>&n;</pos><gloss>cat</gloss>
<example><ex_srce exsrc_type="tat">1</ex_srce><ex_text>猫</ex_text><ex_sent xml:lang="jpn">猫が好き。</ex_sent><ex_sent xml:lang="eng">I like cats.</ex_sent></example>
</sense>
<sense><pos>&n;</pos><gloss>shamisen</gloss></sense>
</entry>
<entry>
<ent_seq>1358280</ent_seq>
<k_ele><keb>食べる</keb></k_ele>
<r_ele><reb>たべる</reb></r_ele>
<sense><pos>&v1;</pos><gloss>to eat</gloss></sense>
</entry>
</JMdict>
"#;

/// The multilingual JMdict, as in `JMdict`: English senses repeated, other
/// languages in their own senses, empty glosses, and an entry missing from the
/// examp file.
const JMDICT_MULTILINGUAL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1467640</ent_seq>
<k_ele><keb>猫</keb></k_ele>
<r_ele><reb>ねこ</reb></r_ele>
<sense><pos>&n;</pos><gloss>cat</gloss></sense>
<sense><pos>&n;</pos><gloss>shamisen</gloss></sense>
<sense><gloss xml:lang="ger">Katze</gloss><gloss xml:lang="ger" g_gend="fem">Hauskatze</gloss></sense>
<sense><gloss xml:lang="swe">katt</gloss><gloss xml:lang="swe"> </gloss></sense>
<sense><gloss xml:lang="spa"></gloss></sense>
</entry>
<entry>
<ent_seq>9999999</ent_seq>
<r_ele><reb>だけ</reb></r_ele>
<sense><gloss xml:lang="ger">nur</gloss></sense>
</entry>
</JMdict>
"#;

#[test]
fn build_merges_multilingual_glosses() -> Result<()> {
    let (_temp, db) = open_jmdict_with(JMDICT_EXAMP, Some(JMDICT_MULTILINGUAL))?;

    let result = db.search("猫")?;
    assert_eq!(result.phrases.len(), 1);
    let (_, entry) = &result.phrases[0];
    assert_eq!(entry.sequence, 1467640);

    let glosses = entry
        .senses
        .iter()
        .map(|s| {
            s.gloss
                .iter()
                .map(|g| (g.lang.unwrap_or("eng"), g.text))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();

    // The English senses come first and aren't duplicated, the other
    // languages follow as their own senses.
    assert_eq!(
        glosses,
        [
            vec![("eng", "cat")],
            vec![("eng", "shamisen")],
            vec![("ger", "Katze"), ("ger", "Hauskatze")],
            vec![("swe", "katt")],
        ]
    );

    // Examples and parts of speech are kept from the examp file, and the
    // merged senses carry neither.
    assert_eq!(entry.senses[0].examples.len(), 1);
    assert!(!entry.senses[0].pos.is_empty());
    assert!(entry.senses[2].pos.is_empty());
    assert!(entry.senses[2].examples.is_empty());

    // An entry only in the multilingual file is not added.
    assert!(db.search("だけ")?.phrases.is_empty());

    // Entries without other-language glosses are untouched.
    let result = db.search("食べる")?;
    assert_eq!(result.phrases.len(), 1);
    assert_eq!(result.phrases[0].1.senses.len(), 1);

    // English glosses are searchable, merged ones are not analyzed.
    assert!(db
        .search("cat")?
        .phrases
        .iter()
        .any(|(_, e)| e.sequence == 1467640));
    assert!(db.search("Katze")?.phrases.is_empty());
    Ok(())
}

#[test]
fn retain_lang_falls_back_to_english() -> Result<()> {
    let (_temp, db) = open_jmdict_with(JMDICT_EXAMP, Some(JMDICT_MULTILINGUAL))?;
    let cat = db.search("猫")?;
    let eat = db.search("食べる")?;

    let glosses = |entry: &crate::jmdict::Entry<'_>, lang: &str| {
        let mut entry = entry.clone();
        entry.retain_lang(lang);
        entry
            .senses
            .iter()
            .map(|s| {
                s.gloss
                    .iter()
                    .map(|g| g.text.to_owned())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };

    let cat = &cat.phrases[0].1;
    let eat = &eat.phrases[0].1;

    // The chosen language comes first, then every English sense.
    assert_eq!(
        glosses(cat, "ger"),
        [vec!["Katze", "Hauskatze"], vec!["cat"], vec!["shamisen"]]
    );
    assert_eq!(
        glosses(cat, "swe"),
        [vec!["katt"], vec!["cat"], vec!["shamisen"]]
    );
    assert_eq!(glosses(cat, "eng"), [vec!["cat"], vec!["shamisen"]]);
    // No French senses, so the English ones are kept.
    assert_eq!(glosses(cat, "fre"), [vec!["cat"], vec!["shamisen"]]);
    assert_eq!(glosses(eat, "ger"), [vec!["to eat"]]);
    Ok(())
}

const JMDICT_ROMAJI: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1522150</ent_seq>
<k_ele><keb>本</keb></k_ele>
<r_ele><reb>ほん</reb></r_ele>
<sense><pos>&n;</pos><gloss>book</gloss></sense>
</entry>
<entry>
<ent_seq>1554270</ent_seq>
<k_ele><keb>料理</keb></k_ele>
<r_ele><reb>りょうり</reb></r_ele>
<sense><pos>&n;</pos><gloss>cooking</gloss></sense>
</entry>
<entry>
<ent_seq>1429150</ent_seq>
<k_ele><keb>調子</keb></k_ele>
<r_ele><reb>ちょうし</reb></r_ele>
<sense><pos>&n;</pos><gloss>tune</gloss></sense>
</entry>
<entry>
<ent_seq>1254640</ent_seq>
<k_ele><keb>結婚</keb></k_ele>
<r_ele><reb>けっこん</reb></r_ele>
<sense><pos>&n;</pos><gloss>marriage</gloss></sense>
</entry>
<entry>
<ent_seq>1000930</ent_seq>
<r_ele><reb>いらっしゃる</reb></r_ele>
<sense><pos>&v5aru;</pos><gloss>to come</gloss></sense>
</entry>
<entry>
<ent_seq>1485010</ent_seq>
<k_ele><keb>尻尾</keb></k_ele>
<r_ele><reb>しっぽ</reb></r_ele>
<sense><pos>&n;</pos><gloss>tail</gloss></sense>
</entry>
<entry>
<ent_seq>1299330</ent_seq>
<k_ele><keb>雑誌</keb></k_ele>
<r_ele><reb>ざっし</reb></r_ele>
<sense><pos>&n;</pos><gloss>magazine</gloss></sense>
</entry>
<entry>
<ent_seq>1289400</ent_seq>
<r_ele><reb>こんにちは</reb></r_ele>
<sense><pos>&int;</pos><gloss>hello</gloss></sense>
</entry>
<entry>
<ent_seq>1206900</ent_seq>
<k_ele><keb>学校</keb></k_ele>
<r_ele><reb>がっこう</reb></r_ele>
<sense><pos>&n;</pos><gloss>school</gloss></sense>
</entry>
<entry>
<ent_seq>1447690</ent_seq>
<k_ele><keb>東京</keb></k_ele>
<r_ele><reb>とうきょう</reb></r_ele>
<sense><pos>&n;</pos><gloss>Tokyo</gloss></sense>
</entry>
<entry>
<ent_seq>1137520</ent_seq>
<r_ele><reb>ラーメン</reb></r_ele>
<sense><pos>&n;</pos><gloss>ramen</gloss></sense>
</entry>
<entry>
<ent_seq>1129240</ent_seq>
<r_ele><reb>マッチ</reb></r_ele>
<sense><pos>&n;</pos><gloss>match</gloss></sense>
</entry>
</JMdict>
"#;

#[test]
fn search_romaji() -> Result<()> {
    let (_temp, db) = open_jmdict_with(JMDICT_ROMAJI, None)?;

    let romanized = Source::Phrase {
        index: PhraseIndex::Romanized,
    };

    for (reading, queries) in [
        ("ほん", &["hon", "Hon", "hon'", "honn"][..]),
        (
            "りょうり",
            &["ryouri", "ryôri", "ryōri", "ryour*", "ryôr*", "*ôri"],
        ),
        (
            "ちょうし",
            &["choushi", "tyousi", "tyôshi", "tyou*", "tyô*"],
        ),
        ("けっこん", &["kekkon", "kekkon'", "kekko*", "ke*kon'"]),
        ("いらっしゃる", &["irassharu", "irassyaru", "iraxtusharu"]),
        ("しっぽ", &["shippo", "sippo"]),
        ("ざっし", &["zasshi", "zassi"]),
        ("こんにちは", &["konnichiha", "konnnichiha", "kon'nichiha"]),
        ("がっこう", &["gakkou", "gakkô"]),
        ("とうきょう", &["toukyou", "tōkyō"]),
        ("ラーメン", &["ra-men", "ra-men'", "ra-menn"]),
        ("マッチ", &["matchi", "macchi", "matti"]),
    ] {
        for query in queries {
            let result = db.search(query)?;
            assert_eq!(result.phrases.len(), 1, "query: {query}");
            let (key, entry) = &result.phrases[0];
            assert_eq!(entry.reading_elements[0].text, reading, "query: {query}");
            assert_eq!(
                key.sources.iter().collect::<Vec<_>>(),
                [&romanized],
                "query: {query}"
            );
        }
    }

    let ids = db.lookup("kekkon")?;
    assert_eq!(ids.len(), 1, "the same match is only reported once");

    let analyzed = db.analyze("ryôriwo", 0)?;
    assert!(analyzed.iter().any(|&(_, text)| text == "ryôri"));
    Ok(())
}

fn sequences(db: &Database, ids: Vec<Id>) -> Result<Vec<u64>> {
    let mut output = Vec::new();

    for id in ids {
        if let Entry::Phrase(entry) = db.entry_at(id)? {
            output.push(entry.sequence);
        }
    }

    output.sort();
    output.dedup();
    Ok(output)
}

#[test]
fn lookup_wildcards() -> Result<()> {
    let (_temp, db) = open_jmdict()?;

    for query in [
        "た*",
        "*べ*",
        "た*べ*",
        "*た*べ*",
        "た**べ**",
        "＊べ＊",
        "*べる",
        "た*る",
        "*ab*r*",
    ] {
        let found = sequences(&db, db.lookup(query)?)?;
        assert!(found.contains(&1358280), "query: {query}");
    }

    for query in ["*べ", "た*べ", "*べ*べ*", "べ*"] {
        let found = sequences(&db, db.lookup(query)?)?;
        assert!(!found.contains(&1358280), "query: {query}");
    }

    Ok(())
}

#[test]
fn lookup_empty() -> Result<()> {
    let (_temp, db) = open_jmdict()?;
    assert!(db.lookup("")?.is_empty());
    assert_eq!(sequences(&db, db.lookup("*")?)?.len(), 10);
    Ok(())
}

#[test]
fn search_ignores_case() -> Result<()> {
    let (_temp, db) = open_jmdict()?;

    for query in ["to eat", "To eat", "TO EAT", "To e*", "Taberu"] {
        let result = db.search(query)?;
        assert_eq!(result.phrases.len(), 1, "query: {query}");
        assert_eq!(result.phrases[0].1.sequence, 1358280, "query: {query}");
    }

    let (_temp, db) = open_jmdict_with(JMDICT_ROMAJI, None)?;

    for query in ["tokyo", "Tokyo", "TOKYO", "Tôkyô", "TŌKYŌ"] {
        let result = db.search(query)?;
        assert_eq!(result.phrases.len(), 1, "query: {query}");
        assert_eq!(result.phrases[0].1.sequence, 1447690, "query: {query}");
    }

    let (_temp, db) = open(Input::Kanjidic2(KANJIDIC2))?;

    for query in ["asia", "Asia"] {
        assert_eq!(db.search(query)?.characters.len(), 1, "query: {query}");
    }

    Ok(())
}

#[test]
fn search_unfinished_tag() -> Result<()> {
    let (_temp, db) = open_jmdict()?;

    for (query, expected) in [("たべる #", 1), ("たべる #v1", 1), ("たべる #n", 0)] {
        assert_eq!(db.search(query)?.phrases.len(), expected, "query: {query}");
    }

    Ok(())
}

#[test]
fn by_several_parts_of_speech() -> Result<()> {
    const JMDICT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1</ent_seq>
<r_ele><reb>みどり</reb></r_ele>
<sense><pos>&n;</pos><pos>&adj-no;</pos><gloss>green</gloss></sense>
</entry>
<entry>
<ent_seq>2</ent_seq>
<r_ele><reb>ねこ</reb></r_ele>
<sense><pos>&n;</pos><gloss>cat</gloss></sense>
</entry>
<entry>
<ent_seq>3</ent_seq>
<r_ele><reb>なみ</reb></r_ele>
<sense><pos>&adj-no;</pos><gloss>average</gloss></sense>
</entry>
</JMdict>
"#;

    let (_temp, db) = open_jmdict_with(JMDICT, None)?;

    for (keywords, expected) in [
        (&["n"][..], &[1, 2][..]),
        (&["adj-no"], &[1, 3]),
        (&["n", "adj-no"], &[1]),
        // Nothing in the index is an adverb.
        (&["n", "adv"], &[]),
        (&["adv", "n"], &[]),
        (&["n", "adj-no", "adv"], &[]),
    ] {
        let mut pos = fixed_map::Set::new();

        for keyword in keywords {
            pos.insert(PartOfSpeech::parse_keyword(keyword).expect("unknown part of speech"));
        }

        assert_eq!(
            sequences(&db, db.by_pos(pos)?)?,
            expected,
            "parts of speech: {keywords:?}"
        );
    }

    Ok(())
}

#[test]
fn search_readings() -> Result<()> {
    let kanjidic2 = KANJIDIC2.replace(
        r#"<reading r_type="ja_on">ア</reading>"#,
        r#"<reading r_type="ja_kun">は.む</reading>
<reading r_type="ja_kun">ひと-</reading>
<reading r_type="ja_kun">-づ.け</reading>
<reading r_type="ja_on">-ネン</reading>"#,
    );

    let (_temp, db) = open(Input::Kanjidic2(&kanjidic2))?;

    for query in [
        "はむ", "ハム", "hamu", "は", "ひと", "ヒト", "hito", "づけ", "づ", "ネン", "ねん", "nen",
    ] {
        assert_eq!(db.search(query)?.characters.len(), 1, "query: {query}");
    }

    for query in ["は.む", "ひと-", "-づ.け", "-づ", "-ネン"] {
        assert!(db.lookup(query)?.is_empty(), "query: {query}");
    }

    // The entry itself keeps the reading as written.
    let c = db.literal_to_kanji("亜")?.expect("missing character");
    assert_eq!(c.readings[0].text, "は.む");
    Ok(())
}

/// Entries which share the reading はし, with the best match last.
const JMDICT_RANKED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1</ent_seq>
<k_ele><keb>嘴</keb></k_ele>
<r_ele><reb>はし</reb></r_ele>
<sense><pos>&n;</pos><gloss>thing</gloss></sense>
</entry>
<entry>
<ent_seq>2</ent_seq>
<r_ele><reb>はし</reb></r_ele>
<sense><pos>&n;</pos><gloss>thing</gloss></sense>
</entry>
<entry>
<ent_seq>3</ent_seq>
<k_ele><keb>橋</keb><ke_pri>ichi1</ke_pri></k_ele>
<r_ele><reb>はし</reb><re_pri>ichi1</re_pri></r_ele>
<sense><pos>&n;</pos><gloss>thing</gloss></sense>
</entry>
<entry>
<ent_seq>4</ent_seq>
<k_ele><keb>歯</keb></k_ele>
<r_ele><reb>は</reb></r_ele>
<sense><pos>&n;</pos><gloss>tooth</gloss></sense>
</entry>
</JMdict>
"#;

#[test]
fn search_orders_phrases() -> Result<()> {
    let (_temp, db) = open_jmdict_with(JMDICT_RANKED, None)?;

    // Neither tags nor other phrases hide that はし is an exact match, which
    // counts for more in the entry written only in kana.
    for query in [
        "はし",
        "はし #n",
        "#n はし",
        "はし, thing",
        "thing, はし #n",
    ] {
        let result = db.search(query)?;
        let order = result.phrases.iter().map(|(_, e)| e.sequence);
        assert_eq!(order.collect::<Vec<_>>(), [3, 2, 1], "query: {query}");
    }

    let weight = |query| anyhow::Ok(db.search(query)?.phrases[0].0.weight);
    assert_eq!(weight("はし")?, weight("はし #n")?);
    Ok(())
}

#[test]
fn search_orders_names() -> Result<()> {
    const JMNEDICT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMnedict>
<entry>
<ent_seq>1</ent_seq>
<k_ele><keb>花</keb></k_ele>
<r_ele><reb>はな</reb></r_ele>
<trans><name_type>&fem;</name_type><trans_det>Hana</trans_det></trans>
</entry>
<entry>
<ent_seq>2</ent_seq>
<r_ele><reb>ハナ</reb></r_ele>
<trans><name_type>&fem;</name_type><trans_det>Hana</trans_det></trans>
</entry>
</JMnedict>
"#;

    let (_temp, db) = open(Input::Jmnedict(JMNEDICT))?;

    for query in ["ハナ", "ハナ #fem"] {
        let result = db.search(query)?;
        let order = result.names.iter().map(|(_, e)| e.sequence);
        assert_eq!(order.collect::<Vec<_>>(), [2, 1], "query: {query}");
        assert!(result.names[0].0.weight > result.names[1].0.weight);
    }

    Ok(())
}

/// A limited search is the start of the unlimited one, ties included, and
/// still counts everything.
#[test]
fn search_best_is_start_of_search() -> Result<()> {
    const HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
    const KANJI: [&str; 6] = ["橋", "箸", "端", "嘴", "梯", "花"];

    let mut jmdict = format!("{HEADER}<JMdict>");
    let mut jmnedict = format!("{HEADER}<JMnedict>");
    let mut kanjidic2 = format!("{HEADER}<kanjidic2>");

    // Three weights, each shared by several entries, and not in order.
    for (n, kanji) in KANJI.iter().enumerate() {
        let priority = ["", "<ke_pri>news1</ke_pri>", "<ke_pri>ichi1</ke_pri>"][n % 3];
        jmdict.push_str(&format!(
            "<entry><ent_seq>{n}</ent_seq><k_ele><keb>{kanji}日</keb>{priority}</k_ele>\
            <r_ele><reb>はし</reb></r_ele><sense><pos>&n;</pos><gloss>thing</gloss></sense></entry>"
        ));
    }

    for (n, kanji) in KANJI.iter().rev().enumerate() {
        let reading = ["はしだ", "はし"][n % 2];
        jmnedict.push_str(&format!(
            "<entry><ent_seq>{n}</ent_seq><k_ele><keb>{kanji}田</keb></k_ele>\
            <r_ele><reb>{reading}</reb></r_ele>\
            <trans><name_type>&surname;</name_type><trans_det>Name</trans_det></trans></entry>"
        ));
    }

    for literal in KANJI.iter().chain(&["日", "田"]) {
        kanjidic2.push_str(&format!(
            "<character><literal>{literal}</literal><misc><stroke_count>7</stroke_count></misc>\
            <reading_meaning><rmgroup><meaning>thing</meaning></rmgroup></reading_meaning>\
            </character>"
        ));
    }

    jmdict.push_str("</JMdict>");
    jmnedict.push_str("</JMnedict>");
    kanjidic2.push_str("</kanjidic2>");

    let (_temp, db) = open_all([
        Input::Jmdict {
            jmdict: &jmdict,
            glosses: None,
        },
        Input::Jmnedict(&jmnedict),
        Input::Kanjidic2(&kanjidic2),
    ])?;

    for (query, phrases, names, characters) in [
        ("はし", 6, 3, 8),
        ("はし*", 6, 6, 8),
        ("はし* #surname", 0, 6, 7),
        ("橋*", 1, 1, 3),
        ("thing", 6, 0, 8),
        ("*", 6, 0, 7),
        ("", 0, 0, 0),
    ] {
        let all = search_order(&db.search(query)?);
        let len = (all.0.len(), all.1.len(), all.2.len());
        assert_eq!(len, (phrases, names, characters), "query: {query}");

        for limit in 0..10 {
            let best = db.search_best(query, limit)?;
            let totals = (best.total_phrases, best.total_names, best.total_characters);
            assert_eq!(totals, len, "query: {query}, limit: {limit}");

            let best = search_order(&best);
            let what = format!("query: {query}, limit: {limit}");
            assert_eq!(best.0, all.0[..limit.min(len.0)], "{what}");
            assert_eq!(best.1, all.1[..limit.min(len.1)], "{what}");
            assert_eq!(best.2, all.2[..limit.min(len.2)], "{what}");
        }
    }

    // Entries of the same weight stay in the order they are looked up, and
    // characters follow the entries using them.
    let (phrases, _, characters) = search_order(&db.search("はし*")?);
    assert_eq!(phrases, [5, 2, 4, 1, 3, 0]);
    assert_eq!(characters, ["花", "日", "端", "梯", "箸", "嘴", "橋", "田"]);
    Ok(())
}

fn search_order(search: &Search<'_>) -> (Vec<u64>, Vec<u64>, Vec<String>) {
    (
        search.phrases.iter().map(|(_, e)| e.sequence).collect(),
        search.names.iter().map(|(_, e)| e.sequence).collect(),
        search
            .characters
            .iter()
            .map(|c| c.literal.to_owned())
            .collect(),
    )
}

#[test]
fn analyze_uses_best_entry() -> Result<()> {
    let (_temp, db) = open_jmdict_with(JMDICT_RANKED, None)?;

    let best = db.search("はし")?.phrases[0].0.weight;
    let analyzed = db.analyze("はし", 0)?;
    assert_eq!(analyzed.len(), 2);
    assert_eq!(analyzed[0], (best, "はし"));
    assert_eq!(analyzed[1].1, "は");
    Ok(())
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One damaged index must not keep the others from being used.
#[test]
fn damaged_installed_indexes_are_skipped() -> Result<()> {
    let root =
        TempDir(std::env::temp_dir().join(format!("jpv-lib-test-{}-damaged", std::process::id())));
    let dirs = Dirs::in_root(&root.0);

    let input = Input::Jmdict {
        jmdict: JMDICT,
        glosses: None,
    };
    let good = build(&EmptyReporter, &Token::default(), "jmdict", input)?;
    let good = good.as_slice();

    // A name which is not UTF-8.
    let mut renamed = good.to_vec();
    let at = good.windows(6).position(|w| w == b"jmdict").expect("name");
    renamed[at] = 0xff;

    let empty_path = dirs.index_path("empty");
    fs::create_dir_all(empty_path.parent().expect("parent"))?;
    fs::write(&empty_path, [])?;
    fs::write(dirs.index_path("truncated"), &good[..16])?;
    fs::write(dirs.index_path("renamed"), &renamed)?;
    fs::write(dirs.index_path("jmdict"), good)?;

    let real = Filesystem::from(terrarium::Real::new());
    let config = Config::default();
    let db = Database::open(open_from_args(&real, &[], &dirs)?, &config)?;
    assert_eq!(db.installed()?, HashSet::from(["jmdict".to_owned()]));
    assert_eq!(db.search("猫")?.phrases.len(), 1);

    // An index which was asked for has to open.
    assert!(open_from_args(&real, &[dirs.index_path("missing")], &dirs).is_err());
    Ok(())
}

#[test]
fn xml_references_are_decoded() -> Result<()> {
    const JMDICT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1</ent_seq>
<r_ele><reb>エスエム</reb></r_ele>
<sense>
<pos>&n;</pos>
<gloss>S&amp;M</gloss>
<gloss>&lt;whip&gt; &#38; chain</gloss>
<example>
<ex_srce exsrc_type="tat">1</ex_srce>
<ex_text>エスエム</ex_text>
<ex_sent xml:lang="eng">The sign &quot;&amp;&quot;.</ex_sent>
</example>
</sense>
</entry>
</JMdict>
"#;

    let (_temp, db) = open_jmdict_with(JMDICT, None)?;
    let result = db.search("S&M #n")?;
    let [(_, entry)] = &result.phrases[..] else {
        panic!("expected one phrase, got {}", result.phrases.len());
    };
    let sense = &entry.senses[0];
    assert!(sense.pos.contains(PartOfSpeech::Noun));
    let glosses = sense.gloss.iter().map(|g| g.text).collect::<Vec<_>>();
    assert_eq!(glosses, ["S&M", "<whip> & chain"]);
    assert_eq!(sense.examples[0].sentences[0].text, "The sign \"&\".");

    let kanjidic2 = KANJIDIC2.replace("Asia", "man &amp; wife");
    let (_temp, db) = open(Input::Kanjidic2(&kanjidic2))?;
    let c = db.literal_to_kanji("亜")?.expect("missing character");
    assert_eq!(c.meanings[0].text, "man & wife");
    Ok(())
}

/// Everything the DTD allows, and things it may come to allow.
#[test]
fn jmnedict_skips_what_is_not_stored() -> Result<()> {
    const JMNEDICT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMnedict>
<entry>
<ent_seq>1</ent_seq>
<k_ele><keb>花</keb><ke_inf>&iK;</ke_inf><ke_pri>spec1</ke_pri></k_ele>
<k_ele><keb>華</keb></k_ele>
<r_ele>
<reb>はな</reb>
<re_restr>花</re_restr><re_restr>華</re_restr>
<re_inf>&ik;</re_inf>
<re_pri>spec1</re_pri><re_pri>news1</re_pri>
</r_ele>
<trans>
<name_type>&fem;</name_type><name_type>&unheard-of;</name_type>
<xref>花子</xref>
<trans_det>Hana &amp; Co</trans_det>
<trans_det xml:lang="ger">Hana</trans_det>
<trans_det/>
</trans>
<extra kind="new">text<nested>text</nested><empty/></extra>
</entry>
<entry>
<ent_seq>2</ent_seq>
<r_ele><reb>ハナ</reb></r_ele>
<trans><name_type>&fem;</name_type><trans_det>Hana</trans_det></trans>
</entry>
</JMnedict>
"#;

    let (_temp, db) = open(Input::Jmnedict(JMNEDICT))?;
    let result = db.search("花")?;
    let [(_, entry)] = &result.names[..] else {
        panic!("expected one name, got {}", result.names.len());
    };

    assert_eq!(entry.kanji, ["花", "華"]);
    assert_eq!(entry.reading[0].reading_string, Some("花"));
    assert_eq!(entry.reading[0].priority, Some("spec1"));
    assert_eq!(entry.name_types, [NameType::Feminine]);
    let translations = entry.translations.iter().map(|t| (t.text, t.lang));
    assert_eq!(
        translations.collect::<Vec<_>>(),
        [("Hana & Co", None), ("Hana", Some("ger"))]
    );
    assert_eq!(db.search("ハナ")?.names.len(), 2);
    Ok(())
}
