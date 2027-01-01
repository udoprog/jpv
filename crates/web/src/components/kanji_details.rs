use std::rc::Rc;

use lib::api;
use phrasebook::yew023::PhrasesContext;
use phrasebook::{args, Phrases};
use yew::prelude::*;

use crate::c;
use crate::class;
use crate::error::Error;
use crate::ws;

use super::{colon, comma, icons, row, seq, spacing};

pub(crate) enum Msg {
    GetKanji(Box<api::OwnedKanjiResponse>),
    Error(Error),
    StateChange(ws::State),
    Phrases(Phrases),
}

impl From<ws::State> for Msg {
    #[inline]
    fn from(state: ws::State) -> Self {
        Msg::StateChange(state)
    }
}

#[derive(Properties, PartialEq)]
pub(crate) struct Props {
    /// Whether the component is embedded or not.
    #[prop_or_default]
    pub(crate) embed: bool,
    /// The current log state.
    pub(crate) kanji: Rc<str>,
    ///  What to do when the back button has been pressed.
    pub(crate) onback: Callback<()>,
    pub(crate) ws: ws::Handle,
    pub(crate) onclick: Callback<String>,
}

pub(crate) struct KanjiDetails {
    pending: bool,
    _request: ws::Request,
    kanji: Option<api::OwnedKanjiResponse>,
    /// Why there is no `kanji` to show.
    error: Option<Error>,
    l10n: PhrasesContext,
    _state_changes: ws::StateListener,
}

impl KanjiDetails {
    fn load(&mut self, ctx: &Context<Self>) {
        self.pending = true;
        self.error = None;
        self._request = request(ctx);
    }
}

fn request(ctx: &Context<KanjiDetails>) -> ws::Request {
    ctx.props().ws.request(
        api::GetKanji {
            kanji: ctx.props().kanji.to_string(),
        },
        ctx.link().callback(|result| match result {
            Ok(response) => Msg::GetKanji(Box::new(response)),
            Err(error) => Msg::Error(error),
        }),
    )
}

impl Component for KanjiDetails {
    type Message = Msg;
    type Properties = Props;

    fn create(ctx: &Context<Self>) -> Self {
        Self {
            pending: true,
            _request: request(ctx),
            kanji: None,
            error: None,
            l10n: PhrasesContext::new(ctx.link(), ctx.link().callback(Msg::Phrases)),
            _state_changes: ctx.props().ws.state_changes(ctx),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            Msg::GetKanji(kanji) => {
                self.pending = false;
                self.kanji = Some(*kanji);
                self.error = None;
            }
            Msg::Error(error) => {
                log::error!("{error:#}");
                self.pending = false;
                self.kanji = None;
                self.error = Some(error);
            }
            Msg::StateChange(state) => {
                // What was asked over the lost connection is not answered.
                // This is kept until the connection is open again.
                if state != ws::State::Closed || self.error.is_none() {
                    return false;
                }

                self.load(ctx);
            }
            Msg::Phrases(phrases) => {
                return self.l10n.set(phrases);
            }
        }

        true
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.kanji == ctx.props().kanji {
            return false;
        }

        self.load(ctx);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let phrases = self.l10n.phrases();

        let heading = (!ctx.props().embed).then(|| {
            let pending = self.pending.then(|| html!(<span class={class::HINT}>{phrases.text("loading")}</span>));

            html! {
                <sockel_yew023::Cluster>
                    <sockel_yew023::Button icon={icons::named(icons::BACK)} onclick={ctx.props().onback.reform(|_| ())}>{phrases.text("back")}</sockel_yew023::Button>
                    {for pending}
                </sockel_yew023::Cluster>
            }
        });

        let kanji = self.kanji.as_ref().map(|kanji| {
            let radicals = (!kanji.radicals.is_empty()).then(|| {
                let radicals = seq(&kanji.radicals, |literal, not_last| {
                    let text = if kanji.radicals_without_entry.contains(literal) {
                        html!({ literal })
                    } else {
                        let onclick = ctx.props().onclick.reform({
                            let literal = literal.clone();
                            move |_| literal.clone()
                        });
                        html!(<a {onclick}>{literal}</a>)
                    };

                    html! {<><span class={class::TEXT}>{text}</span>{not_last.then(comma)}</>}
                });

                row(html! {
                    <>
                        <span>{phrases.text("kanji-radicals")}</span>
                        {colon()}
                        {spacing()}
                        {for radicals}
                    </>
                })
            });

            let strokes = (!kanji.kanji.misc.stroke_counts.is_empty()).then(|| {
                let strokes = seq(&kanji.kanji.misc.stroke_counts, |strokes, not_last| {
                    html! {<><span class={class::TEXT}>{strokes}</span>{not_last.then(comma)}</>}
                });

                row(html! {
                    <>
                        <span>{phrases.text("kanji-strokes")}</span>
                        {colon()}
                        {spacing()}
                        {for strokes}
                    </>
                })
            });

            html! {
                <sockel_yew023::Stack gap={sockel_yew023::Gap::Tight}>
                    <c::Character embed={false} character={kanji.kanji.clone()} />
                    {for strokes}
                    {for radicals}
                </sockel_yew023::Stack>
            }
        });

        let error = self.error.as_ref().map(|error| {
            html! {
                <sockel_yew023::Notice tone={sockel_yew023::Tone::Danger}>
                    {phrases.msg("kanji-failed", &args!(kanji = &*ctx.props().kanji, error = error.describe(phrases)))}
                </sockel_yew023::Notice>
            }
        });

        html! {
            <sockel_yew023::Stack gap={sockel_yew023::Gap::Loose}>
                {for heading}
                {for error}
                {for kanji}
            </sockel_yew023::Stack>
        }
    }
}
