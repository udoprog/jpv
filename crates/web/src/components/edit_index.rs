use std::collections::BTreeSet;

use lib::config::{ConfigIndex, IndexFormat};
use phrasebook::yew023::PhrasesContext;
use phrasebook::Phrases;
use sockel_yew023::ListRequest;
use url::Url;
use yew::prelude::*;

pub(crate) enum Msg {
    ChangeId(String),
    ChangeFormat(IndexFormat),
    ChangeDescription(String),
    ChangeUrl(String),
    ChangeSource(Source),
    ChangePath(String),
    Browse(bool),
    ChangeHelp(String),
    Save,
    Phrases(Phrases),
}

/// Where the dictionary's source file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Url,
    File,
}

impl Source {
    const fn value(self) -> &'static str {
        match self {
            Source::Url => "url",
            Source::File => "file",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum IdError {
    Invalid,
    Taken,
}

#[derive(Debug, PartialEq, Eq)]
enum UrlError {
    Empty,
    Invalid(String),
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Errors {
    id: Option<IdError>,
    url: Option<UrlError>,
    path: bool,
    help: Option<String>,
}

impl Errors {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What has been entered into the form.
struct Form {
    /// Only asked for when adding a dictionary.
    id: String,
    format: IndexFormat,
    description: String,
    url: String,
    source: Source,
    path: String,
    help: String,
}

impl Form {
    fn new(index: Option<&ConfigIndex>) -> Self {
        Self {
            id: String::new(),
            format: index.map(|i| i.format).unwrap_or_default(),
            description: index
                .and_then(|i| i.description.clone())
                .unwrap_or_default(),
            url: index.map(|i| i.url.clone()).unwrap_or_default(),
            source: if index.and_then(|i| i.path()).is_some() {
                Source::File
            } else {
                Source::Url
            },
            path: index.and_then(|i| i.path.clone()).unwrap_or_default(),
            help: index.and_then(|i| i.help.clone()).unwrap_or_default(),
        }
    }

    /// The dictionary as entered, keeping what the form doesn't edit from the
    /// `index` it was opened for. A new dictionary is enabled.
    fn to_index(&self, index: Option<&ConfigIndex>) -> ConfigIndex {
        let path = match self.source {
            Source::Url => "",
            Source::File => &self.path,
        };

        ConfigIndex {
            enabled: index.is_none_or(|i| i.enabled),
            format: self.format,
            description: optional(
                &self.description,
                index.and_then(|i| i.description.as_deref()),
            ),
            url: self.url.clone(),
            gloss_url: index.and_then(|i| i.gloss_url.clone()),
            path: optional(path, index.and_then(|i| i.path.as_deref())),
            help: optional(&self.help, index.and_then(|i| i.help.as_deref())),
        }
    }

    /// Validate the form, and its id against the `taken` ones if it is for a
    /// new dictionary.
    fn validate(&self, taken: Option<&BTreeSet<String>>) -> Errors {
        let url = match self.source {
            Source::File => None,
            Source::Url if self.url.is_empty() => Some(UrlError::Empty),
            Source::Url => Url::parse(&self.url)
                .err()
                .map(|error| UrlError::Invalid(error.to_string())),
        };

        let help = if self.help.is_empty() {
            None
        } else {
            Url::parse(&self.help).err().map(|error| error.to_string())
        };

        Errors {
            id: taken.and_then(|taken| self.validate_id(taken)),
            url,
            path: self.source == Source::File && self.path.trim().is_empty(),
            help,
        }
    }

    fn validate_id(&self, taken: &BTreeSet<String>) -> Option<IdError> {
        if self.id.is_empty() || !self.id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Some(IdError::Invalid);
        }

        taken.contains(&self.id).then_some(IdError::Taken)
    }
}

/// The value of an optional field, where an empty one is unset unless it
/// already was empty in the configuration.
fn optional(value: &str, previous: Option<&str>) -> Option<String> {
    (!value.is_empty() || previous == Some("")).then(|| value.to_owned())
}

#[derive(Properties, PartialEq)]
pub(crate) struct Props {
    /// The id of the dictionary being edited, or none for a new one.
    #[prop_or_default]
    pub(crate) id: Option<AttrValue>,
    /// Ids a new dictionary can't have.
    #[prop_or_default]
    pub(crate) taken: BTreeSet<String>,
    #[prop_or_default]
    pub(crate) index: Option<ConfigIndex>,
    #[prop_or_default]
    pub(crate) pending: bool,
    pub(crate) oncancel: Callback<()>,
    #[prop_or_default]
    pub(crate) onsavenew: Option<Callback<(String, ConfigIndex)>>,
    #[prop_or_default]
    pub(crate) onsave: Callback<ConfigIndex>,
    #[prop_or_default]
    pub(crate) ondelete: Option<Callback<()>>,
    #[prop_or_default]
    pub(crate) isupdate: bool,
    #[prop_or_default]
    pub(crate) onupdate: Option<Callback<()>>,
    /// Lists the service's directories, for choosing a local source file.
    pub(crate) list: Callback<ListRequest>,
}

pub(crate) struct EditIndex {
    form: Form,
    browsing: bool,
    errors: Errors,
    l10n: PhrasesContext,
}

impl Component for EditIndex {
    type Message = Msg;
    type Properties = Props;

    fn create(ctx: &Context<Self>) -> Self {
        Self {
            form: Form::new(ctx.props().index.as_ref()),
            browsing: false,
            errors: Errors::default(),
            l10n: PhrasesContext::new(ctx.link(), ctx.link().callback(Msg::Phrases)),
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, old: &Self::Properties) -> bool {
        let props = ctx.props();

        if props.id.is_none() && props.taken != old.taken && !self.form.id.is_empty() {
            self.errors.id = self.form.validate_id(&props.taken);
        }

        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            Msg::ChangeId(id) => {
                self.form.id = id;
                self.validate(ctx);
            }
            Msg::ChangeFormat(format) => {
                self.form.format = format;
            }
            Msg::ChangeDescription(description) => {
                self.form.description = description;
            }
            Msg::ChangeUrl(url) => {
                self.form.url = url;
                self.validate(ctx);
            }
            Msg::ChangeSource(source) => {
                self.form.source = source;
                self.validate(ctx);
                // An empty file is only an error once saving it is tried.
                self.errors.path = false;
            }
            Msg::ChangePath(path) => {
                self.form.path = path;
                self.browsing = false;
                self.validate(ctx);
            }
            Msg::Browse(browsing) => {
                self.browsing = browsing;
            }
            Msg::ChangeHelp(help) => {
                self.form.help = help;
                self.validate(ctx);
            }
            Msg::Save => {
                self.validate(ctx);

                if self.errors.is_empty() {
                    let index = self.form.to_index(ctx.props().index.as_ref());

                    if let Some(onsave) = &ctx.props().onsavenew {
                        onsave.emit((self.form.id.clone(), index));
                    } else {
                        ctx.props().onsave.emit(index);
                    }
                }
            }
            Msg::Phrases(phrases) => {
                return self.l10n.set(phrases);
            }
        }

        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let pending = ctx.props().pending;
        let phrases = self.l10n.phrases();

        let format_options = IndexFormat::all()
            .into_iter()
            .map(|format| sockel_yew023::SelectOption::new(format, format.description()))
            .collect::<Vec<_>>();

        let on_format = ctx.link().callback(Msg::ChangeFormat);
        let on_id = ctx.link().callback(Msg::ChangeId);
        let on_url = ctx.link().callback(Msg::ChangeUrl);
        let on_description = ctx.link().callback(Msg::ChangeDescription);
        let on_help = ctx.link().callback(Msg::ChangeHelp);

        let oncancel = ctx.props().oncancel.reform(|_| ());
        let onsave = ctx.link().callback(move |_| Msg::Save);

        // Several forms can be open at once.
        let field = |name: &str| match &ctx.props().id {
            Some(id) => AttrValue::from(format!("index-{id}-{name}")),
            None => AttrValue::from(format!("new-index-{name}")),
        };

        let id = ctx.props().id.is_none().then(|| {
            let error = self.errors.id.as_ref().map(|error| match error {
                IdError::Invalid => html!({ phrases.text("index-id-invalid") }),
                IdError::Taken => html!({ phrases.text("index-id-taken") }),
            });
            let hint = html!({ phrases.text("index-id-hint") });
            let describedby = sockel_yew023::field_describedby(&field("id"), true, error.is_some());

            html! {
                <sockel_yew023::Field id={field("id")} label={html!({ phrases.text("index-id") })} {hint} {error}>
                    <sockel_yew023::TextInput id={field("id")} value={self.form.id.clone()} on_input={on_id}
                        disabled={pending} invalid={self.errors.id.is_some()} {describedby} />
                </sockel_yew023::Field>
            }
        });

        let delete = ctx.props().ondelete.as_ref().map(|ondelete| {
            html! {
                <sockel_yew023::Button variant={sockel_yew023::ButtonVariant::Danger} disabled={pending} onclick={ondelete.reform(|_| ())}>{phrases.text("index-delete")}</sockel_yew023::Button>
            }
        });

        let update = ctx.props().onupdate.as_ref().map(|onupdate| {
            let (variant, label) = if ctx.props().isupdate {
                (
                    sockel_yew023::ButtonVariant::Secondary,
                    phrases.text("index-no-update"),
                )
            } else {
                (sockel_yew023::ButtonVariant::Primary, phrases.text("index-update"))
            };

            html! {
                <sockel_yew023::Button {variant} disabled={pending} onclick={onupdate.reform(|_| ())}>{label}</sockel_yew023::Button>
            }
        });

        let url_error = self.errors.url.as_ref().map(|error| match error {
            UrlError::Empty => html!({ phrases.text("index-url-empty") }),
            UrlError::Invalid(error) => html!({ error }),
        });
        let source_options = vec![
            sockel_yew023::ChoiceOption::new(Source::Url.value(), phrases.text("index-source-url")),
            sockel_yew023::ChoiceOption::new(
                Source::File.value(),
                phrases.text("index-source-file"),
            ),
        ];

        let on_source = ctx.link().callback(|value: AttrValue| {
            if value == Source::File.value() {
                Msg::ChangeSource(Source::File)
            } else {
                Msg::ChangeSource(Source::Url)
            }
        });

        let source = match self.form.source {
            Source::Url => {
                let describedby =
                    sockel_yew023::field_describedby(&field("url"), false, url_error.is_some());

                html! {
                    <sockel_yew023::Field id={field("url")} label={html!({ phrases.text("index-url") })} error={url_error.clone()}>
                        <sockel_yew023::TextInput id={field("url")} value={self.form.url.clone()} on_input={on_url}
                            disabled={pending} invalid={url_error.is_some()} {describedby} />
                    </sockel_yew023::Field>
                }
            }
            Source::File => {
                let error = self
                    .errors
                    .path
                    .then(|| html!({ phrases.text("index-path-empty") }));
                let hint = html!({ phrases.text("index-path-hint") });
                let describedby =
                    sockel_yew023::field_describedby(&field("path"), true, error.is_some());
                let on_path = ctx.link().callback(Msg::ChangePath);
                let onbrowse = ctx.link().callback(|_| Msg::Browse(true));

                html! {
                    <sockel_yew023::Field id={field("path")} label={html!({ phrases.text("index-path") })} {hint} error={error.clone()}>
                        <sockel_yew023::Cluster gap={sockel_yew023::Gap::Tight} nowrap={true}>
                            <sockel_yew023::TextInput id={field("path")} value={self.form.path.clone()} on_input={on_path}
                                disabled={pending} invalid={error.is_some()} {describedby} spellcheck={false}
                                class={sockel_yew023::class::IN_ROW} />
                            <sockel_yew023::Button disabled={pending} onclick={onbrowse} haspopup="dialog"
                                expanded={Some(self.browsing)}>{phrases.text("index-path-browse")}</sockel_yew023::Button>
                        </sockel_yew023::Cluster>
                    </sockel_yew023::Field>
                }
            }
        };

        let browser = {
            let on_choose = ctx.link().callback(Msg::ChangePath);
            let on_dismiss = ctx.link().callback(|()| Msg::Browse(false));

            html! {
                <sockel_yew023::FileBrowser open={self.browsing} title={phrases.text("index-path-choose")}
                    path={self.form.path.clone()} extensions={vec![AttrValue::from(".gz")]}
                    list={ctx.props().list.clone()} {on_choose} {on_dismiss} testid="file-browser" />
            }
        };

        let help_error = self.errors.help.clone().map(|error| html!({ error }));
        let help_describedby =
            sockel_yew023::field_describedby(&field("help"), false, help_error.is_some());

        html! {
            <sockel_yew023::Card inset={sockel_yew023::Inset::Compact}>
                <sockel_yew023::Stack>
                    <sockel_yew023::Field id={field("format")} label={html!({ phrases.text("index-format") })}>
                        <sockel_yew023::Select<IndexFormat> id={field("format")} options={format_options}
                            value={Some(self.form.format)} on_change={on_format} disabled={pending} />
                    </sockel_yew023::Field>
                    {id}
                    <sockel_yew023::Field id={field("source")} label={html!({ phrases.text("index-source") })} group={true}>
                        <sockel_yew023::Choice options={source_options} value={Some(AttrValue::from(self.form.source.value()))}
                            on_change={on_source} label={phrases.text("index-source")} labelled_by={field("source-label")}
                            disabled={pending} />
                    </sockel_yew023::Field>
                    {source}
                    <sockel_yew023::Field id={field("description")} label={html!({ phrases.text("index-description") })}>
                        <sockel_yew023::TextInput id={field("description")} value={self.form.description.clone()} on_input={on_description}
                            disabled={pending} />
                    </sockel_yew023::Field>
                    <sockel_yew023::Field id={field("help")} label={html!({ phrases.text("index-help") })} error={help_error.clone()}>
                        <sockel_yew023::TextInput id={field("help")} value={self.form.help.clone()} on_input={on_help}
                            disabled={pending} invalid={help_error.is_some()} describedby={help_describedby} />
                    </sockel_yew023::Field>
                    <sockel_yew023::Cluster justify={sockel_yew023::Justify::Between}>
                        <sockel_yew023::Button disabled={pending} onclick={oncancel}>{phrases.text("cancel")}</sockel_yew023::Button>
                        <sockel_yew023::Cluster>
                            {delete}
                            {update}
                            <sockel_yew023::Button variant={sockel_yew023::ButtonVariant::Primary} disabled={pending} onclick={onsave}>{phrases.text("save")}</sockel_yew023::Button>
                        </sockel_yew023::Cluster>
                    </sockel_yew023::Cluster>
                </sockel_yew023::Stack>
                {browser}
            </sockel_yew023::Card>
        }
    }
}

impl EditIndex {
    fn validate(&mut self, ctx: &Context<Self>) {
        let props = ctx.props();
        self.errors = self
            .form
            .validate(props.id.is_none().then_some(&props.taken));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> ConfigIndex {
        IndexFormat::Jmdict.default_config(true)
    }

    fn new_form(id: &str) -> Form {
        Form {
            id: id.to_owned(),
            url: "http://example.com/dict.gz".to_owned(),
            ..Form::new(None)
        }
    }

    #[test]
    fn untouched_form_changes_nothing() {
        let unset = ConfigIndex {
            gloss_url: None,
            description: None,
            help: None,
            ..index()
        };

        let empty = ConfigIndex {
            gloss_url: Some(String::new()),
            path: Some(String::new()),
            description: Some(String::new()),
            help: Some(String::new()),
            ..index()
        };

        let file = ConfigIndex {
            path: Some("/dict.gz".to_owned()),
            ..index()
        };

        let disabled = ConfigIndex {
            enabled: false,
            ..index()
        };

        for index in [index(), unset, empty, file, disabled] {
            assert_eq!(Form::new(Some(&index)).to_index(Some(&index)), index);
        }
    }

    #[test]
    fn cleared_fields_are_unset() {
        let index = ConfigIndex {
            path: Some("/dict.gz".to_owned()),
            ..index()
        };

        let form = Form {
            description: String::new(),
            help: String::new(),
            source: Source::Url,
            ..Form::new(Some(&index))
        };

        let edited = form.to_index(Some(&index));
        assert_eq!(edited.description, None);
        assert_eq!(edited.help, None);
        assert_eq!(edited.path, None);
    }

    #[test]
    fn new_dictionary_is_enabled() {
        assert!(new_form("extra").to_index(None).enabled);
    }

    #[test]
    fn id_must_be_valid_and_free() {
        let taken = BTreeSet::from(["jmdict".to_owned()]);
        let id_error = |id: &str| new_form(id).validate(Some(&taken)).id;

        assert_eq!(id_error(""), Some(IdError::Invalid));
        assert_eq!(id_error("a b"), Some(IdError::Invalid));
        assert_eq!(id_error("jmdict"), Some(IdError::Taken));
        assert_eq!(id_error("extra"), None);
        assert_eq!(new_form("").validate(None).id, None);
    }

    #[test]
    fn invalid_help_is_an_error() {
        let form = Form {
            help: "not a url".to_owned(),
            ..new_form("extra")
        };

        assert!(!form.validate(None).is_empty());
        assert!(new_form("extra").validate(None).is_empty());
    }
}
