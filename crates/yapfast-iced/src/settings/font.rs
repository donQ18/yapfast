//! Appearance's Font: the typeface the whole window is drawn in, one of those
//! Yapfast ships or the person's own files. The files are the kit's
//! ([`custom_font`]); this holds the page's list and buttons, and keeps the
//! files' paths in `layout.json` (`ui_font_files`) for the next start, with
//! the font smoothing chosen (`font_smoothing`). See docs/themes.md.

use iced::{
    Alignment, Element, Length, Task,
    widget::{column, row, text},
};

use yapfast_core::i18n::tr;

use super::{Drop, Event, Key, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::{Cx, Pref as Shown, Request},
    custom_font::{self, Bundled, Entry},
    form,
    layout::FontSmoothing,
    pictures::Icon,
};

/// What Font's buttons do.
#[derive(Clone, Debug)]
pub enum FontEvent {
    /// Opens the system's file dialog.
    Choose,
    /// The files it gave, by their paths.
    Chosen(Vec<String>),
    /// Takes a file out, by its place in the list.
    Remove(usize),
    /// Goes back to DM Sans.
    Reset,
    /// One of the typefaces Yapfast ships.
    Bundled(Bundled),
    /// The person's own files again, or the dialog to choose some.
    Own,
    /// Saves the smoothing mode for the next start.
    Smoothing(FontSmoothing),
}

fn font_message(event: FontEvent) -> Message {
    crate::app::settings(Event::Font(event))
}

impl Settings {
    pub(super) fn font_event(&mut self, event: FontEvent, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            FontEvent::Choose => return choose_files(),
            FontEvent::Chosen(files) => self.add_fonts(&files, cx),
            FontEvent::Remove(index) => {
                let mut paths = custom_font::paths();
                if index < paths.len() {
                    paths.remove(index);
                    self.font_note = None;
                    use_files(&paths, cx);
                    keep_own(cx);
                }
            }
            FontEvent::Smoothing(mode) => {
                self.open = None;
                cx.layout.prefs.font_smoothing = Some(mode);
                cx.keep("font_smoothing", mode);
                cx.touch();
            }
            FontEvent::Reset => {
                self.open = None;
                self.font_note = None;
                use_files(&[], cx);
            }
            FontEvent::Bundled(font) => {
                self.open = None;
                self.font_note = None;
                use_files(&[font.path().to_owned()], cx);
            }
            FontEvent::Own => {
                self.open = None;
                let own = own_files(cx);
                if own.is_empty() {
                    return choose_files();
                }
                use_files(&own, cx);
            }
        }
        Task::none()
    }

    /// Adds the files chosen to the ones loaded. A file that isn't a usable
    /// font is left out, and the note says why.
    fn add_fonts(&mut self, chosen: &[String], cx: &mut Cx<'_>) {
        let mut paths = own_files(cx);
        paths.extend(chosen.iter().cloned());
        use_files(&paths, cx);
        let failed = custom_font::drop_failed(chosen);
        if failed.is_empty() {
            self.font_note = None;
            return;
        }
        keep_paths(cx);
        let named = |entry: &Entry| match &entry.outcome {
            Err(problem) => format!("{}: {problem}", entry.name()),
            Ok(_) => entry.name().to_owned(),
        };
        self.font_note = match failed.as_slice() {
            [one] => Some(named(one)),
            [first, rest @ ..] => Some(format!(
                "{} And {} more weren't loaded.",
                named(first),
                rest.len()
            )),
            [] => None,
        };
    }
}

/// The person's own files: those loaded, or those a shipped typeface or
/// Yapfast's own took the place of.
fn own_files(cx: &Cx<'_>) -> Vec<String> {
    let loaded = custom_font::paths();
    if custom_font::bundled().is_some() || loaded.is_empty() {
        cx.layout.prefs.own_font_files.clone()
    } else {
        loaded
    }
}

/// The system's file dialog for font files: `FontEvent::Chosen` with the
/// files, or nothing if it's closed.
fn choose_files() -> Task<Message> {
    Task::perform(
        async {
            rfd::AsyncFileDialog::new()
                .set_title(tr("Choose font files"))
                .add_filter(tr("Fonts"), &["ttf", "otf", "ttc", "woff"])
                .pick_files()
                .await
                .map(|files| {
                    files
                        .iter()
                        .filter_map(|file| file.path().to_str().map(str::to_owned))
                        .collect::<Vec<_>>()
                })
        },
        |files| match files {
            Some(files) if !files.is_empty() => font_message(FontEvent::Chosen(files)),
            _ => Message::Nothing,
        },
    )
}

/// Loads `paths` in place of the files loaded and keeps them chosen: the
/// window shapes its text again, and the timeline's rows are measured
/// again, as when their text size changes.
fn use_files(paths: &[String], cx: &mut Cx<'_>) {
    custom_font::set(paths);
    keep_paths(cx);
    cx.request(Request::Changed(Shown::Rows));
    cx.touch();
}

/// The files chosen, as the next start loads them.
fn keep_paths(cx: &mut Cx<'_>) {
    cx.layout.prefs.ui_font_files = custom_font::paths();
    cx.keep("ui_font_files", &cx.layout.prefs.ui_font_files);
    if custom_font::bundled().is_none() && !cx.layout.prefs.ui_font_files.is_empty() {
        keep_own(cx);
    }
}

/// The files loaded, as the person's own to go back to.
fn keep_own(cx: &mut Cx<'_>) {
    cx.layout.prefs.own_font_files = custom_font::paths();
    cx.keep("own_font_files", &cx.layout.prefs.own_font_files);
}

impl<'a> Page<'a> {
    /// The Font group: what it does, a row for each file chosen with what
    /// it gave, a note when some didn't load, the buttons, and Font
    /// smoothing's choices.
    pub(super) fn font_rows(self) -> [Element<'a, Message>; 3] {
        let look = self.cx.look;
        let theme = look.theme;
        let bundled = custom_font::bundled();
        let entries = if bundled.is_some() {
            Vec::new()
        } else {
            custom_font::entries()
        };
        let note = self.s.font_note.clone().unwrap_or_else(custom_font::note);
        let choose = action(
            theme,
            tr("Choose font files"),
            Kind::Plain,
            Some(font_message(FontEvent::Choose)),
        )
        .icon(look.icon(Icon::Plus, 16, crate::theme::rgb(theme.text)));
        let mut files: Vec<Element<'a, Message>> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            let failed = entry.outcome.is_err();
            files.push(
                column![
                    row![
                        text(entry.name().to_owned())
                            .size(15)
                            .color(theme.text)
                            .width(Length::Fill)
                            .wrapping(text::Wrapping::None),
                        action(
                            theme,
                            tr("Remove"),
                            Kind::Plain,
                            Some(font_message(FontEvent::Remove(index)))
                        )
                        .small()
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(entry.detail()).size(12).color(if failed {
                        theme.danger
                    } else {
                        theme.muted
                    })
                ]
                .spacing(2)
                .into(),
            );
        }
        if !note.is_empty() {
            files.push(form::note(theme, note));
        }
        if !entries.is_empty() {
            files.push(
                action(
                    theme,
                    tr("Reset to default"),
                    Kind::Plain,
                    Some(font_message(FontEvent::Reset)),
                )
                .into(),
            );
        }
        // Yapfast's own, those it ships and the person's, in this order.
        let names = [
            tr("Yapfast (DM Sans)"),
            tr("Like Discord's (Hanken Grotesk)"),
            "Inter",
            "Roboto",
            "IBM Plex Sans",
            tr("Easy to read (Atkinson)"),
            tr("Your own font"),
        ];
        let own = Bundled::ALL.len() + 1;
        let chosen = match bundled {
            Some(font) => 1 + font as usize,
            None if entries.is_empty() => 0,
            None => own,
        };
        // As wide as the longest of the names.
        let family = self.row(Key::FontFamily).end(self.end_choice(
            Drop::FontFamily,
            &names,
            chosen,
            290.0,
            true,
            move |index| {
                font_message(match index.checked_sub(1) {
                    None => FontEvent::Reset,
                    Some(at) => Bundled::ALL
                        .get(at)
                        .map_or(FontEvent::Own, |font| FontEvent::Bundled(*font)),
                })
            },
        ));
        let mut font = self
            .row(Key::Font)
            .hint(tr("Draw all of Yapfast in your own font. Code and emoji keep their fonts."))
            .more(
                tr("Choose its TTF, OTF, TTC or WOFF files, every weight and italic you have. WOFF2 isn't supported."),
                self.s.more == Some(Key::Font),
                crate::app::settings(Event::More(Key::Font)),
            )
            .end(choose);
        if !files.is_empty() {
            font = font.below(column(files).spacing(8));
        }
        let smoothing = self.cx.layout.prefs.font_smoothing();
        // In the order of `FontSmoothing`'s variants, so its own number
        // picks it out.
        const SMOOTHINGS: [FontSmoothing; 3] = [
            FontSmoothing::None,
            FontSmoothing::Grayscale,
            FontSmoothing::Subpixel,
        ];
        let mut smooth = self.row(Key::FontSmoothing).end(self.end_dropdown(
            Drop::FontSmoothing,
            &[tr("None"), tr("Grayscale"), tr("Subpixel")],
            smoothing as usize,
            |index| font_message(FontEvent::Smoothing(SMOOTHINGS[index])),
        ));
        // The glyphs are drawn in the mode read at start
        // (`set_window_font_smoothing`), so a change waits for a restart.
        if smoothing.renderer_mode()
            != iced::advanced::graphics::text::cosmic_text::window_font_smoothing()
        {
            let ink = crate::theme::rgb(theme.text);
            smooth = smooth.below(form::beside(
                text(tr(
                    "Font smoothing changes when Yapfast restarts. Restarting leaves any call.",
                ))
                .size(14)
                .color(theme.text),
                action(
                    theme,
                    tr("Restart Yapfast"),
                    Kind::Plain,
                    Some(crate::app::settings(Event::Restart)),
                )
                .icon(look.icon(Icon::Refresh, 18, ink)),
            ));
        }
        [family.view(look), font.view(look), smooth.view(look)]
    }
}
