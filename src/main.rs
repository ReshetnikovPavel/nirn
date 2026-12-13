use std::time::Duration;

use iced::widget::{column, container, mouse_area, row, space, stack, text};
use iced::{Alignment, Color, Element, Font, Length, Subscription, Task as Command, time};
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
mod audio;
mod battery;
mod bluetooth;
mod brightness;
mod marquee;
mod mpris;
mod niri;
mod notifications;
mod power_profile;
mod services;
mod sleep_inhibitor;
mod system;
pub mod theme;
mod wifi;

const HEIGHT: u32 = 35;
const RIGHT_ICON_SIZE: f32 = 22.0;
const BATTERY_ICON_SIZE: f32 = 16.0;

// Keep the track centered left of the clock. This is anchored to the bar
// center, so changing the number of workspaces never moves the track.
const TRACK_CENTER_OFFSET: f32 = marquee::WIDTH / 2.0 + 300.0;

pub fn main() -> Result<(), iced_layershell::Error> {
    application(|| Bar::default(), "Nirn", update, view)
        .theme(theme::rose_pine())
        .style(style)
        .subscription(subscription)
        .settings(Settings {
            default_font: Font::with_name("JetBrainsMono Nerd Font Mono"),
            layer_settings: LayerShellSettings {
                anchor: Anchor::Top | Anchor::Left | Anchor::Right,
                exclusive_zone: HEIGHT as i32,
                layer: Layer::Top,
                size: Some((0, HEIGHT)),
                start_mode: StartMode::Active,
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

fn subscription(bar: &Bar) -> Subscription<Message> {
    let mut subscriptions = vec![
        time::every(Duration::from_secs(1)).map(|_| Message::Tick1s),
        Subscription::run(audio::updates).map(Message::Audio),
        Subscription::run(battery::updates).map(Message::Battery),
        Subscription::run(bluetooth::updates).map(Message::Bluetooth),
        Subscription::run(brightness::updates).map(Message::Brightness),
        Subscription::run(mpris::updates).map(Message::Mpris),
        Subscription::run(niri::updates).map(Message::Niri),
        Subscription::run(power_profile::updates).map(Message::PowerProfile),
        Subscription::run(system::updates).map(Message::System),
        Subscription::run(wifi::updates).map(Message::Wifi),
    ];

    if bar.marquee.needs_animation() {
        subscriptions.push(time::every(marquee::TICK).map(|_| Message::MarqueeTick));
    }

    Subscription::batch(subscriptions)
}

struct Bar {
    clock: String,
    audio: services::Status,
    microphone: services::Status,
    battery: services::Status,
    bluetooth: services::Status,
    brightness: services::Status,
    memory: services::Status,
    cpu: services::Status,
    keyboard_layout: services::Status,
    power_profile: services::Status,
    wifi: services::Status,
    sleep_inhibitor: Option<sleep_inhibitor::Inhibitor>,
    sleep_inhibiting: bool,
    track: String,
    marquee: marquee::State,
    workspaces: Vec<niri::Workspace>,
    overview: bool,
    hovered_workspace: Option<u64>,
    hovered: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            clock: services::clock(),
            audio: services::audio(None),
            microphone: services::microphone(None),
            battery: services::Status::default(),
            bluetooth: services::Status::default(),
            brightness: services::brightness(None),
            memory: services::memory(None),
            cpu: services::cpu(None),
            keyboard_layout: services::Status::default(),
            power_profile: services::Status::default(),
            wifi: services::Status::default(),
            sleep_inhibitor: None,
            sleep_inhibiting: false,
            track: String::new(),
            marquee: marquee::State::default(),
            workspaces: Vec::new(),
            overview: false,
            hovered_workspace: None,
            hovered: false,
        }
    }
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Tick1s,
    Audio(audio::Update),
    Battery(battery::Update),
    Bluetooth(bluetooth::Update),
    Brightness(brightness::Update),
    Mpris(mpris::Update),
    Niri(niri::Update),
    NiriAction(Result<(), niri::Error>),
    PowerProfile(power_profile::Update),
    SleepInhibitor(Result<sleep_inhibitor::Inhibitor, sleep_inhibitor::Error>),
    System(system::Update),
    Wifi(wifi::Update),
    ToggleSleepInhibitor,
    WorkspaceClicked(u64),
    WorkspaceEntered(u64),
    WorkspaceExited(u64),
    MarqueeTick,
    MouseEnter,
    MouseExit,
}

fn update(bar: &mut Bar, message: Message) -> Command<Message> {
    match message {
        Message::Tick1s => {
            bar.clock = services::clock();
            Command::none()
        }
        Message::Audio(update) => {
            match update {
                Ok(snapshot) => {
                    bar.audio = services::audio(Some(&snapshot));
                    bar.microphone = services::microphone(snapshot.microphone.as_ref());
                }
                Err(error) => {
                    eprintln!("{}", error);
                    bar.audio = services::audio(None);
                    bar.microphone = services::microphone(None);
                }
            }
            Command::none()
        }
        Message::Battery(update) => {
            bar.battery = match update {
                Ok(Some(snapshot)) => services::battery(&snapshot),
                // No battery, e.g. on a desktop machine.
                Ok(None) => services::Status::default(),
                Err(error) => {
                    eprintln!("{}", error);
                    services::Status::text("Err")
                }
            };
            Command::none()
        }
        Message::Bluetooth(update) => {
            bar.bluetooth = match update {
                Ok(snapshot) => services::bluetooth(snapshot.as_ref()),
                Err(error) => {
                    eprintln!("{}", error);
                    services::bluetooth(None)
                }
            };
            Command::none()
        }
        Message::Brightness(update) => {
            bar.brightness = match update {
                Ok(snapshot) => services::brightness(snapshot.as_ref()),
                Err(error) => {
                    eprintln!("{}", error);
                    services::Status::text("Err")
                }
            };
            Command::none()
        }
        Message::Mpris(update) => {
            let track = match update {
                Ok(snapshot) => services::mpris(snapshot.as_ref()),
                Err(error) => {
                    eprintln!("{}", error);
                    String::new()
                }
            };

            if bar.track != track {
                bar.track = track;
                bar.marquee.set_track(&bar.track);
            }

            Command::none()
        }
        Message::Niri(update) => {
            match update {
                Ok(snapshot) => {
                    bar.workspaces = snapshot.workspaces;
                    bar.overview = snapshot.overview;
                    bar.keyboard_layout = snapshot
                        .keyboard
                        .as_ref()
                        .map(services::keyboard_layout)
                        .unwrap_or_default();
                }
                Err(error) => {
                    eprintln!("{}", error);
                    bar.keyboard_layout = services::Status::text("Err");
                    bar.workspaces.clear();
                }
            }
            Command::none()
        }
        Message::NiriAction(result) => {
            if let Err(error) = result {
                eprintln!("{}", error);
            }
            Command::none()
        }
        Message::WorkspaceClicked(id) => {
            let Some(workspace) = bar.workspaces.iter().find(|workspace| workspace.id == id) else {
                return Command::none();
            };

            let actions = niri::workspace_click_actions(workspace, bar.overview);

            Command::perform(niri::perform_actions(actions), Message::NiriAction)
        }
        Message::WorkspaceEntered(id) => {
            bar.hovered_workspace = Some(id);
            Command::none()
        }
        Message::WorkspaceExited(id) => {
            if bar.hovered_workspace == Some(id) {
                bar.hovered_workspace = None;
            }
            Command::none()
        }
        Message::PowerProfile(update) => {
            bar.power_profile = match update {
                Ok(snapshot) => services::power_profile(snapshot.as_ref()),
                Err(error) => {
                    eprintln!("{}", error);
                    services::power_profile(None)
                }
            };
            Command::none()
        }
        Message::SleepInhibitor(result) => {
            bar.sleep_inhibiting = false;
            match result {
                Ok(inhibitor) => bar.sleep_inhibitor = Some(inhibitor),
                Err(error) => eprintln!("{}", error),
            }
            Command::none()
        }
        Message::ToggleSleepInhibitor => {
            if bar.sleep_inhibitor.take().is_some() || bar.sleep_inhibiting {
                Command::none()
            } else {
                bar.sleep_inhibiting = true;
                Command::perform(sleep_inhibitor::inhibit(), Message::SleepInhibitor)
            }
        }
        Message::System(update) => {
            match update {
                Ok(snapshot) => {
                    bar.memory = services::memory(Some(&snapshot));
                    bar.cpu = services::cpu(Some(&snapshot));
                }
                Err(error) => {
                    eprintln!("{}", error);
                    bar.memory = services::Status::default();
                    bar.cpu = services::Status::default();
                }
            }
            Command::none()
        }
        Message::Wifi(update) => {
            bar.wifi = match update {
                Ok(snapshot) => services::wifi(snapshot.as_ref()),
                Err(error) => {
                    eprintln!("{}", error);
                    services::wifi(None)
                }
            };
            Command::none()
        }
        Message::MarqueeTick => {
            bar.marquee.tick();
            Command::none()
        }
        Message::MouseEnter => {
            bar.hovered = true;
            Command::none()
        }
        Message::MouseExit => {
            bar.hovered = false;
            Command::none()
        }
        _ => unreachable!(),
    }
}

fn view(bar: &'_ Bar) -> Element<'_, Message> {
    let clock = text(&bar.clock).center();
    let wifi = status_view(&bar.wifi, RIGHT_ICON_SIZE);
    let bluetooth = status_view(&bar.bluetooth, RIGHT_ICON_SIZE);
    let audio = status_view(&bar.audio, RIGHT_ICON_SIZE);
    let microphone = status_view(&bar.microphone, RIGHT_ICON_SIZE);
    let brightness = status_view(&bar.brightness, RIGHT_ICON_SIZE);
    let memory = status_view(&bar.memory, RIGHT_ICON_SIZE);
    let cpu = status_view(&bar.cpu, RIGHT_ICON_SIZE);
    let keyboard_layout = status_view(&bar.keyboard_layout, RIGHT_ICON_SIZE);
    let power_profile = status_view(&bar.power_profile, RIGHT_ICON_SIZE);
    let sleep_inhibitor = toggle_view(
        services::sleep_inhibitor(bar.sleep_inhibitor.is_some()).icon,
        RIGHT_ICON_SIZE,
        Message::ToggleSleepInhibitor,
    );
    let battery = status_view(&bar.battery, BATTERY_ICON_SIZE);

    let workspaces = row(bar
        .workspaces
        .iter()
        .map(|workspace| workspace_view(workspace, bar.hovered_workspace == Some(workspace.id))))
    .spacing(6);
    let left = column![workspaces]
        .align_x(Alignment::Start)
        .width(Length::Fill);

    let center = column![clock].align_x(Alignment::Center);

    let right = column![
        row![
            cpu,
            memory,
            audio,
            microphone,
            brightness,
            wifi,
            bluetooth,
            keyboard_layout,
            power_profile,
            sleep_inhibitor,
            battery
        ]
        .align_y(Alignment::Center)
        .spacing(12)
    ]
    .align_x(Alignment::End)
    .width(Length::Fill);
    let content = row![left, center, right]
        .height(Length::Fill)
        .align_y(Alignment::Center);

    let hovered = bar.hovered;

    let mut layers: Vec<Element<'_, Message>> = vec![
        container(content)
            .padding(iced::Padding {
                top: 4.0,
                right: 14.0,
                bottom: 0.0,
                left: 14.0,
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .style(bar_style)
            .into(),
    ];

    if !bar.track.is_empty() {
        layers.push(
            container(marquee::widget(&bar.track, &bar.marquee))
                .padding(iced::Padding {
                    top: 4.0,
                    right: 14.0 + 2.0 * TRACK_CENTER_OFFSET,
                    bottom: 0.0,
                    left: 14.0,
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        );
    }

    layers.push(
        container(space())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |theme| hover_border_style(theme, hovered))
            .into(),
    );

    let bar = stack(layers).width(Length::Fill).height(Length::Fill);

    // The border container is taller than the bar and shifted up so its top
    // edge is clipped by the layer surface.
    let bar = container(bar)
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: -4.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        });

    mouse_area(bar)
        .on_enter(Message::MouseEnter)
        .on_exit(Message::MouseExit)
        .into()
}

fn status_view(status: &services::Status, icon_size: f32) -> Element<'_, Message> {
    let icon: Option<Element<'_, Message>> = if status.icon.is_empty() {
        None
    } else {
        Some(text(&status.icon).size(icon_size).center().into())
    };
    let label: Option<Element<'_, Message>> = if status.text.is_empty() {
        None
    } else {
        Some(text(&status.text).center().into())
    };

    match (icon, label) {
        (Some(icon), Some(label)) => row![icon, label]
            .spacing(4)
            .align_y(Alignment::Center)
            .into(),
        (Some(icon), None) => icon,
        (None, Some(label)) => label,
        (None, None) => space().width(Length::Shrink).into(),
    }
}

fn bar_style(theme: &iced::Theme) -> iced::widget::container::Style {
    use iced::widget::container;

    container::Style {
        background: Some(theme.palette().background.scale_alpha(0.6).into()),
        border: iced::border::Border {
            radius: iced::border::bottom(12.0),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn hover_border_style(theme: &iced::Theme, hovered: bool) -> iced::widget::container::Style {
    use iced::widget::container;

    container::Style {
        border: iced::border::Border {
            color: if hovered {
                theme.palette().primary
            } else {
                Color::TRANSPARENT
            },
            width: if hovered { 4.0 } else { 0.0 },
            radius: iced::border::bottom(12.0),
        },
        ..Default::default()
    }
}

fn toggle_view(icon: String, icon_size: f32, message: Message) -> Element<'static, Message> {
    mouse_area(text(icon).size(icon_size).center())
        .on_press(message)
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

fn workspace_view(workspace: &niri::Workspace, hovered: bool) -> Element<'_, Message> {
    let label =
        container(text(services::workspace_label(workspace)).color(workspace_color(workspace)))
            .padding([2, 4])
            .style(move |theme| workspace_style(theme, hovered));

    mouse_area(label)
        .on_press(Message::WorkspaceClicked(workspace.id))
        .on_enter(Message::WorkspaceEntered(workspace.id))
        .on_exit(Message::WorkspaceExited(workspace.id))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
}

fn workspace_style(theme: &iced::Theme, hovered: bool) -> iced::widget::container::Style {
    use iced::widget::container;

    container::Style {
        background: hovered.then(|| theme.palette().primary.scale_alpha(0.18).into()),
        border: iced::border::Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn workspace_color(workspace: &niri::Workspace) -> Color {
    let palette = theme::RosePine::MAIN;

    if workspace.is_urgent {
        palette.love
    } else if workspace.is_focused || workspace.is_active {
        palette.text
    } else {
        palette.muted
    }
}

fn style(_counter: &Bar, theme: &iced::Theme) -> iced::theme::Style {
    use iced::theme::Style;
    Style {
        background_color: Color::TRANSPARENT,
        text_color: theme.palette().text,
    }
}
