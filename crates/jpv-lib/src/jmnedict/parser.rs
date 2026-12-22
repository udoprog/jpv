use because::Context;
use bumpalo::Bump;
use relative_path::RelativePathBuf;
use xmlparser::{ElementEnd, Token, Tokenizer};

use crate::entities::NameType;
use crate::xml;

use super::{Entry, Reading, Translation};

#[derive(Debug)]
enum State<'a> {
    Root,
    Entry(EntryBuilder<'a>),
    Kanji(Option<&'a str>),
    Reading(ReadingBuilder<'a>),
    Translations(TranslationsBuilder<'a>),
    NameType(Option<NameType>),
    Translation(TranslationBuilder<'a>),
    Text(&'static str, Option<&'a str>),
    /// An element which is not stored.
    Skip,
}

#[derive(Debug, Default)]
struct ReadingBuilder<'a> {
    text: Option<&'a str>,
    priority: Option<&'a str>,
    reading_string: Option<&'a str>,
}

#[derive(Debug, Default)]
struct TranslationsBuilder<'a> {
    name_types: Vec<NameType>,
    translations: Vec<Translation<'a>>,
}

#[derive(Debug, Default)]
struct TranslationBuilder<'a> {
    text: Option<&'a str>,
    lang: Option<&'a str>,
}

#[derive(Debug, Default)]
struct EntryBuilder<'a> {
    sequence: Option<u64>,
    kanji: Vec<&'a str>,
    reading: Vec<Reading<'a>>,
    name_types: Vec<NameType>,
    translations: Vec<Translation<'a>>,
}

type Result<T, E = Error> = core::result::Result<T, E>;

/// Error raised while parsing JMnedict.
#[derive(because::Error)]
pub struct Error {
    #[error(boxed)]
    message: Box<Message>,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
#[message("{path}: {kind}")]
struct Message {
    path: Box<str>,
    kind: Kind,
}

#[derive(because::Message)]
enum Kind {
    #[message("Expected token")]
    ExpectedToken,
    #[message("Tokenizing XML")]
    Tokenizing,
    #[message("Duplicate elements")]
    DuplicateElements,
    #[message("Unsupported open element: {0}")]
    UnsupportedOpenElement(Box<str>),
    #[message("Expected close element `{expected}` but got `{actual}`")]
    ExpectedCloseElement {
        expected: &'static str,
        actual: Box<str>,
    },
    #[message("Missing state")]
    MissingState,
    #[message("Missing sequence")]
    MissingSequence,
    #[message("Invalid sequence")]
    InvalidSequence,
    #[message("Missing text")]
    MissingText,
    #[message("Unexpected close element: {0}")]
    UnexpectedCloseElement(Box<str>),
    #[message("Unexpected text: {0}")]
    UnexpectedText(Box<str>),
    #[message("Unsupported token: {0}")]
    UnsupportedToken(Box<str>),
}

#[derive(Debug, because::Source)]
enum Source {
    Xml(xmlparser::Error),
}

pub struct Parser<'a> {
    stack: Vec<State<'a>>,
    path: RelativePathBuf,
    tokenizer: Tokenizer<'a>,
    arena: &'a Bump,
}

impl<'a> Parser<'a> {
    /// Parse `input`, storing decoded text in `arena`.
    pub fn new(input: &'a str, arena: &'a Bump) -> Self {
        Self {
            stack: vec![],
            path: RelativePathBuf::new(),
            tokenizer: Tokenizer::from(input),
            arena,
        }
    }

    fn message(&self, kind: Kind) -> Message {
        Message {
            path: self.path.as_str().into(),
            kind,
        }
    }

    fn error(&self, kind: Kind) -> Error {
        Error::from(self.message(kind))
    }

    /// Get the next parsed name.
    pub(crate) fn next(&mut self) -> Result<Option<Entry<'a>>> {
        loop {
            let Some(token) = self.tokenizer.next() else {
                if self.stack.is_empty() {
                    return Ok(None);
                }

                return Err(self.error(Kind::ExpectedToken));
            };

            let token = token.with_context(|| self.message(Kind::Tokenizing))?;

            macro_rules! set_option {
                ($target:expr, $value:expr) => {
                    if $target.is_some() {
                        return Err(self.error(Kind::DuplicateElements));
                    }

                    *$target = $value;
                };
            }

            match token {
                Token::Declaration { .. } if self.stack.is_empty() => {}
                Token::DtdStart { .. } if self.stack.is_empty() => {}
                Token::EntityDeclaration { .. } if self.stack.is_empty() => {}
                Token::DtdEnd { .. } if self.stack.is_empty() => {}
                Token::Comment { .. } => {}
                Token::ElementStart { local, .. } => {
                    match (&self.stack[..], local.as_str()) {
                        ([], "JMnedict") => {
                            self.stack.push(State::Root);
                        }
                        ([State::Root], "entry") => {
                            self.stack.push(State::Entry(EntryBuilder::default()));
                        }
                        ([.., State::Entry(..)], "ent_seq") => {
                            self.stack.push(State::Text("ent_seq", None));
                        }
                        ([.., State::Entry(..)], "k_ele") => {
                            self.stack.push(State::Kanji(None));
                        }
                        ([.., State::Kanji(..)], "keb") => {
                            self.stack.push(State::Text("keb", None));
                        }
                        ([.., State::Entry(..)], "r_ele") => {
                            self.stack.push(State::Reading(ReadingBuilder::default()));
                        }
                        ([.., State::Reading(..)], "reb") => {
                            self.stack.push(State::Text("reb", None));
                        }
                        ([.., State::Reading(..)], "re_pri") => {
                            self.stack.push(State::Text("re_pri", None));
                        }
                        ([.., State::Reading(..)], "re_restr") => {
                            self.stack.push(State::Text("re_restr", None));
                        }
                        ([.., State::Entry(..)], "trans") => {
                            self.stack
                                .push(State::Translations(TranslationsBuilder::default()));
                        }
                        ([.., State::Translations(..)], "name_type") => {
                            self.stack.push(State::NameType(None));
                        }
                        ([.., State::Translations(..)], "trans_det") => {
                            self.stack
                                .push(State::Translation(TranslationBuilder::default()));
                        }
                        ([], element) => {
                            return Err(self.error(Kind::UnsupportedOpenElement(element.into())));
                        }
                        ([.., State::Skip], _)
                        | ([.., State::Kanji(..)], "ke_inf" | "ke_pri")
                        | ([.., State::Reading(..)], "re_inf")
                        | ([.., State::Translations(..)], "xref") => {
                            self.stack.push(State::Skip);
                        }
                        (_, element) => {
                            log::warn!("Skipping unknown element: {}/{element}", self.path);
                            self.stack.push(State::Skip);
                        }
                    }

                    self.path.push(local.as_str());
                }
                Token::ElementEnd { end, .. } => {
                    let actual = match end {
                        ElementEnd::Open => continue,
                        ElementEnd::Close(_, name) => Some(name.as_str()),
                        ElementEnd::Empty => None,
                    };

                    macro_rules! expect_close {
                        ($name:expr) => {
                            if let Some(actual) = actual {
                                if actual != $name {
                                    return Err(self.error(Kind::ExpectedCloseElement {
                                        expected: $name,
                                        actual: actual.into(),
                                    }));
                                }
                            }
                        };
                    }

                    let Some(top) = self.stack.pop() else {
                        return Err(self.error(Kind::MissingState));
                    };

                    match (&mut self.stack[..], top) {
                        ([State::Root], State::Entry(entry)) => {
                            let Some(sequence) = entry.sequence else {
                                return Err(self.error(Kind::MissingSequence));
                            };

                            self.path.pop();

                            return Ok(Some(Entry {
                                sequence,
                                kanji: entry.kanji,
                                reading: entry.reading,
                                name_types: entry.name_types,
                                translations: entry.translations,
                            }));
                        }
                        ([.., State::Entry(entry)], State::Text("ent_seq", value)) => {
                            expect_close!("ent_seq");

                            let Ok(value) = value.map(str::parse).transpose() else {
                                return Err(self.error(Kind::InvalidSequence));
                            };

                            set_option!(&mut entry.sequence, value);
                        }
                        ([.., State::Entry(entry)], State::Kanji(value)) => {
                            expect_close!("k_ele");

                            let Some(value) = value else {
                                return Err(self.error(Kind::MissingText));
                            };

                            entry.kanji.push(value);
                        }
                        ([.., State::Kanji(entry)], State::Text("keb", value)) => {
                            expect_close!("keb");
                            set_option!(entry, value);
                        }
                        ([.., State::Entry(entry)], State::Reading(value)) => {
                            expect_close!("r_ele");

                            let Some(text) = value.text else {
                                return Err(self.error(Kind::MissingText));
                            };

                            entry.reading.push(Reading {
                                text,
                                priority: value.priority,
                                reading_string: value.reading_string,
                            });
                        }
                        ([.., State::Entry(entry)], State::Translations(value)) => {
                            expect_close!("trans");
                            entry.name_types.extend(value.name_types);
                            entry.translations.extend(value.translations);
                        }
                        ([.., State::Reading(entry)], State::Text("reb", value)) => {
                            expect_close!("reb");
                            set_option!(&mut entry.text, value);
                        }
                        ([.., State::Reading(entry)], State::Text("re_pri", value)) => {
                            expect_close!("re_pri");
                            // There can be several, but only one is stored.
                            entry.priority = entry.priority.or(value);
                        }
                        ([.., State::Reading(entry)], State::Text("re_restr", value)) => {
                            expect_close!("re_restr");
                            // There can be several, but only one is stored.
                            entry.reading_string = entry.reading_string.or(value);
                        }
                        ([.., State::Translations(entry)], State::NameType(value)) => {
                            expect_close!("name_type");
                            entry.name_types.extend(value);
                        }
                        ([.., State::Translations(entry)], State::Translation(value)) => {
                            expect_close!("trans_det");

                            if let Some(text) = value.text {
                                entry.translations.push(Translation {
                                    text,
                                    lang: value.lang,
                                });
                            }
                        }
                        ([.., _], State::Skip) => {}
                        ([], State::Root) => {
                            expect_close!("JMnedict");
                        }
                        (_, top) => {
                            return Err(
                                self.error(Kind::UnexpectedCloseElement(format!("{top:?}").into()))
                            );
                        }
                    }

                    self.path.pop();
                }
                Token::Attribute { local, value, .. } => {
                    match (&mut self.stack[..], local.as_str()) {
                        ([.., State::Translation(translation)], "lang") => {
                            translation.lang = Some(xml::decode(self.arena, value.as_str()));
                        }
                        ([.., State::Skip], _) => {}
                        (_, name) => {
                            log::warn!("Skipping unknown attribute: {}@{name}", self.path);
                        }
                    }
                }
                Token::Text { text } => {
                    let text = xml::decode(self.arena, text.as_str().trim());

                    if text.is_empty() {
                        continue;
                    }

                    match &mut self.stack[..] {
                        [.., State::Skip] => {}
                        [.., State::Text(_, value)] => {
                            *value = Some(text);
                        }
                        [.., State::NameType(value)] => {
                            let Some(name_type) = NameType::parse(text) else {
                                log::warn!("Skipping unknown name type: {text}");
                                continue;
                            };

                            set_option!(value, Some(name_type));
                        }
                        [.., State::Translation(translation)] => {
                            set_option!(&mut translation.text, Some(text));
                        }
                        _ => {
                            return Err(self.error(Kind::UnexpectedText(text.into())));
                        }
                    }
                }
                token => {
                    return Err(self.error(Kind::UnsupportedToken(format!("{token:?}").into())));
                }
            }
        }
    }
}
