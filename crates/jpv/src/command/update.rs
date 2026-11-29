//! `jpv update`: replaces the running binary with the prebuilt one for this
//! platform from the latest release, the same archive `install.sh` installs.
//!
//! The release lookup, download and swap are [`reinstallme::reinstall`]'s.

use anyhow::Result;
use clap::Parser;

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
    anyhow::bail!("jpv was built without the `reqwest` feature and cannot download updates")
}

#[cfg(feature = "reqwest")]
pub(crate) async fn run(args: &UpdateArgs) -> Result<()> {
    let force = args.force;
    tokio::task::spawn_blocking(move || imp::run(force)).await?
}

#[cfg(feature = "reqwest")]
mod imp {
    use anyhow::Result;
    use reinstallme::reinstall::{Check, Error, Event, Reporter, Update};

    pub(super) fn run(force: bool) -> Result<()> {
        let reporter = Reporter::new(|event| {
            if let Event::Downloading { name, version, .. } = event {
                println!("Downloading {name} {version}");
            }
        });

        let update = Update::new("jpv", "udoprog/jpv", crate::VERSION)
            .force(force)
            .reporter(reporter);

        let pending = match update.check() {
            Ok(Check::UpToDate { current, .. }) => {
                println!("jpv {current} is up to date");
                return Ok(());
            }
            Ok(Check::Available(pending)) => pending,
            Err(error) => return Err(explain(error)),
        };

        let (from, to) = (pending.current().to_owned(), pending.latest().to_owned());
        pending.install().map_err(explain)?;

        println!("jpv updated from {from} to {to}");
        println!("Restart the jpv service if it is running to use the new version");
        Ok(())
    }

    /// Phrases errors the user can act on in jpv's terms.
    fn explain(error: Error) -> anyhow::Error {
        match error {
            Error::Managed { exe } if cfg!(windows) => anyhow::anyhow!(
                "{} was installed by the MSI; install the new MSI from https://github.com/udoprog/jpv/releases instead",
                exe.display()
            ),
            Error::Managed { exe } => anyhow::anyhow!(
                "{} is managed by the system package manager; update jpv through it instead",
                exe.display()
            ),
            Error::Incomparable { latest, current } => anyhow::anyhow!(
                "Cannot tell whether {latest} is newer than this build ({current}); pass --force to install it anyway"
            ),
            error => anyhow::Error::new(error).context("Updating jpv"),
        }
    }
}
