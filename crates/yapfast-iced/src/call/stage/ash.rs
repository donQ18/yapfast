//! The call as Discord's own client shows it, for Discord Ceniza: on black,
//! each person on their picture's colour, the controls in two rounded groups
//! with Leave beside them, and an empty voice channel over a glow. The other
//! themes keep Yapfast's call, and share the invitation beside someone alone.

use std::sync::OnceLock;

use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Rectangle, Size,
    advanced::image::Handle,
    widget::{button, column, container, image, row, stack, text},
};
use yapfast_core::{
    i18n::tr,
    voice::{self, CameraPhase},
};

use super::{CONTROLS_HEIGHT, Slot, can_share, layout, voice_here};
use crate::{
    app::{App, Message},
    call::{Event, Popup, voice_ready},
    controls,
    pictures::Icon,
    style::fill,
    theme::mix,
};

/// A group of controls and its edge.
const GROUP: u32 = 0x12_1214;
const EDGE: u32 = 0x1e_1e21;
const SIDE: f32 = 48.0;
const RADIUS: f32 = 10.0;
const GLYPH: u32 = 20;

/// Whether the call is drawn as Discord's.
pub(super) fn on(app: &App) -> bool {
    app.theme.ash && !app.theme.packaged()
}

/// The controls under the call.
pub(super) fn call_controls(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let ctx = app.ctx();
    let voice = &app.client.state().voice;
    let ready = voice_ready(voice);
    let when = |event: Event| ready.then_some(Message::Call(event));
    let tool = |icon, label: &'static str, ink: Color, width: f32, message: Option<Message>| {
        let glyph = if width < SIDE { 14 } else { GLYPH };
        let lit = theme.raised;
        let face = button(ctx.look.glyph(icon, glyph, ink).boxed(Length::Fill))
            .width(width)
            .height(SIDE)
            .padding(0)
            .on_press_maybe(message)
            .style(move |_, status| button::Style {
                background: controls::lights(status).then(|| lit.into()),
                border: crate::style::round(RADIUS as u32),
                ..Default::default()
            });
        let tip = controls::tip(theme, label);
        iced::widget::tooltip(face, tip, iced::widget::tooltip::Position::Top).gap(6)
    };
    let caret = |label, popup| {
        ctx.spot(tool(
            Icon::ChevronDown,
            label,
            theme.secondary,
            26.0,
            when(Event::Open(popup)),
        ))
    };
    let blocked = voice.speaking_blocked();
    let silent = voice.muted || blocked;
    let mut devices = row![
        tool(
            if silent { Icon::MicOff } else { Icon::Mic },
            if blocked {
                tr("Speaking is restricted in this channel")
            } else if voice.muted {
                tr("Unmute")
            } else {
                tr("Mute")
            },
            if silent { theme.danger } else { theme.text },
            SIDE,
            when(Event::Mute).filter(|_| !blocked),
        ),
        caret(tr("Input options"), Popup::Input),
    ];
    if voice.can_film {
        let filming = voice.camera_phase != CameraPhase::Off;
        devices = devices
            .push(tool(
                if filming { Icon::Video } else { Icon::VideoOff },
                if voice.camera_phase == CameraPhase::Starting {
                    tr("Starting camera...")
                } else if filming {
                    tr("Turn off camera")
                } else {
                    tr("Turn on camera")
                },
                if filming { theme.live_text } else { theme.text },
                SIDE,
                when(Event::Camera),
            ))
            .push(caret(tr("Camera options"), Popup::Camera));
    }

    let mut more = row![];
    let sharing = voice.sharing.is_some();
    if can_share(ctx) || sharing {
        more = more.push(ctx.spot(tool(
            Icon::ScreenShare,
            if sharing {
                tr("Stream Settings")
            } else {
                tr("Share your screen")
            },
            if sharing { theme.live_text } else { theme.text },
            SIDE,
            when(if sharing {
                Event::StreamSettings
            } else {
                Event::Open(Popup::Share)
            }),
        )));
    }
    if voice.soundboard.is_some() {
        more = more.push(
            ctx.popup_on_right_click(
                tool(
                    Icon::Soundboard,
                    tr("Open Soundboard"),
                    theme.text,
                    SIDE,
                    when(Event::Open(Popup::Soundboard)),
                )
                .into(),
                Popup::SoundboardVolume,
            ),
        );
    }
    more = more.push(ctx.spot(tool(
        Icon::Ellipsis,
        tr("More Options"),
        theme.text,
        SIDE,
        when(Event::Open(Popup::MoreOptions)),
    )));

    let leaving = voice.phase == voice::Phase::Leaving;
    let faded = |colour| crate::style::faded(colour, if leaving { 0.5 } else { 1.0 });
    let leave = button(
        ctx.look
            .glyph(Icon::PhoneOff, GLYPH + 2, theme.on_danger)
            .boxed(Length::Fill),
    )
    .width(66)
    .height(SIDE + 2.0)
    .padding(0)
    .on_press_maybe((!leaving).then_some(Message::Call(Event::Leave)))
    .style(controls::lit_style(
        Some(faded(theme.danger)),
        faded(theme.danger_hover),
        RADIUS,
    ));
    let leave = iced::widget::tooltip(
        leave,
        controls::tip(theme, tr("Leave voice")),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6);
    let mut line = row![group(devices), group(more)]
        .spacing(12)
        .align_y(Alignment::Center);
    #[cfg(feature = "plugins")]
    if let Some(plugins) = crate::plugin_slots::buttons(
        ctx,
        yapfast_core::plugins::slots::Slot::CallActions,
        voice.room.as_deref().unwrap_or_default(),
    ) {
        line = line.push(plugins);
    }
    line = line.push(leave);
    container(line)
        .padding(Padding {
            top: 8.0,
            bottom: 16.0,
            left: 16.0,
            right: 16.0,
        })
        .center_x(Length::Fill)
        .height(CONTROLS_HEIGHT)
        .into()
}

/// Controls side by side in one of the two rounded boxes.
fn group<'a>(tools: iced::widget::Row<'a, Message>) -> Element<'a, Message> {
    container(tools.align_y(Alignment::Center))
        .padding(1)
        .style(|_| container::Style {
            background: Some(rgb_of(GROUP).into()),
            border: Border {
                color: rgb_of(EDGE),
                width: 1.0,
                radius: RADIUS.into(),
            },
            ..Default::default()
        })
        .into()
}

fn rgb_of(colour: u32) -> Color {
    crate::style::hex(colour)
}

/// Whether the one tile on the stage has an invitation beside it: this
/// account alone in a server's voice channel, with nothing large.
pub(super) fn invites(app: &App, slots: &[Slot], focused: Option<usize>, full: bool) -> bool {
    alone(app) && matches!(slots, [Slot::Person(_)]) && focused.is_none() && !full
}

/// Whether this account is alone in the server's voice channel shown, where
/// the invitation says so.
pub(super) fn alone(app: &App) -> bool {
    !app.theme.packaged()
        && voice_here(app)
        && app.client.state().voice.participants.len() == 1
        && app
            .client
            .state()
            .selected_room()
            .is_some_and(|room| !room.direct)
}

/// Where the tile and the invitation go on a stage of `size`, half each.
pub(super) fn halves(size: Size) -> [Rectangle; 2] {
    let (tiles, _) = layout::tiles(2, None, size, false, false, f32::INFINITY);
    [tiles[0], tiles[1]]
}

/// The invitation beside someone alone in a voice channel.
pub(super) fn invitation<'a>(app: &'a App, size: Size) -> Element<'a, Message> {
    let theme = &app.theme;
    let ink = theme.text;
    let discords = on(app);
    // Black under a purple light as Discord's, or the other themes' tile.
    let (ground, lit, line, mark) = if discords {
        (
            rgb_of(GROUP),
            theme.raised,
            rgb_of(0x2a_2a2e),
            rgb_of(0x8f_6cd9),
        )
    } else {
        (theme.wash(0.06), theme.wash(0.12), theme.line, theme.accent)
    };
    let tile = theme.raised;
    let invite = button(
        row![
            app.look().glyph(Icon::UserPlus, 18, ink),
            text(tr("Invite to Voice")).size(15).color(ink),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([10, 16])
    .on_press(Message::Call(Event::InviteToVoice))
    .style(move |_, status| button::Style {
        background: Some(
            if controls::lights(status) {
                lit
            } else {
                ground
            }
            .into(),
        ),
        border: Border {
            color: line,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    });
    let words = column![
        app.look().glyph(Icon::Volume, 44, mark),
        text(tr("You're here alone. Invite someone to talk."))
            .size(15)
            .color(theme.secondary)
            .align_x(Alignment::Center),
        invite,
    ]
    .spacing(16)
    .align_x(Alignment::Center);
    container(words)
        .center_x(size.width)
        .center_y(size.height)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(if !discords {
                tile.into()
            } else {
                Background::Gradient(
                    iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                        .add_stop(0.0, rgb_of(0x2a_0c33))
                        .add_stop(0.55, Color::BLACK)
                        .into(),
                )
            }),
            border: crate::style::round(8),
            ..Default::default()
        })
        .into()
}

/// What someone without a camera sits on: their picture's own colour, as
/// dark as Discord's; the plain tile's while it loads.
pub(super) fn ground(app: &App, avatar: Option<&str>) -> Option<Color> {
    let url = avatar.filter(|_| on(app))?;
    if let Some(known) = app.call.grounds.borrow().get(url) {
        return Some(*known);
    }
    let picture = app.client.state().pictures.get(url)?;
    let order = crate::pictures::byte_order(picture);
    let colour = yapfast_core::dominant_colour::dominant(&picture.rgba, order)?;
    let ground = dark(rgb_of(colour & 0xff_ffff));
    let mut grounds = app.call.grounds.borrow_mut();
    if grounds.len() > 200 {
        grounds.clear();
    }
    grounds.insert(url.to_owned(), ground);
    Some(ground)
}

/// `colour` as a tile's ground: its hue, at the darkness Discord gives all.
fn dark(colour: Color) -> Color {
    let grey = 0.2126 * colour.r + 0.7152 * colour.g + 0.0722 * colour.b;
    let soft = mix(colour, Color::from_rgb(grey, grey, grey), 0.55);
    let scale = 0.14 / grey.max(0.05);
    let part = |value: f32| (value * scale).min(0.3);
    Color::from_rgb(part(soft.r), part(soft.g), part(soft.b))
}

/// The glow under a voice channel this account isn't in, small and drawn
/// over the whole stage: from blue at the foot's middle through purple and
/// navy to black at the top.
fn glow() -> Handle {
    static GLOW: OnceLock<Handle> = OnceLock::new();
    GLOW.get_or_init(|| {
        const WIDTH: u32 = 480;
        const HEIGHT: u32 = 300;
        // How far from the foot's middle, in heights, and the colour there.
        const STOPS: [(f32, u32); 10] = [
            (0.0, 0x65_54cc),
            (0.09, 0x68_4bb9),
            (0.17, 0x66_41a4),
            (0.26, 0x5f_368e),
            (0.34, 0x50_2b7a),
            (0.42, 0x3b_226c),
            (0.54, 0x24_1a5c),
            (0.66, 0x1a_1751),
            (0.82, 0x0a_091f),
            (0.95, 0x00_0000),
        ];
        let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let down = 1.0 - (y as f32 + 0.5) / HEIGHT as f32;
                let across = ((x as f32 + 0.5) / WIDTH as f32 - 0.5) * 1.1;
                let far = (down * down + across * across).sqrt();
                let next = STOPS.iter().position(|(at, _)| *at > far);
                let colour = match next {
                    None => Color::BLACK,
                    Some(0) => rgb_of(STOPS[0].1),
                    Some(next) => {
                        let ((from, before), (to, after)) = (STOPS[next - 1], STOPS[next]);
                        mix(rgb_of(before), rgb_of(after), (to - far) / (to - from))
                    }
                };
                pixels.extend(colour.into_rgba8());
            }
        }
        crate::paint::to_native(&mut pixels);
        Handle::from_rgba(WIDTH, HEIGHT, pixels)
    })
    .clone()
}

/// A voice channel this account isn't in: its name, who's there and a way
/// to join, over the glow.
pub(super) fn join_view<'a>(
    app: &'a App,
    name: Element<'a, Message>,
    words: String,
    warning: Option<Element<'a, Message>>,
    label: &'static str,
    join: Option<Message>,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let enter = button(
        text(label)
            .size(16)
            .font(crate::fonts::MEDIUM)
            .color(Color::BLACK),
    )
    .padding([10, 17])
    .on_press_maybe(join)
    .style(|_, status| button::Style {
        background: Some(
            if controls::lights(status) {
                rgb_of(0xe3_e3e6)
            } else {
                Color::WHITE
            }
            .into(),
        ),
        border: crate::style::round(8),
        ..Default::default()
    });
    let panel = column![
        name,
        text(words)
            .size(13)
            .color(theme.text)
            .align_x(Alignment::Center),
    ]
    .push(warning)
    .push(container(enter).padding(Padding::ZERO.top(12)))
    .spacing(10)
    .padding(32)
    .align_x(Alignment::Center);
    let glow = image(glow())
        .width(Length::Fill)
        .height(Length::Fill)
        .content_fit(iced::ContentFit::Fill)
        .filter_method(iced::advanced::image::FilterMethod::Linear);
    stack![glow, container(panel).center(Length::Fill)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// The conversation's header, on the call's black.
pub(super) fn header<'a>(app: &'a App, header: Element<'a, Message>) -> Element<'a, Message> {
    let stage = app.theme.stage;
    container(header)
        .width(Length::Fill)
        .style(move |_| fill(stage))
        .into()
}
