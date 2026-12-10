use std::fmt::{self, Display};
use std::time::Duration;

use async_io::Timer;
use iced::futures::channel::mpsc::Sender;
use iced::futures::sink::SinkExt;
use iced::futures::{Stream, StreamExt};
use iced::stream;
use zbus::fdo::PropertiesChanged;
use zbus::message::Type as MessageType;
use zbus::{Connection, MatchRule, Message, MessageStream, Proxy};

const SERVICE: &str = "net.hadess.PowerProfiles";
const PATH: &str = "/net/hadess/PowerProfiles";
const INTERFACE: &str = "net.hadess.PowerProfiles";
const PROPERTY: &str = "ActiveProfile";

const RETRY_DELAY: Duration = Duration::from_secs(5);

pub type Update = Result<Option<Snapshot>, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    PowerSaver,
    Balanced,
    Performance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub profile: Profile,
}

impl Profile {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "power-saver" => Some(Self::PowerSaver),
            "balanced" => Some(Self::Balanced),
            "performance" => Some(Self::Performance),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Error(String);

impl Error {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "power profile: {}", self.0)
    }
}

impl std::error::Error for Error {}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Self(error.to_string())
    }
}

impl From<zbus::fdo::Error> for Error {
    fn from(error: zbus::fdo::Error) -> Self {
        Self(error.to_string())
    }
}

pub fn updates() -> impl Stream<Item = Update> {
    stream::channel(4, async |mut output| {
        let mut delay = Duration::ZERO;

        loop {
            if !delay.is_zero() {
                Timer::after(delay).await;
            }

            match watch(&mut output).await {
                Ok(()) => break,
                Err(error) => {
                    if output.send(Err(error)).await.is_err() {
                        break;
                    }
                    delay = RETRY_DELAY;
                }
            }
        }
    })
}

async fn watch(output: &mut Sender<Update>) -> Result<(), Error> {
    let connection = Connection::system().await?;
    let proxy = Proxy::new(&connection, SERVICE, PATH, INTERFACE).await?;

    // Watch before reading the current value so a change that lands between
    // the two cannot be missed.
    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(SERVICE)?
        .path(PATH)?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut signals = MessageStream::for_match_rule(rule, &connection, Some(16)).await?;

    forward(output, &proxy).await?;

    while let Some(message) = signals.next().await {
        if relevant(&message?) {
            forward(output, &proxy).await?;
        }
    }

    Err(Error::new("power-profiles-daemon stopped sending updates"))
}

async fn forward(output: &mut Sender<Update>, proxy: &Proxy<'_>) -> Result<(), Error> {
    let active: String = proxy.get_property(PROPERTY).await?;

    output
        .send(Ok(
            Profile::parse(&active).map(|profile| Snapshot { profile })
        ))
        .await
        .map_err(|_| Error::new("update channel closed"))
}

fn relevant(message: &Message) -> bool {
    let Some(signal) = PropertiesChanged::from_message(message.clone()) else {
        return false;
    };
    let Ok(args) = signal.args() else {
        return false;
    };

    args.interface_name().as_str() == INTERFACE
        && (args.changed_properties().contains_key(PROPERTY)
            || args.invalidated_properties().contains(&PROPERTY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_profiles() {
        assert_eq!(Profile::parse("power-saver"), Some(Profile::PowerSaver));
        assert_eq!(Profile::parse("balanced"), Some(Profile::Balanced));
        assert_eq!(Profile::parse("performance"), Some(Profile::Performance));
        assert_eq!(Profile::parse("unknown"), None);
    }
}
