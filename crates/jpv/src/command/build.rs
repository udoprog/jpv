use std::sync::Arc;

use because::Context;
use clap::Parser;

use lib::config::Config;
use lib::reporter::EmptyReporter;
use lib::Dirs;
use terrarium::Filesystem;

use super::{Message, Result};
use crate::background::{Cancel, DownloadOverrides};
use crate::Args;

#[derive(Parser)]
pub(crate) struct BuildArgs {
    /// Override the path to the index with the specified id and path.
    /// This takes the form `<id>=<path>`. The multilingual JMdict whose
    /// glosses are merged into an index is overridden with
    /// `<id>.glosses=<path>`, as in `jmdict.glosses=JMdict.gz`.
    #[arg(long, value_name = "path")]
    path: Vec<String>,
    /// Force a dictionary rebuild.
    #[arg(long, short = 'f', value_name = "name")]
    force: Vec<String>,
}

pub(crate) async fn run(
    _: &Args,
    build_args: &BuildArgs,
    fs: &Filesystem,
    dirs: &Dirs,
    config: Config,
) -> Result<()> {
    let mut overrides = DownloadOverrides::default();

    for path in &build_args.path {
        let Some((id, path)) = path.split_once('=') else {
            return Err(Message::BadOverride(path.clone()).into());
        };

        overrides.insert(id, path);
    }

    let to_download = crate::background::config_to_download(&config, dirs, overrides, None);

    let force_all = build_args.force.first().is_some_and(|v| v == "all");

    for to_download in to_download {
        let tracing_reporter = Arc::new(EmptyReporter);
        crate::background::build(
            fs,
            tracing_reporter,
            &Cancel::default(),
            dirs,
            &to_download,
            force_all || build_args.force.contains(&to_download.name),
        )
        .await
        .with_context(|| Message::Building(to_download.name.clone()))?;
    }

    crate::dbus::shutdown()
        .await
        .context(Message::ShuttingDownService)?;
    Ok(())
}
