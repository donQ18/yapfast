//! Sharing a screen as Discord's own client offers it, in the theme's colours:
//! a panel over the window with the applications, the screens and the devices
//! each on their tab, a large picture of each and a button over the one under
//! the pointer; under them the stream's quality, SD or HD at a click, and a
//! gear with the rest. A theme package, which draws its own, keeps Yapfast's
//! menu.

use iced::{
    Alignment, Border, Color, Element, Length, Padding, Task,
    advanced::image::Handle,
    widget::{Space, button, column, container, image, mouse_area, operation, row, stack, text},
};
use yapfast_core::{
    i18n::{self, tr},
    stream_worker::Source,
    voice::{Resolution, StreamAudio, StreamQuality},
};

use super::share::{RESOLUTIONS, Setting, Share, ShareEvent, Tab};
use crate::{
    app::{App, Message, NOBODY},
    call::Event,
    controls::{self, Check},
    elide::elide,
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    theme::{Theme, mix},
    widgets::scroll_view,
};

const WIDTH: f32 = 960.0;
const HEIGHT: f32 = 700.0;
/// Its sides, and between two pictures.
const SIDE: f32 = 24.0;
const GAP: f32 = 16.0;
/// The bars' and buttons' height.
const BAR: f32 = 40.0;
/// The gear's menu.
const GEAR_WIDTH: f32 = 244.0;

/// Whether sharing is offered as Discord's client does.
pub(super) fn on(theme: &Theme) -> bool {
    !theme.packaged()
}

fn send(event: ShareEvent) -> Message {
    Message::Call(Event::Share(event))
}

/// The ground of the tabs and of SD and HD.
pub(super) fn well(theme: &Theme) -> Color {
    let kept = if theme.dark { 0.76 } else { 0.94 };
    mix(theme.raised, Color::BLACK, kept)
}

/// The panel's ground a step towards the pointer's wash, `part` of the way:
/// lighter on a dark theme, darker on a light one.
pub(super) fn lifted(theme: &Theme, part: f32) -> Color {
    mix(theme.wash(1.0), theme.raised, part)
}

/// How strongly the system's picture of a minimized window shows while the
/// pointer is on its card: enough to know it, with the button under it.
const DIMMED: u8 = 70;

/// The panel, over a window `across` logical pixels wide; `covered` is
/// whether a menu is open over it.
pub(super) fn panel<'a>(
    ctx: crate::ctx::Ctx<'a>,
    share: &'a Share,
    across: f32,
    covered: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let window = ctx.look.window;
    let width = WIDTH.min(window.width - 48.0).max(320.0);
    let height = HEIGHT.min(window.height - 48.0).max(260.0);
    let inner = width - 2.0 * SIDE;
    let card = ((inner - GAP) / 2.0).floor();
    let first = match share.tab {
        Tab::Windows => share.screens.len(),
        Tab::Screens => 0,
        Tab::Devices => share.screens.len() + share.windows.len() + usize::from(share.dialog),
    };
    let mut cards: Vec<Element<'a, Message>> = Vec::new();
    match share.tab {
        Tab::Windows | Tab::Screens => {
            let screens = share.tab == Tab::Screens;
            let listed = if screens {
                &share.screens
            } else {
                &share.windows
            };
            for (index, (title, picture)) in listed.iter().enumerate() {
                let icon = share.icons.get(index).filter(|_| !screens);
                cards.push(source_card(
                    ctx,
                    share,
                    first + index,
                    Shown {
                        title,
                        picture: picture.as_ref().map(|preview| &preview.handle),
                        icon: icon.and_then(Option::as_ref),
                        minimized: !screens
                            && share.minimized.get(index).copied().unwrap_or_default(),
                        glyph: if screens {
                            Icon::Monitor
                        } else {
                            Icon::AppWindow
                        },
                    },
                    card,
                ));
            }
        }
        Tab::Devices => {
            for (index, title) in share.cameras.iter().enumerate() {
                cards.push(source_card(
                    ctx,
                    share,
                    first + index,
                    Shown {
                        title,
                        picture: None,
                        icon: None,
                        minimized: false,
                        glyph: Icon::Video,
                    },
                    card,
                ));
            }
        }
    }
    let sources: Element<'a, Message> = if cards.is_empty() {
        let words = match share.tab {
            Tab::Windows => tr("No open windows to share"),
            Tab::Screens => tr("No screens to share"),
            Tab::Devices => tr("No cameras or capture devices"),
        };
        container(text(words).size(15).color(theme.secondary))
            .center(Length::Fill)
            .into()
    } else {
        let mut rows = column![].spacing(20);
        let mut cards = cards.into_iter();
        while let Some(left) = cards.next() {
            rows = rows.push(row![left].push(cards.next()).spacing(GAP));
        }
        // The scroll bar stands in the panel's side.
        scroll_view(container(rows).padding(Padding {
            top: 2.0,
            bottom: 8.0,
            left: SIDE,
            right: SIDE,
        }))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    };
    let sided = |child: Element<'a, Message>| container(child).padding([0.0, SIDE]);
    let body = column![
        sided(tabs(ctx, share)),
        container(previewed(share, sources, across, covered))
            .height(Length::Fill)
            .clip(true),
        sided(foot(ctx, share)),
    ]
    .spacing(20)
    .padding([SIDE, 0.0])
    .height(height);
    crate::dialog::dialog(theme, body.into(), width, Message::Call(Event::Close))
}

/// The sources, with the system's own pictures of the minimized windows over
/// their cards. They go over everything the window draws, so a menu open over
/// the panel hides them.
fn previewed<'a>(
    share: &'a Share,
    sources: Element<'a, Message>,
    across: f32,
    covered: bool,
) -> Element<'a, Message> {
    let over = share.over.and_then(|over| share.sources.get(over));
    let tell = move |marked: &[(u64, iced::Rectangle)], list: iced::Rectangle| {
        let sides = |at: iced::Rectangle| [at.x, at.y, at.width, at.height];
        let shown: Vec<_> = (marked.iter().filter(|_| !covered))
            .map(|&(window, card)| crate::desktop::WindowPreview {
                window,
                bounds: sides(iced::Rectangle {
                    height: picture_height(card.width),
                    ..card
                }),
                clip: sides(list),
                opacity: if over == Some(&Source::Window(window)) {
                    DIMMED
                } else {
                    255
                },
            })
            .collect();
        crate::desktop::desktop().window_previews(across, &shown);
    };
    crate::widgets::Marked::new(sources, &share.board, tell).into()
}

fn picture_height(width: f32) -> f32 {
    (width * 9.0 / 16.0).round()
}

/// Applications, Entire screen and Devices, the one shown raised.
fn tabs<'a>(ctx: crate::ctx::Ctx<'a>, share: &Share) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut bar = row![].spacing(4);
    for (tab, icon, label) in [
        (Tab::Windows, Icon::AppWindow, tr("Applications")),
        (Tab::Screens, Icon::Monitor, tr("Entire screen")),
        (Tab::Devices, Icon::Video, tr("Devices")),
    ] {
        let shown = share.tab == tab;
        let ink = if shown { theme.text } else { theme.secondary };
        bar = bar.push(choice(
            theme,
            row![
                ctx.look.glyph(icon, 18, ink),
                text(label).size(14).font(MEDIUM).color(ink)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
            shown,
            Length::Fill,
            send(ShareEvent::Tab(tab)),
        ));
    }
    well_of(theme, bar.into(), Length::Fill)
}

/// The sunken ground the choices stand on.
fn well_of<'a>(
    theme: &Theme,
    choices: Element<'a, Message>,
    width: Length,
) -> Element<'a, Message> {
    let ground = well(theme);
    container(choices)
        .padding(4)
        .width(width)
        .height(BAR)
        .style(move |_| crate::style::rounded(ground, 10))
        .into()
}

/// One of the choices on a well.
fn choice<'a>(
    theme: &Theme,
    face: Element<'a, Message>,
    chosen: bool,
    width: Length,
    message: Message,
) -> Element<'a, Message> {
    let ground = well(theme);
    let raised = if theme.dark {
        lifted(theme, 0.015)
    } else {
        theme.raised
    };
    let lit = mix(ground, theme.raised, 0.5);
    button(container(face).center(Length::Fill))
        .padding(0)
        .width(width)
        .height(Length::Fill)
        .on_press(message)
        .style(move |_, status| button::Style {
            background: if chosen {
                Some(raised.into())
            } else {
                controls::lights(status).then(|| lit.into())
            },
            border: crate::style::round(8),
            ..Default::default()
        })
        .into()
}

/// What a card shows.
struct Shown<'a> {
    title: &'a str,
    picture: Option<&'a Handle>,
    icon: Option<&'a super::share::ProgramIcon>,
    /// It gives no picture until it's back, which sharing it does.
    minimized: bool,
    glyph: Icon,
}

/// A source: its picture, on which the pointer brings up a button, over its
/// icon and its name. A click shares a window or a screen at once; a device
/// is chosen first, as in Discord's client.
fn source_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    share: &'a Share,
    at: usize,
    shown: Shown<'a>,
    width: f32,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let height = picture_height(width);
    let device = share.tab == Tab::Devices;
    let chosen = device && share.pick == Some(at);
    let over = share.over == Some(at);
    // Its last picture, if it's minimized, would say it still shows that.
    let taken = shown.picture.filter(|_| !shown.minimized);
    let picture: Element<'a, Message> = match taken {
        Some(handle) => image(handle.clone())
            .width(width)
            .height(height)
            .content_fit(iced::ContentFit::Contain)
            .into(),
        None => {
            let mark: Element<'a, Message> = match shown.icon {
                Some(icon) => image(icon.large.clone()).width(48).height(48).into(),
                None => ctx.look.glyph(shown.glyph, 48, theme.faint).into(),
            };
            container(mark).center(Length::Fill).into()
        }
    };
    let ground = if taken.is_some() || shown.minimized {
        Color::BLACK
    } else {
        well(theme)
    };
    let mut layers = stack![
        container(picture)
            .width(width)
            .height(height)
            .clip(true)
            .style(move |_| crate::style::rounded(ground, 8))
    ];
    if over {
        let words = if device {
            tr("Select")
        } else {
            tr("Share your screen")
        };
        let face = container(text(words).size(14).font(MEDIUM).color(Color::BLACK))
            .padding([0, 24])
            .center_y(42)
            .style(|_| crate::style::rounded(Color::WHITE, 8));
        layers = layers.push(container(face).center(Length::Fill).style(|_| {
            crate::style::rounded(
                Color {
                    a: 0.7,
                    ..Color::BLACK
                },
                8,
            )
        }));
    }
    let ring = if chosen {
        Some(theme.accent)
    } else {
        over.then(|| lifted(theme, 0.14))
    };
    if let Some(ring) = ring {
        layers = layers.push(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    border: Border {
                        color: ring,
                        width: 2.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    let icon: Element<'a, Message> = match shown.icon {
        Some(icon) => image(icon.small.clone()).width(16).height(16).into(),
        None => ctx.look.glyph(shown.glyph, 16, theme.secondary).into(),
    };
    let name = row![
        icon,
        container(elide(shown.title).size(14).font(MEDIUM).color(theme.text)).width(Length::Fill),
    ]
    .extend(
        shown
            .minimized
            .then(|| text(tr("Minimized")).size(13).color(theme.muted).into()),
    )
    .spacing(8)
    .align_y(Alignment::Center);
    let press = if device {
        ShareEvent::Choose(at)
    } else {
        ShareEvent::Pick(at)
    };
    let card = mouse_area(
        button(column![layers, name].spacing(8))
            .padding(0)
            .width(width)
            .on_press(send(press))
            .style(|_, _| button::Style::default()),
    )
    .on_enter(send(ShareEvent::Over(at, true)))
    .on_exit(send(ShareEvent::Over(at, false)));
    match share.sources.get(at) {
        Some(Source::Window(window)) if shown.minimized => {
            crate::widgets::Mark::new(card, &share.board, *window).into()
        }
        _ => card.into(),
    }
}

/// The stream's quality in words, SD and HD, and the gear; with a device
/// chosen, the button that shares it.
fn foot<'a>(ctx: crate::ctx::Ctx<'a>, share: &'a Share) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let title = if share.switching {
        tr("Change Stream")
    } else if share.games {
        tr("Games")
    } else {
        tr("Custom settings")
    };
    let mut facts: Vec<String> = Vec::new();
    if !share.switching {
        facts.push(share.value(Setting::Resolution).into_owned());
        facts.push(share.value(Setting::FrameRate).into_owned());
    }
    // The sound only where it isn't everything's.
    if share.switching || share.audio != StreamAudio::All {
        facts.push(share.value(Setting::Audio).into_owned());
    }
    let words = column![
        text(title).size(16).font(BOLD).color(theme.text),
        elide(facts.join("  ·  ")).size(13).color(theme.muted),
    ]
    .spacing(2)
    .width(Length::Fill);
    let mut foot = row![words].spacing(8).align_y(Alignment::Center);
    if !share.switching {
        let height = share.resolution().bounds().1;
        let mut sizes = row![].spacing(0);
        for (label, resolution, chosen) in [
            ("SD", Resolution::P720, height <= 720),
            ("HD", Resolution::P1080, height > 720),
        ] {
            let ink = if chosen { theme.text } else { theme.secondary };
            sizes = sizes.push(choice(
                theme,
                text(label).size(14).font(MEDIUM).color(ink).into(),
                chosen,
                Length::Fixed(52.0),
                send(ShareEvent::Resolution(resolution)),
            ));
        }
        foot = foot.push(well_of(theme, sizes.into(), Length::Shrink));
    }
    if share.tab == Tab::Devices {
        foot = foot.push(
            controls::action(
                theme,
                tr("Go Live"),
                controls::Kind::Primary,
                share.pick.map(|_| send(ShareEvent::Go)),
            )
            .height(BAR),
        );
    }
    let (rest, lit) = (lifted(theme, 0.04), lifted(theme, 0.08));
    let gear = button(
        ctx.look
            .glyph(Icon::Settings, 20, theme.text)
            .boxed(Length::Fill),
    )
    .padding(0)
    .width(BAR)
    .height(BAR)
    .on_press(send(ShareEvent::Gear))
    .style(move |_, status| button::Style {
        background: Some(if controls::lights(status) { lit } else { rest }.into()),
        border: crate::style::round(8),
        ..Default::default()
    });
    foot.push(ctx.spot(gear)).into()
}

/// The gear's menu, over the gear: the games' preset or the person's own
/// quality, that quality's parts, and the stream's sound.
pub(super) fn open_gear(app: &mut App) -> Task<Message> {
    let Some(share) = &app.call.share else {
        return Task::none();
    };
    let gpu = app.layout.voice.gpu_encoding.unwrap_or(true);
    let rows = gear_rows(share, gpu);
    let spot = app.call.spot.get();
    let at = iced::Point::new(spot.x + spot.width - GEAR_WIDTH, spot.y);
    app.win.menu = Some(
        crate::menus::Menu::new(at, rows)
            .width(GEAR_WIDTH)
            .anchor(crate::widgets::Anchor::Bottom),
    );
    operation::focus(NOBODY)
}

fn gear_rows(share: &Share, gpu: bool) -> Vec<crate::menus::MenuRow> {
    use crate::menus::{MenuAct, MenuRow, ShareChoice};
    let plain = |choice, label: std::borrow::Cow<'static, str>| {
        MenuRow::plain(MenuAct::Share(choice), label)
    };
    let mut rows = Vec::new();
    if !share.switching {
        rows.push(MenuRow {
            disabled: true,
            ..MenuRow::plain(MenuAct::Event, tr("Stream mode"))
        });
        rows.push(MenuRow {
            check: Check::Radio(share.games),
            subtitle: Some(tr("Smoother video (720p, 60 FPS)").into()),
            ..plain(ShareChoice::Games(true), tr("Games").into())
        });
        rows.push(MenuRow {
            check: Check::Radio(!share.games),
            ..plain(ShareChoice::Games(false), tr("Custom settings").into())
        });
        let resolutions = RESOLUTIONS
            .iter()
            .map(|&(resolution, _)| MenuRow {
                check: Check::Radio(resolution == share.resolution()),
                disabled: !share.supports(resolution),
                ..plain(
                    ShareChoice::Resolution(resolution),
                    share.resolution_label(resolution),
                )
            })
            .collect();
        rows.push(MenuRow {
            separated: true,
            submenu: resolutions,
            ..MenuRow::plain(MenuAct::Event, tr("Resolution"))
        });
        let rates = StreamQuality::FRAME_RATES
            .iter()
            .map(|&fps| MenuRow {
                check: Check::Radio(fps == share.quality.fps),
                ..plain(
                    ShareChoice::Fps(fps),
                    i18n::fill(tr("{} fps"), &[&fps]).into(),
                )
            })
            .collect();
        rows.push(MenuRow {
            submenu: rates,
            ..MenuRow::plain(MenuAct::Event, tr("Frame rate"))
        });
    }
    rows.push(MenuRow {
        separated: !share.switching,
        check: Check::Box(share.audio == StreamAudio::Off),
        ..plain(ShareChoice::Silent, tr("Mute stream audio").into())
    });
    let sounds = share
        .audio_options
        .iter()
        .filter(|(audio, _)| *audio != StreamAudio::Off)
        .map(|(audio, title)| MenuRow {
            check: Check::Radio(*audio == share.audio),
            ..plain(ShareChoice::Audio(audio.clone()), title.clone().into())
        })
        .collect();
    rows.push(MenuRow {
        subtitle: Some(share.value(Setting::Audio).into_owned().into()),
        submenu: sounds,
        ..MenuRow::plain(MenuAct::Event, tr("Audio"))
    });
    if !share.switching {
        let (hint, on) = if gpu {
            (
                tr("Quality preset for the GPU encoder"),
                share.quality.gpu_high_quality,
            )
        } else {
            (tr("Sharper, at twice the CPU"), share.quality.high_quality)
        };
        rows.push(MenuRow {
            check: Check::Box(on),
            subtitle: Some(hint.into()),
            ..plain(ShareChoice::HighQuality, tr("Higher quality").into())
        });
    }
    rows
}
