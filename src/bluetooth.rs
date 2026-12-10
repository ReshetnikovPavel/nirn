use std::collections::HashMap;
use std::fmt::{self, Display};
use std::time::Duration;

use async_io::Timer;
use iced::futures::channel::mpsc::Sender;
use iced::futures::sink::SinkExt;
use iced::futures::{Stream, StreamExt};
use iced::stream;
use zbus::fdo::{ManagedObjects, ObjectManagerProxy, PropertiesChanged, PropertiesChangedArgs};
use zbus::message::Type as MessageType;
use zbus::zvariant::OwnedValue;
use zbus::{Connection, MatchRule, Message, MessageStream};

const SERVICE: &str = "org.bluez";
const ADAPTER_INTERFACE: &str = "org.bluez.Adapter1";
const DEVICE_INTERFACE: &str = "org.bluez.Device1";

const RETRY_DELAY: Duration = Duration::from_secs(5);

pub type Update = Result<Option<Snapshot>, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub powered: bool,
    pub connected: Vec<String>,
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
        write!(f, "bluetooth: {}", self.0)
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
    let manager = ObjectManagerProxy::builder(&connection)
        .destination(SERVICE)?
        .path("/")?
        .build()
        .await?;

    let rule = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .sender(SERVICE)?
        .build();
    let mut signals = MessageStream::for_match_rule(rule, &connection, Some(16)).await?;

    forward(output, &manager).await?;

    while let Some(message) = signals.next().await {
        if relevant(&message?) {
            forward(output, &manager).await?;
        }
    }

    Err(Error::new("BlueZ stopped sending updates"))
}

async fn forward(
    output: &mut Sender<Update>,
    manager: &ObjectManagerProxy<'_>,
) -> Result<(), Error> {
    let objects = manager.get_managed_objects().await?;

    output
        .send(Ok(snapshot(objects)))
        .await
        .map_err(|_| Error::new("update channel closed"))
}

fn relevant(message: &Message) -> bool {
    let header = message.header();

    let Some(interface) = header.interface() else {
        return false;
    };

    match interface.as_str() {
        "org.freedesktop.DBus.Properties" => {
            let Some(signal) = PropertiesChanged::from_message(message.clone()) else {
                return false;
            };
            let Ok(args) = signal.args() else {
                return false;
            };

            match args.interface_name().as_str() {
                ADAPTER_INTERFACE => property_changed(&args, "Powered"),
                DEVICE_INTERFACE => ["Connected", "Alias", "Name", "Address"]
                    .into_iter()
                    .any(|property| property_changed(&args, property)),
                _ => false,
            }
        }
        "org.freedesktop.DBus.ObjectManager" => matches!(
            header.member().map(|member| member.as_str()),
            Some("InterfacesAdded" | "InterfacesRemoved")
        ),
        _ => false,
    }
}

fn property_changed(args: &PropertiesChangedArgs<'_>, property: &str) -> bool {
    args.changed_properties().contains_key(property)
        || args.invalidated_properties().contains(&property)
}

fn snapshot(objects: ManagedObjects) -> Option<Snapshot> {
    let mut present = false;
    let mut powered = false;
    let mut connected = Vec::new();

    for interfaces in objects.values() {
        for (interface, properties) in interfaces {
            match interface.as_str() {
                ADAPTER_INTERFACE => {
                    present = true;
                    powered |= bool_property(properties, "Powered").unwrap_or(false);
                }
                DEVICE_INTERFACE => {
                    if bool_property(properties, "Connected").unwrap_or(false)
                        && let Some(name) = string_property(properties, "Alias")
                            .or_else(|| string_property(properties, "Name"))
                            .or_else(|| string_property(properties, "Address"))
                    {
                        connected.push(name);
                    }
                }
                _ => {}
            }
        }
    }

    if !present {
        return None;
    }

    connected.sort();
    connected.dedup();

    Some(Snapshot { powered, connected })
}

fn bool_property(properties: &HashMap<String, OwnedValue>, name: &str) -> Option<bool> {
    properties
        .get(name)
        .and_then(|value| bool::try_from(value).ok())
}

fn string_property(properties: &HashMap<String, OwnedValue>, name: &str) -> Option<String> {
    properties
        .get(name)
        .and_then(|value| <&str>::try_from(value).ok())
        .map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::names::OwnedInterfaceName;
    use zbus::zvariant::{OwnedObjectPath, Value};

    fn path(value: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(value).unwrap()
    }

    fn interface(name: &str) -> OwnedInterfaceName {
        OwnedInterfaceName::try_from(name).unwrap()
    }

    fn bool_value(value: bool) -> OwnedValue {
        OwnedValue::try_from(Value::from(value)).unwrap()
    }

    fn string_value(value: &'static str) -> OwnedValue {
        OwnedValue::try_from(Value::from(value)).unwrap()
    }

    fn adapter(powered: bool) -> (OwnedInterfaceName, HashMap<String, OwnedValue>) {
        (
            interface(ADAPTER_INTERFACE),
            HashMap::from([("Powered".to_owned(), bool_value(powered))]),
        )
    }

    fn device(
        connected: bool,
        alias: &'static str,
    ) -> (OwnedInterfaceName, HashMap<String, OwnedValue>) {
        (
            interface(DEVICE_INTERFACE),
            HashMap::from([
                ("Connected".to_owned(), bool_value(connected)),
                ("Alias".to_owned(), string_value(alias)),
            ]),
        )
    }

    #[test]
    fn no_adapter_means_no_snapshot() {
        assert_eq!(snapshot(ManagedObjects::new()), None);
    }

    #[test]
    fn reports_adapter_power() {
        let objects = HashMap::from([(path("/org/bluez/hci0"), HashMap::from([adapter(false)]))]);

        assert_eq!(
            snapshot(objects),
            Some(Snapshot {
                powered: false,
                connected: Vec::new(),
            })
        );
    }

    #[test]
    fn reports_connected_devices() {
        let objects = HashMap::from([
            (path("/org/bluez/hci0"), HashMap::from([adapter(true)])),
            (
                path("/org/bluez/hci0/dev_00"),
                HashMap::from([device(true, "Mouse")]),
            ),
            (
                path("/org/bluez/hci0/dev_01"),
                HashMap::from([device(false, "Keyboard")]),
            ),
            (
                path("/org/bluez/hci0/dev_02"),
                HashMap::from([device(true, "Headphones")]),
            ),
        ]);

        assert_eq!(
            snapshot(objects),
            Some(Snapshot {
                powered: true,
                connected: vec!["Headphones".to_owned(), "Mouse".to_owned()],
            })
        );
    }
}
