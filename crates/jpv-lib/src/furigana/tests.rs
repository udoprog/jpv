use super::*;

use FuriganaGroup::Kana as Kn;
use FuriganaGroup::Kanji as K;

macro_rules! test_case {
    ($kanji:expr, $kana:expr, $expected:expr) => {
        test_case!($kanji, $kana, $expected, "");
    };

    ($kanji:expr, $kana:expr, $expected:expr, $suffix:expr) => {
        let groups = furigana($kanji, $kana, $suffix).collect::<Vec<_>>();
        assert_eq!(groups, $expected);
        assert_eq!(text(&groups), concat!($kanji, $suffix));
    };
}

/// The text of every group put together, which should be the whole word.
fn text(groups: &[FuriganaGroup<'_>]) -> String {
    groups
        .iter()
        .map(|group| match *group {
            K(kanji, _) => kanji,
            Kn(kana) => kana,
        })
        .collect()
}

#[test]
fn furigana_many() {
    test_case!("お金", "おかね", [Kn("お"), K("金", "かね")]);

    test_case!(
        "使い放題",
        "つかいほうだい",
        [K("使", "つか"), Kn("い"), K("放題", "ほうだい"),]
    );

    test_case!(
        "私はお金がない星",
        "わたしはおかねがないほし",
        [
            K("私", "わたし"),
            Kn("はお"),
            K("金", "かね"),
            Kn("がない"),
            K("星", "ほし")
        ]
    );

    test_case!(
        "お金がない星",
        "おかねがないほし",
        [Kn("お"), K("金", "かね"), Kn("がない"), K("星", "ほし")]
    );

    test_case!(
        "私はお金がない",
        "わたしはおかねがない",
        [K("私", "わたし"), Kn("はお"), K("金", "かね"), Kn("がない")]
    );

    test_case!("十八禁", "じゅうはちきん", [K("十八禁", "じゅうはちきん")]);
    test_case!("18禁", "じゅうはちきん", [K("18禁", "じゅうはちきん")]);
    test_case!("見失", "みうしな", [K("見失", "みうしな"), Kn("う")], "う");
    test_case!("見失う", "みうしなう", [K("見失", "みうしな"), Kn("う")]);

    test_case!("愛する", "あいする", [K("愛", "あい"), Kn("する")]);
    test_case!("愛", "あい", [K("愛", "あい"), Kn("する")], "する");

    test_case!(
        "兄たり難く弟たり難し",
        "けいたりがたくていたりがたし",
        [
            K("兄", "けい"),
            Kn("たり"),
            K("難", "がた"),
            Kn("く"),
            K("弟", "てい"),
            Kn("たり"),
            K("難", "がた"),
            Kn("し")
        ]
    );

    test_case!(
        "月とすっぽん",
        "つきとすっぽん",
        [K("月", "つき"), Kn("とすっぽん")]
    );

    test_case!(
        "月の物",
        "つきのもの",
        [K("月", "つき"), Kn("の"), K("物", "もの")]
    );
}

#[test]
fn furigana_marks() {
    test_case!("コーヒー", "コーヒー", [Kn("コーヒー")]);
    test_case!(
        "コーヒー豆",
        "コーヒーまめ",
        [Kn("コーヒー"), K("豆", "まめ")]
    );
    test_case!("いすゞ", "いすゞ", [Kn("いすゞ")]);
    test_case!("バナヽ", "バナヽ", [Kn("バナヽ")]);

    // The reading spells out the mark.
    test_case!(
        "学問のすゝめ",
        "がくもんのすすめ",
        [K("学問", "がくもん"), Kn("のす"), K("ゝ", "す"), Kn("め")]
    );
}

#[test]
fn furigana_repeated_kana() {
    test_case!(
        "長い計画",
        "ながいけいかく",
        [K("長", "なが"), Kn("い"), K("計画", "けいかく")]
    );
    test_case!(
        "赤い会社員",
        "あかいかいしゃいん",
        [K("赤", "あか"), Kn("い"), K("会社員", "かいしゃいん")]
    );

    // The kanji before the kana keep a reading.
    test_case!(
        "言い合い",
        "いいあい",
        [K("言", "い"), Kn("い"), K("合", "あ"), Kn("い")]
    );
    test_case!(
        "見聞き書き",
        "みききがき",
        [K("見聞", "みき"), Kn("き"), K("書", "が"), Kn("き")]
    );
    test_case!(
        "薬が効き過ぎる",
        "くすりがききすぎる",
        [
            K("薬", "くすり"),
            Kn("が"),
            K("効", "き"),
            Kn("き"),
            K("過", "す"),
            Kn("ぎる")
        ]
    );
    test_case!(
        "役に立た無い",
        "やくにたたない",
        [
            K("役", "やく"),
            Kn("に"),
            K("立", "た"),
            Kn("た"),
            K("無", "な"),
            Kn("い")
        ]
    );
    test_case!(
        "話し上手は聞き上手",
        "はなしじょうずはききじょうず",
        [
            K("話", "はな"),
            Kn("し"),
            K("上手", "じょうず"),
            Kn("は"),
            K("聞", "き"),
            Kn("き"),
            K("上手", "じょうず")
        ]
    );

    // The kana before the kanji are still found.
    test_case!(
        "選り取り見取り",
        "よりどりみどり",
        [
            K("選", "よ"),
            Kn("り"),
            K("取", "ど"),
            Kn("り"),
            K("見取", "みど"),
            Kn("り")
        ]
    );
    test_case!(
        "切り売り主義",
        "きりうりしゅぎ",
        [
            K("切", "き"),
            Kn("り"),
            K("売", "う"),
            Kn("り"),
            K("主義", "しゅぎ")
        ]
    );
    test_case!(
        "身の毛の弥立つ",
        "みのけのよだつ",
        [
            K("身", "み"),
            Kn("の"),
            K("毛", "け"),
            Kn("の"),
            K("弥立", "よだ"),
            Kn("つ")
        ]
    );

    // The reading never has the kana before the kanji.
    test_case!(
        "タコ焼き器",
        "たこやきき",
        [K("タコ焼", "たこや"), Kn("き"), K("器", "き")]
    );
}

#[test]
fn furigana_unmatched() {
    // Reading does not match.
    test_case!(
        "月とすっぽん",
        "つきてすっぽん",
        [K("月とすっぽん", "つきてすっぽん")]
    );

    // The reading lacks a kana group which starts like a later one.
    test_case!(
        "くだを巻く",
        "くだまく",
        [K("くだを巻", "くだま"), Kn("く")]
    );
    test_case!(
        "くだ巻く",
        "くだをまく",
        [Kn("くだ"), K("巻", "をま"), Kn("く")]
    );
}

#[test]
fn furigana_isolated() {
    test_case!(
        "月の物",
        "つきのもの",
        [K("月", "つき"), Kn("の"), K("物", "もの")]
    );
}

#[test]
fn kana_groups() {
    macro_rules! test_case {
        ($kanji:expr, $expected:expr) => {
            assert_eq!(groups($kanji, "").collect::<Vec<_>>(), $expected);
        };
    }

    test_case!("お金がない星", [6..15, 0..3]);
    test_case!("兄たり難く弟たり難し", [27..30, 18..24, 12..15, 3..9]);
}

#[test]
fn pair() {
    macro_rules! test_case {
        (($a_pre:expr, $a_suf:expr), ($b_pre:expr, $b_suf:expr)) => {
            assert_eq!(Pair::new($a_pre, $a_suf), Pair::new($b_pre, $b_suf));
            assert_eq!(Pair::new($b_pre, $b_suf), Pair::new($a_pre, $a_suf));
        };
    }

    test_case!(("ab", ""), ("", "ab"));
    test_case!(("a", "bc"), ("ab", "c"));
    test_case!(("ab", "cd"), ("ab", "cd"));

    // One prefix ends in the middle of a character of the other.
    assert_ne!(Pair::new("a", "べる"), Pair::new("食", "べる"));
    assert_ne!(Pair::new("食", "べる"), Pair::new("a", "べる"));
    assert_ne!(Pair::new("ab", "c"), Pair::new("ab", "cd"));
}
