use std::mem;

use because::Context;
use bumpalo::Bump;
use relative_path::RelativePathBuf;
use xmlparser::{ElementEnd, Token, Tokenizer};

use crate::xml;

use super::{
    Character, CodePoint, DictionaryReference, Header, Meaning, Misc, QueryCode, Radical, Reading,
    Variant,
};

type Result<T, E = Error> = core::result::Result<T, E>;

/// Error raised while parsing KANJIDIC2.
#[derive(because::Error)]
pub struct Error {
    #[error(boxed)]
    message: Box<Message>,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
enum Message {
    #[message("in /{0}")]
    At(Box<str>),
    #[message("Unexpected text {0}")]
    UnexpectedText(Box<str>),
    #[message("Unexpected open tag {0}")]
    UnexpectedOpenTag(Box<str>),
    #[message("Unexpected attribute {0}=\"{1}\"")]
    UnexpectedAttribute(Box<str>, Box<str>),
    #[message("Missing {0}")]
    Missing(&'static str),
    #[message("Parsing {0}")]
    Parsing(&'static str),
    #[message("Unexpected close tag at {0}")]
    UnexpectedCloseTag(Box<str>),
    #[message("Unexpected EOF")]
    UnexpectedEof,
    #[message("Tokenizing XML")]
    Tokenizing,
}

#[derive(Debug, because::Source)]
enum Source {
    Xml(xmlparser::Error),
    ParseInt(std::num::ParseIntError),
    Nested(Error),
}

#[derive(Debug)]
enum S<'a> {
    Root(Root<'a>),
    Text(&'a str, Option<&'a str>),
    AttrValue(&'a str, &'a str, AttrValue<'a>),
    Header {
        file_version: Option<&'a str>,
        database_version: Option<&'a str>,
        date_of_creation: Option<&'a str>,
    },
    Character(CharacterState<'a>),
    CodePoint(Vec<CodePoint<'a>>),
    Radical(Vec<Radical<'a>>),
    Misc(Misc<'a>),
    DictionaryReferences(Vec<DictionaryReference<'a>>),
    DictionaryReference {
        base: AttrValue<'a>,
        volume: Option<&'a str>,
        page: Option<&'a str>,
    },
    QueryCodes(Vec<QueryCode<'a>>),
    QueryCode {
        base: AttrValue<'a>,
        skip_misclass: Option<&'a str>,
    },
    ReadingMeaning {
        readings: Vec<Reading<'a>>,
        meanings: Vec<Meaning<'a>>,
        nanori: Vec<&'a str>,
    },
    ReadingMeaningGroup,
}

#[derive(Debug, Default)]
struct Root<'a> {
    header: Option<Header<'a>>,
}

#[derive(Debug, Default)]
struct CharacterState<'a> {
    literal: Option<&'a str>,
    code_points: Vec<CodePoint<'a>>,
    radicals: Vec<Radical<'a>>,
    misc: Option<Misc<'a>>,
    dictionary_references: Vec<DictionaryReference<'a>>,
    query_codes: Vec<QueryCode<'a>>,
    readings: Vec<Reading<'a>>,
    meanings: Vec<Meaning<'a>>,
    nanori: Vec<&'a str>,
}

#[derive(Debug, Default)]
struct AttrValue<'a> {
    text: Option<&'a str>,
    attr: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Output<'a> {
    Text(&'a str),
    Open(&'a str),
    Attribute(&'a str, &'a str),
    Close,
    Eof,
}

pub struct Parser<'a> {
    stack: Vec<S<'a>>,
    closed: bool,
    path: RelativePathBuf,
    tokenizer: Tokenizer<'a>,
    arena: &'a Bump,
}

impl<'a> Parser<'a> {
    /// Parse `input`, storing decoded text in `arena`.
    pub fn new(input: &'a str, arena: &'a Bump) -> Self {
        Self {
            stack: Vec::new(),
            closed: false,
            path: RelativePathBuf::new(),
            tokenizer: Tokenizer::from(input),
            arena,
        }
    }

    /// Parse the next entry.
    pub fn parse(&mut self) -> Result<Option<Character<'a>>> {
        self.parse_inner()
            .with_context(|| Message::At(self.path.as_str().into()))
    }

    fn parse_inner(&mut self) -> Result<Option<Character<'a>>> {
        loop {
            let output = self.parse_next()?;

            match output {
                Output::Text(text) => match &mut self.stack[..] {
                    [.., S::Text(_, o @ None)] => {
                        *o = Some(text);
                    }
                    [.., S::AttrValue(_, _, AttrValue { text: o @ None, .. })] => {
                        *o = Some(text);
                    }
                    [.., S::DictionaryReference {
                        base: AttrValue { text: o @ None, .. },
                        ..
                    }] => {
                        *o = Some(text);
                    }
                    [.., S::QueryCode {
                        base: AttrValue { text: o @ None, .. },
                        ..
                    }] => {
                        *o = Some(text);
                    }
                    _ => {
                        return Err(Message::UnexpectedText(text.into()).into());
                    }
                },
                Output::Open(tag) => {
                    let state = match (tag, &self.stack[..]) {
                        ("kanjidic2", []) => S::Root(Root::default()),
                        ("header", [S::Root(..)]) => S::Header {
                            file_version: None,
                            database_version: None,
                            date_of_creation: None,
                        },
                        (
                            tag @ ("file_version" | "database_version" | "date_of_creation"),
                            [.., S::Header { .. }],
                        ) => S::Text(tag, None),
                        ("character", [S::Root(..)]) => S::Character(CharacterState::default()),
                        (tag @ "literal", [.., S::Character(..)]) => S::Text(tag, None),
                        ("codepoint", [.., S::Character(..)]) => S::CodePoint(Vec::new()),
                        ("cp_value", [.., S::CodePoint(..)]) => {
                            S::AttrValue("cp_value", "cp_type", AttrValue::default())
                        }
                        ("radical", [.., S::Character(..)]) => S::Radical(Vec::new()),
                        ("rad_value", [.., S::Radical(..)]) => {
                            S::AttrValue("rad_value", "rad_type", AttrValue::default())
                        }
                        ("misc", [.., S::Character(..)]) => S::Misc(Misc::default()),
                        (tag @ ("grade" | "stroke_count" | "freq" | "jlpt"), [.., S::Misc(..)]) => {
                            S::Text(tag, None)
                        }
                        ("variant", [.., S::Misc(..)]) => {
                            S::AttrValue("variant", "var_type", AttrValue::default())
                        }
                        ("rad_name", [.., S::Misc(..)]) => S::Text("rad_name", None),
                        ("dic_number", [.., S::Character(..)]) => {
                            S::DictionaryReferences(Vec::new())
                        }
                        ("dic_ref", [.., S::DictionaryReferences(..)]) => S::DictionaryReference {
                            base: AttrValue::default(),
                            volume: None,
                            page: None,
                        },
                        ("query_code", [.., S::Character(..)]) => S::QueryCodes(Vec::new()),
                        ("q_code", [.., S::QueryCodes(..)]) => S::QueryCode {
                            base: AttrValue::default(),
                            skip_misclass: None,
                        },
                        ("reading_meaning", [.., S::Character(..)]) => S::ReadingMeaning {
                            readings: Vec::new(),
                            meanings: Vec::new(),
                            nanori: Vec::new(),
                        },
                        ("rmgroup", [.., S::ReadingMeaning { .. }]) => S::ReadingMeaningGroup,
                        ("reading", [.., S::ReadingMeaningGroup]) => {
                            S::AttrValue("reading", "r_type", AttrValue::default())
                        }
                        ("meaning", [.., S::ReadingMeaningGroup]) => {
                            S::AttrValue("meaning", "m_lang", AttrValue::default())
                        }
                        ("nanori", [.., S::ReadingMeaning { .. }]) => S::Text("nanori", None),
                        _ => {
                            return Err(Message::UnexpectedOpenTag(tag.into()).into());
                        }
                    };

                    self.stack.push(state);
                }
                Output::Attribute(key, value) => match (&mut self.stack[..], key) {
                    ([.., S::AttrValue(_, ty, state)], actual) if actual == *ty => {
                        state.attr = Some(value);
                    }
                    ([.., S::DictionaryReference { base, .. }], "dr_type") => {
                        base.attr = Some(value);
                    }
                    ([.., S::DictionaryReference { volume, .. }], "m_vol") => {
                        *volume = Some(value);
                    }
                    ([.., S::DictionaryReference { page, .. }], "m_page") => {
                        *page = Some(value);
                    }
                    ([.., S::QueryCode { base, .. }], "qc_type") => {
                        base.attr = Some(value);
                    }
                    ([.., S::QueryCode { skip_misclass, .. }], "skip_misclass") => {
                        *skip_misclass = Some(value);
                    }
                    _ => {
                        return Err(Message::UnexpectedAttribute(key.into(), value.into()).into());
                    }
                },
                Output::Close => {
                    let head = self.stack.pop().context(Message::Missing("state"))?;

                    match (&mut self.stack[..], head) {
                        (
                            [.., S::Header {
                                file_version: o @ None,
                                ..
                            }],
                            S::Text("file_version", content),
                        ) => {
                            *o = content;
                        }
                        (
                            [.., S::Header {
                                database_version: o @ None,
                                ..
                            }],
                            S::Text("database_version", content),
                        ) => {
                            *o = content;
                        }
                        (
                            [.., S::Header {
                                date_of_creation: o @ None,
                                ..
                            }],
                            S::Text("date_of_creation", content),
                        ) => {
                            *o = content;
                        }
                        (
                            [S::Root(root)],
                            S::Header {
                                file_version,
                                database_version,
                                date_of_creation,
                            },
                        ) => {
                            root.header = Some(Header {
                                file_version: file_version
                                    .context(Message::Missing("file_version"))?,
                                database_version: database_version
                                    .context(Message::Missing("database_version"))?,
                                date_of_creation: date_of_creation
                                    .context(Message::Missing("date_of_creation"))?,
                            });
                        }
                        (
                            [.., S::Character(CharacterState {
                                literal: o @ None, ..
                            })],
                            S::Text("literal", content),
                        ) => {
                            *o = content;
                        }
                        ([.., S::CodePoint(state)], S::AttrValue("cp_value", "cp_type", value)) => {
                            state.push(CodePoint {
                                text: value.text.context(Message::Missing("cp_value"))?,
                                ty: value.attr.context(Message::Missing("cp_type"))?,
                            });
                        }
                        (
                            [.., S::Character(CharacterState { code_points: o, .. })],
                            S::CodePoint(value),
                        ) => {
                            *o = value;
                        }
                        ([.., S::Radical(state)], S::AttrValue("rad_value", "rad_type", value)) => {
                            state.push(Radical {
                                text: value.text.context(Message::Missing("rad_value"))?,
                                ty: value.attr.context(Message::Missing("rad_type"))?,
                            });
                        }
                        (
                            [.., S::Character(CharacterState { radicals: o, .. })],
                            S::Radical(value),
                        ) => {
                            *o = value;
                        }
                        (
                            [.., S::Misc(Misc {
                                grade: grade @ None,
                                ..
                            })],
                            S::Text("grade", content),
                        ) => {
                            *grade = content
                                .map(str::parse)
                                .transpose()
                                .context(Message::Parsing("grade"))?;
                        }
                        (
                            [.., S::Misc(Misc { stroke_counts, .. })],
                            S::Text("stroke_count", content),
                        ) => {
                            if let Some(content) = content {
                                stroke_counts.push(
                                    content.parse().context(Message::Parsing("stroke_count"))?,
                                );
                            }
                        }
                        (
                            [.., S::Misc(Misc { variant, .. })],
                            S::AttrValue("variant", "var_type", content),
                        ) => {
                            *variant = Some(Variant {
                                text: content.text.context(Message::Missing("variant"))?,
                                ty: content.attr.context(Message::Missing("var_type"))?,
                            });
                        }
                        (
                            [.., S::Misc(Misc {
                                freq: freq @ None, ..
                            })],
                            S::Text("freq", content),
                        ) => {
                            *freq = content
                                .map(str::parse)
                                .transpose()
                                .context(Message::Parsing("freq"))?;
                        }
                        (
                            [.., S::Misc(Misc {
                                jlpt: jlpt @ None, ..
                            })],
                            S::Text("jlpt", content),
                        ) => {
                            *jlpt = content
                                .map(str::parse)
                                .transpose()
                                .context(Message::Parsing("jlpt"))?;
                        }
                        (
                            [.., S::Misc(Misc { radical_names, .. })],
                            S::Text("rad_name", content),
                        ) => {
                            radical_names.push(content.context(Message::Missing("rad_name"))?);
                        }
                        (
                            [.., S::Character(CharacterState {
                                misc: misc @ None, ..
                            })],
                            S::Misc(value),
                        ) => {
                            *misc = Some(value);
                        }
                        (
                            [.., S::DictionaryReferences(state)],
                            S::DictionaryReference { base, volume, page },
                        ) => {
                            state.push(DictionaryReference {
                                text: base.text.context(Message::Missing("dic_ref"))?,
                                ty: base.attr.context(Message::Missing("dr_type"))?,
                                volume,
                                page,
                            });
                        }
                        ([.., S::Character(state)], S::DictionaryReferences(references)) => {
                            state.dictionary_references = references;
                        }
                        (
                            [.., S::QueryCodes(state)],
                            S::QueryCode {
                                base,
                                skip_misclass,
                            },
                        ) => {
                            state.push(QueryCode {
                                text: base.text.context(Message::Missing("q_code"))?,
                                ty: base.attr.context(Message::Missing("qc_type"))?,
                                skip_misclass,
                            });
                        }
                        ([.., S::Character(state)], S::QueryCodes(query_codes)) => {
                            state.query_codes = query_codes;
                        }
                        (
                            [.., S::ReadingMeaning { readings, .. }, S::ReadingMeaningGroup],
                            S::AttrValue("reading", "r_type", attr),
                        ) => {
                            readings.push(Reading {
                                text: attr.text.context(Message::Missing("reading"))?,
                                ty: attr.attr.context(Message::Missing("r_type"))?,
                            });
                        }
                        (
                            [.., S::ReadingMeaning { meanings, .. }, S::ReadingMeaningGroup],
                            S::AttrValue("meaning", "m_lang", attr),
                        ) => {
                            meanings.push(Meaning {
                                text: attr.text.context(Message::Missing("reading"))?,
                                lang: attr.attr,
                            });
                        }
                        ([.., S::ReadingMeaning { .. }], S::ReadingMeaningGroup) => {}
                        ([.., S::ReadingMeaning { nanori, .. }], S::Text("nanori", text)) => {
                            if let Some(text) = text {
                                nanori.push(text);
                            }
                        }
                        (
                            [.., S::Character(state)],
                            S::ReadingMeaning {
                                readings,
                                meanings,
                                nanori,
                            },
                        ) => {
                            state.readings = readings;
                            state.meanings = meanings;
                            state.nanori = nanori;
                        }
                        ([S::Root(..)], S::Character(state)) => {
                            return Ok(Some(Character {
                                literal: state.literal.context(Message::Missing("literal"))?,
                                code_point: state.code_points,
                                radical: state.radicals,
                                misc: state.misc.unwrap_or_default(),
                                dictionary_references: state.dictionary_references,
                                query_codes: state.query_codes,
                                readings: state.readings,
                                meanings: state.meanings,
                                nanori: state.nanori,
                            }));
                        }
                        ([], S::Root(..)) => {
                            return Ok(None);
                        }
                        _ => {
                            return Err(Message::UnexpectedCloseTag(
                                format!("{:?}", self.stack.last()).into(),
                            )
                            .into());
                        }
                    }
                }
                Output::Eof => {
                    if !self.stack.is_empty() {
                        return Err(Message::UnexpectedEof.into());
                    }

                    return Ok(None);
                }
            }
        }
    }

    fn parse_next(&mut self) -> Result<Output<'a>> {
        loop {
            if mem::take(&mut self.closed) {
                self.path.pop();
            }

            let Some(token) = self.tokenizer.next() else {
                return Ok(Output::Eof);
            };

            match token.context(Message::Tokenizing)? {
                Token::Text { text } => {
                    if text.as_str().trim().is_empty() {
                        continue;
                    }

                    return Ok(Output::Text(xml::decode(self.arena, text.as_str())));
                }
                Token::Cdata { text, .. } => {
                    if text.as_str().trim().is_empty() {
                        continue;
                    }

                    return Ok(Output::Text(text.as_str()));
                }
                Token::ElementStart { local, .. } => {
                    self.path.push(local.as_str());
                    tracing::trace!(path = self.path.as_str(), "enter");
                    return Ok(Output::Open(local.as_str()));
                }
                Token::ElementEnd {
                    end: ElementEnd::Close { .. } | ElementEnd::Empty { .. },
                    ..
                } => {
                    tracing::trace!(path = self.path.as_str(), "leave");
                    self.closed = true;
                    return Ok(Output::Close);
                }
                Token::Attribute { local, value, .. } => {
                    let value = xml::decode(self.arena, value.as_str());
                    return Ok(Output::Attribute(local.as_str(), value));
                }
                _ => {
                    // intentionally ignore unsupported data.
                }
            }
        }
    }
}
