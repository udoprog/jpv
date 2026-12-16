use crate::system::Setup;

/// Setting up the system integration cannot fail where there is none.
pub(crate) type Error = std::convert::Infallible;

pub fn setup() -> Result<Setup, Error> {
    Ok(Setup::Start(None))
}
