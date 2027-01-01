//! The call's soundboard as Discord's own client shows it, in the theme's
//! colours: a search with the volume beside it, a column with each server's
//! icon down the left, and the sounds three to a row under headings that
//! fold. The pointer on a sound brings up Play over it, with Preview and the
//! favourites' star at its sides. A theme package keeps Yapfast's.

use std::collections::HashSet;

use iced::{
    Alignment, Color, Element, Length, Padding, Size, Task,
    widget::{
        Id, Space, button, column, container, mouse_area, operation, row, stack, text, text_input,
    },
};
use yapfast_core::{
    application::{Action, Application},
    chat::SettingsSection,
    i18n::{self, tr},
    voice::{SoundChoice, SoundGroup, State},
};

use super::share_panel::{lifted, well};
use crate::{
    app::{App, Message},
    call::Event,
    controls,
    ctx::Ctx,
    elide::elide,
    fonts::{BOLD, MEDIUM},
    pictures::{Icon, initials},
    theme::mix,
    widgets::{Pic, name_line, scroll_view},
};

/// The panel, as Discord's client draws it at 100%.
pub(super) const WIDTH: f32 = 530.0;
const HEIGHT: f32 = 415.0;
const HEAD: f32 = 60.0;
const VOLUME: f32 = 44.0;
const RAIL: f32 = 48.0;
/// The sounds' sides, three across, and what's between them.
const SIDE: f32 = 8.0;
const GAP: f32 = 8.0;
const COLUMNS: usize = 3;
const CELL: f32 = 40.0;
/// A group's heading, with the room above it.
const HEADING: f32 = 40.0;
const LIST: &str = "soundboard-sounds";
const SEARCH: &str = "soundboard-search";

/// What the panel keeps: the folded groups while Yapfast runs, the rest
/// until it closes.
#[derive(Default)]
pub struct Board {
    query: String,
    /// The sound the pointer is on, by its group and its place there.
    over: Option<(usize, usize)>,
    /// The groups folded, by [`key`].
    folded: HashSet<String>,
    /// The volume's slider shows under the search.
    volume: bool,
}

impl Board {
    /// The panel closes.
    pub(super) fn close(&mut self) {
        self.query.clear();
        self.over = None;
        self.volume = false;
    }
}

#[derive(Clone, Debug)]
pub enum BoardEvent {
    Search(String),
    /// The pointer onto a sound, or off it.
    Over(usize, usize, bool),
    Fold(String),
    /// To a group, from its icon in the column.
    Jump(usize),
    Volume,
    /// Add Sound: the server's settings, at its soundboard.
    Add(String),
}

fn send(event: BoardEvent) -> Message {
    Message::Call(Event::Board(event))
}

/// A group as the panel shows it.
struct Shown<'a> {
    key: &'a str,
    name: &'a str,
    /// Its server, in Yapfast's id.
    server: Option<String>,
    sounds: Vec<&'a SoundChoice>,
    /// Ends with Add Sound.
    add: bool,
}

impl Shown<'_> {
    fn rows(&self) -> usize {
        (self.sounds.len() + usize::from(self.add)).div_ceil(COLUMNS)
    }

    fn height(&self, folded: bool) -> f32 {
        HEADING
            + if folded {
                0.0
            } else {
                self.rows() as f32 * (CELL + GAP)
            }
    }
}

/// What a group is kept folded by: its server, or its name.
fn key(group: &SoundGroup) -> &str {
    group.server.as_deref().unwrap_or(&group.name)
}

/// The call's server, in Yapfast's id, if this account may add a sound
/// there.
fn adds(app: &Application, voice: &State) -> Option<String> {
    let (guild, _) = yapfast_core::discord::parse_room(voice.room.as_deref()?)?;
    let server = yapfast_core::discord::server_id(guild);
    app.settings_sections(&server)
        .contains(&SettingsSection::Soundboard)
        .then_some(server)
}

/// The groups to show: those with a sound the search finds, and the call's
/// server even without one where this account may add it.
fn groups<'a>(app: &'a Application, voice: &'a State, query: &str) -> Vec<Shown<'a>> {
    let query = query.trim().to_lowercase();
    let adds = adds(app, voice);
    let mut shown: Vec<Shown<'a>> = voice
        .soundboard
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|group| {
            let server = group
                .server
                .as_deref()
                .map(yapfast_core::discord::server_id);
            Shown {
                key: key(group),
                name: match group.server {
                    Some(_) => &group.name,
                    None if group.name == "Favorites" => tr("Favorites"),
                    None => tr("Discord Sounds"),
                },
                sounds: (group.sounds.iter())
                    .filter(|sound| query.is_empty() || sound.name.to_lowercase().contains(&query))
                    .collect(),
                add: query.is_empty() && server.is_some() && server == adds,
                server,
            }
        })
        .collect();
    if query.is_empty()
        && !shown.is_empty()
        && !shown.iter().any(|group| group.add)
        && let Some(server) = adds
        && let Some(own) = app.state.servers.iter().find(|own| own.id == server)
    {
        // After the favourites, as the server's sounds would be.
        let at = usize::from(shown[0].key == "Favorites");
        shown.insert(
            at,
            Shown {
                key: yapfast_core::discord::parse_server(&own.id).unwrap_or(&own.id),
                name: &own.name,
                server: Some(server),
                sounds: Vec::new(),
                add: true,
            },
        );
    }
    if !query.is_empty() {
        // A favourite would show twice: here with its own group's.
        shown.retain(|group| group.key != "Favorites" && !group.sounds.is_empty());
    }
    shown
}

pub(super) fn update(app: &mut App, event: BoardEvent) -> Task<Message> {
    let board = &mut app.call.board;
    match event {
        BoardEvent::Search(query) => {
            board.query = query;
            board.over = None;
            return operation::scroll_to(
                Id::new(LIST),
                operation::AbsoluteOffset { x: 0.0, y: 0.0 },
            );
        }
        BoardEvent::Over(group, sound, true) => board.over = Some((group, sound)),
        BoardEvent::Over(group, sound, false) => {
            // The next sound may have been entered before this one is left.
            board.over = board.over.filter(|over| *over != (group, sound));
        }
        BoardEvent::Fold(key) => {
            if !board.folded.remove(&key) {
                board.folded.insert(key);
            }
        }
        BoardEvent::Jump(to) => {
            let client = &app.client.app;
            let shown = groups(client, &client.state.voice, &board.query);
            let searching = !board.query.is_empty();
            let folded = |group: &Shown<'_>| !searching && board.folded.contains(group.key);
            let top = (shown.iter().take(to))
                .map(|group| group.height(folded(group)))
                .sum();
            return operation::scroll_to(
                Id::new(LIST),
                operation::AbsoluteOffset { x: 0.0, y: top },
            );
        }
        BoardEvent::Volume => board.volume = !board.volume,
        BoardEvent::Add(server) => {
            super::close_popup(app);
            app.client.dispatch(Action::OpenServerSettings(server));
            app.client
                .dispatch(Action::ServerSettingsSection(SettingsSection::Soundboard));
            return app.sync();
        }
    }
    Task::none()
}

/// The pictures the panel shows besides the sounds' own: the servers' icons.
pub(super) fn icons(app: &App) -> Vec<String> {
    let client = &app.client.app;
    groups(client, &client.state.voice, "")
        .iter()
        .filter_map(|group| {
            let id = group.server.as_ref()?;
            let server = client
                .state
                .servers
                .iter()
                .find(|server| &server.id == id)?;
            server.icon.clone()
        })
        .collect()
}

/// The panel, saying in `note` why nothing plays, if nothing does.
pub(super) fn panel<'a>(ctx: Ctx<'a>, note: Option<&'static str>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let board = &ctx.call.board;
    let voice = &ctx.state.voice;
    let shown = groups(ctx.app, voice, &board.query);
    let searching = !board.query.trim().is_empty();
    let width = width(ctx);
    let height = HEIGHT.min(ctx.look.window.height - 120.0).max(220.0);

    let mut page = column![head(ctx)];
    if board.volume {
        page = page.push(
            container(super::device::call_soundboard_slider(ctx))
                .height(VOLUME)
                .padding([0, 12])
                .align_y(Alignment::Center),
        );
    }
    let rule = if theme.dark {
        mix(theme.raised, Color::BLACK, 0.8)
    } else {
        lifted(theme, 0.12)
    };
    page = page.push(
        container(Space::new())
            .width(Length::Fill)
            .height(1)
            .style(move |_| crate::style::fill(rule)),
    );
    if let Some(note) = note {
        page = page.push(
            container(text(note).size(13).color(theme.secondary)).padding(Padding {
                top: 8.0,
                right: 12.0,
                bottom: 6.0,
                left: 12.0,
            }),
        );
    }
    let body: Element<'a, Message> = if shown.is_empty() {
        let words = if searching {
            tr("No sounds match your search")
        } else {
            tr("Loading sounds...")
        };
        container(text(words).size(14).color(theme.secondary))
            .center(Length::Fill)
            .into()
    } else {
        let cell = ((width - RAIL - 2.0 * SIDE - 6.0 - GAP * 2.0) / COLUMNS as f32).floor();
        let mut list = column![].padding(Padding {
            right: SIDE + 6.0,
            left: SIDE,
            ..Padding::ZERO
        });
        for (at, group) in shown.iter().enumerate() {
            let folded = !searching && board.folded.contains(group.key);
            list = list.push(heading(ctx, group, folded));
            if folded {
                continue;
            }
            let mut cells: Vec<Element<'a, Message>> = (group.sounds.iter().enumerate())
                .map(|(place, sound)| sound_cell(ctx, sound, (at, place), cell, note.is_none()))
                .collect();
            if let Some(server) = group.server.clone().filter(|_| group.add) {
                cells.push(add_cell(ctx, server, cell));
            }
            let mut cells = cells.into_iter().peekable();
            while cells.peek().is_some() {
                let line = row(cells.by_ref().take(COLUMNS)).spacing(GAP);
                list = list.push(container(line).height(CELL + GAP));
            }
        }
        scroll_view(list)
            .id(Id::new(LIST))
            .height(Length::Fill)
            .style(crate::style::scrollbar(theme))
            .into()
    };
    page.push(row![rail(ctx, &shown), body].height(Length::Fill))
        .width(width)
        .height(height)
        .into()
}

pub(super) fn width(ctx: Ctx<'_>) -> f32 {
    WIDTH.min((ctx.look.window.width - 16.0).max(260.0))
}

/// The search, and the volume's button.
fn head(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let board = &ctx.call.board;
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let input = text_input(tr("Find the perfect sound"), &board.query)
        .id(Id::new(SEARCH))
        .size(15)
        .padding(0)
        .on_input(|typed| send(BoardEvent::Search(typed)))
        .style(move |_, _| text_input::Style {
            background: Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: ink,
            placeholder: hint,
            value: ink,
            selection,
        });
    let end: Element<'_, Message> = if board.query.is_empty() {
        ctx.look.glyph(Icon::Search, 18, theme.secondary).into()
    } else {
        let clear = send(BoardEvent::Search(String::new()));
        (ctx.look.icon_button(Icon::X, tr("Clear search"), clear))
            .size(24.0, 16)
            .below()
            .into()
    };
    let ground = well(theme);
    let line = theme.line;
    let field = container(row![input, end].spacing(8).align_y(Alignment::Center))
        .padding([0, 12])
        .height(CELL)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::outlined(ground, line, 8.0));
    let volume = (ctx.look)
        .icon_button(
            Icon::Volume,
            tr("Soundboard volume"),
            send(BoardEvent::Volume),
        )
        .size(32.0, 22)
        .below();
    container(row![field, volume].spacing(8).align_y(Alignment::Center))
        .height(HEAD)
        .padding(Padding {
            right: 10.0,
            left: 12.0,
            ..Padding::ZERO
        })
        .align_y(Alignment::Center)
        .into()
}

/// A group's mark, `side` across: its server's icon or initial, the
/// favourites' star, or Discord's sounds'.
fn mark<'a>(ctx: Ctx<'a>, group: &Shown<'_>, side: u32, tile: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let across = side as f32;
    let Some(id) = &group.server else {
        let icon = if group.key == "Favorites" {
            Icon::StarFilled
        } else {
            Icon::Soundboard
        };
        let glyph = if tile { side * 5 / 8 } else { side };
        return container(ctx.look.glyph(icon, glyph, theme.secondary))
            .center(across)
            .into();
    };
    let server = ctx.state.servers.iter().find(|server| &server.id == id);
    let radius = if tile { 8.0 } else { 4.0 };
    if let Some(picture) = server
        .and_then(|server| server.icon.as_deref())
        .and_then(|url| ctx.picture(url, side, side, true))
    {
        return Pic::new(picture, Size::new(across, across))
            .radius(radius)
            .into();
    }
    let ground = lifted(theme, 0.07);
    container(
        text(initials(group.name))
            .size(across * 0.45)
            .font(MEDIUM)
            .color(theme.text),
    )
    .center(across)
    .style(move |_| crate::style::rounded(ground, radius))
    .into()
}

/// The column of groups, a click going to each.
fn rail<'a>(ctx: Ctx<'a>, shown: &[Shown<'a>]) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = well(theme);
    let lit = theme.wash(0.1);
    let mut marks = column![]
        .spacing(8)
        .padding([8, 0])
        .width(RAIL)
        .align_x(Alignment::Center);
    for (at, group) in shown.iter().enumerate() {
        let face = button(mark(ctx, group, 32, true))
            .padding(0)
            .on_press(send(BoardEvent::Jump(at)))
            .style(controls::lit_style(None, lit, 8.0));
        marks = marks.push(
            iced::widget::tooltip(
                face,
                controls::tip(theme, group.name.to_owned()),
                iced::widget::tooltip::Position::Right,
            )
            .gap(6),
        );
    }
    container(scroll_view(marks).barless())
        .width(RAIL)
        .height(Length::Fill)
        .style(move |_| crate::style::rounded(ground, crate::style::corners([0.0, 0.0, 0.0, 8.0])))
        .into()
}

/// A group's heading, which folds it.
fn heading<'a>(ctx: Ctx<'a>, group: &Shown<'a>, folded: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = theme.secondary;
    let chevron = if folded {
        Icon::ChevronRight
    } else {
        Icon::ChevronDown
    };
    let face = row![
        mark(ctx, group, 16, false),
        text(group.name.to_uppercase())
            .size(12)
            .font(BOLD)
            .color(ink)
            .wrapping(text::Wrapping::None),
        ctx.look.glyph(chevron, 14, ink),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    button(
        container(face)
            .height(HEADING)
            .align_y(Alignment::Center)
            .clip(true),
    )
    .padding(0)
    .width(Length::Fill)
    .on_press(send(BoardEvent::Fold(group.key.to_owned())))
    .style(|_, _| button::Style::default())
    .into()
}

/// A sound: a click plays it for the call. With the pointer on it, its face
/// dims under Play, and Preview and the star stand at its sides.
fn sound_cell<'a>(
    ctx: Ctx<'a>,
    sound: &'a SoundChoice,
    at: (usize, usize),
    width: f32,
    plays: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let over = ctx.call.board.over == Some(at);
    let picture = match &sound.picture {
        Some(url) => ctx.picture(url, 20, 20, false),
        None => emojis::get(&sound.emoji).and_then(|emoji| ctx.emoji_picture(emoji.as_str(), 20)),
    };
    let dim = match (plays, over) {
        (false, _) => 0.45,
        (true, true) => 0.3,
        (true, false) => 1.0,
    };
    let mut face = row![].spacing(8).align_y(Alignment::Center);
    if let Some(picture) = picture {
        face = face.push(Pic::square(picture, 20.0).opacity(dim));
    } else if sound.picture.is_some() {
        face = face.push(Space::new().width(20).height(20));
    }
    let ink = crate::style::faded(theme.text, dim);
    // Only as wide as its words, so it stands in the middle with its emoji.
    face = face
        .push(name_line(
            elide(sound.name.as_str()).size(14).font(MEDIUM).color(ink),
            Space::new(),
        ))
        .width(Length::Shrink);
    let rest = lifted(theme, 0.045);
    let ground = if over { lifted(theme, 0.09) } else { rest };
    let base = button(container(face).center(Length::Fill).clip(true))
        .padding([0, 10])
        .width(width)
        .height(CELL)
        .on_press_maybe(plays.then(|| Message::Call(Event::Play(sound.id.clone()))))
        .style(move |_, _| button::Style {
            background: Some(ground.into()),
            border: crate::style::round(8),
            ..Default::default()
        });
    let play = if theme.dark { Color::WHITE } else { theme.text };
    let mut layers = stack![base].width(width).height(CELL);
    if over {
        let small = |icon, label: String, tint: Color, message| {
            let face = button(ctx.look.glyph(icon, 18, tint).boxed(28))
                .padding(0)
                .on_press(message)
                .style(controls::lit_style(None, theme.wash(0.12), 6.0));
            iced::widget::tooltip(
                face,
                controls::tip(theme, label),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6)
        };
        let (icon, label, tint) = if sound.favorite {
            (
                Icon::StarFilled,
                tr("Remove from Favorites"),
                crate::style::hex(crate::style::CROWN),
            )
        } else {
            (Icon::Star, tr("Add to Favorites"), theme.text)
        };
        if plays {
            layers =
                layers.push(container(ctx.look.glyph(Icon::Play, 20, play)).center(Length::Fill));
        }
        layers = layers.push(
            container(
                row![
                    small(
                        Icon::Volume,
                        i18n::fill(tr("Preview {}"), &[&sound.name]),
                        theme.text,
                        Message::Call(Event::Preview(sound.id.clone())),
                    ),
                    Space::new().width(Length::Fill),
                    small(
                        icon,
                        label.to_owned(),
                        tint,
                        Message::Call(Event::Favorite(sound.id.clone(), !sound.favorite)),
                    ),
                ]
                .align_y(Alignment::Center),
            )
            .padding([0, 4])
            .center_y(Length::Fill),
        );
    }
    let (group, place) = at;
    mouse_area(layers)
        .on_enter(send(BoardEvent::Over(group, place, true)))
        .on_exit(send(BoardEvent::Over(group, place, false)))
        .into()
}

/// Add Sound, at the end of the call's server's.
fn add_cell<'a>(ctx: Ctx<'a>, server: String, width: f32) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = theme.secondary;
    let (line, lit) = (theme.line, theme.wash(0.06));
    let face = row![
        ctx.look.glyph(Icon::Add, 14, ink),
        name_line(
            elide(tr("Add Sound")).size(14).font(MEDIUM).color(ink),
            Space::new(),
        )
    ]
    .width(Length::Shrink)
    .spacing(6)
    .align_y(Alignment::Center);
    button(container(face).center(Length::Fill).clip(true))
        .padding([0, 10])
        .width(width)
        .height(CELL)
        .on_press(send(BoardEvent::Add(server)))
        .style(move |_, status| button::Style {
            background: controls::lights(status).then(|| lit.into()),
            border: crate::style::edge(line, 8),
            ..Default::default()
        })
        .into()
}
