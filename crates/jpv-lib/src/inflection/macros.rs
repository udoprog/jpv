//! Conjugation tables, and the macro to construct an inflection.
//!
//! Tables pass the pieces of each inflected ending to a callback, along with
//! the forms it stands for. Tables without voices leave out the passive,
//! potential and causative, which inflect like ichidan verbs of their own.

use crate::inflection::godan::Godan;
use crate::inflection::Form;

use Form::*;

/// Forms of the auxiliary ます.
fn polite(mut r: impl FnMut(&'static str, &[Form])) {
    r("ます", &[Honorific]);
    r("ません", &[Negative, Honorific]);
    r("まして", &[Te, Honorific]);
    r("ました", &[Past, Honorific]);
    r("ませんでした", &[Past, Negative, Honorific]);
    r("ましたら", &[Conditional, Honorific]);
    r("ませんでしたら", &[Conditional, Negative, Honorific]);
    r("ましょう", &[Volitional, Honorific]);
    r("ましたろう", &[Volitional, Past, Honorific]);
}

/// Forms of the auxiliary ない, which are the same after verbs and adjectives.
pub(crate) fn negative(mut r: impl FnMut(&'static str, &[Form])) {
    r("ない", &[Negative]);
    r("なくて", &[Te, Negative]);
    r("なかった", &[Past, Negative]);
    r("なけりゃ", &[Hypothetical, Conversation, Negative]);
    r("なければ", &[Hypothetical, Negative]);
    r("なきゃ", &[Hypothetical, Negative, Kya]);
    r("なかったら", &[Conditional, Negative]);
    r("ないだろう", &[Volitional, Negative]);
    r("ないでしょう", &[Volitional, Negative, Honorific]);
    r("なかっただろう", &[Volitional, Past, Negative]);
    r("なかったでしょう", &[Volitional, Past, Negative, Honorific]);
    r("なさそう", &[LooksLike, Negative]);
}

/// Forms which attach to the plain past.
fn past(mut r: impl FnMut(&'static str, &[Form])) {
    r("", &[Past]);
    r("ら", &[Conditional]);
    r("ろう", &[Volitional, Past]);
    r("だろう", &[Volitional, Past, Darou]);
    r("でしょう", &[Volitional, Past, Darou, Honorific]);
}

/// Ichidan conjugations without voices and the plain command.
pub(crate) fn ichidan_base(mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    r("", "る", &[]);
    r("", "なさい", &[Command, Honorific]);
    r("", "てください", &[Command, Honorific, CommandTeKudasai]);
    r("", "よ", &[Command, CommandYo]);
    r("", "るな", &[Command, Negative]);
    r("", "ないでください", &[Command, Negative, Honorific]);
    r("", "りゃ", &[Hypothetical, Conversation]);
    r("", "れば", &[Hypothetical]);
    r("", "よう", &[Volitional]);
    r("", "るだろう", &[Volitional, Darou]);
    r("", "るでしょう", &[Volitional, Darou, Honorific]);
    r("", "ながら", &[Simultaneous]);
    r("", "そう", &[LooksLike]);
    polite(|suffix, forms| r("", suffix, forms));
    negative(|suffix, forms| r("", suffix, forms));
    past(|suffix, forms| r("た", suffix, forms));
}

/// Ichidan conjugations without voices.
pub(crate) fn ichidan_plain(mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    r("", "ろ", &[Command]);
    ichidan_base(r);
}

/// Ichidan conjugations.
pub(crate) fn ichidan(mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    ichidan_plain(&mut r);
    r("", "られる", &[Passive]);
    r("", "られます", &[Passive, Honorific]);
    r("", "られない", &[Passive, Negative]);
    r("", "られません", &[Passive, Negative, Honorific]);
    r("", "られた", &[Passive, Past]);
    r("", "られました", &[Passive, Past, Honorific]);
    r("", "られなかった", &[Passive, Past, Negative]);
    r(
        "",
        "られませんでした",
        &[Passive, Past, Negative, Honorific],
    );
    r("", "られる", &[Potential]);
    r("", "られます", &[Potential, Honorific]);
    r("", "られない", &[Potential, Negative]);
    r("", "られません", &[Potential, Negative, Honorific]);
    r("", "られた", &[Potential, Past]);
    r("", "られました", &[Potential, Past, Honorific]);
    r("", "られなかった", &[Potential, Past, Negative]);
    r(
        "",
        "られませんでした",
        &[Potential, Past, Negative, Honorific],
    );
    r("", "させる", &[Causative]);
}

/// Godan conjugations without voices and the negatives built on ない.
fn godan_base(g: &'static Godan, mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    r("", g.u, &[]);
    r("", g.command, &[Command]);
    r(g.polite, "なさい", &[Command, Honorific]);
    r(g.te, "ください", &[Command, Honorific, CommandTeKudasai]);
    r(g.command, "よ", &[Command, CommandYo]);
    r(g.u, "な", &[Command, Negative]);

    if let Some(kya) = g.kya {
        r("", kya, &[Hypothetical, Conversation]);
    }

    r(g.e, "ば", &[Hypothetical]);
    r(g.o, "う", &[Volitional]);
    r(g.u, "だろう", &[Volitional, Darou]);
    r(g.u, "でしょう", &[Volitional, Darou, Honorific]);
    r(g.i, "ながら", &[Simultaneous]);
    r(g.i, "そう", &[LooksLike]);
    polite(|suffix, forms| r(g.polite, suffix, forms));
    past(|suffix, forms| r(g.past, suffix, forms));
}

/// Godan conjugations without voices.
pub(crate) fn godan_plain(
    g: &'static Godan,
    mut r: impl FnMut(&'static str, &'static str, &[Form]),
) {
    godan_base(g, &mut r);
    r(g.a, "ないでください", &[Command, Negative, Honorific]);
    negative(|suffix, forms| r(g.a, suffix, forms));
}

/// Godan conjugations.
pub(crate) fn godan(g: &'static Godan, mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    godan_plain(g, &mut r);
    r(g.a, "れる", &[Passive]);
    r(g.a, "れます", &[Passive, Honorific]);
    r(g.a, "れない", &[Passive, Negative]);
    r(g.a, "れません", &[Passive, Negative, Honorific]);
    r(g.a, "れた", &[Passive, Past]);
    r(g.a, "れました", &[Passive, Past, Honorific]);
    r(g.a, "れなかった", &[Passive, Past, Negative]);
    r(g.a, "れませんでした", &[Passive, Past, Negative, Honorific]);
    r(g.e, "る", &[Potential]);
    r(g.e, "ます", &[Potential, Honorific]);
    r(g.e, "ない", &[Potential, Negative]);
    r(g.e, "ません", &[Potential, Negative, Honorific]);
    r(g.e, "た", &[Potential, Past]);
    r(g.e, "ました", &[Potential, Past, Honorific]);
    r(g.e, "なかった", &[Potential, Past, Negative]);
    r(g.e, "ませんでした", &[Potential, Past, Negative, Honorific]);
    r(g.a, "せる", &[Causative]);
}

/// Conjugations of ある after the あ, apart from its negatives: ない replaces
/// the whole verb.
pub(crate) fn aru_base(r: impl FnMut(&'static str, &'static str, &[Form])) {
    godan_base(crate::inflection::godan::RU, r);
}

/// Kuru conjugations without voices.
pub(crate) fn kuru_plain(mut r: impl FnMut(&'static str, &'static str, &'static str, &[Form])) {
    r("く", "", "る", &[]);
    r("こ", "", "い", &[Command]);
    r("き", "", "なさい", &[Command, Honorific]);
    r(
        "き",
        "",
        "てください",
        &[Command, Honorific, CommandTeKudasai],
    );
    r("こ", "い", "よ", &[Command, CommandYo]);
    r("く", "", "るな", &[Command, Negative]);
    r("こ", "", "ないでください", &[Command, Negative, Honorific]);
    r("く", "", "りゃ", &[Hypothetical, Conversation]);
    r("く", "", "れば", &[Hypothetical]);
    r("こ", "", "よう", &[Volitional]);
    r("く", "", "るだろう", &[Volitional, Darou]);
    r("く", "", "るでしょう", &[Volitional, Darou, Honorific]);
    r("き", "", "ながら", &[Simultaneous]);
    r("き", "", "そう", &[LooksLike]);
    polite(|suffix, forms| r("き", "", suffix, forms));
    negative(|suffix, forms| r("こ", "", suffix, forms));
    past(|suffix, forms| r("き", "た", suffix, forms));
}

/// Kuru conjugations.
pub(crate) fn kuru(mut r: impl FnMut(&'static str, &'static str, &'static str, &[Form])) {
    kuru_plain(&mut r);
    r("こ", "", "られる", &[Passive]);
    r("こ", "", "られます", &[Passive, Honorific]);
    r("こ", "", "られない", &[Passive, Negative]);
    r("こ", "", "られません", &[Passive, Negative, Honorific]);
    r("こ", "", "られた", &[Passive, Past]);
    r("こ", "", "られました", &[Passive, Past, Honorific]);
    r("こ", "", "られる", &[Potential]);
    r("こ", "", "られます", &[Potential, Honorific]);
    r("こ", "", "られない", &[Potential, Negative]);
    r("こ", "", "られません", &[Potential, Negative, Honorific]);
    r("こ", "", "られた", &[Potential, Past]);
    r("こ", "", "られました", &[Potential, Past, Honorific]);
    r("こ", "", "られなかった", &[Potential, Past, Negative]);
    r(
        "こ",
        "",
        "られませんでした",
        &[Potential, Past, Negative, Honorific],
    );
    r("こ", "", "させる", &[Causative]);
    r("こ", "", "させます", &[Causative, Honorific]);
    r("こ", "", "させない", &[Causative, Negative]);
    r("こ", "", "させません", &[Causative, Negative, Honorific]);
}

/// Suru conjugations without voices.
pub(crate) fn suru_plain(mut r: impl FnMut(&'static str, &'static str, &'static str, &[Form])) {
    r("す", "", "る", &[]);
    r("し", "", "ろ", &[Command]);
    r("し", "", "なさい", &[Command, Honorific]);
    r(
        "し",
        "",
        "てください",
        &[Command, Honorific, CommandTeKudasai],
    );
    r("し", "", "よ", &[Command, CommandYo]);
    r("す", "", "るな", &[Command, Negative]);
    r("し", "", "ないでください", &[Command, Negative, Honorific]);
    r("す", "", "りゃ", &[Hypothetical, Conversation]);
    r("す", "", "れば", &[Hypothetical]);
    r("し", "", "よう", &[Volitional]);
    r("す", "", "るだろう", &[Volitional, Darou]);
    r("す", "", "るでしょう", &[Volitional, Darou, Honorific]);
    r("し", "", "ながら", &[Simultaneous]);
    r("し", "", "そう", &[LooksLike]);
    polite(|suffix, forms| r("し", "", suffix, forms));
    negative(|suffix, forms| r("し", "", suffix, forms));
    past(|suffix, forms| r("し", "た", suffix, forms));
}

/// Forms which attach to the dictionary form of an i-adjective.
fn adjective_dictionary(mut r: impl FnMut(&'static str, &[Form])) {
    r("い", &[]);
    r("いです", &[Honorific]);
    r("いだろう", &[Volitional, Darou]);
    r("いでしょう", &[Volitional, Darou, Honorific]);
}

/// Forms which attach to the stem of an i-adjective.
fn adjective_stem(mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    r("", "く", &[Stem]);
    r("", "くて", &[Te]);
    r("", "かったです", &[Past, Honorific]);
    r("", "くないです", &[Negative, Honorific]);
    r("", "くなかったです", &[Past, Negative, Honorific]);
    r("", "ければ", &[Hypothetical]);
    r("", "かろう", &[Volitional]);
    negative(|suffix, forms| r("く", suffix, forms));
    past(|suffix, forms| r("かった", suffix, forms));
}

pub(crate) fn adjective_i(mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    adjective_dictionary(|suffix, forms| r("", suffix, forms));
    adjective_stem(&mut r);
    r("", "そう", &[LooksLike]);
}

pub(crate) fn adjective_ii(mut r: impl FnMut(&'static str, &'static str, &'static str, &[Form])) {
    adjective_dictionary(|suffix, forms| r("い", "", suffix, forms));
    adjective_stem(|prefix, suffix, forms| r("よ", prefix, suffix, forms));
    r("よ", "", "さそう", &[LooksLike]);
}

pub(crate) fn adjective_na(mut r: impl FnMut(&'static str, &'static str, &[Form])) {
    r("", "だ", &[]);
    r("", "です", &[Honorific]);
    r("", "に", &[Stem]);
    r("", "で", &[Te]);
    r("", "でした", &[Past, Honorific]);
    r("", "でしたら", &[Conditional, Honorific]);
    r("", "なら", &[Hypothetical]);
    r("", "だろう", &[Volitional, Darou]);
    r("", "でしょう", &[Volitional, Darou, Honorific]);
    r("", "そう", &[LooksLike]);
    past(|suffix, forms| r("だった", suffix, forms));

    r("では", "ありません", &[Negative, Honorific]);
    r("では", "ありませんでした", &[Past, Negative, Honorific]);
    negative(|suffix, forms| r("では", suffix, forms));
}

/// The negatives of a na-adjective, with では contracted to じゃ.
pub(crate) fn adjective_na_ja(mut r: impl FnMut(&'static str, &[Form])) {
    r("ありません", &[Negative, Honorific]);
    r("ありませんでした", &[Past, Negative, Honorific]);
    negative(r);
}

/// Helper to construct a particular [`Inflection`].
///
/// [`Inflection`]: crate::Inflection
///
/// # Examples
///
/// ```rust
/// jpv_lib::inflect!(Past);
/// jpv_lib::inflect!(Past, Honorific);
/// jpv_lib::inflect!(Past, Short);
/// ```
#[macro_export]
macro_rules! inflect {
    ($($form:ident),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut form = $crate::macro_support::fixed_map::Set::new();
        $(form.insert($crate::Form::$form);)*
        $crate::Inflection::new(form)
    }}
}
