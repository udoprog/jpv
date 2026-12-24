#![allow(clippy::too_many_arguments)]

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::io::Write;
use std::path::PathBuf;

use because::Context;
use clap::Parser;
use lib::config::Config;
use lib::data;
use lib::database::{Database, Entry, Id};
use lib::inflection;
use lib::{Dirs, Form, Furigana, PartOfSpeech};
use terrarium::{Filesystem, OpenOptions};

use super::{Message, Result};
use crate::Args;

#[derive(Parser)]
pub(crate) struct CliArgs {
    #[arg(long)]
    long: Option<PathBuf>,
    /// Filter by parts of speech. Can be specified more than once, in which
    /// case entries must match all of them.
    #[arg(long = "pos", name = "pos")]
    parts_of_speech: Vec<String>,
    /// List available parts of speech options and exit.
    #[arg(long)]
    list_pos: bool,
    /// Perform inflection.
    #[arg(long)]
    inflection: bool,
    /// Show examples for results.
    #[arg(long)]
    examples: bool,
    /// Show glossary entries for the specified language. Defaults to "eng".
    #[arg(long)]
    lang: Option<String>,
    /// Show glossary entries for any language. Overrides `--lang <lang>`.
    #[arg(long)]
    any_lang: bool,
    /// Don't print output in furigana.
    #[arg(long)]
    no_furigana: bool,
    /// Include polite variants of inflections.
    #[arg(long)]
    polite: bool,
    /// Only fetch the specified sequence ids.
    #[arg(long = "seq")]
    sequences: Vec<u32>,
    /// Output format to use, defaults to `json`. Available options are: rich,
    /// json, json-pretty.
    #[arg(long)]
    output_format: Option<String>,
    /// Search arguments to filter by. Must be either kana or kanji, which is
    /// matched against entries searched for.
    #[arg(name = "arguments")]
    arguments: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
enum OutputFormat {
    Rich,
    Json,
    JsonPretty,
}

pub(crate) async fn run(
    args: &Args,
    cli_args: &CliArgs,
    fs: &Filesystem,
    dirs: &Dirs,
    config: Config,
) -> Result<()> {
    let format = match cli_args.output_format.as_deref() {
        Some("rich") => OutputFormat::Rich,
        Some("json") | None => OutputFormat::Json,
        Some("json-pretty") => OutputFormat::JsonPretty,
        Some(name) => return Err(Message::UnsupportedOutputFormat(name.to_owned()).into()),
    };

    if cli_args.list_pos {
        println!("Available `--pos` arguments:");

        for pos in PartOfSpeech::VALUES {
            println!("{} - {} / {}", pos.ident(), pos.variant(), pos.help());
        }

        return Ok(());
    }

    let indexes =
        data::open_from_args(fs, &args.index[..], dirs).context(Message::OpeningDatabaseFiles)?;
    let db = Database::open(indexes, &config).context(Message::OpeningDatabase)?;

    if let Some(path) = &cli_args.long {
        let ids = db.all().context(Message::ListingEntries)?;

        let mut f = fs
            .open_with(
                path,
                OpenOptions::new().write(true).create(true).truncate(true),
            )
            .with_context(|| Message::Creating(path.clone()))?;

        let mut uniq = HashSet::new();

        for id in ids {
            let Entry::Phrase(entry) = db.entry_at(id).context(Message::ReadingEntry)? else {
                continue;
            };

            for (kanji, (_, reading), _) in lib::inflection::reading_permutations(&entry) {
                let Some((_, kanji)) = kanji else {
                    continue;
                };

                for group in lib::Furigana::new(kanji, reading, "").iter() {
                    let lib::FuriganaGroup::Kanji(kanji, reading) = group else {
                        continue;
                    };

                    if kanji.chars().count() != 1 || lib::morae::iter(reading).count() < 4 {
                        continue;
                    }

                    if uniq.insert((kanji, reading)) {
                        writeln!(f, "#{}: {kanji}: {reading}", entry.sequence)
                            .with_context(|| Message::Writing(path.clone()))?;
                    }

                    let e = db
                        .literal_to_kanji(kanji)
                        .with_context(|| Message::LookingUpKanji(kanji.to_owned()))?;

                    if let Some(e) = e {
                        for reading in e.readings {
                            if matches!(reading.ty, "ja_kun" | "ja_on") {
                                writeln!(f, "  {}: {}", reading.ty, reading.text)
                                    .with_context(|| Message::Writing(path.clone()))?;
                            }
                        }
                    };
                }
            }
        }

        return Ok(());
    }

    let to_look_up = select_ids(
        &db,
        &cli_args.sequences,
        &cli_args.arguments,
        &cli_args.parts_of_speech,
    )?;

    let current_lang = cli_args.lang.as_deref().unwrap_or("eng");

    let o = std::io::stdout();
    let mut o = o.lock();

    for (i, id) in to_look_up.iter().enumerate() {
        match format {
            OutputFormat::Rich => {
                print_rich(&mut o, &db, cli_args, current_lang, &to_look_up, i, *id)?
            }
            OutputFormat::Json | OutputFormat::JsonPretty => print_json(
                &mut o,
                &db,
                cli_args,
                matches!(format, OutputFormat::JsonPretty),
                i,
                id,
            )?,
        }
    }

    Ok(())
}

/// Collect the entries selected by sequences, queries and parts of speech.
///
/// Ids from different lookups carry the source they were found through, so
/// filters compare entries by [`Id::key`].
fn select_ids(
    db: &Database,
    sequences: &[u32],
    arguments: &[String],
    parts_of_speech: &[String],
) -> Result<BTreeSet<Id>> {
    let mut to_look_up = BTreeSet::new();

    for &seq in sequences {
        to_look_up.extend(
            db.sequence_to_id(seq)
                .context(Message::LookingUpSequence(seq))?,
        );
    }

    for input in arguments {
        if sequences.is_empty() {
            to_look_up.extend(
                db.lookup(input)
                    .with_context(|| Message::LookingUp(input.clone()))?,
            );
        } else {
            let filter = db
                .lookup(input)
                .with_context(|| Message::LookingUp(input.clone()))?
                .into_iter()
                .map(|id| id.key())
                .collect::<HashSet<_>>();
            to_look_up.retain(|id| filter.contains(&id.key()));
        }
    }

    if !parts_of_speech.is_empty() {
        let mut pos = fixed_map::Set::new();

        for p in parts_of_speech
            .iter()
            .flat_map(|s| PartOfSpeech::parse_keyword(s))
        {
            pos.insert(p);
        }

        let ids = db.by_pos(pos).context(Message::FilteringByPos)?;

        if arguments.is_empty() && sequences.is_empty() {
            to_look_up.extend(ids);
        } else {
            let filter = ids.iter().map(|id| id.key()).collect::<HashSet<_>>();
            to_look_up.retain(|id| filter.contains(&id.key()));
        }
    }

    Ok(to_look_up)
}

fn print_rich<O>(
    o: &mut O,
    db: &Database,
    cli_args: &CliArgs,
    current_lang: &str,
    to_look_up: &BTreeSet<Id>,
    i: usize,
    id: Id,
) -> Result<()>
where
    O: ?Sized + Write,
{
    match db.entry_at(id).context(Message::ReadingEntry)? {
        Entry::Phrase(d) => {
            println!("#{i} Sequence: {}", d.sequence);

            for (index, reading) in d.reading_elements.iter().enumerate() {
                println!("  #{index} {:?}", reading.debug_sparse());
            }

            for (index, kanji) in d.kanji_elements.iter().enumerate() {
                println!("  #{index} {:?}", kanji.debug_sparse());
            }

            for (index, sense) in d.senses.iter().enumerate() {
                if !cli_args.any_lang && !sense.is_lang(current_lang) {
                    continue;
                }

                println!("  #{index} {:?}", sense.debug_sparse());

                for g in &sense.gloss {
                    if let Some(lang) = g.lang {
                        println!("  - {} ({lang})", g.text);
                    } else {
                        println!("  - {}", g.text);
                    }
                }

                if cli_args.examples && !sense.examples.is_empty() {
                    println!("  Examples:");

                    for e in &sense.examples {
                        println!("  - {e:?}");
                    }
                }
            }

            if !cli_args.inflection || (to_look_up.len() > 1 && cli_args.sequences.is_empty()) {
                return Ok(());
            }

            let p = "  ";

            for (_, c, _) in inflection::conjugate(&d) {
                writeln!(o, "{p}# Inflections:").context(Message::WritingOutput)?;

                writeln!(o, "{p}  Dictionary:").context(Message::WritingOutput)?;
                writeln!(
                    o,
                    "{p}  - {}",
                    maybe_furigana(c.dictionary.furigana(), !cli_args.no_furigana)
                )
                .context(Message::WritingOutput)?;

                for (c, form) in c.inflections {
                    if cli_args.polite != c.contains(Form::Honorific) {
                        continue;
                    }

                    let fur = form.furigana();
                    writeln!(o, "{p}  {c:?}:").context(Message::WritingOutput)?;
                    writeln!(
                        o,
                        "{p}  - {}",
                        maybe_furigana(fur.borrow(), !cli_args.no_furigana)
                    )
                    .context(Message::WritingOutput)?;
                }
            }
        }
        Entry::Kanji(kanji) => {
            writeln!(o, "Kanji: {}", kanji.literal).context(Message::WritingOutput)?;

            for reading in kanji.readings {
                writeln!(o, "{}: {}", reading.ty, reading.text).context(Message::WritingOutput)?;
            }

            for meaning in kanji.meanings {
                if let Some(lang) = meaning.lang {
                    writeln!(o, "{lang}: {}", meaning.text).context(Message::WritingOutput)?;
                } else {
                    writeln!(o, "{}", meaning.text).context(Message::WritingOutput)?;
                }
            }
        }
        Entry::Name(entry) => {
            for kanji in entry.kanji.iter() {
                writeln!(o, "Kanji: {kanji}").context(Message::WritingOutput)?;
            }

            for reading in entry.reading.iter() {
                writeln!(o, "Reading: {}", reading.text).context(Message::WritingOutput)?;
            }
        }
        _ => {
            writeln!(o, "Unsupported entry").context(Message::WritingOutput)?;
        }
    }

    o.flush().context(Message::WritingOutput)?;
    Ok(())
}

fn print_json<O>(
    o: &mut O,
    db: &Database,
    _: &CliArgs,
    pretty: bool,
    _: usize,
    id: &Id,
) -> Result<()>
where
    O: ?Sized + Write,
{
    let output = db.entry_at(*id).context(Message::ReadingEntry)?;

    if pretty {
        serde_json::to_writer_pretty(&mut *o, &output).context(Message::WritingOutput)?;
    } else {
        serde_json::to_writer(&mut *o, &output).context(Message::WritingOutput)?;
    }

    writeln!(o).context(Message::WritingOutput)?;
    Ok(())
}

fn maybe_furigana(furigana: Furigana<'_>, do_furigana: bool) -> impl fmt::Display + '_ {
    struct Display<'a> {
        furigana: Furigana<'a>,
        do_furigana: bool,
    }

    impl fmt::Display for Display<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            if self.do_furigana {
                self.furigana.fmt(f)
            } else if self.furigana.kanji() != self.furigana.reading() {
                write!(f, "{} ({})", self.furigana.kanji(), self.furigana.reading())
            } else {
                write!(f, "{}", self.furigana.kanji())
            }
        }
    }

    Display {
        furigana,
        do_furigana,
    }
}

#[cfg(test)]
#[allow(
    clippy::disallowed_methods,
    reason = "indexes are opened from the disk"
)]
mod tests {
    use std::fs;

    use anyhow::Result;
    use lib::config::Config;
    use lib::data;
    use lib::database::{self, Database, Entry, Input, Location};
    use lib::reporter::EmptyReporter;
    use lib::token::Token;

    use super::select_ids;

    const JMDICT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<JMdict>
<entry>
<ent_seq>1</ent_seq>
<k_ele><keb>書く</keb></k_ele>
<r_ele><reb>かく</reb></r_ele>
<sense><pos>&v5k;</pos><gloss>to write</gloss></sense>
</entry>
<entry>
<ent_seq>2</ent_seq>
<k_ele><keb>本</keb></k_ele>
<r_ele><reb>ほん</reb></r_ele>
<sense><pos>&n;</pos><gloss>book</gloss></sense>
</entry>
</JMdict>
"#;

    fn sequences(db: &Database, ids: impl IntoIterator<Item = database::Id>) -> Result<Vec<u64>> {
        let mut out = Vec::new();

        for id in ids {
            if let Entry::Phrase(e) = db.entry_at(id)? {
                out.push(e.sequence);
            }
        }

        out.sort();
        out.dedup();
        Ok(out)
    }

    #[test]
    fn pos_filters_query() -> Result<()> {
        let buf = database::build(
            &EmptyReporter,
            &Token::default(),
            "jmdict",
            Input::Jmdict {
                jmdict: JMDICT,
                glosses: None,
            },
        )?;

        let path =
            std::env::temp_dir().join(format!("jpv-cli-test-{}-jmdict.index", std::process::id()));
        fs::write(&path, buf.as_slice())?;

        let result = (|| {
            let data = data::open(&path)?;
            let db = Database::open(
                [(data, Location::Path(path.clone().into()))],
                &Config::default(),
            )?;

            let s = |args: &[&str], pos: &[&str]| -> Result<Vec<u64>> {
                let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
                let pos = pos.iter().map(|s| s.to_string()).collect::<Vec<_>>();
                sequences(&db, select_ids(&db, &[], &args, &pos)?)
            };

            assert_eq!(s(&[], &["v5k"])?, [1]);
            assert_eq!(s(&["書く"], &[])?, [1]);
            assert_eq!(s(&["書く"], &["v5k"])?, [1]);
            assert_eq!(s(&["かく"], &["v5k"])?, [1]);
            assert_eq!(s(&["書いた"], &["v5k"])?, [1]);
            assert_eq!(s(&["書く"], &["n"])?, Vec::<u64>::new());
            Ok(())
        })();

        fs::remove_file(&path)?;
        result
    }
}
