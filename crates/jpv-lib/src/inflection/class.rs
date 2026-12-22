//! The word classes which inflect, and every row each of them inflects into.
//!
//! This is the one definition behind both directions: conjugation applies the
//! rows to a dictionary form, stemming looks a surface up among them.

use crate::inflection::conjugate::Kind;
use crate::inflection::godan::{self, Godan};
use crate::inflection::{macros, Form, Inflection};
use crate::kana::Fragments;
use crate::PartOfSpeech;

use Form::*;

/// Conjugable word class identified by the stemmer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WordClass {
    Ichidan,
    GodanKS,
    GodanUS,
    GodanU,
    GodanT,
    GodanR,
    GodanK,
    GodanG,
    GodanM,
    GodanB,
    GodanN,
    GodanS,
    Suru,
    Kuru,
    AdjectiveI,
    AdjectiveIx,
    AdjectiveNa,
}

/// How the dictionary form of a word class is written.
pub(super) struct Ending {
    /// The replaced end of the dictionary form.
    pub(super) text: &'static str,
    /// Kanji which stays in the inflected word, and is read as the head of a
    /// [`Row`].
    pub(super) kanji: Option<&'static str>,
}

impl Ending {
    /// The start of the given row, as written with this ending.
    pub(super) fn head(&self, row: &Row) -> &'static str {
        self.kanji.unwrap_or(row.head)
    }
}

const fn kana(text: &'static str) -> Ending {
    Ending { text, kanji: None }
}

const fn kanji(text: &'static str, kanji: &'static str) -> Ending {
    Ending {
        text,
        kanji: Some(kanji),
    }
}

/// One inflected form of a word class, replacing the end of the dictionary
/// form.
pub(super) struct Row {
    /// The part which is read into the kanji of an irregular word, such as the
    /// き in 来ます.
    pub(super) head: &'static str,
    /// What follows the head, always written in kana.
    pub(super) suffix: [&'static str; 4],
    pub(super) inflection: Inflection,
}

/// A dictionary form with its ending removed.
pub(super) struct Base<'a> {
    text: &'a str,
    reading: &'a str,
    ending: &'static Ending,
}

impl<'a> Base<'a> {
    /// Build the word that the given row inflects into.
    pub(super) fn inflect(&self, row: &Row) -> Fragments<'a> {
        Fragments::new(
            [self.text, self.ending.head(row)],
            [self.reading, row.head],
            row.suffix,
        )
    }
}

/// The forms of a verb which compounds are built from.
struct Bases {
    /// Head shared by all of the bases.
    head: &'static str,
    /// The stem, as in ～たい.
    stem: &'static str,
    /// The て form, as in ～ている.
    te: &'static str,
    /// The contracted ては, as in ～ちゃう.
    chau: &'static str,
}

impl WordClass {
    pub(super) const ALL: &'static [WordClass] = &[
        WordClass::Ichidan,
        WordClass::GodanKS,
        WordClass::GodanUS,
        WordClass::GodanU,
        WordClass::GodanT,
        WordClass::GodanR,
        WordClass::GodanK,
        WordClass::GodanG,
        WordClass::GodanM,
        WordClass::GodanB,
        WordClass::GodanN,
        WordClass::GodanS,
        WordClass::Suru,
        WordClass::Kuru,
        WordClass::AdjectiveI,
        WordClass::AdjectiveIx,
        WordClass::AdjectiveNa,
    ];

    /// The word class of a JMdict [`PartOfSpeech`], if it inflects.
    pub fn from_pos(pos: PartOfSpeech) -> Option<Self> {
        Some(match pos {
            PartOfSpeech::VerbIchidan | PartOfSpeech::VerbIchidanS => WordClass::Ichidan,
            PartOfSpeech::VerbGodanKS => WordClass::GodanKS,
            PartOfSpeech::VerbGodanUS => WordClass::GodanUS,
            PartOfSpeech::VerbGodanU => WordClass::GodanU,
            PartOfSpeech::VerbGodanT => WordClass::GodanT,
            PartOfSpeech::VerbGodanR
            | PartOfSpeech::VerbGodanRI
            | PartOfSpeech::VerbGodanAru
            | PartOfSpeech::VerbGodanUru => WordClass::GodanR,
            PartOfSpeech::VerbGodanK => WordClass::GodanK,
            PartOfSpeech::VerbGodanG => WordClass::GodanG,
            PartOfSpeech::VerbGodanM => WordClass::GodanM,
            PartOfSpeech::VerbGodanB => WordClass::GodanB,
            PartOfSpeech::VerbGodanN => WordClass::GodanN,
            PartOfSpeech::VerbGodanS => WordClass::GodanS,
            PartOfSpeech::VerbSuruSpecial | PartOfSpeech::VerbSuruIncluded => WordClass::Suru,
            PartOfSpeech::VerbKuru => WordClass::Kuru,
            PartOfSpeech::AdjectiveI => WordClass::AdjectiveI,
            PartOfSpeech::AdjectiveIx => WordClass::AdjectiveIx,
            PartOfSpeech::AdjectiveNa => WordClass::AdjectiveNa,
            _ => return None,
        })
    }

    /// Return whether this word class is a verb or an adjective.
    pub fn kind(self) -> Kind {
        match self {
            WordClass::AdjectiveI | WordClass::AdjectiveIx | WordClass::AdjectiveNa => {
                Kind::Adjective
            }
            _ => Kind::Verb,
        }
    }

    /// Test whether a JMdict [`PartOfSpeech`] belongs to this word class.
    pub fn matches_pos(self, pos: PartOfSpeech) -> bool {
        Self::from_pos(pos) == Some(self)
    }

    fn godan(self) -> Option<&'static Godan> {
        Some(match self {
            WordClass::GodanKS => godan::IKU,
            WordClass::GodanUS => godan::US,
            WordClass::GodanU => godan::U,
            WordClass::GodanT => godan::TSU,
            WordClass::GodanR => godan::RU,
            WordClass::GodanK => godan::KU,
            WordClass::GodanG => godan::GU,
            WordClass::GodanM => godan::MU,
            WordClass::GodanB => godan::BU,
            WordClass::GodanN => godan::NU,
            WordClass::GodanS => godan::SU,
            _ => return None,
        })
    }

    /// The ways the dictionary form can end.
    pub(super) fn endings(self) -> &'static [Ending] {
        match self {
            WordClass::Ichidan | WordClass::GodanR => const { &[kana("る")] },
            WordClass::GodanKS | WordClass::GodanK => const { &[kana("く")] },
            WordClass::GodanUS | WordClass::GodanU => const { &[kana("う")] },
            WordClass::GodanT => const { &[kana("つ")] },
            WordClass::GodanG => const { &[kana("ぐ")] },
            WordClass::GodanM => const { &[kana("む")] },
            WordClass::GodanB => const { &[kana("ぶ")] },
            WordClass::GodanN => const { &[kana("ぬ")] },
            WordClass::GodanS => const { &[kana("す")] },
            WordClass::Suru => const { &[kana("する"), kanji("為る", "為")] },
            WordClass::Kuru => {
                const { &[kana("くる"), kanji("来る", "来"), kanji("來る", "來")] }
            }
            WordClass::AdjectiveI => const { &[kana("い")] },
            WordClass::AdjectiveIx => {
                const {
                    &[
                        kana("いい"),
                        kana("よい"),
                        kanji("良い", "良"),
                        kanji("好い", "好"),
                    ]
                }
            }
            WordClass::AdjectiveNa => const { &[kana("")] },
        }
    }

    /// Whether the ending is a word by itself, like する.
    pub(super) fn is_ending_word(self) -> bool {
        matches!(
            self,
            WordClass::Suru | WordClass::Kuru | WordClass::AdjectiveIx
        )
    }

    /// Remove the ending of a dictionary form, or `None` if it's not one of
    /// this word class.
    pub(super) fn split<'a>(self, text: &'a str, reading: &'a str) -> Option<Base<'a>> {
        let endings = self.endings();

        let reading = endings
            .iter()
            .filter(|ending| ending.kanji.is_none())
            .find_map(|ending| reading.strip_suffix(ending.text))?;

        endings.iter().find_map(|ending| {
            Some(Base {
                text: text.strip_suffix(ending.text)?,
                reading,
                ending,
            })
        })
    }

    fn bases(self) -> Option<Bases> {
        if let Some(g) = self.godan() {
            return Some(Bases {
                head: "",
                stem: g.i,
                te: g.te,
                chau: g.chau,
            });
        }

        let head = match self {
            WordClass::Ichidan => "",
            WordClass::Suru => "し",
            WordClass::Kuru => "き",
            _ => return None,
        };

        Some(Bases {
            head,
            stem: "",
            te: "て",
            chau: "ちゃ",
        })
    }

    /// Visit every row of the word class.
    pub(super) fn rows(self, mut visit: impl FnMut(Row)) {
        let mut row = |head, suffix, forms: &[Form], compound: &[Form]| {
            visit(Row {
                head,
                suffix,
                inflection: forms.iter().chain(compound).copied().collect(),
            })
        };

        match self {
            WordClass::Ichidan => {
                macros::ichidan_te(|suffix, forms| row("", ["", "", "", suffix], forms, &[]));
            }
            WordClass::Suru => {
                macros::suru_base(|head, suffix, forms| {
                    row(head, ["", "", "", suffix], forms, &[])
                });
            }
            WordClass::Kuru => {
                macros::kuru_base(|head, suffix, forms| {
                    row(head, ["", "", "", suffix], forms, &[])
                });
            }
            WordClass::AdjectiveI => {
                macros::adjective_i(|suffix, forms| row("", ["", "", "", suffix], forms, &[]));
            }
            WordClass::AdjectiveIx => {
                macros::adjective_ii(|head, suffix, forms| {
                    row(head, ["", "", "", suffix], forms, &[])
                });
            }
            WordClass::AdjectiveNa => {
                macros::adjective_na(|suffix, forms| row("", ["", "", "", suffix], forms, &[]));
            }
            _ => {
                if let Some(g) = self.godan() {
                    macros::godan_base(g, |prefix, suffix, forms| {
                        row("", ["", "", prefix, suffix], forms, &[])
                    });
                }
            }
        }

        let Some(Bases {
            head,
            stem,
            te,
            chau,
        }) = self.bases()
        else {
            return;
        };

        macros::godan(godan::RU, |prefix, suffix, forms| {
            row(head, [stem, "たが", prefix, suffix], forms, &[TaGaRu]);
        });

        macros::adjective_i(|suffix, forms| {
            row(head, [stem, "た", "", suffix], forms, &[Tai]);
            row(head, [stem, "やす", "", suffix], forms, &[EasyTo]);
            row(head, [stem, "にく", "", suffix], forms, &[HardTo]);
        });

        row(head, [te, "る", "", ""], &[], &[TeIru, Te, Short]);
        row(
            head,
            [te, "ます", "", ""],
            &[Honorific],
            &[TeIru, Te, Short],
        );
        row(head, [te, "た", "", ""], &[Past], &[TeIru, Te, Short]);

        macros::ichidan(|suffix, forms| {
            row(head, [te, "い", "", suffix], forms, &[TeIru, Te]);
        });

        macros::godan(godan::RU, |prefix, suffix, forms| {
            row(head, [te, "あ", prefix, suffix], forms, &[TeAru, Te]);
        });

        macros::godan(godan::IKU, |prefix, suffix, forms| {
            row(head, [te, "い", prefix, suffix], forms, &[TeIku, Te]);
        });

        macros::godan(godan::U, |prefix, suffix, forms| {
            row(head, [te, "しま", prefix, suffix], forms, &[TeShimau, Te]);
        });

        macros::godan(godan::KU, |prefix, suffix, forms| {
            row(head, [te, "お", prefix, suffix], forms, &[TeOku, Te]);
        });

        row(head, [te, "く", "", ""], &[], &[TeOku, Te, Short]);

        macros::kuru(|prefix, suffix, forms| {
            row(head, [te, "", prefix, suffix], forms, &[TeKuru, Te]);
        });

        macros::godan(godan::U, |prefix, suffix, forms| {
            row(head, [chau, "", prefix, suffix], forms, &[Chau]);
        });
    }
}
