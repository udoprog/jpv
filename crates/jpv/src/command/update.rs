//! `jpv update`: replaces the running binary with the prebuilt one for this
//! platform from the latest release, the same archive `install.sh` installs.
//!
//! The release lookup, download and swap are [`reinstallme::reinstall`]'s.

#[cfg(feature = "reqwest")]
use because::Context;
use clap::Parser;

use super::{Message, Result};

#[derive(Parser)]
pub(crate) struct UpdateArgs {
    /// Install the latest release even if it is not newer than the running
    /// version, or the running version cannot be compared, as with builds
    /// from source.
    #[arg(long)]
    force: bool,
}

#[cfg(not(feature = "reqwest"))]
pub(crate) async fn run(_: &UpdateArgs) -> Result<()> {
    Err(Message::UpdateUnsupported.into())
}

#[cfg(feature = "reqwest")]
pub(crate) async fn run(args: &UpdateArgs) -> Result<()> {
    let force = args.force;
    tokio::task::spawn_blocking(move || imp::run(force))
        .await
        .context(Message::RunningUpdate)?
}

#[cfg(feature = "reqwest")]
mod imp {
    use because::Context;
    use reinstallme::reinstall::{Check, Error, Event, Reporter, Update};

    use crate::command::{Message, Result};

    pub(super) fn run(force: bool) -> Result<()> {
        let reporter = Reporter::new(|event| {
            if let Event::Downloading { name, version, .. } = event {
                println!("Downloading {name} {version}");
            }
        });

        let update = Update::new("jpv", "udoprog/jpv", crate::VERSION)
            .force(force)
            .reporter(reporter);

        let pending = match explain(update.check())? {
            Check::UpToDate { current, .. } => {
                println!("jpv {current} is up to date");
                return Ok(());
            }
            Check::Available(pending) => pending,
        };

        let (from, to) = (pending.current().to_owned(), pending.latest().to_owned());
        explain(pending.install())?;

        println!("jpv updated from {from} to {to}");
        println!("Restart the jpv service if it is running to use the new version");
        Ok(())
    }

    /// Phrases errors the user can act on in jpv's terms.
    fn explain<T>(result: std::result::Result<T, Error>) -> Result<T> {
        match result {
            Ok(value) => Ok(value),
            Err(Error::Managed { exe }) if cfg!(windows) => {
                Err(Message::UpdateManagedByMsi(exe).into())
            }
            Err(Error::Managed { exe }) => Err(Message::UpdateManagedBySystem(exe).into()),
            Err(Error::Incomparable { latest, current }) => {
                Err(Message::UpdateIncomparable { latest, current }.into())
            }
            Err(error) => Err(error).context(Message::Updating),
        }
    }
}
