use std::array;
use std::iter;

use yew::prelude::*;

use crate::class;

/// The tags of an entry (`pos`, `misc`, ...) as sockel pill buttons, each
/// adding its tag to the search when clicked.
macro_rules! bullets {
    ($ctx:expr, $base:ident . $name:ident) => {{
        let onclick = $ctx.link().callback(Msg::AddTag);

        $base.$name.iter().map(move |d| {
            let ident = d.ident();
            let onclick = onclick.reform(move |_| ident);
            super::tag(d.ident(), d.help(), onclick)
        })
    }};
}

/// A tag: a plain pill button with its help as a tip.
pub(super) fn tag(
    text: impl Into<Html>,
    help: impl Into<AttrValue>,
    onclick: Callback<MouseEvent>,
) -> Html {
    html! {
        <sockel_yew023::Pill tone={sockel_yew023::Tone::Success} plain=true tip={help.into()} {onclick}>
            {text.into()}
        </sockel_yew023::Pill>
    }
}

/// Tags in a row of their own, set apart from the text before them.
pub(super) fn tags<I>(iter: I) -> Option<Html>
where
    I: IntoIterator<Item = Html>,
{
    self::iter(iter, |iter| {
        html! {
            <sockel_yew023::Cluster tag="span" gap={sockel_yew023::Gap::Snug} inline={true} class={class::TAGS}>{for iter}</sockel_yew023::Cluster>
        }
    })
}

/// Copies `text` to the clipboard, logging when the browser refuses.
pub(super) fn copy_text(text: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };

    let promise = window.navigator().clipboard().write_text(text);

    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = wasm_bindgen_futures::JsFuture::from(promise).await {
            log::warn!("Failed to copy: {error:?}");
        }
    });
}

/// A row of words: wraps, with no gap of its own, as the words carry their
/// own separators.
pub(super) fn row(children: Html) -> Html {
    html!(<sockel_yew023::Cluster gap={sockel_yew023::Gap::None}>{children}</sockel_yew023::Cluster>)
}

/// Construct a convenient sequence callback which calls the given `builder`
/// with the item being iterated over, and a `bool` indicating if it is the last
/// in sequence.
pub(super) fn seq<'a, I, T, B>(iter: I, builder: B) -> impl Iterator<Item = Html> + 'a
where
    I: IntoIterator<Item = T>,
    I::IntoIter: 'a,
    B: 'a + Fn(T, bool) -> Html,
{
    let mut it = iter.into_iter().peekable();

    iter::from_fn(move || {
        let value = it.next()?;
        Some(builder(value, it.peek().is_some()))
    })
}

pub(super) fn comma() -> Html {
    html!(<><span class={class::SEP}>{","}</span>{spacing()}</>)
}

pub(super) fn colon() -> Html {
    html!(<span class={class::SEP}>{":"}</span>)
}

/// A simple spacing to insert between elements.
pub(super) fn spacing() -> Html {
    html!(<span class={class::SEP}>{" "}</span>)
}

/// Render the given iterator if it has at least one element. Else returns
/// `None`.
pub(super) fn iter<I, F, O>(iter: I, render: F) -> Option<O>
where
    I: IntoIterator,
    F: FnOnce(iter::Chain<array::IntoIter<I::Item, 1>, I::IntoIter>) -> O,
{
    let mut iter = iter.into_iter();
    let first = iter.next();
    first.map(move |first| render([first].into_iter().chain(iter)))
}

pub(super) fn romaji(furigana: lib::Furigana<'_>) -> String {
    // Joined first, since ん and っ depend on what follows them.
    let reading = furigana.reading().into_iter().collect::<String>();

    lib::romaji::analyze(&reading)
        .map(|segment| segment.romanize())
        .collect()
}

pub(super) fn ruby(furigana: lib::Furigana<'_>) -> Html {
    let elements = furigana.iter().map(|group| match group {
        lib::FuriganaGroup::Kanji(kanji, kana) => {
            html!(<ruby>{kanji}<rt>{kana}</rt></ruby>)
        }
        lib::FuriganaGroup::Kana(kana) => {
            html!({ kana })
        }
    });

    html!(<>{for elements}</>)
}
