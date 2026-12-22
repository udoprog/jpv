use std::borrow::Cow;
use std::fmt::{self, Write};
use std::rc::Rc;

use lib::romaji;
use web_sys::{window, Url};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Unfiltered,
    Hiragana,
    Katakana,
}

impl Mode {
    /// Convert `text` the way this mode treats input.
    pub(crate) fn convert(self, text: String, input: Input) -> String {
        match self {
            Mode::Unfiltered => text,
            Mode::Hiragana => convert(&text, input, romaji::Segment::hiragana),
            Mode::Katakana => convert(&text, input, romaji::Segment::katakana),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Input {
    /// More might be typed, so a trailing `n` isn't converted yet.
    Typing,
    /// The whole text is known.
    Complete,
}

fn convert<'a, F>(text: &'a str, input: Input, segment: F) -> String
where
    F: Fn(&romaji::Segment<'a>) -> &'a str,
{
    let query = lib::search::parse(text);

    let mut out = String::new();
    let mut current = 0;

    for range in query.phrase_ranges {
        out.push_str(text.get(current..range.start).unwrap_or_default());
        current = range.end;

        let is_last = range.end >= text.len();
        let mut segments = romaji::analyze(text.get(range).unwrap_or_default());

        if input == Input::Complete || !is_last {
            segments = segments.complete();
        }

        for s in segments {
            out.push_str(segment(&s));
        }
    }

    out.push_str(text.get(current..).unwrap_or_default());
    out
}

/// The current tab.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Phrases,
    Names,
    Kanji,
    KanjiDetails(Rc<str>),
    Settings,
}

#[derive(Debug)]
#[cfg_attr(test, derive(Default, PartialEq))]
pub(crate) struct Query {
    pub(crate) text: String,
    pub(crate) translation: Option<String>,
    pub(crate) analyze_at: Option<usize>,
    pub(crate) index: usize,
    pub(crate) mode: Mode,
    pub(crate) capture_clipboard: bool,
    pub(crate) embed: bool,
    pub(crate) tab: Tab,
}

impl Query {
    pub(crate) fn append(&mut self, text: impl fmt::Display) {
        if !self.text.is_empty() {
            self.text.push(' ');
            _ = write!(self.text, "{text}");
        }
    }

    /// Update query in the most common way.
    pub(crate) fn set(&mut self, text: String, translation: Option<String>) {
        self.text = text;
        self.translation = translation;
        self.analyze_at = None;
        self.index = 0;
    }

    /// Change the input mode and convert the text to it, returning whether that
    /// changed the text. What was analyzed is a position in the old text, so it
    /// is dropped with it.
    pub(crate) fn set_mode(&mut self, mode: Mode) -> bool {
        self.mode = mode;

        let text = mode.convert(self.text.clone(), Input::Complete);

        if text == self.text {
            return false;
        }

        let translation = self.translation.take();
        self.set(text, translation);
        true
    }

    pub(crate) fn to_href(&self, no_embed: bool) -> Option<String> {
        let href = window()?.location().href().ok()?;
        let query = self.serialize(no_embed);
        let query = serde_urlencoded::to_string(query).ok()?;
        let url = Url::new_with_base("/", &href).ok()?;
        url.set_search(&query);
        Some(url.href())
    }

    /// Update analyze at character.
    pub(crate) fn update_analyze_at_char(&mut self, index: usize) {
        let mut len = 0;

        for c in self.text.chars().take(index) {
            len += c.len_utf8();
        }

        self.analyze_at = Some(len);
    }

    pub(crate) fn deserialize(raw: Vec<(String, String)>) -> (Self, Option<usize>) {
        let mut analyze_at = None;
        let mut analyze_at_char = None;
        let mut text = String::new();
        let mut translation = None;
        let mut mode = Mode::default();
        let mut capture_clipboard = false;
        let mut embed = false;
        let mut tab = Tab::default();
        let mut index = 0;

        for (key, value) in raw {
            match key.as_str() {
                "q" => {
                    text = value;
                }
                "t" => {
                    translation = Some(value);
                }
                "mode" => {
                    mode = match value.as_str() {
                        "hiragana" => Mode::Hiragana,
                        "katakana" => Mode::Katakana,
                        _ => Mode::Unfiltered,
                    };
                }
                "cb" => {
                    capture_clipboard = value == "yes";
                }
                "embed" => {
                    embed = value == "yes";
                }
                "tab" => {
                    tab = if let Some((first, second)) = value.split_once('/') {
                        match (first, second) {
                            ("kanji", kanji) => Tab::KanjiDetails(kanji.into()),
                            _ => Tab::default(),
                        }
                    } else {
                        match value.as_str() {
                            "phrases" => Tab::Phrases,
                            "names" => Tab::Names,
                            "kanji" => Tab::Kanji,
                            "settings" => Tab::Settings,
                            _ => Tab::default(),
                        }
                    };
                }
                "at" => {
                    if let Ok(i) = value.parse() {
                        analyze_at = Some(i);
                    }
                }
                "analyze_at_char" => {
                    if let Ok(i) = value.parse() {
                        analyze_at_char = Some(i);
                    }
                }
                "index" => {
                    if let Ok(i) = value.parse() {
                        index = i;
                    }
                }
                _ => {}
            }
        }

        let this = Self {
            text,
            translation,
            mode,
            capture_clipboard,
            embed,
            tab,
            analyze_at,
            index,
        };

        (this, analyze_at_char)
    }

    pub(crate) fn serialize(&self, no_embed: bool) -> Vec<(&'static str, Cow<'_, str>)> {
        let mut out = Vec::new();

        if !self.text.is_empty() {
            out.push(("q", Cow::Borrowed(self.text.as_str())));
        }

        if let Some(t) = &self.translation {
            out.push(("t", Cow::Borrowed(t)));
        }

        match self.mode {
            Mode::Unfiltered => {}
            Mode::Hiragana => {
                out.push(("mode", Cow::Borrowed("hiragana")));
            }
            Mode::Katakana => {
                out.push(("mode", Cow::Borrowed("katakana")));
            }
        }

        if self.capture_clipboard {
            out.push(("cb", Cow::Borrowed("yes")));
        }

        if !no_embed && self.embed {
            out.push(("embed", Cow::Borrowed("yes")));
        }

        if let Some(analyze_at) = self.analyze_at {
            out.push(("at", Cow::Owned(analyze_at.to_string())));
        }

        match &self.tab {
            Tab::Phrases => {}
            Tab::Names => {
                out.push(("tab", Cow::Borrowed("names")));
            }
            Tab::Kanji => {
                out.push(("tab", Cow::Borrowed("kanji")));
            }
            Tab::KanjiDetails(kanji) => {
                out.push(("tab", Cow::Owned(format!("kanji/{kanji}"))));
            }
            Tab::Settings => {
                out.push(("tab", Cow::Borrowed("settings")));
            }
        }

        if self.index > 0 {
            out.push(("index", Cow::Owned(self.index.to_string())));
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(query: &Query, no_embed: bool) -> Query {
        let encoded = serde_urlencoded::to_string(query.serialize(no_embed)).unwrap();
        let (query, analyze_at_char) =
            Query::deserialize(serde_urlencoded::from_str(&encoded).unwrap());
        assert_eq!(analyze_at_char, None);
        query
    }

    #[test]
    fn serialize_round_trip() {
        let query = Query::default();
        assert!(query.serialize(false).is_empty());
        assert_eq!(round_trip(&query, false), query);

        let mut query = Query {
            text: "食べる & #v1".to_owned(),
            translation: Some("to eat=".to_owned()),
            analyze_at: Some(3),
            index: 2,
            mode: Mode::Hiragana,
            capture_clipboard: true,
            embed: true,
            tab: Tab::KanjiDetails("食".into()),
        };
        assert_eq!(round_trip(&query, false), query);

        assert!(!round_trip(&query, true).embed);

        for tab in [Tab::Phrases, Tab::Names, Tab::Kanji, Tab::Settings] {
            query.tab = tab;
            assert_eq!(round_trip(&query, false), query);
        }

        for mode in [Mode::Unfiltered, Mode::Katakana] {
            query.mode = mode;
            assert_eq!(round_trip(&query, false), query);
        }
    }

    #[test]
    fn deserialize_skips_what_it_cannot_read() {
        let pairs = [
            ("tab", "unknown/x"),
            ("at", "x"),
            ("index", "-1"),
            ("mode", "x"),
            ("other", "x"),
            ("analyze_at_char", "4"),
        ];
        let pairs = pairs.map(|(key, value)| (key.to_owned(), value.to_owned()));

        let (query, analyze_at_char) = Query::deserialize(pairs.into());
        assert_eq!(query, Query::default());
        assert_eq!(analyze_at_char, Some(4));
    }

    #[test]
    fn analyze_at_char_is_a_byte_offset() {
        let mut query = Query {
            text: "aべ食b".to_owned(),
            ..Query::default()
        };

        for (index, at) in [(0, 0), (1, 1), (2, 4), (3, 7), (4, 8), (10, 8)] {
            query.update_analyze_at_char(index);
            assert_eq!(query.analyze_at, Some(at));
        }
    }

    #[test]
    fn unfiltered_mode_keeps_the_query() {
        let mut query = Query {
            text: "食べる taberu".to_owned(),
            analyze_at: Some(3),
            index: 1,
            mode: Mode::Hiragana,
            ..Query::default()
        };

        assert!(!query.set_mode(Mode::Unfiltered));
        assert_eq!(query.text, "食べる taberu");
        assert_eq!((query.analyze_at, query.index), (Some(3), 1));
    }

    #[test]
    fn mode_which_changes_the_text_drops_the_analysis() {
        let mut query = Query {
            text: "taberu, hon #v1".to_owned(),
            translation: Some("to eat".to_owned()),
            analyze_at: Some(4),
            index: 1,
            ..Query::default()
        };

        assert!(query.set_mode(Mode::Hiragana));
        assert_eq!(query.text, "たべる, ほん #v1");
        assert_eq!((query.analyze_at, query.index), (None, 0));
        assert_eq!(query.translation.as_deref(), Some("to eat"));

        query.analyze_at = Some(3);
        assert!(!query.set_mode(Mode::Hiragana));
        assert_eq!(query.analyze_at, Some(3));
    }

    #[test]
    fn trailing_n_waits_while_typing() {
        let convert = |input| Mode::Hiragana.convert("hon".to_owned(), input);
        assert_eq!(convert(Input::Typing), "ほn");
        assert_eq!(convert(Input::Complete), "ほん");
    }
}
