use std::collections::HashMap;
use std::fmt::{self, Display};

use zbus::Connection;
use zbus::proxy;
use zbus::zvariant::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Low,
    Critical,
    Urgent,
}

impl Level {
    fn summary(self) -> &'static str {
        match self {
            Self::Low => "Battery low",
            Self::Critical => "Battery critically low",
            Self::Urgent => "Battery almost empty",
        }
    }

    fn body(self, percentage: i64) -> String {
        match self {
            Self::Low => format!("{percentage}% remaining. Plug in your charger."),
            Self::Critical => format!("{percentage}% remaining. Plug in your charger soon."),
            Self::Urgent => format!("{percentage}% remaining. Plug in your charger now."),
        }
    }

    fn urgency(self) -> u8 {
        match self {
            Self::Low => 1,
            Self::Critical | Self::Urgent => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Active {
    id: u32,
    level: Level,
}

#[derive(Debug, Default)]
pub struct Notifier {
    active: Option<Active>,
}

impl Notifier {
    pub fn level(&self) -> Option<Level> {
        self.active.map(|active| active.level)
    }

    pub async fn show(&mut self, level: Level, percentage: i64) -> Result<(), Error> {
        let replaces_id = self.active.map(|active| active.id).unwrap_or(0);
        let connection = Connection::session().await?;
        let proxy = NotificationsProxy::new(&connection).await?;

        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("urgency", Value::from(level.urgency()));
        hints.insert("category", Value::from("battery"));

        let body = level.body(percentage);
        let id = proxy
            .notify(
                "Nirn",
                replaces_id,
                "battery-caution",
                level.summary(),
                &body,
                &[],
                hints,
                0,
            )
            .await?;

        self.active = Some(Active { id, level });
        Ok(())
    }

    pub async fn close(&mut self) -> Result<(), Error> {
        let Some(active) = self.active.take() else {
            return Ok(());
        };

        let connection = Connection::session().await?;
        let proxy = NotificationsProxy::new(&connection).await?;
        proxy.close_notification(active.id).await?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Error(String);

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "notifications: {}", self.0)
    }
}

impl std::error::Error for Error {}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Self(error.to_string())
    }
}

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_blocking = false
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;
}
