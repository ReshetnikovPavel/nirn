use std::fmt::{self, Display};
use std::os::fd::OwnedFd;
use std::sync::Arc;

use zbus::Proxy;

const SERVICE: &str = "org.freedesktop.login1";
const PATH: &str = "/org/freedesktop/login1";
const INTERFACE: &str = "org.freedesktop.login1.Manager";

const WHAT: &str = "sleep:idle";
const WHO: &str = "nirn";
const WHY: &str = "Sleep inhibitor toggled from the bar";
const MODE: &str = "block";

pub type Inhibitor = Arc<OwnedFd>;

#[derive(Debug, Clone)]
pub struct Error(String);

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sleep inhibitor: {}", self.0)
    }
}

impl std::error::Error for Error {}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Self(error.to_string())
    }
}

/// Asks systemd-logind to block sleeping until the returned file descriptor is
/// closed.
pub async fn inhibit() -> Result<Inhibitor, Error> {
    let connection = zbus::Connection::system().await?;
    let proxy = Proxy::new(&connection, SERVICE, PATH, INTERFACE).await?;

    let fd: zbus::zvariant::OwnedFd = proxy.call("Inhibit", &(WHAT, WHO, WHY, MODE)).await?;

    Ok(Arc::new(fd.into()))
}
