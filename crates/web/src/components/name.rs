use lib::{jmnedict, kana};
use yew::prelude::*;

use super::{comma, romaji, ruby, seq, tags};

use crate::class;

pub enum Msg {
    AddTag(&'static str),
}

#[derive(Properties, PartialEq)]
pub struct Props {
    pub embed: bool,
    pub entry: jmnedict::OwnedEntry,
    pub onclick: Callback<String>,
    pub ontag: Callback<&'static str>,
}

pub struct Name;

impl Component for Name {
    type Message = Msg;
    type Properties = Props;

    fn create(_: &Context<Self>) -> Self {
        Self
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            Msg::AddTag(tag) => {
                ctx.props().ontag.emit(tag);
            }
        }

        false
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let entry = &ctx.props().entry;

        let entries = if entry.kanji.is_empty() {
            let it = entry.reading.iter().map(|reading| {
                html! {
                    <span class={classes!(class::TEXT, class::KANJI)}>{&reading.text}</span>
                }
            });

            html!({for it})
        } else {
            let it = entry.reading.iter().flat_map(|reading| {
                entry.kanji.iter().map(|kanji| {
                    let furigana = kana::Full::new(kanji, &reading.text, "").furigana();

                    let onclick = ctx.props().onclick.reform({
                        let kanji = kanji.clone();
                        move |_| kanji.clone()
                    });

                    html! {
                        <a class={classes!(class::TEXT, class::KANJI)} data-tip={romaji(furigana)} {onclick}>{ruby(furigana)}</a>
                    }
                })
            });

            let it = seq(
                it,
                |it, not_last| html!(<>{it}{for not_last.then(comma)}</>),
            );

            html!({for it})
        };

        let bullets = tags(bullets!(ctx, entry.name_types));

        html! {
            <sockel_yew023::Cluster tag="span" gap={sockel_yew023::Gap::None} inline={true}>
                {entries}
                {for bullets}
            </sockel_yew023::Cluster>
        }
    }
}
