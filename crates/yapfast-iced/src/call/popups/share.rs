//! Go Live's menu: the screens, windows and cameras to share, then a row
//! for each of the stream's settings (its audio, resolution and frame rate)
//! that names what's chosen and opens its choices beside it, as a context
//! menu's submenu, so the menu keeps its size and place.

use crate::widgets::scroll_view;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};

use iced::{
    Alignment, Border, Element, Length, Padding, Task,
    advanced::image::Handle,
    widget::{button, column, container, mouse_area, operation, row, text},
};
use yapfast_core::{
    application::Action,
    stream_worker::{Shareable, Source},
    voice::{Command, Resolution, StreamAudio, StreamQuality},
};

use crate::call::{Event, Popup};
use crate::{
    app::{App, Message, NOBODY},
    controls::{self, Check, Item, Light, heading},
    menus::{PAD, SUB_WIDTH},
    pictures::Icon,
};
use yapfast_core::i18n::{self, tr};

pub(super) const SHARE_WIDE: f32 = 496.0;

pub(super) const SHARE_NARROW: f32 = 240.0;

/// A preview in the share menu, in pixels.
const GLANCE: (u32, u32) = (240, 135);
/// One in the panel as Discord's, where they're large.
const PANEL_GLANCE: (u32, u32) = (448, 252);

/// The tallest the sources get before they scroll: two rows of screens
/// or windows and the top of a third.
const SOURCES_TALLEST: f32 = 400.0;
/// The tallest a setting's choices get before they scroll, as with many
/// windows to take the audio from.
const SIDE_TALLEST: f32 = 400.0;
/// The line between the sources and the settings, as a menu's separator.
const SEPARATOR: f32 = 17.0;
/// Between two of the settings' rows.
const ROW_GAP: f32 = 2.0;
/// Higher quality's row, with its second line.
const TOGGLE: f32 = 44.0;
/// The settings' rows among the menu's parts: the sources, the line, the
/// rows.
const SETTINGS: usize = 2;

/// A setting of the stream whose row opens its choices beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Audio,
    Resolution,
    FrameRate,
}

/// Discord's preset for games: a smooth picture before a sharp one.
pub(super) const GAMES: (Resolution, u32) = (Resolution::P720, 60);

pub(super) const RESOLUTIONS: [(Resolution, &str); 5] = [
    (Resolution::P480, "480p"),
    (Resolution::P720, "720p"),
    (Resolution::P1080, "1080p"),
    (Resolution::P1440, "1440p"),
    (Resolution::Source, i18n::later("Source")),
];

/// Used by the share control and the local stream tile.
pub(super) fn live_quality_rows(voice: &yapfast_core::voice::State) -> Vec<crate::menus::MenuRow> {
    use crate::menus::{MenuAct, MenuRow};
    use yapfast_core::voice::SharePhase;

    let Some(sharing) = voice
        .sharing
        .as_ref()
        .filter(|share| share.phase == SharePhase::Live)
    else {
        return Vec::new();
    };
    let heading = |label, separated| MenuRow {
        disabled: true,
        separated,
        ..MenuRow::plain(MenuAct::Event, label)
    };
    let choice = |act, label: std::borrow::Cow<'static, str>, selected| MenuRow {
        check: Check::Radio(selected),
        ..MenuRow::plain(act, label)
    };
    let mut rows = vec![heading("Frame rate", false)];
    let current = voice.quality.fps;
    rows.extend(StreamQuality::FRAME_RATES.map(|fps| {
        choice(
            MenuAct::StreamFps(fps),
            format!("{fps} FPS").into(),
            fps == current,
        )
    }));
    // A plugin can start a stream at a rate outside the menu's presets.
    if !StreamQuality::FRAME_RATES.contains(&current) {
        rows.push(MenuRow {
            disabled: true,
            ..choice(MenuAct::Event, format!("{current} FPS").into(), true)
        });
    }
    rows.push(heading("Resolution", true));
    for (resolution, label) in RESOLUTIONS {
        let supported = resolution == Resolution::Source
            || sharing
                .source_size
                .is_none_or(|(_, height)| resolution.bounds().1 <= height);
        let selected = resolution == sharing.resolution;
        // A window can shrink below the selected limit and grow back.
        if supported || selected {
            rows.push(MenuRow {
                disabled: !supported,
                ..choice(
                    MenuAct::StreamResolution(resolution),
                    label.into(),
                    selected,
                )
            });
        }
    }
    rows
}

pub(in crate::call) fn open_quality(app: &mut App) -> Task<Message> {
    if app.client.state().voice.sharing.is_none() {
        return super::open_popup(app, Popup::Share);
    }
    let rows = live_quality_rows(&app.client.state().voice);
    if rows.is_empty() {
        return Task::none();
    }
    let spot = app.call.spot.get();
    super::close_popup(app);
    app.win.menu = Some(
        crate::menus::Menu::new(spot.position(), rows)
            .width(crate::menus::MENU_NARROWEST)
            .anchor(crate::widgets::Anchor::Bottom),
    );
    operation::focus(NOBODY)
}

pub(in crate::call) fn open_stream_settings(app: &mut App) -> Task<Message> {
    use crate::menus::{MenuAct, MenuRow};
    let voice = &app.client.state().voice;
    if voice.sharing.is_none() {
        return super::open_popup(app, Popup::Share);
    }
    let quality = live_quality_rows(voice);
    let mut stop = MenuRow::new(
        MenuAct::StopSharing,
        tr("Stop Streaming"),
        Icon::ScreenShareOff,
    );
    stop.danger = true;
    let rows = vec![
        stop,
        MenuRow {
            disabled: quality.is_empty(),
            ..MenuRow::new(
                MenuAct::ChangeStream,
                tr("Change Stream"),
                Icon::ScreenShare,
            )
        },
        MenuRow {
            disabled: quality.is_empty(),
            submenu: quality,
            ..MenuRow::plain(MenuAct::Event, tr("Stream Quality"))
        },
        MenuRow {
            check: Check::Box(voice.stream_audio != StreamAudio::Off),
            ..MenuRow::plain(MenuAct::StreamAudio, tr("Share Stream Audio"))
        },
    ];
    let spot = app.call.spot.get();
    super::close_popup(app);
    app.win.menu =
        Some(crate::menus::Menu::new(spot.position(), rows).anchor(crate::widgets::Anchor::Bottom));
    operation::focus(NOBODY)
}

pub(crate) fn toggle_audio(app: &mut App, enabled: bool) -> Task<Message> {
    let voice = &app.client.state().voice;
    if voice.sharing.is_none() {
        return Task::none();
    }
    let audio = if enabled {
        app.call
            .last_stream_audio
            .clone()
            .unwrap_or(StreamAudio::All)
    } else {
        StreamAudio::Off
    };
    app.client
        .dispatch(Action::Voice(Command::StreamAudio(audio)));
    app.sync()
}

pub(crate) fn change_quality(app: &mut App, command: Command) -> Task<Message> {
    app.client.dispatch(Action::Voice(command));
    app.sync()
}

/// The share menu's sources and choices.
pub struct Share {
    /// The screens with their pictures once taken, the windows, the
    /// cameras; then every source in the menu's order (screens, windows,
    /// the system's dialog, cameras).
    pub screens: Vec<(String, Option<SourcePreview>)>,
    pub windows: Vec<(String, Option<SourcePreview>)>,
    pub cameras: Vec<String>,
    pub sources: Vec<yapfast_core::stream_worker::Source>,
    /// The windows' programs' icons, where the system has them.
    pub icons: Vec<Option<ProgramIcon>>,
    /// The system's dialog picks a screen or window.
    pub dialog: bool,
    pub pick: Option<usize>,
    pub quality: StreamQuality,
    /// It switches what's shared, at the stream's quality.
    pub switching: bool,
    count: u64,
    preview_stop: Arc<AtomicBool>,
    pub(super) audio: StreamAudio,
    pub(super) audio_options: Vec<(StreamAudio, String)>,
    /// The sound can be one application's, by its window.
    windowed_audio: bool,
    /// The setting whose choices show beside its row.
    pub side: Option<Setting>,
    /// In the panel as Discord's: the tab shown, the source under the
    /// pointer, whether the quality is the games' preset, and the quality it
    /// took the place of.
    pub tab: Tab,
    pub over: Option<usize>,
    /// Which windows are minimized, in the windows' order.
    pub minimized: Vec<bool>,
    /// The tab shown, for the thread that keeps its pictures live.
    looking: Arc<AtomicU8>,
    /// Where the minimized windows' cards are, for the system's pictures.
    pub(super) board: crate::widgets::Board,
    pub games: bool,
    pub custom: Option<StreamQuality>,
}

/// A tab of the panel as Discord's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Windows,
    Screens,
    Devices,
}

/// What this account last shared, for the dock: a program's icon, or what
/// kind of source it is.
#[derive(Clone, Debug)]
pub struct Shared {
    pub icon: Option<ProgramIcon>,
    pub camera: bool,
}

#[derive(Clone, Debug)]
pub struct SourcePreview {
    pub handle: Handle,
    pub width: u32,
    pub height: u32,
}

impl Share {
    fn dimensions(&self) -> Option<(u32, u32)> {
        let preview = self.screens.get(self.pick?)?.1.as_ref()?;
        Some((preview.width, preview.height))
    }

    pub(super) fn supports(&self, resolution: Resolution) -> bool {
        resolution == Resolution::Source
            || self
                .dimensions()
                .is_none_or(|(_, native)| resolution.bounds().1 <= native)
    }

    pub(super) fn resolution(&self) -> Resolution {
        if self.supports(self.quality.resolution) {
            self.quality.resolution
        } else {
            Resolution::Source
        }
    }

    pub(super) fn resolution_label(
        &self,
        resolution: Resolution,
    ) -> std::borrow::Cow<'static, str> {
        if resolution == Resolution::Source
            && let Some((width, height)) = self.dimensions()
        {
            let (max_width, max_height) = resolution.bounds();
            let cap = if width > max_width || height > max_height {
                tr(" (up to 4K)")
            } else {
                ""
            };
            return format!("{} · {width} × {height}{cap}", tr("Source")).into();
        }
        RESOLUTIONS
            .iter()
            .find(|(preset, _)| *preset == resolution)
            .map_or("", |(_, label)| tr(label))
            .into()
    }

    /// Takes in the windows there are now. Those that stay keep their place
    /// and their picture, so no card moves from under the pointer, and the
    /// new ones come after them.
    fn relist(&mut self, now: &Windows) {
        let at = |share: &Self, index: Option<usize>| {
            index.and_then(|index| share.sources.get(index).cloned())
        };
        let (pick, over) = (at(self, self.pick), at(self, self.over));
        let first = self.screens.len();
        let old = self.sources.splice(first..first + self.windows.len(), []);
        let mut kept: Vec<(Source, Option<SourcePreview>)> = old
            .zip(self.windows.drain(..).map(|(_, picture)| picture))
            .collect();
        kept.retain(|(source, _)| now.listed.iter().any(|listed| listed.source == *source));
        for listed in &now.listed {
            if !kept.iter().any(|(source, _)| *source == listed.source) {
                kept.push((listed.source.clone(), None));
            }
        }
        self.icons.clear();
        self.minimized.clear();
        let mut sources = Vec::with_capacity(kept.len());
        for (source, picture) in kept {
            let listed = now.listed.iter().find(|listed| listed.source == source);
            let title = listed.map_or_else(String::new, |listed| listed.title.clone());
            let id = window_of(&source);
            self.icons
                .push(id.and_then(|id| now.icons.get(&id).cloned()));
            self.minimized
                .push(id.is_some_and(|id| now.minimized.contains(&id)));
            self.windows.push((title, picture));
            sources.push(source);
        }
        self.sources.splice(first..first, sources);
        // Each application's sound is offered by its window.
        if self.windowed_audio {
            self.audio_options.retain(|(audio, _)| {
                !matches!(audio, StreamAudio::Window(_)) || *audio == self.audio
            });
            for listed in &now.listed {
                let Some(id) = window_of(&listed.source) else {
                    continue;
                };
                let audio = StreamAudio::Window(id);
                match self
                    .audio_options
                    .iter_mut()
                    .find(|(option, _)| *option == audio)
                {
                    Some((_, title)) => title.clone_from(&listed.title),
                    None => self.audio_options.push((audio, listed.title.clone())),
                }
            }
        }
        let place = |source: Option<Source>| {
            source.and_then(|source| self.sources.iter().position(|listed| *listed == source))
        };
        (self.pick, self.over) = (place(pick), place(over));
    }

    fn go_live(&self) -> Command {
        Command::GoLive {
            quality: self.quality,
            effective_resolution: self.resolution(),
        }
    }

    /// The settings with a row, in the rows' order: a stream that's live
    /// keeps its quality, so only its audio changes.
    fn settings(&self) -> &'static [Setting] {
        if self.switching {
            &[Setting::Audio]
        } else {
            &[Setting::Audio, Setting::Resolution, Setting::FrameRate]
        }
    }

    /// How tall the settings' rows are together, the line over them too.
    fn settings_height(&self) -> f32 {
        let rows = self.settings().len() as f32;
        let toggle = if self.switching {
            0.0
        } else {
            ROW_GAP + TOGGLE
        };
        SEPARATOR + rows * controls::ITEM + (rows - 1.0) * ROW_GAP + toggle
    }

    /// What `setting` is set to, as its row names it.
    pub(crate) fn value(&self, setting: Setting) -> std::borrow::Cow<'_, str> {
        match setting {
            Setting::Audio => self
                .audio_options
                .iter()
                .find(|(audio, _)| *audio == self.audio)
                .map_or("", |(_, title)| title.as_str())
                .into(),
            Setting::Resolution => self.resolution_label(self.resolution()),
            Setting::FrameRate => i18n::fill(tr("{} fps"), &[&self.quality.fps]).into(),
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.preview_stop.store(true, Ordering::Relaxed);
        crate::desktop::desktop().window_previews(0.0, &[]);
    }
}

/// What's listed to share, as it comes from the thread that lists it.
#[derive(Default)]
pub struct Listing {
    pub sources: Vec<Shareable>,
    pub playback: Vec<Arc<yapfast_core::voice::PlaybackApp>>,
    /// The windows' programs' icons, by the window's id.
    pub icons: HashMap<u64, ProgramIcon>,
    /// The windows that are minimized.
    pub minimized: HashSet<u64>,
}

/// The windows there are now, while the panel is open.
pub struct Windows {
    pub listed: Vec<Shareable>,
    pub icons: HashMap<u64, ProgramIcon>,
    pub minimized: HashSet<u64>,
}

impl std::fmt::Debug for Windows {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} windows", self.listed.len())
    }
}

/// The window's id, of a source that's one.
fn window_of(source: &Source) -> Option<u64> {
    match source {
        Source::Window(id) => Some(*id),
        _ => None,
    }
}

/// Which of the windows are minimized.
fn minimized(listed: &[Shareable]) -> HashSet<u64> {
    (listed.iter().filter_map(|listed| window_of(&listed.source)))
        .filter(|id| yapfast_core::minimized::is(*id))
        .collect()
}

impl std::fmt::Debug for Listing {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} shareable", self.sources.len())
    }
}

/// What's done in the share menu.
#[derive(Clone, Debug)]
pub enum ShareEvent {
    /// The sources listed, by the listing's count.
    Listed(u64, Arc<Listing>),
    /// A picture from this listing, keyed by source kind and id.
    Picture(u64, Source, SourcePreview),
    /// Pictures of the panel's, several at once so the window draws once.
    Pictures(u64, Vec<(Source, SourcePreview)>),
    /// The windows of this listing's panel came, went or changed.
    Windows(u64, Arc<Windows>),
    /// Shares the source at this index at once, as Discord's client does.
    Pick(usize),
    /// A setting's choices open beside its row, or close.
    Side(Option<Setting>),
    Audio(StreamAudio),
    Resolution(Resolution),
    Fps(u32),
    HighQuality,
    Go,
    /// The panel's: a tab, the source under the pointer, a camera chosen to
    /// be shared, the games' preset or the person's own quality, the
    /// stream's sound on or off, and the gear's menu.
    Tab(Tab),
    Over(usize, bool),
    Choose(usize),
    Games(bool),
    Silent(bool),
    Gear,
}

/// Lists what can be shared beside the window, as listing starts a
/// capturer for screens and one for windows and looks at each camera; the
/// menu opens when it's done.
pub(super) fn list_sources(count: u64) -> Task<Message> {
    Task::done(()).then(move |()| {
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let sources = yapfast_core::stream_worker::shareable();
            let playback = yapfast_core::stream_audio::playback_apps()
                .into_iter()
                .map(Arc::new)
                .collect();
            let icons = sources
                .iter()
                .filter_map(|listed| match listed.source {
                    Source::Window(id) => Some((id, program_icon(id)?)),
                    _ => None,
                })
                .collect();
            let minimized = minimized(&sources);
            sender
                .send(Listing {
                    sources,
                    playback,
                    icons,
                    minimized,
                })
                .ok();
        });
        Task::perform(receiver, move |listed| {
            Message::Call(Event::Share(ShareEvent::Listed(
                count,
                Arc::new(listed.unwrap_or_default()),
            )))
        })
    })
}

/// A program's icon, ready to draw at each size it shows: twice as large, so
/// that it stays crisp on a scaled display too.
#[derive(Clone, Debug)]
pub struct ProgramIcon {
    /// Beside a window's name, 16 px.
    pub small: Handle,
    /// In the dock, 28 px.
    pub large: Handle,
}

/// The icon of a window's program.
fn program_icon(window: u64) -> Option<ProgramIcon> {
    let icon = yapfast_core::window_icon::of_window(window)?;
    let mut rgba = icon.rgba;
    // Weighed by its opacity first, so its edge takes in no black.
    crate::paint::to_native(&mut rgba);
    let icon = image::RgbaImage::from_raw(icon.width, icon.height, rgba)?;
    let at = |side: u32| {
        let filter = image::imageops::FilterType::Triangle;
        let drawn = image::imageops::resize(&icon, side, side, filter);
        Handle::from_rgba(side, side, drawn.into_raw())
    };
    Some(ProgramIcon {
        small: at(32),
        large: at(56),
    })
}

/// How often the panel looks for windows that came or went.
const RELIST_EVERY: Duration = Duration::from_secs(1);
/// How often the panel draws the pictures that came.
const DRAW_EVERY: Duration = Duration::from_millis(80);

/// What the panel as Discord's keeps up to date while it's open.
struct Live {
    /// The windows as listed, their programs' icons and the minimized ones.
    windows: Windows,
    /// The tab shown.
    looking: Arc<AtomicU8>,
}

impl Live {
    /// What the tab shown has pictures of: the screens and the windows, but
    /// for the minimized, which give none.
    fn look(&self, screens: &[u64]) -> (Vec<u64>, Vec<u64>) {
        match self.looking.load(Ordering::Relaxed) {
            tab if tab == Tab::Screens as u8 => (screens.to_vec(), Vec::new()),
            tab if tab == Tab::Windows as u8 => {
                let windows = (self.windows.listed.iter())
                    .filter_map(|listed| window_of(&listed.source))
                    .filter(|id| !self.windows.minimized.contains(id));
                (Vec::new(), windows.collect())
            }
            _ => (Vec::new(), Vec::new()),
        }
    }

    /// Lists the windows again; whether anything changed.
    fn relist(&mut self) -> bool {
        let listed = yapfast_core::stream_worker::shareable_windows();
        let minimized = minimized(&listed);
        if listed == self.windows.listed && minimized == self.windows.minimized {
            return false;
        }
        let ids: Vec<u64> = (listed.iter())
            .filter_map(|listed| window_of(&listed.source))
            .collect();
        let icons = &mut self.windows.icons;
        icons.retain(|id, _| ids.contains(id));
        for id in ids {
            if !icons.contains_key(&id)
                && let Some(icon) = program_icon(id)
            {
                icons.insert(id, icon);
            }
        }
        (self.windows.listed, self.windows.minimized) = (listed, minimized);
        true
    }
}

/// Pictures of the screens and windows to share, from a worker, so capturing
/// them takes memory only until they're in; `live`, for as long as the panel
/// is open, with the windows that come and go.
fn glance(
    count: u64,
    screens: Vec<u64>,
    windows: Vec<u64>,
    size: (u32, u32),
    stop: Arc<AtomicBool>,
    live: Option<Live>,
) -> Task<Message> {
    if screens.is_empty() && windows.is_empty() {
        return Task::none();
    }
    // The worker starts as the task runs, not as it's made.
    Task::done(()).then(move |()| {
        let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
        let (screens, windows, stop) = (screens.clone(), windows.clone(), stop.clone());
        let live = live.as_ref().map(|live| Live {
            windows: Windows {
                listed: live.windows.listed.clone(),
                icons: live.windows.icons.clone(),
                minimized: live.windows.minimized.clone(),
            },
            looking: live.looking.clone(),
        });
        std::thread::spawn(move || {
            watch_sources(count, screens, windows, size, &stop, live, &|event| {
                sender.unbounded_send(event).is_ok()
            });
        });
        Task::run(receiver, |event| Message::Call(Event::Share(event)))
    })
}

/// Runs [`glance`]'s worker, passing on what it and the list of windows say
/// until nobody listens.
fn watch_sources(
    count: u64,
    screens: Vec<u64>,
    windows: Vec<u64>,
    size: (u32, u32),
    stop: &AtomicBool,
    mut live: Option<Live>,
    send: &dyn Fn(ShareEvent) -> bool,
) {
    use yapfast_core::stream_worker::{Control, Report, Worker};
    if stop.load(Ordering::Relaxed) {
        return;
    }
    let mut look = match &live {
        Some(live) => live.look(&screens),
        None => (screens.clone(), windows),
    };
    let started = Worker::glance(
        look.0.clone(),
        look.1.clone(),
        size.0,
        size.1,
        live.is_some(),
    );
    let (mut worker, mut reports) = match started {
        Ok(started) => started,
        Err(error) => {
            tracing::warn!("no pictures of the sources to share: {error:#}");
            return;
        }
    };
    let mut listed = std::time::Instant::now();
    // The latest picture of each source, until they go out together.
    let mut taken: Vec<(Source, SourcePreview)> = Vec::new();
    let mut sent = std::time::Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if let Some(live) = &mut live {
            if listed.elapsed() >= RELIST_EVERY {
                let changed = live.relist();
                listed = std::time::Instant::now();
                let windows = &live.windows;
                if changed
                    && !send(ShareEvent::Windows(
                        count,
                        Arc::new(Windows {
                            listed: windows.listed.clone(),
                            icons: windows.icons.clone(),
                            minimized: windows.minimized.clone(),
                        }),
                    ))
                {
                    return;
                }
            }
            let next = live.look(&screens);
            if next != look {
                let told = worker.tell(&Control::Look {
                    screens: next.0.clone(),
                    windows: next.1.clone(),
                });
                if let Err(error) = told {
                    tracing::warn!("the pictures of the sources to share stay: {error:#}");
                }
                look = next;
            }
        }
        if !taken.is_empty() && sent.elapsed() >= DRAW_EVERY {
            if !send(ShareEvent::Pictures(count, std::mem::take(&mut taken))) {
                return;
            }
            sent = std::time::Instant::now();
        }
        let report = match reports.try_recv() {
            Ok(report) => report,
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return,
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
        };
        match report {
            Report::Screen {
                id,
                window,
                source_width,
                source_height,
                width,
                height,
                mut rgba,
            } => {
                crate::paint::to_native(&mut rgba);
                let preview = SourcePreview {
                    handle: Handle::from_rgba(width, height, rgba),
                    width: source_width,
                    height: source_height,
                };
                let source = if window {
                    Source::Window(id)
                } else {
                    Source::Display(id)
                };
                match taken.iter_mut().find(|(other, _)| *other == source) {
                    Some((_, before)) => *before = preview,
                    None => taken.push((source, preview)),
                }
            }
            Report::Ended { error } => {
                if !taken.is_empty() {
                    send(ShareEvent::Pictures(count, taken));
                }
                if let Some(error) = error {
                    tracing::warn!("no pictures of the sources to share: {error}");
                }
                return;
            }
            _ => {}
        }
    }
}

/// Opens the menu with what was listed. `applications` is whether the
/// stream's audio can be one application's, picked by its window: on
/// Windows.
pub(crate) fn list(
    app: &mut App,
    count: u64,
    listing: &Listing,
    applications: bool,
) -> Task<Message> {
    // Only the listing the menu waits for, in a call.
    if app.call.share_listing != Some(count) || !app.client.state().voice.active() {
        return Task::none();
    }
    app.call.share_listing = None;
    let (mut screens, mut windows, mut cameras) = (vec![], vec![], vec![]);
    for listed in &listing.sources {
        match listed.source {
            Source::Display(_) => screens.push(listed),
            Source::Camera(_) => cameras.push(listed),
            Source::Window(_) => windows.push(listed),
            _ => {}
        }
    }
    let screen_ids = screens
        .iter()
        .filter_map(|listed| match listed.source {
            Source::Display(id) => Some(id),
            _ => None,
        })
        .collect();
    let window_ids = windows
        .iter()
        .filter_map(|listed| match listed.source {
            Source::Window(id) => Some(id),
            _ => None,
        })
        .collect();
    // Where the system's dialog picks a screen or window, the
    // menu's first choice asks it, before the cameras.
    let dialog = yapfast_core::stream_worker::portal_picks();
    let sources = screens
        .iter()
        .chain(&windows)
        .map(|listed| listed.source.clone())
        .chain(dialog.then_some(Source::Screen))
        .chain(cameras.iter().map(|listed| listed.source.clone()))
        .collect();
    let voice = &app.client.state().voice;
    let switching = voice.sharing.is_some();
    // Keep audio choices reachable when the portal is the only video source.
    let dialog_alone = switching
        && dialog
        && screens.is_empty()
        && windows.is_empty()
        && cameras.is_empty()
        && listing.playback.is_empty()
        && !matches!(voice.stream_audio, StreamAudio::Playback(_));
    let mut audio = voice.stream_audio.clone();
    let mut audio_options = vec![
        (StreamAudio::Off, tr("No audio").into()),
        (StreamAudio::All, tr("All applications").into()),
    ];
    for (index, app) in listing.playback.iter().enumerate() {
        // The sound server can give two different programs the same name.
        let same = |other: &Arc<yapfast_core::voice::PlaybackApp>| other.name == app.name;
        let duplicate = index > 0 && same(&listing.playback[index - 1])
            || listing.playback.get(index + 1).is_some_and(same);
        let title = match &app.program {
            Some(program) if duplicate => format!("{} ({program})", app.name),
            _ => app.name.clone(),
        };
        audio_options.push((StreamAudio::Playback(app.clone()), title));
    }
    if applications {
        audio_options.extend(windows.iter().filter_map(|listed| match listed.source {
            Source::Window(id) => Some((StreamAudio::Window(id), listed.title.clone())),
            _ => None,
        }));
    }
    // The application chosen earlier, in this run or one before, is
    // found again by a window it has now, unless one of its windows is
    // the choice already. Not while live: a stream's audio changes only
    // when asked.
    let chosen = matches!(audio, StreamAudio::Window(_))
        && audio_options.iter().any(|(option, _)| *option == audio);
    let found = voice
        .stream_app
        .as_ref()
        .filter(|_| applications && !switching && !chosen)
        .and_then(|program| {
            windows.iter().find_map(|listed| match listed.source {
                Source::Window(id) if listed.program.as_ref() == Some(program) => {
                    Some(StreamAudio::Window(id))
                }
                _ => None,
            })
        });
    if let Some(found) = &found {
        audio = found.clone();
    }
    if !audio_options.iter().any(|(option, _)| *option == audio) {
        audio_options.push((audio.clone(), tr("Unavailable application").into()));
    }
    let preview_stop = Arc::new(AtomicBool::new(false));
    let tab = if windows.is_empty() && !super::share_panel::on(&app.theme) {
        Tab::Screens
    } else {
        Tab::Windows
    };
    let looking = Arc::new(AtomicU8::new(tab as u8));
    // The panel as Discord's names each source on its own; none is chosen
    // until it's clicked.
    let panel = super::share_panel::on(&app.theme) && !(screens.is_empty() && windows.is_empty());
    let share = Share {
        icons: windows
            .iter()
            .map(|listed| match listed.source {
                Source::Window(id) => listing.icons.get(&id).cloned(),
                _ => None,
            })
            .collect(),
        tab,
        over: None,
        minimized: windows
            .iter()
            .filter_map(|listed| window_of(&listed.source))
            .map(|id| listing.minimized.contains(&id))
            .collect(),
        looking: looking.clone(),
        board: Default::default(),
        games: app.layout.voice.stream_games
            && (voice.quality.resolution, voice.quality.fps) == GAMES,
        custom: None,
        screens: screens
            .iter()
            .map(|listed| (listed.title.clone(), None))
            .collect(),
        windows: windows
            .iter()
            .map(|listed| (listed.title.clone(), None))
            .collect(),
        cameras: cameras.iter().map(|listed| listed.title.clone()).collect(),
        sources,
        dialog,
        pick: (dialog_alone || !switching && !panel).then_some(0),
        quality: voice.quality,
        switching,
        count,
        preview_stop: preview_stop.clone(),
        audio,
        audio_options,
        windowed_audio: applications,
        side: None,
    };
    app.call.share = Some(share);
    if dialog_alone {
        return share_event(app, ShareEvent::Go);
    }
    app.call.popup = Some(Popup::Share);
    let live = panel.then(|| Live {
        windows: Windows {
            listed: windows.iter().map(|&listed| listed.clone()).collect(),
            icons: listing.icons.clone(),
            minimized: listing.minimized.clone(),
        },
        looking,
    });
    let mut tasks = vec![
        glance(
            count,
            screen_ids,
            window_ids,
            if panel { PANEL_GLANCE } else { GLANCE },
            preview_stop,
            live,
        ),
        operation::focus(NOBODY),
    ];
    if let Some(window) = app.shell.window.filter(|_| panel && cfg!(windows)) {
        tasks.push(
            iced::window::run(window, |window| {
                crate::desktop::desktop().previews_over(window);
            })
            .discard(),
        );
    }
    if let Some(found) = found {
        app.client
            .dispatch(Action::Voice(Command::StreamAudio(found)));
        tasks.push(app.sync());
    }
    Task::batch(tasks)
}

/// Remembers the quality chosen, whether or not this ends in a stream.
fn keep_quality(app: &mut App) -> Task<Message> {
    let Some(share) = app.call.share.as_ref().filter(|share| !share.switching) else {
        return Task::none();
    };
    let (quality, games) = (share.quality, share.games);
    if app.layout.voice.stream_games != games {
        app.layout.voice.stream_games = games;
        crate::layout::store(app.client.root(), "stream_games", games);
    }
    app.client
        .dispatch(Action::Voice(Command::Quality(quality)));
    app.sync()
}

pub(in crate::call) fn share_event(app: &mut App, event: ShareEvent) -> Task<Message> {
    match event {
        ShareEvent::Listed(count, listing) => {
            return list(
                app,
                count,
                &listing,
                cfg!(any(windows, target_os = "macos")),
            );
        }
        ShareEvent::Picture(count, source, preview) => {
            if let Some(share) = &mut app.call.share
                && share.count == count
                && let Some(at) = share.sources.iter().position(|listed| *listed == source)
            {
                let row = match source {
                    Source::Display(_) => share.screens.get_mut(at),
                    Source::Window(_) => share.windows.get_mut(at - share.screens.len()),
                    _ => None,
                };
                if let Some((_, picture)) = row {
                    *picture = Some(preview);
                }
            }
        }
        ShareEvent::Pictures(count, pictures) => {
            for (source, preview) in pictures {
                let _ = share_event(app, ShareEvent::Picture(count, source, preview));
            }
        }
        ShareEvent::Windows(count, windows) => {
            if let Some(share) = &mut app.call.share
                && share.count == count
            {
                share.relist(&windows);
            }
        }
        ShareEvent::Pick(pick) => {
            if let Some(share) = &mut app.call.share {
                share.pick = Some(pick);
                return share_event(app, ShareEvent::Go);
            }
        }
        ShareEvent::Side(side) => {
            if let Some(share) = &mut app.call.share {
                share.side = side.filter(|setting| share.settings().contains(setting));
            }
        }
        // A choice made beside a row closes its list. The audio's is
        // the call's at once, live or not, and remembered.
        ShareEvent::Audio(audio) => {
            if let Some(share) = &mut app.call.share {
                share.audio.clone_from(&audio);
                share.side = None;
                app.client
                    .dispatch(Action::Voice(Command::StreamAudio(audio)));
                return app.sync();
            }
        }
        ShareEvent::Resolution(resolution) => {
            if let Some(share) = &mut app.call.share
                && share.supports(resolution)
            {
                share.quality.resolution = resolution;
                share.side = None;
                share.games = false;
                return keep_quality(app);
            }
        }
        ShareEvent::Fps(fps) => {
            if let Some(share) = &mut app.call.share {
                share.quality.fps = fps;
                share.side = None;
                share.games = false;
                return keep_quality(app);
            }
        }
        ShareEvent::HighQuality => {
            let gpu = app.layout.voice.gpu_encoding.unwrap_or(true);
            if let Some(share) = &mut app.call.share {
                let quality = if gpu {
                    &mut share.quality.gpu_high_quality
                } else {
                    &mut share.quality.high_quality
                };
                *quality = !*quality;
                share.side = None;
                return keep_quality(app);
            }
        }
        ShareEvent::Tab(tab) => {
            if let Some(share) = &mut app.call.share {
                (share.tab, share.over, share.pick) = (tab, None, None);
                share.looking.store(tab as u8, Ordering::Relaxed);
            }
        }
        ShareEvent::Over(at, over) => {
            if let Some(share) = &mut app.call.share {
                if over {
                    share.over = Some(at);
                } else if share.over == Some(at) {
                    share.over = None;
                }
            }
        }
        ShareEvent::Choose(at) => {
            if let Some(share) = &mut app.call.share {
                share.pick = Some(at);
            }
        }
        ShareEvent::Games(games) => {
            if let Some(share) = &mut app.call.share
                && share.games != games
            {
                share.games = games;
                if games {
                    share.custom = Some(share.quality);
                    (share.quality.resolution, share.quality.fps) = GAMES;
                } else if let Some(custom) = share.custom.take() {
                    share.quality = custom;
                }
                return keep_quality(app);
            }
        }
        ShareEvent::Silent(silent) => {
            let audio = if silent {
                StreamAudio::Off
            } else {
                StreamAudio::All
            };
            return share_event(app, ShareEvent::Audio(audio));
        }
        ShareEvent::Gear => return super::share_panel::open_gear(app),
        ShareEvent::Go => {
            let Some(share) = app.call.share.take() else {
                return Task::none();
            };
            let picked = share.pick.and_then(|at| share.sources.get(at)).cloned();
            app.call.shared = Some(Shared {
                icon: share
                    .pick
                    .and_then(|at| at.checked_sub(share.screens.len()))
                    .and_then(|at| share.icons.get(at).cloned().flatten()),
                camera: matches!(picked, Some(Source::Camera(_))),
            });
            // A minimized window gives no picture until it's back.
            if let Some(window) = picked.as_ref().and_then(window_of) {
                yapfast_core::minimized::restore(window);
            }
            let command = if share.switching {
                picked.map(|source| {
                    yapfast_core::stream_worker::pick(source);
                    Command::SwitchLive
                })
            } else {
                yapfast_core::stream_worker::pick(
                    picked.unwrap_or(yapfast_core::stream_worker::Source::Screen),
                );
                Some(share.go_live())
            };
            crate::call::popups::close_popup(app);
            if let Some(command) = command {
                app.client.dispatch(Action::Voice(command));
            }
            return Task::batch([app.sync(), crate::composer::refocus(app)]);
        }
    }
    Task::none()
}

/// The share menu: the sources, which scroll, over the settings' rows,
/// which stay in view. A click on a source shares it, with the settings as
/// they are; a button does only where nothing could be listed.
pub(super) fn share_menu<'a>(
    ctx: crate::ctx::Ctx<'a>,
    share: &'a Share,
    width: f32,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let pick = |index: usize| Message::Call(Event::Share(ShareEvent::Pick(index)));
    let mut choices = column![].spacing(2);
    let card_width = (width - 16.0) / 2.0;
    for (label, sources, first) in [
        (tr("SCREENS"), &share.screens, 0),
        (tr("WINDOWS"), &share.windows, share.screens.len()),
    ] {
        if sources.is_empty() {
            continue;
        }
        choices = choices.push(heading(theme, label, if first == 0 { 4.0 } else { 8.0 }));
        let mut rows = column![].spacing(4);
        for (row_index, pair) in sources.chunks(2).enumerate() {
            let mut cards = row![].spacing(4);
            for (index, (title, picture)) in pair.iter().enumerate() {
                let at = first + row_index * 2 + index;
                cards = cards.push(screen_card(
                    ctx,
                    title,
                    picture.as_ref().map(|preview| &preview.handle),
                    card_width,
                    pick(at),
                ));
            }
            rows = rows.push(container(cards).center_x(Length::Fill));
        }
        choices = choices.push(rows);
    }
    let dialog_index = share.screens.len() + share.windows.len();
    if share.dialog {
        choices =
            choices
                .push(heading(theme, tr("SCREEN"), 4.0))
                .push(crate::call::popups::popup_row(
                    ctx,
                    tr("Screen or window"),
                    Some(tr("Picked in the system's dialog").into()),
                    None,
                    Check::None,
                    Some(pick(dialog_index)),
                ));
    }
    if !share.cameras.is_empty() {
        let top = if dialog_index > 0 || share.dialog {
            8.0
        } else {
            4.0
        };
        choices = choices.push(heading(theme, tr("CAMERAS"), top));
        let first = dialog_index + usize::from(share.dialog);
        for (index, title) in share.cameras.iter().enumerate() {
            let at = first + index;
            choices = choices.push(crate::call::popups::popup_row(
                ctx,
                title.as_str(),
                None,
                None,
                Check::None,
                Some(pick(at)),
            ));
        }
    }
    // Each setting in a row that names what's chosen; its choices open
    // beside it ([`side_list`]), so nothing here moves.
    let event = |event| Message::Call(Event::Share(event));
    let mut settings = column![].spacing(ROW_GAP);
    for &setting in share.settings() {
        let item = Item {
            label: match setting {
                Setting::Audio => tr("Audio"),
                Setting::Resolution => tr("Resolution"),
                Setting::FrameRate => tr("Frame rate"),
            }
            .into(),
            icon: None,
            danger: false,
            slot: false,
            disabled: false,
            subtitle: None,
            check: Check::Submenu,
        };
        // Lit while its choices show, as a menu's row with its submenu.
        let light = if share.side == Some(setting) {
            Light::Lit(true)
        } else {
            Light::Pointer
        };
        let next = (setting != Setting::Audio || share.side != Some(setting)).then_some(setting);
        let open = event(ShareEvent::Side(next));
        let button = ctx
            .look
            .menu_item_valued(item, share.value(setting), light, open.clone());
        settings = if setting == Setting::Audio {
            settings.push(button)
        } else {
            settings.push(mouse_area(button).on_enter(open))
        };
    }
    if !share.switching {
        let (hint, quality) = if ctx.layout.voice.gpu_encoding.unwrap_or(true) {
            (
                tr("Quality preset for the GPU encoder"),
                share.quality.gpu_high_quality,
            )
        } else {
            (tr("Sharper, at twice the CPU"), share.quality.high_quality)
        };
        settings = settings.push(
            mouse_area(crate::call::popups::popup_row(
                ctx,
                tr("Higher quality"),
                Some(hint.into()),
                None,
                Check::Box(quality),
                Some(event(ShareEvent::HighQuality)),
            ))
            .on_enter(event(ShareEvent::Side(None))),
        );
    }
    let nothing = share.sources.is_empty();
    let start = nothing.then(|| {
        let start = controls::action(
            theme,
            tr("Go Live"),
            controls::Kind::Primary,
            (!share.switching).then_some(Message::Call(Event::Share(ShareEvent::Go))),
        )
        .icon(
            ctx.look
                .icon(Icon::ScreenShare, 18, crate::theme::rgb(theme.on_accent)),
        )
        .wide(38.0);
        container(start).padding(Padding {
            top: 10.0,
            left: 4.0,
            right: 4.0,
            bottom: 4.0,
        })
    });
    // The tallest the sources get: from the window's top margin to the
    // control, less the room of what's under them.
    let spot = ctx.call.spot.get();
    let under = share.settings_height() + if nothing { 52.0 } else { 0.0 };
    let tallest = (spot.y - 6.0 - 8.0 - 12.0 - under).clamp(80.0, SOURCES_TALLEST);
    // The settings' rows are the part at [`SETTINGS`].
    column![
        container(scroll_view(choices).height(Length::Shrink)).max_height(tallest),
        controls::menu_separator(theme),
        settings,
    ]
    .push(start)
    .padding(6)
    .into()
}

/// The open setting's choices, the one chosen ticked, and the place of its
/// row among the menu's parts, which they stand beside. Built only while
/// they show.
pub(super) fn side_list<'a>(
    ctx: crate::ctx::Ctx<'a>,
    share: &'a Share,
) -> Option<(Element<'a, Message>, f32, Vec<usize>)> {
    let setting = share.side?;
    let row = share.settings().iter().position(|&row| row == setting)?;
    let theme = ctx.look.theme;
    let choice = |label: std::borrow::Cow<'a, str>, subtitle, chosen: bool, disabled, event| {
        let item = Item {
            label,
            icon: None,
            danger: false,
            slot: true,
            disabled,
            subtitle,
            check: if chosen { Check::Current } else { Check::None },
        };
        ctx.look
            .context_item(item, Light::Pointer, Message::Call(Event::Share(event)))
    };
    let mut rows = column![].padding(PAD);
    match setting {
        Setting::Audio => {
            if share.switching {
                rows = rows.push(
                    container(
                        text(tr("Changes apply immediately"))
                            .size(12)
                            .color(theme.secondary),
                    )
                    .padding(Padding {
                        top: 2.0,
                        right: 8.0,
                        bottom: 6.0,
                        left: 8.0,
                    }),
                );
            }
            for (audio, title) in &share.audio_options {
                let subtitle =
                    (*audio == StreamAudio::All).then(|| tr("Excludes Yapfast's own audio").into());
                rows = rows.push(choice(
                    title.as_str().into(),
                    subtitle,
                    *audio == share.audio,
                    false,
                    ShareEvent::Audio(audio.clone()),
                ));
            }
        }
        Setting::Resolution => {
            for (resolution, _) in RESOLUTIONS {
                rows = rows.push(choice(
                    share.resolution_label(resolution),
                    None,
                    resolution == share.resolution(),
                    !share.supports(resolution),
                    ShareEvent::Resolution(resolution),
                ));
            }
        }
        Setting::FrameRate => {
            for fps in StreamQuality::FRAME_RATES {
                rows = rows.push(choice(
                    i18n::fill(tr("{} fps"), &[&fps]).into(),
                    None,
                    fps == share.quality.fps,
                    false,
                    ShareEvent::Fps(fps),
                ));
            }
        }
    }
    let tallest = SIDE_TALLEST.min(ctx.look.window.height - 16.0);
    let list = container(scroll_view(rows).height(Length::Shrink))
        .max_height(tallest)
        .into();
    // As wide as a menu's submenu, whichever the setting: all three open
    // on the same side.
    Some((list, SUB_WIDTH, vec![SETTINGS, row]))
}

/// Closes the open setting's choices, as Escape does before it closes the
/// menu. Whether any were open.
pub fn close_side(app: &mut App) -> bool {
    app.call
        .share
        .as_mut()
        .is_some_and(|share| share.side.take().is_some())
}

/// A screen or window in the share menu: its picture, once taken, over its name.
pub(super) fn screen_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    title: &'a str,
    picture: Option<&Handle>,
    width: f32,
    press: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let inner = width - 8.0;
    let height = inner * 9.0 / 16.0;
    let shown: Element<'a, Message> = match picture {
        Some(handle) => iced::widget::image(handle.clone())
            .width(inner)
            .height(height)
            .content_fit(iced::ContentFit::Contain)
            .into(),
        None => container(ctx.look.glyph(Icon::ScreenShare, 24, theme.faint))
            .center(Length::Fill)
            .into(),
    };
    let (sunken, edge) = (theme.sunken, theme.line);
    let frame = container(shown)
        .width(inner)
        .height(height)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(sunken.into()),
            border: Border {
                color: edge,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });
    let (ink, lit_ink) = (theme.secondary, theme.text);
    let active = theme.active;
    button(
        column![
            frame,
            text(title)
                .size(13)
                .font(crate::fonts::REGULAR)
                .wrapping(text::Wrapping::None)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .spacing(4),
    )
    .padding(4)
    .width(width)
    .on_press(press)
    .style(move |_, status| {
        let lit = controls::lights(status);
        button::Style {
            background: lit.then(|| active.into()),
            text_color: if lit { lit_ink } else { ink },
            border: crate::style::round(6),
            ..Default::default()
        }
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_disables_presets_above_its_height() {
        let mut share = Share {
            screens: vec![("Screen".into(), None)],
            icons: vec![],
            tab: Tab::Screens,
            over: None,
            minimized: vec![],
            looking: Arc::default(),
            board: Default::default(),
            games: false,
            custom: None,
            windows: vec![],
            cameras: vec![],
            sources: vec![],
            dialog: false,
            pick: Some(0),
            quality: StreamQuality {
                resolution: Resolution::P1440,
                ..StreamQuality::default()
            },
            switching: false,
            count: 0,
            preview_stop: Arc::new(AtomicBool::new(false)),
            audio: StreamAudio::Off,
            audio_options: vec![],
            windowed_audio: false,
            side: None,
        };
        assert_eq!(share.resolution(), Resolution::P1440);
        share.screens[0].1 = Some(SourcePreview {
            handle: Handle::from_rgba(1, 1, vec![0; 4]),
            width: 1920,
            height: 1080,
        });
        assert_eq!(share.dimensions(), Some((1920, 1080)));
        assert!(share.supports(Resolution::P1080));
        assert!(!share.supports(Resolution::P1440));
        assert_eq!(share.resolution(), Resolution::Source);
        assert!(matches!(
            share.go_live(),
            Command::GoLive {
                quality: StreamQuality {
                    resolution: Resolution::P1440,
                    ..
                },
                effective_resolution: Resolution::Source,
            }
        ));
        share.pick = Some(1);
        assert_eq!(share.resolution(), Resolution::P1440);
    }
}
