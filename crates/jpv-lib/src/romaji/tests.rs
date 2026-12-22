use super::{analyze, Segment};

#[test]
fn segmentations() {
    assert_eq!(
        analyze("ひゃくりょく").collect::<Vec<_>>(),
        ["ひゃ", "く", "りょ", "く",]
    );
}

#[test]
fn romanization() {
    macro_rules! out {
        (w = $expr:expr, $($tt:tt)*) => {
            $expr
        };
    }

    macro_rules! test {
        (
            $((
                $n:expr,
                $hira:tt, $kata:tt,
                $(w = $w:expr,)*
            ),)*
            $(kana $tt:tt,)*
        ) => {
            $(assert_eq!(
                analyze($hira).map(|segment| segment.romanize()).collect::<Vec<_>>(),
                [out!($(w = $w,)*)]
            );)*

            $(assert_eq!(
                analyze($kata).map(|segment| segment.romanize()).collect::<Vec<_>>(),
                [out!($(w = $w,)*)]
            );)*
        };
    }

    romaji_table!(test);
}

#[test]
fn hiragana() {
    macro_rules! test {
        (
            $((
                $n:expr,
                $hira:tt, $kata:tt,
                $(nih = $nih:expr,)?
                $(w = $w:expr,)*
            ),)*
            $(kana $tt:tt,)*
        ) => {
            $(assert_eq!(
                analyze($kata).map(|segment| segment.hiragana()).collect::<Vec<_>>(),
                [$hira]
            );)*

            $($(assert_eq!(
                analyze($w).map(|segment| segment.hiragana()).collect::<Vec<_>>(),
                [$hira]
            );)*)*

            $($(assert_eq!(
                analyze($nih).map(|segment| segment.hiragana()).collect::<Vec<_>>(),
                [$hira]
            );)*)*
        };
    }

    romaji_table!(test);
}

#[test]
fn katakana() {
    macro_rules! test {
        (
            $((
                $n:expr,
                $hira:tt, $kata:tt,
                $(nih = $nih:expr,)?
                $(w = $w:expr,)*
            ),)*
            $(kana $tt:tt,)*
        ) => {
            $(assert_eq!(
                analyze($hira).map(|segment| segment.katakana()).collect::<Vec<_>>(),
                [$kata]
            );)*

            $($(assert_eq!(
                analyze($w).map(|segment| segment.katakana()).collect::<Vec<_>>(),
                [$kata]
            );)*)*

            $($(assert_eq!(
                analyze($nih).map(|segment| segment.katakana()).collect::<Vec<_>>(),
                [$kata]
            );)*)*
        };
    }

    romaji_table!(test);
}

fn convert(input: &str, f: for<'a> fn(&'a Segment<'_>) -> &'a str) -> String {
    let mut output = String::new();

    for segment in analyze(input).complete() {
        output.push_str(f(&segment));
    }

    output
}

fn typing(input: &str) -> String {
    analyze(input).map(|s| s.hiragana()).collect()
}

#[test]
fn romanize_words() {
    for (kana, romaji) in [
        ("ほん", "hon"),
        ("りょうり", "ryouri"),
        ("ちょうし", "choushi"),
        ("けっこん", "kekkon"),
        ("いらっしゃる", "irassharu"),
        ("しっぽ", "shippo"),
        ("ざっし", "zasshi"),
        ("こんにちは", "konnichiha"),
        ("がっこう", "gakkou"),
        ("とうきょう", "toukyou"),
        ("くうき", "kuuki"),
        ("まっちゃ", "matcha"),
        ("いっち", "itchi"),
        ("はっぴゃく", "happyaku"),
        ("きんえん", "kin'en"),
        ("こんや", "kon'ya"),
        ("せんおう", "sen'ou"),
        ("けんま", "kenma"),
        ("あっ", "axtu"),
    ] {
        assert_eq!(convert(kana, |s| s.romanize()), romaji);
        assert_eq!(convert(romaji, |s| s.hiragana()), kana);

        let katakana = convert(kana, |s| s.katakana());
        assert_eq!(convert(&katakana, |s| s.romanize()), romaji);
        assert_eq!(convert(&katakana, |s| s.hiragana()), kana);
        assert_eq!(convert(romaji, |s| s.katakana()), katakana);
    }
}

#[test]
fn romaji_variants() {
    for (romaji, kana) in [
        ("hon'", "ほん"),
        ("honn", "ほん"),
        ("ryôri", "りょうり"),
        ("tyôshi", "ちょうし"),
        ("tyousi", "ちょうし"),
        ("kekkonn", "けっこん"),
        ("irassyaru", "いらっしゃる"),
        ("iraxtusharu", "いらっしゃる"),
        ("maccha", "まっちゃ"),
        ("mattya", "まっちゃ"),
        ("icchi", "いっち"),
        ("itti", "いっち"),
        ("mittsu", "みっつ"),
        ("konnnichiha", "こんにちは"),
        ("konnyaku", "こんにゃく"),
        ("sanpo", "さんぽ"),
        ("kona", "こな"),
        ("hon ya", "ほん や"),
    ] {
        assert_eq!(convert(romaji, |s| s.hiragana()), kana, "{romaji}");
    }
}

#[test]
fn doubled_consonants() {
    for (kana, romaji) in [
        ("っか", "kka"),
        ("っぎ", "ggi"),
        ("っす", "ssu"),
        ("っじ", "jji"),
        ("っぞ", "zzo"),
        ("った", "tta"),
        ("っつ", "ttsu"),
        ("っづ", "ddzu"),
        ("っふ", "ffu"),
        ("っぽ", "ppo"),
        ("っぼ", "bbo"),
        ("っろ", "rro"),
        ("っきゃ", "kkya"),
        ("っしゅ", "sshu"),
        ("っちょ", "tcho"),
    ] {
        assert_eq!(convert(kana, |s| s.romanize()), romaji);
        assert_eq!(convert(romaji, |s| s.hiragana()), kana);
    }
}

/// What has been typed so far is converted again with every key.
#[test]
fn convert_while_typing() {
    for (keys, expected) in [
        ("hon", "ほn"),
        ("ny", "ny"),
        ("kona", "こな"),
        ("honya", "ほにゃ"),
        ("honda", "ほんだ"),
        ("hon'", "ほん"),
        ("honn", "ほん"),
        ("kitte", "きって"),
        ("zasshi", "ざっし"),
        ("matcha", "まっちゃ"),
    ] {
        let mut text = String::new();

        for key in keys.chars() {
            text.push(key);
            text = typing(&text);
        }

        assert_eq!(text, expected, "{keys}");
    }

    assert_eq!(typing("kitt"), "きtt");
    assert_eq!(typing("hon "), "ほん ");
}
