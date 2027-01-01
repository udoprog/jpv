use std::collections::{BTreeSet, HashSet};
use std::mem::replace;

use lib::api;
use lib::config::ConfigIndex;
use phrasebook::args;
use phrasebook::yew023::PhrasesContext;
use phrasebook::Phrases;
use yew::prelude::*;

use crate::c;
use crate::class;
use crate::error::Error;
use crate::ws;

use super::{icons, spacing};

pub(crate) enum Msg {
    GetConfig(api::GetConfigResult),
    GetConfigFailed(Error),
    Broadcast(api::OwnedBroadcastKind),
    StateChange(ws::State),
    Toggle(String),
    ToggleOcr,
    IndexAdd,
    IndexAddSave(String, ConfigIndex),
    IndexAddCancel,
    IndexEdit(String),
    IndexCancel(String),
    IndexSave(String, ConfigIndex),
    IndexDelete(String),
    IndexUpdate(String),
    Save,
    Saved(Option<lib::config::Config>),
    InstallingAll,
    InstallAll,
    Error(Error),
    Phrases(Phrases),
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

#[derive(Properties, PartialEq)]
pub(crate) struct Props {
    /// Whether the component is embedded or not.
    #[prop_or_default]
    pub(crate) embed: bool,
    /// The current log state.
    #[prop_or_default]
    pub(crate) log: Vec<api::OwnedLogEntry>,
    ///  What to do when the back button has been pressed.
    pub(crate) onback: Callback<()>,
    pub(crate) ws: ws::Handle,
}

/// The configuration being edited.
struct State {
    /// The configuration the service uses.
    remote: lib::config::Config,
    /// The configuration with unsaved changes.
    local: lib::config::Config,
    /// Dictionaries whose form is open.
    editing: BTreeSet<String>,
    /// Dictionaries to update once saved.
    update: BTreeSet<String>,
}

impl State {
    fn new(config: lib::config::Config) -> Self {
        Self {
            remote: config.clone(),
            local: config,
            editing: BTreeSet::new(),
            update: BTreeSet::new(),
        }
    }

    /// Use a newer configuration from the service, keeping unsaved changes.
    fn refresh(&mut self, config: lib::config::Config) {
        let remote = replace(&mut self.remote, config.clone());
        let local = replace(&mut self.local, config);

        for id in remote.indexes.keys() {
            if !local.indexes.contains_key(id) {
                self.local.indexes.remove(id);
            }
        }

        for (id, index) in local.indexes {
            if remote.indexes.get(&id) != Some(&index) {
                self.local.indexes.insert(id, index);
            }
        }

        if local.ocr != remote.ocr {
            self.local.ocr = local.ocr;
        }

        let indexes = &self.local.indexes;
        self.editing.retain(|id| indexes.contains_key(id));
        self.update.retain(|id| indexes.contains_key(id));
    }

    /// Add a dictionary, unless there already is one with the same id.
    fn add(&mut self, id: String, index: ConfigIndex) -> bool {
        if self.local.indexes.contains_key(&id) {
            return false;
        }

        self.local.indexes.insert(id, index);
        true
    }

    /// Replace an edited dictionary and close its form.
    fn edit(&mut self, id: &str, new_index: ConfigIndex) {
        self.editing.remove(id);

        if let Some(index) = self.local.indexes.get_mut(id) {
            *index = new_index;
        }
    }

    fn delete(&mut self, id: &str) {
        self.editing.remove(id);
        self.update.remove(id);
        self.local.indexes.remove(id);
    }

    /// Toggle whether a dictionary is updated once saved, and close its form.
    fn toggle_update(&mut self, id: String) {
        self.editing.remove(&id);

        if !self.update.remove(&id) {
            self.update.insert(id);
        }
    }

    /// Whether the dictionary has changes to save.
    fn is_changed(&self, id: &str) -> bool {
        self.update.contains(id) || self.local.indexes.get(id) != self.remote.indexes.get(id)
    }

    /// Whether there is anything to save.
    fn has_changes(&self) -> bool {
        self.local != self.remote || !self.update.is_empty()
    }

    /// The request saving every change.
    fn to_request(&self) -> api::UpdateConfigRequest {
        api::UpdateConfigRequest {
            config: (self.local != self.remote).then(|| self.local.clone()),
            update_indexes: self.update.iter().cloned().collect(),
        }
    }

    /// Changes have been saved, with the resulting configuration if it changed.
    fn saved(&mut self, config: Option<lib::config::Config>) {
        if let Some(config) = config {
            self.remote = config.clone();
            self.local = config;
        }

        self.update.clear();
        self.editing.clear();
    }
}

pub(crate) struct Config {
    /// Whether a save or an installation is waiting for its answer.
    pending: bool,
    error: Option<Error>,
    load_error: Option<Error>,
    state: Option<State>,
    installing: BTreeSet<String>,
    installed: HashSet<String>,
    missing_ocr: Option<api::MissingOcr>,
    index_add: bool,
    connection: ws::State,
    request: ws::Request,
    get_config: ws::Request,
    lister: Callback<sockel_yew023::ListRequest>,
    l10n: PhrasesContext,
    _listener: ws::Listener,
    _state_changes: ws::StateListener,
}

impl Component for Config {
    type Message = Msg;
    type Properties = Props;

    fn create(ctx: &Context<Self>) -> Self {
        let ws = &ctx.props().ws;

        let mut this = Self {
            pending: false,
            error: None,
            load_error: None,
            state: None,
            installing: BTreeSet::new(),
            installed: HashSet::new(),
            missing_ocr: None,
            index_add: false,
            connection: ws.state(),
            request: ws::Request::empty(),
            get_config: ws::Request::empty(),
            lister: c::lister(ws),
            l10n: PhrasesContext::new(ctx.link(), ctx.link().callback(Msg::Phrases)),
            _listener: ws.listen(ctx),
            _state_changes: ws.state_changes(ctx),
        };

        this.get_config(ctx);
        this
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            Msg::GetConfig(result) => {
                match &mut self.state {
                    Some(state) => state.refresh(result.config),
                    None => self.state = Some(State::new(result.config)),
                }

                self.installing = result.installing;
                self.installed = result.installed;
                self.missing_ocr = result.missing_ocr;
            }
            Msg::GetConfigFailed(error) => {
                log::error!("{error:#}");
                self.load_error = Some(error);
            }
            Msg::Broadcast(api::OwnedBroadcastKind::Refresh) => {
                self.get_config(ctx);
            }
            Msg::Broadcast(..) => {
                return false;
            }
            Msg::StateChange(connection) => {
                self.connection = connection;

                // What was asked over the lost connection is not answered, and
                // the service may come back with another config. This is kept
                // until the connection is open again.
                if connection == ws::State::Closed {
                    self.get_config(ctx);
                }
            }
            Msg::Toggle(id) => {
                if let Some(state) = &mut self.state {
                    state.local.toggle(&id);
                }
            }
            Msg::ToggleOcr => {
                if let Some(state) = &mut self.state {
                    state.local.ocr = !state.local.ocr;
                }
            }
            Msg::IndexAdd => {
                self.index_add = true;
            }
            Msg::IndexAddSave(id, index) => {
                if let Some(state) = &mut self.state {
                    if state.add(id, index) {
                        self.index_add = false;
                    }
                }
            }
            Msg::IndexAddCancel => {
                self.index_add = false;
            }
            Msg::IndexEdit(id) => {
                if let Some(state) = &mut self.state {
                    state.editing.insert(id);
                }
            }
            Msg::IndexCancel(id) => {
                if let Some(state) = &mut self.state {
                    state.editing.remove(&id);
                }
            }
            Msg::IndexSave(id, index) => {
                if let Some(state) = &mut self.state {
                    state.edit(&id, index);
                }
            }
            Msg::IndexDelete(id) => {
                if let Some(state) = &mut self.state {
                    state.delete(&id);
                }
            }
            Msg::IndexUpdate(id) => {
                if let Some(state) = &mut self.state {
                    state.toggle_update(id);
                }
            }
            Msg::Save => {
                if !self.can_save() {
                    return false;
                }

                if let Some(state) = &self.state {
                    self.pending = true;
                    self.error = None;

                    self.request = ctx.props().ws.request(
                        state.to_request(),
                        ctx.link().callback(|result| match result {
                            Ok(api::UpdateConfigResponse { config }) => Msg::Saved(config),
                            Err(error) => Msg::Error(error),
                        }),
                    );
                }
            }
            Msg::Saved(config) => {
                if let Some(state) = &mut self.state {
                    state.saved(config);
                }

                self.pending = false;
            }
            Msg::InstallAll => {
                self.pending = true;
                self.error = None;

                self.request = ctx.props().ws.request(
                    api::InstallAllRequest,
                    ctx.link().callback(|result| match result {
                        Ok(api::Empty) => Msg::InstallingAll,
                        Err(error) => Msg::Error(error),
                    }),
                );
            }
            Msg::InstallingAll => {
                self.pending = false;
            }
            Msg::Error(error) => {
                log::error!("{error:#}");
                self.error = Some(error);
                self.pending = false;
            }
            Msg::Phrases(phrases) => {
                return self.l10n.set(phrases);
            }
        }

        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let phrases = self.l10n.phrases();
        let busy = self.pending || self.state.is_none();
        let mut indexes = Vec::new();
        let mut ocr = None;

        if let Some(state) = &self.state {
            for (id, index) in &state.local.indexes {
                let is_updated = state.is_changed(id);

                let checked = index.enabled;

                let installing = self.installing.contains(id);

                if state.editing.contains(id) {
                    let oncancel = ctx.link().callback({
                        let id = id.to_owned();
                        move |_| Msg::IndexCancel(id.clone())
                    });

                    let onsave = ctx.link().callback({
                        let id = id.to_owned();
                        move |index| Msg::IndexSave(id.clone(), index)
                    });

                    let ondelete = ctx.link().callback({
                        let id = id.to_owned();
                        move |()| Msg::IndexDelete(id.clone())
                    });

                    let onupdate = ctx.link().callback({
                        let id = id.to_owned();
                        move |()| Msg::IndexUpdate(id.clone())
                    });

                    let isupdate = state.update.contains(id);
                    indexes.push(html!(<c::EditIndex key={id.as_str()} id={AttrValue::from(id.clone())} index={index.clone()} pending={busy} {oncancel} {onsave} {ondelete} {onupdate} {isupdate} list={self.lister.clone()} />));
                } else {
                    let on_change = ctx.link().callback({
                        let id = id.to_owned();
                        move |_| Msg::Toggle(id.clone())
                    });

                    let onclick = ctx.link().callback({
                        let id = id.to_owned();
                        move |_| Msg::IndexEdit(id.clone())
                    });

                    let help_title = if index.help.is_some() {
                        phrases.text("config-help-tip")
                    } else {
                        phrases.text("config-help-missing")
                    };

                    let help = html! {
                        <sockel_yew023::MenuItem icon={icons::named(icons::HELP)} href={index.help.clone().map(AttrValue::from)}
                            new_tab={true} disabled={index.help.is_none()} detail={help_title}>
                            {phrases.text("config-help")}
                        </sockel_yew023::MenuItem>
                    };

                    let actions = vec![sockel_yew023::RowAction::new(
                        icons::named(icons::EDIT),
                        phrases.msg("config-edit-tip", &args!(index = id.as_str())),
                        onclick,
                    )];

                    let not_installed = (!self.installed.contains(id)).then(|| {
                        html! {
                            <sockel_yew023::Badge tone={sockel_yew023::Tone::Danger}>{phrases.text("config-not-installed")}</sockel_yew023::Badge>
                        }
                    });

                    let updated = is_updated.then(|| {
                        html! {
                            <span data-tip={phrases.text("config-updated-tip")}>{"＊"}</span>
                        }
                    });

                    indexes.push(html! {
                        <sockel_yew023::Card key={id.as_str()} inset={sockel_yew023::Inset::Compact}>
                            <sockel_yew023::Cluster justify={sockel_yew023::Justify::Between}>
                                <sockel_yew023::Cluster>
                                    <sockel_yew023::Checkbox {checked} disabled={busy || installing} {on_change}>
                                        <span class={class::INDEX_ID}>{id.to_owned()}</span>
                                        {spacing()}
                                        <span>{index.description.clone()}</span>
                                    </sockel_yew023::Checkbox>
                                    {for updated}
                                    {not_installed}
                                </sockel_yew023::Cluster>
                                <sockel_yew023::RowActions {actions} tips={true} more={help}
                                    more_label={phrases.msg("config-index-actions", &args!(index = id.as_str()))} />
                            </sockel_yew023::Cluster>
                        </sockel_yew023::Card>
                    });
                }
            }

            ocr = Some({
                let checked = state.local.ocr;

                let on_change = ctx.link().callback(move |_| Msg::ToggleOcr);

                let missing_ocr = self.missing_ocr.as_ref().filter(|_| state.remote.ocr).map(|missing| {
                    let install_url = missing
                        .install_url
                        .as_ref()
                        .map(|install| {
                            html! {
                                <c::ExternalButton icon={icons::named(icons::DOWNLOAD)} href={install.url.clone()} target="_install_url" title={install.title.clone()}>{install.text.clone()}</c::ExternalButton>
                            }
                        });

                    html! {
                        <sockel_yew023::Notice tone={sockel_yew023::Tone::Danger} action={install_url}>
                            {phrases.text("config-ocr-not-installed")}
                        </sockel_yew023::Notice>
                    }
                });

                html! {
                    <>
                        <sockel_yew023::Checkbox {checked} disabled={busy} {on_change}>{phrases.text("config-ocr-support")}</sockel_yew023::Checkbox>
                        {for missing_ocr}
                    </>
                }
            });
        }

        let add = if self.index_add {
            let taken = self
                .state
                .iter()
                .flat_map(|state| state.local.indexes.keys().cloned())
                .collect::<BTreeSet<_>>();

            let oncancel = ctx.link().callback(move |_| Msg::IndexAddCancel);

            let onsave = ctx
                .link()
                .callback(move |(id, index)| Msg::IndexAddSave(id, index));

            html! {
                <c::EditIndex pending={busy} {taken} {oncancel} onsavenew={onsave} list={self.lister.clone()} />
            }
        } else {
            let onclick = ctx.link().callback(|_| Msg::IndexAdd);

            let onrebuild = ctx.link().callback(|_| Msg::InstallAll);

            html! {
                <sockel_yew023::Cluster justify={sockel_yew023::Justify::End}>
                    <sockel_yew023::Button icon={icons::glyph(sockel_yew023::Glyph::Plus)} disabled={busy} {onclick}>{phrases.text("config-new-dictionary")}</sockel_yew023::Button>
                    <sockel_yew023::Button icon={icons::named(icons::DOWNLOAD)} disabled={busy || self.connection != ws::State::Open} onclick={onrebuild} tip={phrases.text("config-install-all-tip")}>{phrases.text("config-install-all")}</sockel_yew023::Button>
                </sockel_yew023::Cluster>
            }
        };

        let dictionaries = html! {
            <>
                {indexes.into_iter().collect::<Html>()}
                {add}
            </>
        };

        let onsave = ctx.link().callback(|_| Msg::Save);

        let back = (!ctx.props().embed).then(|| {
            html! {
                <sockel_yew023::Button icon={icons::named(icons::BACK)} onclick={ctx.props().onback.reform(|_| ())}>{phrases.text("back")}</sockel_yew023::Button>
            }
        });

        let log = (!ctx.props().log.is_empty()).then(|| {
            let log = &ctx.props().log;

            let it = log.iter().map(|entry| {
                html! {
                    <sockel_yew023::Cluster gap={sockel_yew023::Gap::Tight} nowrap={true} class={class::LOG_ENTRY}>
                        <sockel_yew023::Badge tone={log_level_tone(&entry.level)} solid={true} class={class::LOG_LEVEL}>{&entry.level}</sockel_yew023::Badge>
                        <span class={class::LOG_TARGET}>{&entry.target}</span>
                        <span>{&entry.text}</span>
                    </sockel_yew023::Cluster>
                }
            });

            html! {
                <div class={class::LOG}>
                    <sockel_yew023::LogView count={log.len()} label={phrases.text("config-log")}>{for it}</sockel_yew023::LogView>
                </div>
            }
        });

        let disabled = !self.can_save();

        let pending = (busy && self.load_error.is_none()).then(|| {
            html! {
                <div>{phrases.text("loading")}</div>
            }
        });

        let error = self.error.iter().chain(&self.load_error).map(|error| {
            html! {
                <sockel_yew023::Notice tone={sockel_yew023::Tone::Danger}>{error.describe(phrases)}</sockel_yew023::Notice>
            }
        });

        html! {
            <sockel_yew023::Stack gap={sockel_yew023::Gap::Loose}>
                <sockel_yew023::Cluster justify={sockel_yew023::Justify::Between}>
                    {back.unwrap_or_else(|| html!(<span />))}
                    <sockel_yew023::Button variant={sockel_yew023::ButtonVariant::Primary} icon={icons::named(icons::SAVE)} {disabled} onclick={onsave}>{phrases.text("save")}</sockel_yew023::Button>
                </sockel_yew023::Cluster>

                {pending}
                {for error}

                <c::LanguagePicker />
                <c::GlossLanguagePicker />

                <sockel_yew023::Stack gap={sockel_yew023::Gap::Tight}>
                    <h5>{phrases.text("theme")}</h5>
                    <c::ThemeSwitch />
                </sockel_yew023::Stack>

                <sockel_yew023::Stack gap={sockel_yew023::Gap::Tight}>
                    <h5>{phrases.text("config-dictionaries")}</h5>
                    {dictionaries}
                </sockel_yew023::Stack>

                <sockel_yew023::Stack gap={sockel_yew023::Gap::Tight}>
                    <h5>{phrases.text("config-ocr")}</h5>
                    {for ocr}
                </sockel_yew023::Stack>

                <sockel_yew023::Stack gap={sockel_yew023::Gap::Tight}>
                    <h5>{phrases.text("config-log")}</h5>
                    {log}
                </sockel_yew023::Stack>
            </sockel_yew023::Stack>
        }
    }
}

impl Config {
    /// Ask for the configuration and what is installed, replacing any earlier
    /// request.
    fn get_config(&mut self, ctx: &Context<Self>) {
        self.load_error = None;
        self.get_config = ctx.props().ws.request(
            api::GetConfig,
            ctx.link().callback(|result| match result {
                Ok(config) => Msg::GetConfig(config),
                Err(error) => Msg::GetConfigFailed(error),
            }),
        );
    }

    /// A save made while disconnected would only be sent once the connection
    /// is back, and be lost if the page is left before that.
    fn can_save(&self) -> bool {
        !self.pending
            && self.connection == ws::State::Open
            && self.state.as_ref().is_some_and(State::has_changes)
    }
}

fn log_level_tone(level: &str) -> sockel_yew023::Tone {
    match level {
        "info" => sockel_yew023::Tone::Accent,
        "warn" => sockel_yew023::Tone::Warning,
        "error" => sockel_yew023::Tone::Danger,
        _ => sockel_yew023::Tone::Neutral,
    }
}

#[cfg(test)]
mod tests {
    use lib::config::{Config, IndexFormat};

    use super::*;

    fn state() -> State {
        State::new(Config::default())
    }

    fn index(url: &str) -> ConfigIndex {
        ConfigIndex {
            url: url.to_owned(),
            ..IndexFormat::Jmdict.default_config(true)
        }
    }

    #[test]
    fn add_keeps_existing() {
        let mut state = state();

        assert!(!state.add("jmdict".to_owned(), index("http://example.com")));
        assert!(!state.has_changes());

        assert!(state.add("extra".to_owned(), index("http://example.com")));
        assert!(state.is_changed("extra"));
        assert!(!state.is_changed("jmdict"));
    }

    #[test]
    fn saving_an_untouched_form_changes_nothing() {
        let mut state = state();
        state.editing.insert("jmdict".to_owned());

        let index = state.local.indexes["jmdict"].clone();
        state.edit("jmdict", index);

        assert!(state.editing.is_empty());
        assert!(!state.has_changes());
    }

    #[test]
    fn delete_forgets_dictionary() {
        let mut state = state();
        state.toggle_update("jmdict".to_owned());
        state.editing.insert("jmdict".to_owned());
        state.editing.insert("jmnedict".to_owned());
        state.delete("jmdict");

        let request = state.to_request();
        assert!(request.update_indexes.is_empty());
        assert!(!request.config.unwrap().indexes.contains_key("jmdict"));
        assert_eq!(state.editing, BTreeSet::from(["jmnedict".to_owned()]));
    }

    #[test]
    fn update_alone_sends_no_config() {
        let mut state = state();
        state.toggle_update("jmdict".to_owned());
        assert!(state.has_changes());

        let request = state.to_request();
        assert!(request.config.is_none());
        assert_eq!(request.update_indexes, ["jmdict"]);

        state.saved(None);
        assert!(!state.has_changes());
    }

    #[test]
    fn refresh_keeps_unsaved_changes() {
        let mut state = state();
        state.local.toggle("kanjidic2");
        state.local.ocr = false;
        state.delete("kradfile");
        state.add("extra".to_owned(), index("http://example.com/extra"));
        state.editing.insert("jmdict".to_owned());

        let mut config = Config::default();
        config.toggle("jmnedict");
        config.capture_clipboard = true;
        state.refresh(config.clone());

        assert_eq!(state.remote, config);
        assert!(!state.local.is_enabled("kanjidic2"));
        assert!(!state.local.is_enabled("jmnedict"));
        assert!(!state.local.ocr);
        assert!(state.local.capture_clipboard);
        assert!(!state.local.indexes.contains_key("kradfile"));
        assert!(state.local.indexes.contains_key("extra"));
        assert!(!state.is_changed("jmnedict"));
        assert!(state.editing.contains("jmdict"));
    }

    #[test]
    fn refresh_forgets_removed_dictionaries() {
        let mut state = state();
        state.editing.insert("jmdict".to_owned());
        state.toggle_update("jmnedict".to_owned());

        let mut config = Config::default();
        config.indexes.remove("jmdict");
        config.indexes.remove("jmnedict");
        state.refresh(config);

        assert!(state.editing.is_empty());
        assert!(!state.has_changes());
    }
}
