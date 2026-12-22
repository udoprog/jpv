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
    IchidanS,
    GodanKS,
    GodanUS,
    GodanU,
    GodanT,
    GodanR,
    GodanRI,
    GodanAru,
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
        match self.kanji {
            Some(kanji) if !row.replaces_kanji => kanji,
            _ => row.head,
        }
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
    /// Set if the head is written instead of the kanji, as in できる for 為る.
    pub(super) replaces_kanji: bool,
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
    /// The contracted ておく, as in ～とく.
    toku: &'static str,
}

/// An auxiliary such as られる without its る, alone and followed by て and てい.
#[derive(Clone, Copy)]
struct Auxiliary {
    base: &'static str,
    te: &'static str,
    te_i: &'static str,
}

macro_rules! auxiliary {
    ($base:literal) => {
        Auxiliary {
            base: $base,
            te: concat!($base, "て"),
            te_i: concat!($base, "てい"),
        }
    };
}

/// A voice of a verb, which inflects like an ichidan verb.
#[derive(Clone, Copy)]
struct Voice {
    head: &'static str,
    /// The stem of the verb which the auxiliary attaches to.
    stem: &'static str,
    auxiliary: Auxiliary,
    forms: &'static [Form],
}

impl Voice {
    fn new(
        head: &'static str,
        stem: &'static str,
        auxiliary: Auxiliary,
        forms: &'static [Form],
    ) -> Self {
        Self {
            head,
            stem,
            auxiliary,
            forms,
        }
    }
}

impl WordClass {
    pub(super) const ALL: &'static [WordClass] = &[
        WordClass::Ichidan,
        WordClass::IchidanS,
        WordClass::GodanKS,
        WordClass::GodanUS,
        WordClass::GodanU,
        WordClass::GodanT,
        WordClass::GodanR,
        WordClass::GodanRI,
        WordClass::GodanAru,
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
            PartOfSpeech::VerbIchidan => WordClass::Ichidan,
            PartOfSpeech::VerbIchidanS => WordClass::IchidanS,
            PartOfSpeech::VerbGodanKS => WordClass::GodanKS,
            PartOfSpeech::VerbGodanUS => WordClass::GodanUS,
            PartOfSpeech::VerbGodanU => WordClass::GodanU,
            PartOfSpeech::VerbGodanT => WordClass::GodanT,
            PartOfSpeech::VerbGodanR | PartOfSpeech::VerbGodanUru => WordClass::GodanR,
            PartOfSpeech::VerbGodanRI => WordClass::GodanRI,
            PartOfSpeech::VerbGodanAru => WordClass::GodanAru,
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
            WordClass::GodanR | WordClass::GodanRI => godan::RU,
            WordClass::GodanAru => godan::ARU,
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
            WordClass::Ichidan | WordClass::IchidanS | WordClass::GodanR | WordClass::GodanAru => {
                const { &[kana("る")] }
            }
            WordClass::GodanRI => {
                const { &[kana("ある"), kanji("有る", "有"), kanji("在る", "在")] }
            }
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
            WordClass::GodanRI | WordClass::Suru | WordClass::Kuru | WordClass::AdjectiveIx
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
                head: if self == WordClass::GodanRI {
                    "あ"
                } else {
                    ""
                },
                stem: g.i,
                te: g.te,
                chau: g.chau,
                toku: g.toku,
            });
        }

        let head = match self {
            WordClass::Ichidan | WordClass::IchidanS => "",
            WordClass::Suru => "し",
            WordClass::Kuru => "き",
            _ => return None,
        };

        Some(Bases {
            head,
            stem: "",
            te: "て",
            chau: "ちゃ",
            toku: "と",
        })
    }

    fn voices(self) -> Vec<Voice> {
        const CAUSATIVE_PASSIVE: &[Form] = &[Causative, Passive];

        match self {
            WordClass::Ichidan | WordClass::IchidanS => vec![
                Voice::new("", "", auxiliary!("られ"), &[Passive]),
                Voice::new("", "", auxiliary!("られ"), &[Potential]),
                Voice::new("", "", auxiliary!("れ"), &[Potential, Short]),
                Voice::new("", "", auxiliary!("させ"), &[Causative]),
                Voice::new("", "", auxiliary!("させられ"), CAUSATIVE_PASSIVE),
            ],
            WordClass::Kuru => vec![
                Voice::new("こ", "", auxiliary!("られ"), &[Passive]),
                Voice::new("こ", "", auxiliary!("られ"), &[Potential]),
                Voice::new("こ", "", auxiliary!("れ"), &[Potential, Short]),
                Voice::new("こ", "", auxiliary!("させ"), &[Causative]),
                Voice::new("こ", "", auxiliary!("させられ"), CAUSATIVE_PASSIVE),
            ],
            WordClass::Suru => vec![
                Voice::new("さ", "", auxiliary!("れ"), &[Passive]),
                Voice::new("でき", "", auxiliary!(""), &[Potential]),
                Voice::new("さ", "", auxiliary!("せ"), &[Causative]),
                Voice::new("さ", "", auxiliary!("せられ"), CAUSATIVE_PASSIVE),
            ],
            _ => {
                let Some(g) = self.godan() else {
                    return Vec::new();
                };

                let head = if self == WordClass::GodanRI {
                    "あ"
                } else {
                    ""
                };

                let mut voices = vec![
                    Voice::new(head, g.a, auxiliary!("れ"), &[Passive]),
                    Voice::new(head, g.a, auxiliary!("せ"), &[Causative]),
                    Voice::new(head, g.a, auxiliary!("せられ"), CAUSATIVE_PASSIVE),
                ];

                // The potential of ある is the separate word あり得る.
                if self != WordClass::GodanRI {
                    voices.push(Voice::new(head, g.e, auxiliary!(""), &[Potential]));
                }

                // 話さされる is not used.
                if self != WordClass::GodanS {
                    voices.push(Voice::new(
                        head,
                        g.a,
                        auxiliary!("され"),
                        &[Causative, Passive, Short],
                    ));
                }

                voices
            }
        }
    }

    /// Visit every row of the word class.
    pub(super) fn rows(self, mut visit: impl FnMut(Row)) {
        let mut row = |head, suffix, forms: &[&[Form]]| {
            visit(Row {
                head,
                // できる has a kanji of its own, and ない leaves nothing of ある.
                replaces_kanji: matches!(head, "" | "でき"),
                suffix,
                inflection: forms.iter().copied().flatten().copied().collect(),
            })
        };

        match self {
            WordClass::Ichidan => {
                macros::ichidan_plain(|p, s, forms| row("", ["", "", p, s], &[forms]));
            }
            WordClass::IchidanS => {
                row("", [""; 4], &[&[Command]]);
                macros::ichidan_base(|p, s, forms| row("", ["", "", p, s], &[forms]));
            }
            WordClass::GodanRI => {
                macros::aru_base(|p, s, forms| row("あ", ["", "", p, s], &[forms]));
                macros::negative(|s, forms| row("", ["", "", "", s], &[forms]));
            }
            WordClass::Suru => {
                macros::suru_plain(|head, p, s, forms| row(head, ["", "", p, s], &[forms]));
            }
            WordClass::Kuru => {
                macros::kuru_plain(|head, p, s, forms| row(head, ["", "", p, s], &[forms]));
            }
            WordClass::AdjectiveI => {
                macros::adjective_i(|p, s, forms| row("", ["", "", p, s], &[forms]));
            }
            WordClass::AdjectiveIx => {
                macros::adjective_ii(|head, p, s, forms| row(head, ["", "", p, s], &[forms]));
            }
            WordClass::AdjectiveNa => {
                macros::adjective_na(|p, s, forms| row("", ["", "", p, s], &[forms]));
                macros::adjective_na_ja(|s, forms| {
                    row("", ["", "", "じゃ", s], &[forms, &[Short]])
                });
            }
            _ => {
                if let Some(g) = self.godan() {
                    macros::godan_plain(g, |p, s, forms| row("", ["", "", p, s], &[forms]));
                }
            }
        }

        let Some(Bases {
            head,
            stem,
            te,
            chau,
            toku,
        }) = self.bases()
        else {
            return;
        };

        row(head, [stem, "", "", ""], &[&[Stem]]);
        row(head, [te, "", "", ""], &[&[Te]]);

        let voices = self.voices();

        for voice in &voices {
            let Voice {
                head,
                stem,
                auxiliary: Auxiliary { base, te, te_i },
                forms: voice_forms,
            } = *voice;

            let is_potential = voice_forms.contains(&Potential);

            // A shortened voice and a shortened ている have the same forms, so
            // only voices which can't be shortened themselves get the latter.
            let is_shortened = voices.iter().any(|other| {
                other.forms.contains(&Short)
                    && other
                        .forms
                        .iter()
                        .all(|f| *f == Short || voice_forms.contains(f))
            });

            // For a godan verb this is also the command.
            if !is_potential {
                row(head, [stem, base, "", ""], &[&[Stem], voice_forms]);
            }

            row(head, [stem, te, "", ""], &[&[Te], voice_forms]);

            macros::ichidan_plain(|p, s, forms| {
                if !is_potential || !forms.contains(&Command) {
                    row(head, [stem, base, p, s], &[forms, voice_forms]);
                }

                // The potential of ～ている is ～ていられる.
                if is_potential || forms.contains(&Te) {
                    return;
                }

                row(
                    head,
                    [stem, te_i, p, s],
                    &[forms, voice_forms, &[TeIru, Te]],
                );

                if !is_shortened {
                    row(
                        head,
                        [stem, te, p, s],
                        &[forms, voice_forms, &[TeIru, Te, Short]],
                    );
                }
            });
        }

        macros::godan(godan::RU, |p, s, forms| {
            row(head, [stem, "たが", p, s], &[forms, &[TaGaRu]]);
        });

        macros::adjective_i(|p, s, forms| {
            row(head, [stem, "た", p, s], &[forms, &[Tai]]);
            row(head, [stem, "やす", p, s], &[forms, &[EasyTo]]);
            row(head, [stem, "にく", p, s], &[forms, &[HardTo]]);
        });

        // Compounds of the て form are marked by it already, which leaves no way
        // to tell their own て form from the plain one.
        let mut te_row = |suffix, forms: &[Form], compound: &[Form]| {
            if !forms.contains(&Te) {
                row(head, suffix, &[forms, compound, &[Te]]);
            }
        };

        macros::ichidan(|p, s, forms| {
            // These voices go before ～ている, as in ～られている.
            if forms.contains(&Passive) || forms.contains(&Causative) {
                return;
            }

            te_row([te, "い", p, s], forms, &[TeIru]);
            te_row([te, "", p, s], forms, &[TeIru, Short]);
        });

        macros::aru_base(|p, s, forms| te_row([te, "あ", p, s], forms, &[TeAru]));
        macros::negative(|s, forms| te_row([te, "", "", s], forms, &[TeAru]));

        macros::godan(godan::IKU, |p, s, forms| {
            te_row([te, "い", p, s], forms, &[TeIku]);
            te_row([te, "", p, s], forms, &[TeIku, Short]);
        });

        macros::godan(godan::U, |p, s, forms| {
            te_row([te, "しま", p, s], forms, &[TeShimau]);
        });

        macros::godan(godan::KU, |p, s, forms| {
            te_row([te, "お", p, s], forms, &[TeOku]);
            te_row([toku, "", p, s], forms, &[TeOku, Short]);
        });

        macros::kuru(|kuru, p, s, forms| {
            te_row([te, kuru, p, s], forms, &[TeKuru]);
        });

        macros::godan(godan::U, |p, s, forms| {
            row(head, [chau, "", p, s], &[forms, &[Chau]]);
        });
    }
}
