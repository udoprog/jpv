use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::mem::replace;
use std::rc::Rc;
use std::str::from_utf8;

use because::Context as _;

use gloo_utils::format::JsValueSerdeExt;
use lib::api;
use lib::kanjidic2;
use lib::Priority;
use musli::{Decode, Encode};
use phrasebook::yew023::{html_msg, PhrasesContext};
use phrasebook::{args, Args, Phrases};
use serde::Deserialize;
use serde::Serialize;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::js_sys::JSON;
use web_sys::window;
use web_sys::MessageEvent;
use yew::prelude::*;
use yew_router::{prelude::*, AnyRoute};

use crate::c;
use crate::class;
use crate::error::{Error, Message};
use crate::l10n::{self, GlossLang};
use crate::query::{Input, Mode, Query, Tab};
use crate::ws;

use sockel_yew023::Gap;

use super::{comma, icons, seq, spacing};

const DEFAULT_LIMIT: usize = 100;

/// The most log lines kept.
const LOG_LIMIT: usize = 1000;

// How a history update is performed
pub(crate) enum History {
    /// History is pushed.
    Push,
    /// History is replaced.
    Replace,
}

pub(crate) enum Msg {
    Mode(Mode),
    CaptureClipboard(bool),
    Tab(Tab),
    Change(String),
    ForceChange(String, Option<String>),
    AddTag(&'static str),
    AddPriority(Priority),
    Analyze(usize),
    AnalyzeCycle,
    HistoryChanged(Location),
    GetConfig(api::GetConfigResult),
    /// A search's results and the gloss language they were asked in.
    SearchResponse(api::OwnedSearchResponse, &'static str),
    AnalyzeResponse(api::OwnedAnalyzeResponse),
    /// A search or the analysis before it failed.
    SearchFailed(Error),
    MoreEntries,
    MoreNames,
    MoreCharacters,
    ContentMessage(ContentMessage),
    Broadcast(api::OwnedBroadcastKind),
    StateChange(ws::State),
    Error(Error),
    Phrases(Phrases),
    GlossLang(GlossLang),
    CancelTask(String),
    CancelFailed(String, Error),
    DismissCancelled(String),
}

impl From<api::OwnedBroadcastKind> for Msg {
    #[inline]
    fn from(broadcast: api::OwnedBroadcastKind) -> Self {
        Msg::Broadcast(broadcast)
    }
}

impl From<ws::State> for Msg {
    #[inline]
    fn from(state: ws::State) -> Self {
        Msg::StateChange(state)
    }
}

impl From<Error> for Msg {
    #[inline]
    fn from(error: Error) -> Self {
        Msg::Error(error)
    }
}

pub(crate) struct Prompt {
    query: Query,
    phrases: Vec<api::OwnedSearchPhrase>,
    /// The gloss language `phrases` were searched in.
    phrases_gloss: &'static str,
    /// How many phrases match, of which `phrases` may be the best.
    total_phrases: usize,
    limit_entries: usize,
    names: Vec<api::OwnedSearchName>,
    total_names: usize,
    limit_names: usize,
    characters: Vec<kanjidic2::OwnedCharacter>,
    total_characters: usize,
    limit_characters: usize,
    pending_search: ws::Request,
    search_error: Option<Error>,
    log: Vec<api::OwnedLogEntry>,
    tasks: BTreeMap<String, api::OwnedTaskProgress>,
    /// Tasks a cancel has been asked for, with the request asking for it.
    cancelling: BTreeMap<String, ws::Request>,
    cancelled: Vec<api::OwnedTaskCompleted>,
    analysis: Rc<[String]>,
    ocr: bool,
    missing: BTreeSet<String>,
    missing_ocr: Option<api::MissingOcr>,
    get_config: Option<ws::Request>,
    connection: ws::State,
    l10n: PhrasesContext,
    gloss: &'static str,
    _gloss_handle: Option<ContextHandle<GlossLang>>,
    _callback: Closure<dyn FnMut(MessageEvent)>,
    _location_handle: Option<LocationHandle>,
    _listener: ws::Listener,
    _state_changes: ws::StateListener,
}

#[derive(Properties, PartialEq)]
pub(crate) struct Props {
    pub(crate) ws: ws::Handle,
}

impl Component for Prompt {
    type Message = Msg;
    type Properties = Props;

    fn create(ctx: &Context<Self>) -> Self {
        let callback = Closure::wrap({
            let link = ctx.link().clone();

            Box::new(move |value: MessageEvent| {
                if let Some(message) = decode_content_message(&value.data()) {
                    link.send_message(Msg::ContentMessage(message))
                }
            }) as Box<dyn FnMut(MessageEvent)>
        });

        if let Some(window) = window() {
            window.set_onmessage(Some(callback.as_ref().unchecked_ref()));
        }

        let location_handle = ctx
            .link()
            .add_location_listener(ctx.link().callback(Msg::HistoryChanged));

        let query = decode_query(ctx.link().location());

        let listener = ctx.props().ws.listen(ctx);
        let state_changes = ctx.props().ws.state_changes(ctx);

        let (gloss, gloss_handle) = match ctx.link().context(ctx.link().callback(Msg::GlossLang)) {
            Some((gloss, handle)) => (gloss.code, Some(handle)),
            None => (l10n::GLOSS_DEFAULT, None),
        };

        let mut this = Self {
            query,
            phrases: Vec::default(),
            phrases_gloss: gloss,
            total_phrases: 0,
            limit_entries: DEFAULT_LIMIT,
            names: Vec::default(),
            total_names: 0,
            limit_names: DEFAULT_LIMIT,
            characters: Vec::default(),
            total_characters: 0,
            limit_characters: DEFAULT_LIMIT,
            pending_search: ws::Request::empty(),
            search_error: None,
            log: Vec::new(),
            tasks: BTreeMap::new(),
            cancelling: BTreeMap::new(),
            cancelled: Vec::new(),
            analysis: Rc::from([]),
            ocr: false,
            missing: BTreeSet::new(),
            missing_ocr: None,
            get_config: None,
            connection: ctx.props().ws.state(),
            l10n: PhrasesContext::new(ctx.link(), ctx.link().callback(Msg::Phrases)),
            gloss,
            _gloss_handle: gloss_handle,
            _callback: callback,
            _location_handle: location_handle,
            _listener: listener,
            _state_changes: state_changes,
        };

        this.get_config(ctx);
        this.reload(ctx);
        this
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            Msg::GetConfig(state) => {
                log::trace!("{:?}", state);

                let mut missing = state
                    .config
                    .indexes
                    .into_iter()
                    .filter(|(_, index)| index.enabled)
                    .map(|(key, _)| key)
                    .collect::<BTreeSet<_>>();

                for id in state.installed {
                    missing.remove(&id);
                }

                let mut any = false;

                if state.config.ocr != self.ocr {
                    self.ocr = state.config.ocr;
                    any |= true;
                }

                if missing != self.missing {
                    self.missing = missing;
                    any |= true;
                }

                if self.missing_ocr != state.missing_ocr {
                    self.missing_ocr = state.missing_ocr;
                    any |= true;
                }

                any
            }
            Msg::SearchResponse(response, gloss) => {
                self.phrases = response.phrases;
                self.phrases_gloss = gloss;
                self.names = response.names;
                self.phrases.sort_by_key(|a| Reverse(a.key.weight));
                self.names.sort_by_key(|a| Reverse(a.key.weight));
                self.characters = response.characters;
                self.total_phrases = response.total_phrases.unwrap_or(self.phrases.len());
                self.total_names = response.total_names.unwrap_or(self.names.len());
                self.total_characters = response.total_characters.unwrap_or(self.characters.len());
                self.limit_entries = DEFAULT_LIMIT;
                self.limit_names = DEFAULT_LIMIT;
                self.limit_characters = DEFAULT_LIMIT;
                true
            }
            Msg::AnalyzeResponse(response) => {
                log::trace!("Analyze response");
                self.analysis = response.data.into_iter().map(|d| d.string).collect();
                self.search(ctx);
                false
            }
            Msg::SearchFailed(error) => {
                log::error!("{error:#}");
                self.search_error = Some(error);
                true
            }
            Msg::Mode(mode) => {
                if self.query.set_mode(mode) {
                    self.analysis = Rc::from([]);
                    self.save_query(ctx, History::Push);
                    self.search(ctx);
                } else {
                    self.save_query(ctx, History::Replace);
                }

                true
            }
            Msg::CaptureClipboard(capture_clipboard) => {
                self.query.capture_clipboard = capture_clipboard;
                self.save_query(ctx, History::Replace);
                true
            }
            Msg::Tab(tab) => {
                self.query.tab = tab;
                self.save_query(ctx, History::Push);
                true
            }
            Msg::Change(input) => {
                log::trace!("{:?}", input);

                let input = self.query.mode.convert(input, Input::Typing);

                if self.query.text != input {
                    self.query.set(input, None);
                    self.analysis = Rc::from([]);
                    self.save_query(ctx, History::Replace);
                    self.search(ctx);
                }

                true
            }
            Msg::ForceChange(input, translation) => {
                let input = self.query.mode.convert(input, Input::Complete);

                self.query.set(input, translation);
                self.analysis = Rc::from([]);
                self.save_query(ctx, History::Push);
                self.search(ctx);
                true
            }
            Msg::AddTag(tag) => {
                self.query.append(format_args!("#{tag}"));
                self.save_query(ctx, History::Push);
                self.search(ctx);
                true
            }
            Msg::AddPriority(priority) => {
                self.query.append(format_args!("#{priority}"));
                self.save_query(ctx, History::Push);
                self.search(ctx);
                true
            }
            Msg::Analyze(i) => {
                if self.query.analyze_at != Some(i) {
                    self.query.index = 0;
                }

                self.query.analyze_at = Some(i);
                self.save_query(ctx, History::Push);
                self.analyze(ctx);
                true
            }
            Msg::AnalyzeCycle => {
                if !self.analysis.is_empty() {
                    self.query.index += 1;
                    self.query.index %= self.analysis.len();
                    self.save_query(ctx, History::Push);
                    self.search(ctx);
                    true
                } else {
                    false
                }
            }
            Msg::HistoryChanged(location) => {
                // Prevents internal history changes from firing.
                if location.state::<IsInternal>().filter(|s| s.set()).is_some() {
                    return false;
                }

                let query = decode_query(Some(location));
                let old = replace(&mut self.query, query);

                log::trace!("History change");
                log::trace!("From: {:?}", old);
                log::trace!("To: {:?}", self.query);

                if self.query.analyze_at != old.analyze_at || self.query.text != old.text {
                    self.analysis = Rc::from([]);
                    self.reload(ctx);
                } else if self.query.index != old.index {
                    self.search(ctx);
                }

                true
            }
            Msg::MoreEntries => {
                self.limit_entries += DEFAULT_LIMIT;
                true
            }
            Msg::MoreNames => {
                self.limit_names += DEFAULT_LIMIT;
                true
            }
            Msg::MoreCharacters => {
                self.limit_characters += DEFAULT_LIMIT;
                true
            }
            Msg::ContentMessage(message) => {
                match message {
                    ContentMessage::Ping(payload) if self.connection == ws::State::Open => {
                        if let Err(error) = post_parent_message(&ContentMessage::Pong(payload)) {
                            log::warn!("Failed to post message: {error:#}");
                        }
                    }
                    ContentMessage::Open => {}
                    ContentMessage::Update(message) => {
                        self.query.set(message.text, None);

                        if let Some(analyze_at_char) = message.analyze_at_char {
                            self.query.update_analyze_at_char(analyze_at_char);
                        }

                        self.analysis = Rc::from([]);
                        self.save_query(ctx, History::Push);
                        self.reload(ctx);
                    }
                    _ => {}
                }

                false
            }
            Msg::Broadcast(event) => {
                match event {
                    api::OwnedBroadcastKind::SendClipboardData(clipboard) => {
                        if let Err(error) = self.update_from_clipboard(
                            ctx,
                            clipboard.ty.as_deref(),
                            &clipboard.data,
                        ) {
                            ctx.link().send_message(error);
                        }
                    }
                    api::OwnedBroadcastKind::LogBackFill(log) => {
                        self.log = log.log;
                        truncate_log(&mut self.log);
                    }
                    api::OwnedBroadcastKind::LogEntry(entry) => {
                        self.log.push(entry);
                        truncate_log(&mut self.log);
                    }
                    api::OwnedBroadcastKind::TaskProgress(task) => {
                        self.cancelled.retain(|c| c.id != task.id);
                        self.tasks.insert(task.id.clone(), task);
                    }
                    api::OwnedBroadcastKind::TaskList(list) => {
                        self.tasks = list
                            .tasks
                            .into_iter()
                            .map(|task| (task.id.clone(), task))
                            .collect();
                        self.cancelling.retain(|id, _| self.tasks.contains_key(id));
                    }
                    api::OwnedBroadcastKind::TaskCompleted(task) => {
                        self.tasks.remove(&task.id);
                        self.cancelling.remove(&task.id);

                        if task.cancelled {
                            self.cancelled.retain(|c| c.id != task.id);
                            self.cancelled.push(task);
                        }
                    }
                    api::OwnedBroadcastKind::Refresh => {
                        self.get_config(ctx);
                        self.reload(ctx);
                    }
                }

                true
            }
            Msg::StateChange(state) => {
                self.connection = state;

                // What was asked over the lost connection is not answered, and
                // the service may come back with another config. These are kept
                // until the connection is open again.
                if state == ws::State::Closed {
                    self.get_config(ctx);
                    self.reload(ctx);
                }

                if let Err(error) = self.post_update() {
                    log::warn!("Failed to post update: {error:#}")
                }

                true
            }
            Msg::Error(error) => {
                log::error!("{error:#}");
                false
            }
            Msg::Phrases(phrases) => self.l10n.set(phrases),
            Msg::CancelTask(id) => {
                if self.cancelling.contains_key(&id) {
                    return false;
                }

                let request = ctx.props().ws.request(
                    api::CancelTaskRequest { id: id.clone() },
                    ctx.link().batch_callback({
                        let id = id.clone();

                        move |result| match result {
                            Ok(api::Empty) => None,
                            Err(error) => Some(Msg::CancelFailed(id.clone(), error)),
                        }
                    }),
                );

                self.cancelling.insert(id, request);
                true
            }
            Msg::CancelFailed(id, error) => {
                log::error!("{error:#}");
                self.cancelling.remove(&id);
                true
            }
            Msg::DismissCancelled(id) => {
                self.cancelled.retain(|c| c.id != id);
                true
            }
            Msg::GlossLang(gloss) => {
                if gloss.code != self.gloss {
                    self.gloss = gloss.code;
                    self.search(ctx);
                }

                false
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let l10n = self.l10n.phrases();

        let analyze = if self.query.text.is_empty() {
            let text = if self.query.embed {
                l10n.text("nothing-to-analyze")
            } else {
                l10n.text("type-something")
            };

            let compact = self.query.embed.then_some(class::COMPACT);
            html!(<div class={classes!(class::ANALYZE_TEXT, class::EMPTY, compact)}>{text}</div>)
        } else {
            let on_analyze = ctx.link().callback(Msg::Analyze);
            let on_analyze_cycle = ctx.link().callback(|_| Msg::AnalyzeCycle);
            html!(<c::AnalyzeToggle query={self.query.text.clone()} analyzed={self.analysis.clone()} index={self.query.index} analyze_at={self.query.analyze_at} compact={self.query.embed} {on_analyze} {on_analyze_cycle} />)
        };

        let translation = self.query.translation.as_ref().map(|text| {
            html! {
                <sockel_yew023::Cluster gap={Gap::None}>
                    <span class={class::TRANSLATION_TITLE}>{l10n.text("translation")}</span>
                    {spacing()}
                    <span>{text}</span>
                </sockel_yew023::Cluster>
            }
        });

        let phrases = (!self.phrases.is_empty()).then(|| {
            let phrases = self.phrases.iter().take(self.limit_entries).map(|e| {
                let entry = e.phrase.clone();

                let onchange = ctx.link().callback(|(input, translation)| {
                    Msg::ForceChange(input, translation)
                });

                let ontag = ctx.link().callback(Msg::AddTag);
                let onpriority = ctx.link().callback(Msg::AddPriority);
                let gloss = self.phrases_gloss;
                html!(<c::Entry embed={self.query.embed} sources={e.key.sources.clone()} {entry} {gloss} {onchange} {ontag} {onpriority} />)
            });

            let phrases = seq(phrases, |entry, not_last| {
                if not_last {
                    html!(<>{entry}<div class={class::RULE} /></>)
                } else {
                    entry
                }
            });

            let shown = self.limit_entries.min(self.phrases.len());

            let more = (self.total_phrases > shown).then(|| {
                let showing =
                    l10n.msg("showing-phrases", &args!(shown = shown, total = self.total_phrases));
                let onclick = (self.phrases.len() > shown)
                    .then(|| ctx.link().callback(|_| Msg::MoreEntries));
                show_more(l10n, showing, onclick)
            });

            let header = (!self.query.embed).then(|| {
                html!(<h4>{l10n.text("phrases")}</h4>)
            });

            html! {
                <sockel_yew023::Stack gap={Gap::Loose}>
                    {header}
                    {for phrases}
                    {for more}
                </sockel_yew023::Stack>
            }
        });

        let names = (!self.names.is_empty()).then(|| {
            let onclick = ctx.link().callback({
                move |phrase: String| Msg::ForceChange(phrase, None)
            });

            let ontag = ctx.link().callback(Msg::AddTag);

            let names = self
                .names
                .iter()
                .take(self.limit_names)
                .map(|e| html!(<c::Name embed={self.query.embed} entry={e.name.clone()} onclick={onclick.clone()} ontag={ontag.clone()} />));

            let shown = self.limit_names.min(self.names.len());

            let more = (self.total_names > shown).then(|| {
                let showing =
                    l10n.msg("showing-names", &args!(shown = shown, total = self.total_names));
                let onclick =
                    (self.names.len() > shown).then(|| ctx.link().callback(|_| Msg::MoreNames));
                show_more(l10n, showing, onclick)
            });

            let header = (!self.query.embed).then(|| html!(<h4>{l10n.text("names")}</h4>));

            html! {
                <sockel_yew023::Stack gap={Gap::Loose}>
                    {header}
                    <sockel_yew023::Cluster gap={Gap::Tight}>{for names}</sockel_yew023::Cluster>
                    {for more}
                </sockel_yew023::Stack>
            }
        });

        let kanjis = (!self.characters.is_empty()).then(|| {
            let iter = seq(self.characters.iter().take(self.limit_characters), |c, not_last| {
                let separator = not_last.then(|| html!(<div class={class::RULE} />));

                let onclick = ctx.link().callback({
                    let literal = Rc::<str>::from(c.literal.as_str());
                    move |_| Msg::Tab(Tab::KanjiDetails(literal.clone()))
                });

                html! {
                    <>
                        <c::Character embed={self.query.embed} character={c.clone()} {onclick} />

                        {for separator}
                    </>
                }
            });

            let shown = self.limit_characters.min(self.characters.len());

            let more = (self.total_characters > shown).then(|| {
                let showing = l10n.msg(
                    "showing-characters",
                    &args!(shown = shown, total = self.total_characters),
                );
                let onclick = (self.characters.len() > shown)
                    .then(|| ctx.link().callback(|_| Msg::MoreCharacters));
                show_more(l10n, showing, onclick)
            });

            let header = (!self.query.embed).then(|| {
                html!(<h4>{l10n.text("kanji")}</h4>)
            });

            html! {
                <sockel_yew023::Stack gap={Gap::Loose}>
                    {header}
                    {for iter}
                    {for more}
                </sockel_yew023::Stack>
            }
        });

        let tasks = html! {
            <c::Tasks
                tasks={self.tasks.values().cloned().collect::<Vec<_>>()}
                cancelling={self.cancelling.keys().cloned().collect::<BTreeSet<_>>()}
                cancelled={self.cancelled.clone()}
                embed={self.query.embed}
                oncancel={ctx.link().callback(Msg::CancelTask)}
                ondismiss={ctx.link().callback(Msg::DismissCancelled)} />
        };

        let problem = if self.connection == ws::State::Closed {
            Some(html! {
                <sockel_yew023::Notice tone={sockel_yew023::Tone::Warning}>{l10n.text("disconnected")}</sockel_yew023::Notice>
            })
        } else {
            self.search_error.as_ref().map(|error| {
                html! {
                    <sockel_yew023::Notice tone={sockel_yew023::Tone::Danger}>
                        {l10n.msg("search-failed", &args!(error = error.describe(l10n)))}
                    </sockel_yew023::Notice>
                }
            })
        };

        let missing = (self.query.tab != Tab::Settings && !self.missing.is_empty()).then(|| {
            let missing = seq(self.missing.iter(), |id, not_last| {
                html! {
                    <>
                        <span>{id}</span>
                        {not_last.then(comma)}
                    </>
                }
            });

            let onclick = ctx.link().callback(|_| Msg::Tab(Tab::Settings));

            let action =
                html!(<sockel_yew023::Button icon={icons::named(icons::SETTINGS)} {onclick}>{l10n.text("fix-in-settings")}</sockel_yew023::Button>);

            html! {
                <sockel_yew023::Notice tone={sockel_yew023::Tone::Danger} {action}>
                    <span>{l10n.text("missing-dictionaries")}</span>
                    {spacing()}
                    <span>{for missing}</span>
                </sockel_yew023::Notice>
            }
        });

        let missing_ocr = self
            .missing_ocr
            .as_ref()
            .filter(|_| self.query.tab != Tab::Settings && self.ocr);

        let missing_ocr = missing_ocr.map(|missing| {
            let onclick = ctx.link().callback(|_| Msg::Tab(Tab::Settings));

            let install_url = missing
                .install_url
                .as_ref()
                .map(|install| {
                    html! {
                        <c::ExternalButton icon={icons::named(icons::DOWNLOAD)} href={install.url.clone()} target="_install_url" title={install.title.clone()}>{install.text.clone()}</c::ExternalButton>
                    }
                });

            let action = html! {
                <sockel_yew023::Cluster>
                    {for install_url}
                    <sockel_yew023::Button icon={icons::named(icons::SETTINGS)} {onclick}>{l10n.text("disable-ocr")}</sockel_yew023::Button>
                </sockel_yew023::Cluster>
            };

            html! {
                <sockel_yew023::Notice tone={sockel_yew023::Tone::Danger} {action}>
                    {l10n.text("ocr-missing")}
                </sockel_yew023::Notice>
            }
        });

        let (window_start, window_end) = {
            let onclick = ctx.link().callback(|_| Msg::Tab(Tab::Phrases));

            let search = html! {
                <sockel_yew023::Button variant={sockel_yew023::ButtonVariant::Quiet} size={sockel_yew023::ButtonSize::Small} icon={icons::glyph(sockel_yew023::Glyph::Search)} label={l10n.text("search")} tip={l10n.text("search")} {onclick} />
            };

            let onclick = ctx.link().callback(|_| Msg::Tab(Tab::Settings));

            let config = html! {
                <sockel_yew023::Button variant={sockel_yew023::ButtonVariant::Quiet} size={sockel_yew023::ButtonSize::Small} icon={icons::named(icons::SETTINGS)} label={l10n.text("configure")} tip={l10n.text("configure")} {onclick} />
            };

            let maximize = if self.query.embed {
                self.query.to_href(true).map(|href| {
                    html! {
                        <c::ExternalButton variant={sockel_yew023::ButtonVariant::Quiet} size={sockel_yew023::ButtonSize::Small} href={AttrValue::from(href)} target="_window" icon={icons::named(icons::WINDOW)} label={l10n.text("open-window")} title={l10n.text("open-window")} />
                    }
                })
            } else {
                None
            };

            let start = html! {
                <span>
                    <a href="https://github.com/udoprog/jpv">{l10n.text("title")}</a>
                    <span class={class::SUB_TITLE}>
                        {html_msg(l10n, "by-author", &Args::new(), [("author", author())])}
                    </span>
                </span>
            };

            let end = html! {
                <sockel_yew023::Toolbar label={l10n.text("window")}>
                    {search}
                    {config}
                    {maximize}
                </sockel_yew023::Toolbar>
            };

            (start, end)
        };

        let page = if self.query.embed {
            let tab = |value: &'static str, title: &str, len: usize| {
                let label = l10n.msg("tab-count", &args!(title = title, count = len));
                let mut item = sockel_yew023::TabItem::new(value, label);
                item.disabled = len == 0;
                item
            };

            let mut tabs = vec![
                tab(TAB_PHRASES, &l10n.text("phrases"), self.total_phrases),
                tab(TAB_NAMES, &l10n.text("names"), self.total_names),
                tab(TAB_KANJI, &l10n.text("kanji"), self.total_characters),
            ];

            match &self.query.tab {
                Tab::KanjiDetails(kanji) => {
                    tabs.push(sockel_yew023::TabItem::new(
                        TAB_OTHER,
                        l10n.msg("tab-kanji-details", &args!(kanji = &**kanji)),
                    ));
                }
                Tab::Settings => {
                    tabs.push(sockel_yew023::TabItem::new(
                        TAB_OTHER,
                        l10n.text("tab-settings"),
                    ));
                }
                _ => {}
            }

            let value = match &self.query.tab {
                Tab::Phrases => TAB_PHRASES,
                Tab::Names => TAB_NAMES,
                Tab::Kanji => TAB_KANJI,
                Tab::KanjiDetails(..) | Tab::Settings => TAB_OTHER,
            };

            let on_change = ctx
                .link()
                .batch_callback(|value: AttrValue| match value.as_str() {
                    TAB_PHRASES => Some(Msg::Tab(Tab::Phrases)),
                    TAB_NAMES => Some(Msg::Tab(Tab::Names)),
                    TAB_KANJI => Some(Msg::Tab(Tab::Kanji)),
                    _ => None,
                });

            let content = match &self.query.tab {
                Tab::KanjiDetails(kanji) => {
                    let onback = ctx.link().callback(|_| Msg::Tab(Tab::Phrases));
                    let onclick = ctx
                        .link()
                        .callback(|kanji: String| Msg::Tab(Tab::KanjiDetails(kanji.into())));
                    html!(<c::KanjiDetails embed={self.query.embed} ws={ctx.props().ws.clone()} {kanji} {onback} {onclick} />)
                }
                Tab::Settings => {
                    let onback = ctx.link().callback(|_| Msg::Tab(Tab::Phrases));
                    html!(<c::Config embed={self.query.embed} log={self.log.clone()} ws={ctx.props().ws.clone()} {onback} />)
                }
                Tab::Phrases => {
                    html!(<>{phrases}</>)
                }
                Tab::Names => {
                    html!(<>{names}</>)
                }
                Tab::Kanji => {
                    html!(<>{kanjis}</>)
                }
            };

            html! {
                <>
                    {analyze}
                    {for translation}
                    <sockel_yew023::Tabs {tabs} value={AttrValue::Static(value)} {on_change} label={l10n.text("results")} />
                    {content}
                </>
            }
        } else {
            match &self.query.tab {
                Tab::Settings => {
                    let onback = ctx.link().callback(|_| Msg::Tab(Tab::Phrases));
                    html!(<c::Config embed={self.query.embed} log={self.log.clone()} ws={ctx.props().ws.clone()} {onback} />)
                }
                tab => {
                    let oncaptureclipboard = ctx.link().callback({
                        let capture_clipboard = self.query.capture_clipboard;
                        move |_| Msg::CaptureClipboard(!capture_clipboard)
                    });

                    let mode_label = |mode: Mode| -> (AttrValue, AttrValue) {
                        match mode {
                            Mode::Unfiltered => (
                                l10n.text("mode-default").into(),
                                l10n.text("mode-default-tip").into(),
                            ),
                            Mode::Hiragana => {
                                ("ひらがな".into(), l10n.text("mode-hiragana-tip").into())
                            }
                            Mode::Katakana => {
                                ("カタカナ".into(), l10n.text("mode-katakana-tip").into())
                            }
                        }
                    };

                    let (title, description) = mode_label(self.query.mode);

                    let modes = [Mode::Unfiltered, Mode::Hiragana, Mode::Katakana].map(|mode| {
                        let (title, detail) = mode_label(mode);
                        let on_pick = ctx.link().callback(move |()| Msg::Mode(mode));

                        html! {
                            <sockel_yew023::MenuRadio checked={self.query.mode == mode} {on_pick} detail={detail}>{title}</sockel_yew023::MenuRadio>
                        }
                    });

                    let mut group =
                        sockel_yew023::group_classes(&[false, false, false]).into_iter();

                    let prompt = html! {
                        <>
                            <sockel_yew023::InputGroup>
                                <sockel_yew023::TextInput value={self.query.text.clone()} on_input={ctx.link().callback(Msg::Change)}
                                    label={l10n.text("search")} autofocus={true} class={group.next().unwrap_or_default()} />
                                <sockel_yew023::Menu text={html!({title})} tip={description} label={l10n.text("mode")}
                                    opener_class={classes!(group.next(), class::PROMPT_MODE)} width={sockel_yew023::MenuWidth::Wider}>
                                    {for modes}
                                </sockel_yew023::Menu>
                                <sockel_yew023::Button icon={icons::named(icons::CLIPBOARD)} label={l10n.text("capture-clipboard")}
                                    tip={l10n.text("capture-clipboard")} pressed={self.query.capture_clipboard}
                                    onclick={oncaptureclipboard} class={group.next().unwrap_or_default()} />
                            </sockel_yew023::InputGroup>
                        </>
                    };

                    let detail = match tab {
                        Tab::KanjiDetails(kanji) => {
                            let onback = ctx.link().callback(|_| Msg::Tab(Tab::Phrases));
                            let onclick = ctx.link().callback(|kanji: String| {
                                Msg::Tab(Tab::KanjiDetails(kanji.into()))
                            });

                            Some(html! {
                                <div class={class::INSET}>
                                    <c::KanjiDetails embed={self.query.embed} ws={ctx.props().ws.clone()} kanji={kanji.clone()} {onback} {onclick} />
                                </div>
                            })
                        }
                        _ => None,
                    };

                    // Shown in the list pane only while the panes are one
                    // at a time, where the detail pane's kanji are hidden.
                    let narrow_kanjis = kanjis
                        .clone()
                        .map(|kanjis| html!(<div class={class::NARROW_ONLY}>{kanjis}</div>));

                    let list = html! {
                        <sockel_yew023::Stack gap={Gap::Wide} class={class::INSET}>
                            {phrases}
                            {names}
                            {narrow_kanjis}
                            <sockel_yew023::Stack gap={Gap::Tight} class={class::COPYRIGHT}>{copyright(l10n)}</sockel_yew023::Stack>
                        </sockel_yew023::Stack>
                    };

                    let empty = html!(<div class={class::INSET}>{kanjis}</div>);

                    let head = html! {
                        <sockel_yew023::Stack gap={Gap::Loose} class={class::INSET}>
                            {problem}
                            {missing}
                            {missing_ocr}
                            {tasks}
                            {prompt}
                            {analyze}
                            {for translation}
                        </sockel_yew023::Stack>
                    };

                    return html! {
                        <sockel_yew023::AppShell start={window_start} end={window_end}>
                            <div class={class::FILL}>
                                {head}
                                <c::SplitRegion name="results" {list} {detail} {empty} label={l10n.text("resize-results")} />
                            </div>
                        </sockel_yew023::AppShell>
                    };
                }
            }
        };

        let class = classes!(sockel_yew023::class::WORKSPACE_PAGE, class::INSET);

        html! {
            <sockel_yew023::AppShell start={window_start} end={window_end}>
                <sockel_yew023::Stack gap={Gap::Loose} {class}>
                    {problem}
                    {missing}
                    {missing_ocr}
                    {tasks}
                    {page}
                    <sockel_yew023::Stack gap={Gap::Tight} class={class::COPYRIGHT}>{copyright(l10n)}</sockel_yew023::Stack>
                </sockel_yew023::Stack>
            </sockel_yew023::AppShell>
        }
    }
}

impl Prompt {
    fn post_update(&self) -> Result<(), Error> {
        let message = if self.connection == ws::State::Open {
            ContentMessage::Open
        } else {
            ContentMessage::Closed
        };

        post_parent_message(&message)
    }
}

const TAB_PHRASES: &str = "phrases";
const TAB_NAMES: &str = "names";
const TAB_KANJI: &str = "kanji";
const TAB_OTHER: &str = "other";

/// The end of a list which doesn't show every match: what it shows, and a
/// button for more. Without `onclick` there is no more to show, since the
/// service only returned the best matches.
fn show_more(
    l10n: &Phrases,
    showing: impl Into<Html>,
    onclick: Option<Callback<MouseEvent>>,
) -> Html {
    let rest = match onclick {
        Some(onclick) => html! {
            <sockel_yew023::Cluster>
                <sockel_yew023::Button icon={icons::glyph(sockel_yew023::Glyph::ChevronDown)} {onclick}>{l10n.text("show-more")}</sockel_yew023::Button>
            </sockel_yew023::Cluster>
        },
        None => html!(<div>{l10n.text("narrow-search")}</div>),
    };

    html! {
        <sockel_yew023::Stack gap={Gap::Tight}>
            <div>{showing.into()}</div>
            {rest}
        </sockel_yew023::Stack>
    }
}

fn decode_query(location: Option<Location>) -> Query {
    let query = match location {
        Some(location) => location.query::<Vec<(String, String)>>().ok(),
        None => None,
    };

    let query = query.unwrap_or_default();
    let (mut query, analyze_at_char) = Query::deserialize(query);

    if let Some(analyze_at_char) = analyze_at_char {
        query.update_analyze_at_char(analyze_at_char);
    }

    query
}

fn author() -> Html {
    html!(<a href="https://udoprog.github.io">{"John-John Tedro"}</a>)
}

fn copyright(l10n: &Phrases) -> Html {
    let link = |href: &'static str, text: Html| html!(<a {href}>{text}</a>);

    let made = html_msg(
        l10n,
        "credits-made",
        &Args::new(),
        [
            ("author", author()),
            (
                "mit",
                link(
                    "https://github.com/udoprog/jpv/blob/main/LICENSE-MIT",
                    html!("MIT"),
                ),
            ),
            (
                "apache",
                link(
                    "https://github.com/udoprog/jpv/blob/main/LICENSE-APACHE",
                    html!({ l10n.text("credits-apache") }),
                ),
            ),
        ],
    );

    let data = html_msg(
        l10n,
        "credits-data",
        &Args::new(),
        [
            (
                "jmdict",
                link(
                    "https://www.edrdg.org/wiki/index.php/JMdict-EDICT_Dictionary_Project",
                    html!("JMDICT"),
                ),
            ),
            (
                "kanjidic",
                link(
                    "https://www.edrdg.org/wiki/index.php/KANJIDIC_Project",
                    html!("KANJIDIC2"),
                ),
            ),
            (
                "enamdict",
                link(
                    "http://edrdg.org/enamdict/enamdict_doc.html",
                    html!("ENAMDICT"),
                ),
            ),
            (
                "kradfile",
                link("https://www.edrdg.org/krad/kradinf.html", html!("KRADFILE")),
            ),
            ("edrdg", link("https://www.edrdg.org", html!("EDRDG"))),
            (
                "licence",
                link(
                    "https://www.edrdg.org/edrdg/licence.html",
                    html!({ l10n.text("credits-licence") }),
                ),
            ),
        ],
    );

    html! {
        <>
            <div>{made}</div>
            <div>{data}</div>
        </>
    }
}

impl Prompt {
    fn get_config(&mut self, ctx: &Context<Self>) {
        self.get_config = Some(ctx.props().ws.request(
            api::GetConfig,
            ctx.link().callback(|result| match result {
                Ok(state) => Msg::GetConfig(state),
                Err(error) => Msg::Error(error),
            }),
        ));
    }

    fn reload(&mut self, ctx: &Context<Self>) {
        log::trace!("Reload");

        if self.analyze(ctx) {
            return;
        }

        self.search(ctx);
    }

    fn search(&mut self, ctx: &Context<Self>) {
        let text = if let Some(input) = self.analysis.get(self.query.index) {
            input.clone()
        } else {
            self.query.text.clone()
        };

        log::trace!("Search `{text}`");

        let text = text.to_lowercase();

        let gloss = self.gloss;

        self.search_error = None;
        self.pending_search = ctx.props().ws.request(
            api::SearchRequest {
                q: text,
                lang: Some(gloss.to_owned()),
            },
            ctx.link().callback(move |result| match result {
                Ok(response) => Msg::SearchResponse(response, gloss),
                Err(error) => Msg::SearchFailed(error),
            }),
        );
    }

    fn analyze(&mut self, ctx: &Context<Self>) -> bool {
        let Some(analyze) = self.query.analyze_at else {
            return false;
        };

        log::trace!("Analyze {analyze}");

        let input = self.query.text.clone();

        self.search_error = None;
        self.pending_search = ctx.props().ws.request(
            api::AnalyzeRequest {
                q: input,
                start: analyze,
            },
            ctx.link().callback(|result| match result {
                Ok(response) => Msg::AnalyzeResponse(response),
                Err(error) => Msg::SearchFailed(error),
            }),
        );

        true
    }

    fn save_query(&mut self, ctx: &Context<Prompt>, history: History) {
        let (Some(location), Some(navigator)) = (ctx.link().location(), ctx.link().navigator())
        else {
            return;
        };

        let path = location.path();
        let path = AnyRoute::new(path);

        let query = self.query.serialize(false);

        // A frame shares its history with the page it is in, where going back
        // should leave that page rather than step through lookups.
        let history = if self.query.embed {
            History::Replace
        } else {
            history
        };

        let result = match history {
            History::Push => navigator.push_with_query_and_state(&path, &query, IsInternal::new()),
            History::Replace => {
                navigator.replace_with_query_and_state(&path, &query, IsInternal::new())
            }
        };

        if let Err(error) = result {
            log::error!("Failed to set route: {error}");
        }
    }

    /// Update from what looks like JSON in a clipboard.
    fn update_from_clipboard_json(
        &mut self,
        ctx: &Context<Self>,
        json: &lib::api::SendClipboardJson,
    ) -> Result<(), Error> {
        if self.query.capture_clipboard && self.query.text != json.primary.as_str() {
            self.query.set(
                json.primary.clone(),
                json.secondary.as_ref().filter(|s| !s.is_empty()).cloned(),
            );
            self.analysis = Rc::from([]);
            self.save_query(ctx, History::Push);
            self.search(ctx);
        }

        Ok(())
    }

    /// Update from clipboard.
    fn update_from_clipboard(
        &mut self,
        ctx: &Context<Self>,
        ty: Option<&str>,
        data: &[u8],
    ) -> Result<(), Error> {
        if matches!(ty, Some("application/json")) {
            let json = serde_json::from_slice::<lib::api::SendClipboardJson>(data)
                .context(Message::ParsingClipboard)?;
            self.update_from_clipboard_json(ctx, &json)?;
            return Ok(());
        }

        // Heuristics.
        if data.starts_with(b"{") {
            if let Ok(json) = serde_json::from_slice::<lib::api::SendClipboardJson>(data) {
                self.update_from_clipboard_json(ctx, &json)?;
                return Ok(());
            }
        }

        let data = from_utf8(data).context(Message::DecodingClipboard)?;

        if self.query.capture_clipboard && self.query.text != data {
            self.query.set(data.to_owned(), None);
            self.analysis = Rc::from([]);
            self.save_query(ctx, History::Push);
            self.search(ctx);
        }

        Ok(())
    }
}

/// Internal state for the history API, so it can be read by the listener and
/// avoid double-querying.
struct IsInternal(Cell<bool>);

impl IsInternal {
    #[inline]
    fn new() -> Self {
        Self(Cell::new(true))
    }

    #[inline]
    fn set(&self) -> bool {
        let old = self.0.get();
        self.0.set(false);
        old
    }
}

#[derive(Deserialize, Serialize, Encode, Decode)]
pub struct UpdateMessage {
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    analyze_at_char: Option<usize>,
}

#[derive(Deserialize, Serialize, Encode, Decode)]
pub struct PingPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    payload: Option<String>,
}

#[derive(Deserialize, Serialize, Encode, Decode)]
#[serde(tag = "type", rename_all = "kebab-case")]
#[musli(mode = Text, tag = "type", name_all = "kebab-case")]
pub(crate) enum ContentMessage {
    /// Connection is loaded.
    Open,
    /// Connection to backend is closed.
    Closed,
    /// Ping message, for which a pong response is expected.
    Ping(PingPayload),
    Pong(PingPayload),
    Update(UpdateMessage),
}

/// Decode a message posted to the window, or nothing if it is not one of ours.
/// Anything can be posted, including values JSON can't express.
fn decode_content_message(data: &JsValue) -> Option<ContentMessage> {
    let json = JsValue::from(JSON::stringify(data).ok()?).as_string()?;
    serde_json::from_str(&json).ok()
}

/// Drop the oldest lines over [`LOG_LIMIT`].
fn truncate_log(log: &mut Vec<api::OwnedLogEntry>) {
    let excess = log.len().saturating_sub(LOG_LIMIT);
    log.drain(..excess);
}

/// Post a message to the parent window (if present) indicating that the app has
/// loaded.
fn post_parent_message<T>(message: &T) -> Result<(), Error>
where
    T: Serialize,
{
    let Some(w) = window() else {
        return Ok(());
    };

    let Some(parent) = w.parent().context(Message::PostingToParent)? else {
        return Ok(());
    };

    let message = JsValue::from_serde(&message).context(Message::PostingToParent)?;
    parent
        .post_message(&message, "*")
        .context(Message::PostingToParent)?;
    Ok(())
}
