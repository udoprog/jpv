use std::collections::{BTreeSet, HashSet};

use musli::alloc::Global;
use musli::de::DecodeOwned;
use musli::mode::Binary;
use musli::{Decode, Encode};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::database::EntryResultKey;
use crate::jmdict;
use crate::jmnedict;
use crate::kanjidic2;
use crate::Weight;

pub trait Request: Encode<Binary> {
    /// The kind of the request.
    const KIND: &'static str;
    /// The expected response.
    type Response: 'static + DecodeOwned<Binary, Global>;
}

#[derive(Debug, Encode, Decode, Deserialize)]
pub struct AnalyzeRequest {
    pub q: String,
    pub start: usize,
}

impl Request for AnalyzeRequest {
    const KIND: &'static str = "analyze";
    type Response = OwnedAnalyzeResponse;
}

#[derive(Debug, Encode, Decode, Deserialize)]
pub struct SearchRequest {
    pub q: String,
    /// The gloss language as a JMdict ISO 639-2 code, such as `ger`. Phrases
    /// keep only their senses in it, or their English ones when they have
    /// none in it. English when left out.
    #[serde(default)]
    #[musli(default)]
    pub lang: Option<String>,
}

impl Request for SearchRequest {
    const KIND: &'static str = "search";
    type Response = OwnedSearchResponse;
}

#[derive(Debug, Encode, Decode)]
pub struct InstallAllRequest;

impl Request for InstallAllRequest {
    const KIND: &'static str = "install-all";
    type Response = Empty;
}

/// Stop a running task, as identified by the `id` of its progress.
#[derive(Debug, Encode, Decode)]
pub struct CancelTaskRequest {
    pub id: String,
}

impl Request for CancelTaskRequest {
    const KIND: &'static str = "cancel-task";
    type Response = Empty;
}

#[derive(Debug, Encode, Decode)]
pub struct GetState;

impl Request for GetState {
    const KIND: &'static str = "get-state";
    type Response = GetStateResult;
}

#[derive(Debug, Encode, Decode)]
pub struct GetStateResult {
    /// Installed dictionaries.
    pub installed: HashSet<String>,
}

#[derive(Debug, Encode, Decode)]
pub struct GetConfig;

impl Request for GetConfig {
    const KIND: &'static str = "get-config";
    type Response = GetConfigResult;
}

#[derive(Debug, Encode, Decode)]
pub struct GetKanji {
    pub kanji: String,
}

impl Request for GetKanji {
    const KIND: &'static str = "get-kanji";
    type Response = OwnedKanjiResponse;
}

/// List a directory on the service's machine.
#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct ListDirectory {
    /// The directory to list, or a file to list the directory of. Empty for
    /// the user's home directory.
    pub path: String,
    /// List the closest existing ancestor when `path` does not exist, rather
    /// than failing: for opening at a remembered or proposed path.
    #[musli(default)]
    pub nearest: bool,
}

impl Request for ListDirectory {
    const KIND: &'static str = "list-directory";
    type Response = ListDirectoryResponse;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub enum DirectoryEntryKind {
    Directory,
    File,
    /// Neither, or a link that could not be followed.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct DirectoryEntry {
    pub name: String,
    pub kind: DirectoryEntryKind,
    /// Size in bytes, for files.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub enum PlaceKind {
    Home,
    Documents,
    Downloads,
    Root,
}

/// A directory offered as a shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct Place {
    pub kind: PlaceKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct ListDirectoryResponse {
    /// The absolute path of the listed directory.
    pub path: String,
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub parent: Option<String>,
    /// What joins a directory and a name on the service's machine.
    pub separator: String,
    /// Directories first, then by name.
    pub entries: Vec<DirectoryEntry>,
    /// The name in the listed directory the requested path named, when it
    /// was not a directory itself.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub file: Option<String>,
    pub places: Vec<Place>,
}

/// A link to where something can be installed from.
#[derive(Debug, PartialEq, Eq, Encode, Decode)]
pub struct InstallUrl {
    /// Title of the URL.
    pub text: String,
    /// Hover title.
    pub title: String,
    /// The URL where to install it from.
    pub url: String,
}

/// Missing OCR support.
#[derive(Debug, PartialEq, Eq, Encode, Decode)]
pub struct MissingOcr {
    /// The URL where to install it from.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub install_url: Option<InstallUrl>,
}

impl MissingOcr {
    #[cfg(unix)]
    pub fn for_platform() -> Self {
        Self { install_url: None }
    }

    #[cfg(windows)]
    pub fn for_platform() -> Self {
        Self {
            install_url: Some(InstallUrl {
                text: "Install Tesseract-OCR".to_string(),
                title: "Download and install Tesseract-OCR from UB-Mannheim.\nDon't forget to add Japanese as additional script!".to_string(),
                url: "https://github.com/UB-Mannheim/tesseract/wiki".to_string(),
            }),
        }
    }
}

#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct GetConfigResult {
    /// System configuration.
    pub config: Config,
    /// Dictionaries being built.
    #[musli(default, skip_encoding_if = BTreeSet::is_empty)]
    pub installing: BTreeSet<String>,
    /// Installed dictionaries.
    #[musli(default, skip_encoding_if = HashSet::is_empty)]
    pub installed: HashSet<String>,
    /// Indicates that OCR support is missing, and some indications of how to install it.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub missing_ocr: Option<MissingOcr>,
}

#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct UpdateConfigRequest {
    /// Configuration update to save.
    pub config: Option<Config>,
    /// Collection of indexes to update.
    pub update_indexes: Vec<String>,
}

impl Request for UpdateConfigRequest {
    const KIND: &'static str = "update-config";
    type Response = UpdateConfigResponse;
}

#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct UpdateConfigResponse {
    /// Indicates that the configuration has been updated with the given value.
    pub config: Option<Config>,
}

#[derive(Debug, Clone, Copy, Serialize, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct Empty;

#[borrowme::borrowme]
#[derive(Debug, Clone, Encode, Decode)]
pub struct SendClipboard<'a> {
    #[musli(mode = Text, default, name = "type", skip_encoding_if = Option::is_none)]
    pub ty: Option<&'a str>,
    #[borrowme(owned = Box<[u8]>, to_owned_with = Box::from)]
    pub data: &'a [u8],
}

/// Json payload when sending the clipboard.
#[derive(Debug, Serialize, Deserialize, Encode, Decode)]
pub struct SendClipboardJson {
    pub primary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub secondary: Option<String>,
}

#[borrowme::borrowme]
#[derive(Debug, Clone, Encode, Decode)]
pub struct LogBackFill<'a> {
    pub log: Vec<LogEntry<'a>>,
}

#[borrowme::borrowme]
#[derive(Debug, Clone, Encode, Decode)]
pub enum BroadcastKind<'a> {
    SendClipboardData(SendClipboard<'a>),
    LogBackFill(LogBackFill<'a>),
    LogEntry(LogEntry<'a>),
    TaskProgress(TaskProgress<'a>),
    TaskCompleted(TaskCompleted<'a>),
    /// Every running task, replacing what the client knows of them.
    TaskList(TaskList<'a>),
    Refresh,
}

#[borrowme::borrowme]
#[derive(Debug, Clone, Encode, Decode)]
pub struct Broadcast<'a> {
    pub kind: BroadcastKind<'a>,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub enum ClientResponse<'a> {
    Search(SearchResponse<'a>),
    Analyze(AnalyzeResponse<'a>),
    GetConfig(Config),
    Error(String),
    UpdatedConfig,
    Empty,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
pub struct ClientRequestEnvelope<'de> {
    pub index: usize,
    pub serial: u32,
    pub kind: &'de str,
}

#[borrowme::borrowme]
#[derive(Debug, Clone, Encode, Decode)]
pub struct ClientResponseEnvelope<'de> {
    pub index: usize,
    pub serial: u32,
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub error: Option<&'de str>,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
pub enum ClientEvent<'a> {
    Broadcast(Broadcast<'a>),
    ClientResponse(ClientResponseEnvelope<'a>),
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct SearchPhrase<'a> {
    pub key: EntryResultKey,
    pub phrase: jmdict::Entry<'a>,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct SearchName<'a> {
    pub key: EntryResultKey,
    pub name: jmnedict::Entry<'a>,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct SearchResponse<'a> {
    pub phrases: Vec<SearchPhrase<'a>>,
    pub names: Vec<SearchName<'a>>,
    pub characters: Vec<kanjidic2::Character<'a>>,
    /// How many phrases match, when `phrases` holds only the best of them.
    ///
    /// Like the other totals this is left out unless there are more, since
    /// clients which don't know of it can't decode a response with it.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub total_phrases: Option<usize>,
    /// How many names match, when `names` holds only the best of them.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub total_names: Option<usize>,
    /// How many characters match, when `characters` holds only the first of
    /// them.
    #[musli(default, skip_encoding_if = Option::is_none)]
    pub total_characters: Option<usize>,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
pub struct AnalyzeEntry<'a> {
    pub key: Weight,
    pub string: &'a str,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
pub struct AnalyzeResponse<'a> {
    pub data: Vec<AnalyzeEntry<'a>>,
}

#[borrowme::borrowme]
#[derive(Debug, Encode, Decode)]
#[musli(mode = Text, name_all = "kebab-case")]
pub struct EntryResponse<'a> {
    pub entry: jmdict::Entry<'a>,
}

#[borrowme::borrowme]
#[derive(Debug, Clone, Encode, Decode)]
pub struct KanjiResponse<'a> {
    pub kanji: kanjidic2::Character<'a>,
    #[musli(default, skip_encoding_if = Vec::is_empty)]
    pub radicals: Vec<&'a str>,
    /// Those of `radicals` which can't be looked up as a kanji.
    #[musli(default, skip_encoding_if = Vec::is_empty)]
    pub radicals_without_entry: Vec<&'a str>,
}

#[borrowme::borrowme]
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct LogEntry<'a> {
    /// Timestamp of the log entry in milliseconds since the unix epoch.
    pub timestamp: u64,
    /// The target being logged.
    pub target: &'a str,
    /// The level of the log entry.
    pub level: &'a str,
    /// The text of the log entry.
    pub text: &'a str,
}

/// A message indicating task progress.
#[borrowme::borrowme]
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TaskProgress<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub value: usize,
    pub total: Option<usize>,
    pub step: usize,
    pub steps: usize,
    pub text: &'a str,
}

/// Every running task.
#[borrowme::borrowme]
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TaskList<'a> {
    pub tasks: Vec<TaskProgress<'a>>,
}

/// Indicates that a task has been completed.
#[borrowme::borrowme]
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct TaskCompleted<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// The task stopped because it was cancelled.
    pub cancelled: bool,
}

#[cfg(test)]
mod tests {
    use musli::Decode;

    use super::{OwnedSearchName, OwnedSearchPhrase, OwnedSearchResponse};
    use crate::kanjidic2;

    /// A response as known by clients from before it had totals.
    #[derive(Decode)]
    struct WithoutTotals {
        phrases: Vec<OwnedSearchPhrase>,
        names: Vec<OwnedSearchName>,
        characters: Vec<kanjidic2::OwnedCharacter>,
    }

    #[test]
    fn complete_search_response_has_no_totals() {
        let mut response = OwnedSearchResponse {
            phrases: Vec::new(),
            names: Vec::new(),
            characters: Vec::new(),
            total_phrases: None,
            total_names: None,
            total_characters: None,
        };

        let bytes = musli::storage::to_vec(&response).unwrap();
        let old = musli::storage::from_slice::<WithoutTotals>(&bytes).unwrap();
        assert!(old.phrases.is_empty() && old.names.is_empty() && old.characters.is_empty());

        response.total_names = Some(1001);
        let bytes = musli::storage::to_vec(&response).unwrap();
        let new = musli::storage::from_slice::<OwnedSearchResponse>(&bytes).unwrap();
        assert_eq!(new.total_phrases, None);
        assert_eq!(new.total_names, Some(1001));
    }
}
