//! The card over someone live in a voice channel's list, as Discord's client
//! shows it: the latest picture of their stream, which their client sends
//! every few minutes, their name and Watch stream. The pointer resting on
//! their row opens it beside the list; it stays while the pointer is on the
//! row or on the card. Theme packages keep their rows as they are.

use std::time::Duration;

use iced::{
    Alignment, Element, Length, Padding, Rectangle, Size, Task,
    widget::{column, container, mouse_area, opaque, row, stack, text},
};
use yapfast_core::{application::Action, chat::VoicePerson, i18n::tr};

use crate::{
    app::{App, Message},
    controls::{self, Kind, placed},
    ctx::Ctx,
    elide::elide,
    fonts::SEMIBOLD,
    pictures::Icon,
    privacy::Detail,
    style::{raised_shadow, rounded},
    widgets::Pic,
};

/// How long the pointer rests on a row before its card opens, so going down
/// the list asks Discord for nothing.
const SETTLE: Duration = Duration::from_millis(300);
/// How long on another's row while a card shows, which the other takes the
/// place of before it would close.
const SWITCH: Duration = Duration::from_millis(100);
/// How long the card stays once the pointer left, to get from the row to it.
const GRACE: Duration = Duration::from_millis(250);
/// The picture, half of what Discord's clients send, and the card round it.
const PICTURE: (u32, u32) = (272, 153);
const PADDING: f32 = 8.0;
const RADIUS: f32 = 8.0;
/// The card's height, near enough to keep it in the window.
const HEIGHT: f32 = 153.0 + 24.0 + 36.0 + 4.0 * PADDING;
/// From the row, and from the window's edges.
const GAP: f32 = 8.0;

/// Someone live, by their channel's room and their id, and where in the
/// window their row is.
#[derive(Clone, Debug)]
struct Live {
    room: String,
    user: String,
    row: Rectangle,
}

impl Live {
    fn id(&self) -> String {
        row_id(&self.room, &self.user)
    }
}

/// What the card keeps in the window.
#[derive(Default)]
pub struct Hovering {
    /// The row under the pointer.
    row: Option<Live>,
    /// Which of the rows the pointer came to it is, so that one's wait
    /// doesn't open another's card.
    turn: u64,
    open: Option<Live>,
    /// The pointer is on the card.
    over: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The pointer came onto the row of someone live, which is there.
    Row(String, String, Rectangle),
    /// It rested there.
    Due(u64),
    /// It came onto the card, or left it.
    Over(bool),
    /// It had time to get from the one to the other.
    Left,
    Watch,
}

/// A person's row in the list, as [`crate::sidebar::Event::Point`] names it.
pub fn row_id(room: &str, user: &str) -> String {
    format!("person:{room}:{user}")
}

/// A theme package's rows stay as its author drew them.
pub fn on(theme: &crate::theme::Theme) -> bool {
    !theme.packaged()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Row(room, user, row) => {
            let card = &mut app.stream_card;
            card.turn += 1;
            let live = Live { room, user, row };
            // Back from the card onto its own row.
            let back = (card.open.as_ref()).is_some_and(|open| open.id() == live.id());
            card.row = Some(live);
            if back {
                return Task::none();
            }
            let wait = if card.open.is_some() { SWITCH } else { SETTLE };
            crate::after(wait, Message::StreamCard(Event::Due(card.turn)))
        }
        Event::Due(turn) => {
            if turn != app.stream_card.turn || app.win.menu.is_some() || !app.shell.focused {
                return Task::none();
            }
            let Some(live) = app.stream_card.row.clone() else {
                return Task::none();
            };
            let asked = (live.room.clone(), live.user.clone());
            app.stream_card.open = Some(live);
            app.stream_card.over = false;
            // Another's picture goes as this one's is asked for.
            app.client.dispatch(Action::StreamPicture(Some(asked)));
            app.sync()
        }
        Event::Over(over) => {
            app.stream_card.over = over;
            if over { Task::none() } else { leaving() }
        }
        Event::Left => {
            let card = &app.stream_card;
            let on_row = card
                .row
                .as_ref()
                .zip(card.open.as_ref())
                .is_some_and(|(row, open)| row.id() == open.id());
            if card.over || on_row {
                return Task::none();
            }
            // The row of another, where the pointer may be by now, goes on
            // waiting for its own card.
            if hide(app) { app.sync() } else { Task::none() }
        }
        Event::Watch => {
            let Some(live) = app.stream_card.open.clone() else {
                return Task::none();
            };
            crate::call::update(app, crate::call::Event::ShowPerson(live.room, live.user))
        }
    }
}

fn leaving() -> Task<Message> {
    crate::after(GRACE, Message::StreamCard(Event::Left))
}

/// The row under the pointer changed: one left closes its card, unless the
/// pointer gets to the card in time.
pub fn follow(app: &mut App) -> Task<Message> {
    let pointed = app.pointed.side.as_deref();
    let card = &app.stream_card;
    if (card.row.as_ref()).is_none_or(|row| pointed == Some(row.id().as_str())) {
        return Task::none();
    }
    app.stream_card.row = None;
    app.stream_card.turn += 1;
    if app.stream_card.open.is_some() {
        leaving()
    } else {
        Task::none()
    }
}

/// Closes the card, and the wait of one about to open: their row was
/// clicked, or taken to another channel.
pub fn close(app: &mut App) -> Task<Message> {
    if reset(app) { app.sync() } else { Task::none() }
}

/// [`close`], for who has the window follow the core after. Whether a card
/// was open.
pub fn reset(app: &mut App) -> bool {
    app.stream_card.turn += 1;
    app.stream_card.row = None;
    hide(app)
}

/// Closes the card and lets go of its picture. Whether one was open.
fn hide(app: &mut App) -> bool {
    app.stream_card.over = false;
    let open = app.stream_card.open.take().is_some();
    if open {
        app.client.dispatch(Action::StreamPicture(None));
    }
    open
}

/// Who the card is of, while they're there and live.
fn person<'a>(ctx: Ctx<'a>, live: &Live) -> Option<&'a VoicePerson> {
    let room = ctx.state.rooms.iter().find(|room| room.id == live.room)?;
    room.people
        .iter()
        .find(|person| person.id == live.user && person.streaming && !person.elsewhere)
}

pub fn view<'a>(app: &'a App, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let live = app.stream_card.open.as_ref()?;
    let person = person(ctx, live)?;
    let theme = ctx.look.theme;
    let name = ctx.layout.display_name(ctx.state, &person.id, &person.name);
    let face = row![
        ctx.avatar(person.avatar.as_deref(), &person.name, 24.0, 12.0, 1.0),
        container(ctx.cover(
            Detail::DisplayNames,
            elide(name).size(15).font(SEMIBOLD).color(theme.text),
        ))
        .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let watch = controls::action(
        theme,
        tr("Watch stream"),
        Kind::Primary,
        Some(Message::StreamCard(Event::Watch)),
    )
    .wide(36.0);
    let width = PICTURE.0 as f32 + 2.0 * PADDING;
    let (ground, edge) = (theme.raised, theme.edge);
    let card = container(column![picture(ctx, live), face, watch].spacing(PADDING))
        .padding(PADDING)
        .width(width)
        .style(move |_| container::Style {
            shadow: raised_shadow(),
            ..rounded(ground, RADIUS)
        });
    let card = mouse_area(opaque(controls::edged(card, edge, RADIUS)))
        .on_enter(Message::StreamCard(Event::Over(true)))
        .on_exit(Message::StreamCard(Event::Over(false)));
    // Beside the row, on the side with room for it, level with it.
    let window = ctx.look.window;
    let right = live.row.x + live.row.width + GAP;
    let left = if right + width + GAP <= window.width {
        right
    } else {
        (live.row.x - width - GAP).max(GAP)
    };
    let top =
        (live.row.center_y() - HEIGHT / 2.0).clamp(GAP, (window.height - HEIGHT - GAP).max(GAP));
    Some(placed(card, left, top))
}

/// The stream's latest picture under its LIVE mark, or a word in its place
/// while there's none.
fn picture<'a>(ctx: Ctx<'a>, live: &Live) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (width, height) = PICTURE;
    let size = Size::new(width as f32, height as f32);
    let shown = (ctx.state.stream_picture.as_ref())
        .filter(|shown| shown.room == live.room && shown.user == live.user)
        .and_then(|shown| shown.picture.as_ref());
    let drawn: Element<'a, Message> = match shown {
        Some(Some(picture)) if let Some(handle) = ctx.fit(picture, width, height, true) => {
            Pic::new(handle, size).radius(4.0).into()
        }
        shown => {
            let words = if shown.is_some() {
                tr("No preview yet.")
            } else {
                tr("Loading...")
            };
            let ground = crate::call::popups::share_panel::well(theme);
            container(
                column![
                    ctx.look.glyph(Icon::Monitor, 32, theme.muted),
                    text(words).size(13).color(theme.muted),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .center_x(size.width)
            .center_y(size.height)
            .style(move |_| rounded(ground, 4))
            .into()
        }
    };
    stack![
        drawn,
        container(controls::live_pill(theme, None::<Message>)).padding(Padding::new(8.0)),
    ]
    .into()
}
