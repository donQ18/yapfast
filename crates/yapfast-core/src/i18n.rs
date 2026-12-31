//! English interface text doubles as the lookup key. The build compiles
//! the .po files into read-only tables. Switching languages only changes
//! which table we consult, so existing UI strings stay valid.

use std::{
    cell::Cell,
    fmt::{Display, Write},
    sync::atomic::{AtomicU8, Ordering},
};

use crate::clock::DateFormat;

struct Catalog {
    offsets: &'static [u32],
    text: &'static str,
}

impl Catalog {
    fn lookup(&self, context: &str, text: &str, form: usize) -> Option<&'static str> {
        static KEYS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/keys.rs"));
        let i = KEYS.binary_search(&(context, text)).ok()?;
        let forms = &self.text[self.offsets[i] as usize..self.offsets[i + 1] as usize];
        forms.split('\0').nth(form).filter(|s| !s.is_empty())
    }
}

struct Locale {
    code: &'static str,
    name: &'static str,
    plural: Plural,
    dates: Option<DateFormat>,
    catalog: Option<Catalog>,
}

macro_rules! translated {
    ($code:literal, $name:literal, $plural:ident, $dates:ident) => {
        Locale {
            code: $code,
            name: $name,
            plural: Plural::$plural,
            dates: Some(DateFormat::$dates),
            catalog: Some(include!(concat!(env!("OUT_DIR"), "/", $code, ".rs"))),
        }
    };
}

const fn english(code: &'static str, name: &'static str) -> Locale {
    Locale {
        code,
        name,
        plural: Plural::OneOther,
        dates: None,
        catalog: None,
    }
}

// Settings order. Only the code is saved in the layout.
static LOCALES: &[Locale] = &[
    english("en-US", "English (US)"),
    english("en-GB", "English (UK)"),
    translated!("id", "Bahasa Indonesia", Single, DayMonthYear),
    translated!("cs", "Čeština", Czech, DayMonthYear),
    translated!("de", "Deutsch", OneOther, DayMonthYear),
    translated!("es", "Español", OneOther, DayMonthYear),
    translated!("fr", "Français", ZeroOneOther, DayMonthYear),
    translated!("it", "Italiano", OneOther, DayMonthYear),
    translated!("nl", "Nederlands", OneOther, DayMonthYear),
    translated!("pl", "Polski", Polish, DayMonthYear),
    translated!("pt", "Português (Brasil)", ZeroOneOther, DayMonthYear),
    translated!("vi", "Tiếng Việt", Single, DayMonthYear),
    translated!("tr", "Türkçe", OneOther, DayMonthYear),
    translated!("ru", "Русский", Slavic, DayMonthYear),
    translated!("uk", "Українська", Slavic, DayMonthYear),
    translated!("ar", "العربية", Arabic, DayMonthYear),
    translated!("fa", "فارسی", ZeroOneOther, YearMonthDay),
    translated!("zh", "简体中文", Single, YearMonthDay),
    translated!("ja", "日本語", Single, YearMonthDay),
];

/// Indices follow the Plural-Forms header in each catalog.
enum Plural {
    Single,
    OneOther,
    ZeroOneOther,
    Czech,
    Arabic,
    Slavic,
    Polish,
}

impl Plural {
    fn index(&self, n: usize) -> usize {
        match self {
            Self::Single => 0,
            Self::OneOther => usize::from(n != 1),
            Self::ZeroOneOther => usize::from(n > 1),
            Self::Czech => match n {
                1 => 0,
                2..=4 => 1,
                _ => 2,
            },
            Self::Arabic => match n {
                0..=2 => n,
                _ => match n % 100 {
                    3..=10 => 3,
                    11..=99 => 4,
                    _ => 5,
                },
            },
            Self::Slavic if n % 10 == 1 && n % 100 != 11 => 0,
            Self::Polish if n == 1 => 0,
            Self::Slavic | Self::Polish
                if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) =>
            {
                1
            }
            Self::Slavic | Self::Polish => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language(u8);

impl Language {
    pub const ENGLISH: Language = Language(0);

    pub fn offered() -> impl ExactSizeIterator<Item = Language> {
        (0..LOCALES.len()).map(|i| Self(i as u8))
    }

    fn locale(self) -> &'static Locale {
        &LOCALES[self.index()]
    }

    pub fn index(self) -> usize {
        usize::from(self.0)
    }

    pub fn code(self) -> &'static str {
        self.locale().code
    }

    pub fn name(self) -> &'static str {
        self.locale().name
    }

    pub(crate) fn date_order(self) -> Option<DateFormat> {
        self.locale().dates
    }

    pub fn from_code(code: &str) -> Option<Language> {
        Self::offered().find(|l| l.code().eq_ignore_ascii_case(code))
    }

    fn from_tag(tag: &str) -> Option<Language> {
        let tag = tag.split(['.', '@']).next()?.replace('_', "-");
        let mut parts = tag.split('-');
        let language = parts.next()?;
        if language.eq_ignore_ascii_case("en") {
            let british = parts.any(|part| {
                ["GB", "AU", "NZ", "IE", "ZA", "IN"]
                    .iter()
                    .any(|code| part.eq_ignore_ascii_case(code))
            });
            return Self::from_code(if british { "en-GB" } else { "en-US" });
        }
        Self::from_code(&tag).or_else(|| Self::from_code(language))
    }

    pub fn system() -> Language {
        // The simulated system stays English when a test changes the UI language.
        if PINNED.get().is_some() {
            return Self::ENGLISH;
        }
        sys_locale::get_locale()
            .and_then(|tag| Self::from_tag(&tag))
            .unwrap_or(Self::ENGLISH)
    }

    fn lookup(self, context: &str, text: &str, form: usize) -> Option<&'static str> {
        self.locale().catalog.as_ref()?.lookup(context, text, form)
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static PINNED: Cell<Option<Language>> = const { Cell::new(None) };
}

/// Isolate the language of a window test from other tests in this process.
pub fn pin_language(language: Option<Language>) {
    PINNED.set(language);
}

pub fn set_language(language: Language) {
    if PINNED.get().is_some() {
        PINNED.set(Some(language));
    } else {
        CURRENT.store(language.0, Ordering::Relaxed);
    }
}

pub fn language() -> Language {
    PINNED
        .get()
        .unwrap_or_else(|| Language(CURRENT.load(Ordering::Relaxed)))
}

/// Mark a constant for extraction: `const NAMES: [&str; 2] = [later("Day"), later("Month")]`.
pub const fn later(text: &'static str) -> &'static str {
    text
}

/// `text` in the current language; in English when it has no translation.
pub fn tr(text: &'static str) -> &'static str {
    tr_in(language(), text)
}

/// Texts made where there are no translations (the Discord crate, and errors
/// carried up from the audio and the stream), translated as they show.
const ELSEWHERE: &[&str] = &[
    later("Classic palettes"),
    later("Discord voice disconnected. Join again to reconnect."),
    later("The speakers didn't open in time."),
    later("Could not open your speakers. Choose another device."),
    later("The microphone didn't open in time."),
    later("Could not open your microphone. Check permissions or choose another device."),
    later("Could not start your camera. It may be in use by another app."),
    later("Screen sharing was cancelled, or this desktop has no screen sharing dialog."),
    later("Screen sharing isn't available on this system."),
    later("That screen or window is gone."),
    later("That screen is gone."),
    later("The selected audio window is no longer available"),
    later("Audio devices are unavailable. Check your system's audio service and permissions."),
    later("Yapfast couldn't open the speakers."),
    later("Slow down! You're clicking too fast."),
    later("Could not share your screen."),
    later("Entire screen"),
    later("Application window"),
    later("No microphone found. Connect a microphone and refresh devices."),
    later("Your microphone isn't connected. Choose another in Voice settings."),
    later("Discord rejected the login. Link Discord again."),
    later("Can't reach Discord."),
    later("Can't reach Discord's file storage."),
    later("Discord didn't open the DM."),
    later("This server has paused invites."),
    later("Discord made no invite."),
    later("Discord didn't take the captcha. Try again."),
    later("Nobody solved the captcha in time. Try again."),
    later("Discord has nobody by that username."),
    later("They don't take friend requests from people they don't know."),
    later("You're already friends."),
    later("This invite is invalid or has expired."),
    later("You're banned from this server."),
    later("You're in as many servers as Discord allows. Leave one to join another."),
    later("This server is full."),
    later("This gift code is invalid or has expired."),
    later("You already have what this gift grants."),
    later("You can't redeem a gift you made."),
    later("That didn't work. Check it and try again."),
    later("Discord asks for two-factor authentication, which Yapfast can't do here."),
    later("You don't have permission to do that in this server."),
    later("Discord says you don't have permission to do that here."),
    later("Discord no longer has that message or channel."),
    later("Discord says the file is too large for your account."),
    later("Discord asked for a captcha. Do this in the Discord app for now."),
    later("Discord didn't list the commands. Try again in a moment."),
    later("Discord is still listing the commands. Try again soon."),
    later("Lost the connection to Discord. Join again when it's back."),
    later("Timed out connecting to Discord."),
    later("Discord isn't connected. Restart Yapfast and try again."),
    later("Discord isn't connected yet. Try again in a moment."),
    later("Discord isn't connected right now. Try again in a moment."),
    later("Discord isn't connected right now"),
    later("Discord is offline."),
    later("Discord didn't answer the search."),
    later("Discord disconnected during the search."),
    later("Discord disconnected while joining voice."),
    later("Discord disconnected while starting the stream."),
    later("Discord disconnected while opening the stream."),
    later("Discord refused the saved login. Link your Discord account again."),
    later("Can't reach Discord. Reconnecting..."),
    later("Join the call before going live."),
    later("Join the call to watch its streams."),
    later("The stream was stopped before it started."),
    later("The stream is full."),
    later("You aren't allowed to stream or watch here."),
    later("The stream ended before it started."),
    later("Discord didn't assign a stream server. Try again."),
    later("Discord invalidated the voice session."),
    later("The code expired."),
    later("Linking was cancelled on the phone."),
    later("Can't reach Discord's login service."),
    later("That doesn't look like a Discord token."),
    later("Accept the message request first"),
    later("That channel is unavailable"),
    later("Discord user"),
    later("Unnamed group"),
    later("No Access"),
    later("Playing"),
    later("Playing on Xbox"),
    later("Playing on PlayStation"),
    later("Streaming"),
    later("Listening to"),
    later("Watching"),
    later("Competing in"),
    later("Favorite Game"),
    later("Games in Rotation"),
    later("Want to Play"),
    later("Games I Like"),
    later("This invite isn't to a server."),
    later(
        "You subscribe to Nitro through another provider, such as an app store, so you can't redeem Nitro gifts.",
    ),
    later("Discord asks to confirm with two-factor authentication."),
    later("Discord returned different accounts while linking. Try again."),
    later("Discord is still getting these threads ready to search. Try again in a moment."),
    later(
        "Discord refused this login. Unlock the credential store and log out before linking again.",
    ),
    later("Discord refused the Gateway configuration. Check for a Yapfast update."),
    later(
        "Discord keeps ending the connection, so Yapfast stopped reconnecting. Restart Yapfast to try again.",
    ),
    later("Discord didn't assign a voice server. Try again."),
    later("Going live again replaced this attempt."),
    later("Watching again replaced this attempt."),
    later("That isn't a stream Yapfast knows how to watch."),
];

/// The same with a name, a number or a reason in them.
const ELSEWHERE_WITH: &[&str] = &[
    later("Playing {}"),
    later("Streaming {}"),
    later("Listening to {}"),
    later("Watching {}"),
    later("Competing in {}"),
    later("Screen {}"),
    later("Lost the stream connection: {}"),
    later("Lost the stream: {}"),
    later("Discord asks Yapfast to slow down. Try again in {} s."),
    later(
        "Discord refused too many of Yapfast's requests lately, so Yapfast stopped asking. Try again in {} min.",
    ),
    later(
        "You started 8 new DMs in the last few minutes, and Discord treats more as spam. Try again in {} min.",
    ),
    later("Discord refused: {}"),
    later("Discord answered {}."),
];

/// Has the texts the Discord crate words itself read in this language.
pub fn translate_discord() {
    yapfast_discord::words::translate_with(tr);
}

/// A text made elsewhere (see [`ELSEWHERE`]) in the current language; any
/// other as it is.
pub fn known(text: &str) -> String {
    if let Some(whole) = whole(text) {
        return whole.to_owned();
    }
    filled(text, ELSEWHERE_WITH.iter().copied()).unwrap_or_else(|| text.to_owned())
}

/// A reason from the Discord crate in the current language. Only whole
/// sentences of its own count, never what a person may have named something.
fn reason(text: &str) -> Option<String> {
    let sentence = |form: &&str| form.ends_with('.') && form.len() > 20;
    whole(text)
        .map(str::to_owned)
        .or_else(|| filled(text, ELSEWHERE_WITH.iter().copied().filter(sentence)))
}

/// `text` in the current language, where it's one of `forms` filled in.
fn filled(text: &str, mut forms: impl Iterator<Item = &'static str>) -> Option<String> {
    forms.find_map(|form| {
        let (before, after) = form.split_once("{}").unwrap_or((form, ""));
        let value = text.strip_prefix(before)?.strip_suffix(after)?;
        Some(tr(form).replacen("{}", value, 1))
    })
}

fn whole(text: &str) -> Option<&'static str> {
    ELSEWHERE
        .iter()
        .find(|whole| **whole == text)
        .map(|whole| tr(whole))
}

/// `text` in `language`.
pub fn tr_in(language: Language, text: &'static str) -> &'static str {
    language.lookup("", text, 0).unwrap_or(text)
}

/// `text` as `context` tells it apart from the same words elsewhere, in the
/// current language.
pub fn tr_ctx(context: &'static str, text: &'static str) -> &'static str {
    tr_ctx_in(language(), context, text)
}

pub fn tr_ctx_in(language: Language, context: &'static str, text: &'static str) -> &'static str {
    language.lookup(context, text, 0).unwrap_or(text)
}

/// `text` with its `{}` filled in order, and `{0}`, `{1}` by place, from
/// `values`; so a language can put them in the order its sentence needs.
pub fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut next = values.iter().copied();
    render(text, |field| {
        if field.is_empty() {
            next.next()
        } else {
            values.get(field.parse::<usize>().ok()?).copied()
        }
    })
}

pub(crate) fn named(text: &str, values: &[(&str, &dyn Display)]) -> String {
    render(text, |field| {
        values
            .iter()
            .find(|(key, _)| *key == field)
            .map(|(_, value)| *value)
    })
}

/// Write values directly into one buffer. Never interpret braces in a value.
fn render<'a>(mut text: &str, mut value: impl FnMut(&str) -> Option<&'a dyn Display>) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    while let Some((before, after)) = text.split_once('{') {
        let Some((field, rest)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        match value(field) {
            // A reason told by the Discord crate is translated here.
            Some(value) => {
                let value = value.to_string();
                match reason(&value) {
                    Some(value) => out.push_str(&value),
                    None => out.push_str(&value),
                }
            }
            None => write!(out, "{{{field}}}").unwrap(),
        }
        text = rest;
    }
    out.push_str(text);
    out
}

/// A counted text, `one` for 1 and `other` for the rest in English, in the
/// form the current language gives `n`, with `{n}` replaced by the count.
pub fn trn(one: &'static str, other: &'static str, n: usize) -> String {
    trn_in(language(), one, other, n)
}

pub fn trn_in(language: Language, one: &'static str, other: &'static str, n: usize) -> String {
    let index = language.locale().plural.index(n);
    let english = if n == 1 { one } else { other };
    let form = language.lookup("", one, index).unwrap_or(english);
    named(form, &[("n", &n)])
}

#[cfg(test)]
#[path = "../build/po.rs"]
mod po;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_made_elsewhere_are_translated_as_they_show() {
        pin_language(Language::from_code("es"));
        assert_eq!(known("Entire screen"), "Pantalla completa");
        assert_eq!(known("Playing Factorio"), "Jugando a Factorio");
        assert_eq!(known("Fray's window"), "Fray's window");
        assert_eq!(
            fill(tr("Couldn't vote: {}"), &[&"Discord is offline."]),
            "No se ha podido votar: Discord está desconectado."
        );
        pin_language(None);
    }

    #[test]
    fn fill_puts_values_in_by_order_or_place() {
        assert_eq!(fill("Kick {}", &[&"Sam"]), "Kick Sam");
        assert_eq!(fill("{} of {}", &[&2, &5]), "2 of 5");
        assert_eq!(fill("{1} von {0}", &[&5, &2]), "2 von 5");
        assert_eq!(fill("{name} stays", &[&1]), "{name} stays");
        assert_eq!(fill("open {", &[&1]), "open {");
        assert_eq!(
            named("{name}: {count}", &[("name", &"{count}"), ("count", &4)]),
            "{count}: 4"
        );
    }

    fn german() -> Language {
        Language::from_code("de").unwrap()
    }

    #[test]
    fn language_choices_round_trip_by_code() {
        for language in Language::offered() {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        assert_eq!(Language::ENGLISH.code(), "en-US");
        assert_eq!(german().name(), "Deutsch");
        assert_eq!(Language::from_tag("en_US.UTF-8"), Some(Language::ENGLISH));
        assert_eq!(Language::from_tag("en-AU").unwrap().code(), "en-GB");
        assert_eq!(Language::from_tag("de_AT"), Some(german()));
        for (tag, code) in [
            ("pt_BR.UTF-8", "pt"),
            ("zh-Hans-CN", "zh"),
            ("es-419", "es"),
            ("ar_EG", "ar"),
        ] {
            assert_eq!(Language::from_tag(tag).unwrap().code(), code);
        }
        assert_eq!(Language::from_tag("xx"), None);
    }

    #[test]
    fn compiled_catalog_distinguishes_context_and_number() {
        let de = german();
        assert_eq!(tr_in(de, "Next"), "Weiter");
        assert_eq!(tr_ctx_in(de, "month", "May"), "Mai");
        assert_eq!(tr_ctx_in(de, "unknown", "May"), "May");
        assert_eq!(
            trn_in(de, "{n} other", "{n} others", 2),
            "2 weitere Personen"
        );
    }

    #[test]
    fn plural_forms_count_as_each_language_does() {
        assert_eq!(Plural::Single.index(17), 0);
        assert_eq!(Plural::OneOther.index(0), 1);
        assert_eq!(Plural::ZeroOneOther.index(0), 0);
        assert_eq!(
            [0, 1, 2, 4, 5, 21].map(|n| Plural::Czech.index(n)),
            [2, 0, 1, 1, 2, 2]
        );
        assert_eq!(
            [0, 1, 2, 3, 10, 11, 99, 100, 101, 102, 103].map(|n| Plural::Arabic.index(n)),
            [0, 1, 2, 3, 3, 4, 4, 5, 5, 5, 3]
        );
        let counts = [1, 2, 5, 11, 12, 21, 22, 25];
        assert_eq!(
            counts.map(|n| Plural::Slavic.index(n)),
            [0, 1, 2, 2, 2, 0, 1, 2]
        );
        assert_eq!(
            counts.map(|n| Plural::Polish.index(n)),
            [0, 1, 2, 2, 2, 2, 1, 2]
        );
    }

    #[test]
    fn compiled_plural_forms_follow_the_locale() {
        let days = |code, n| trn_in(Language::from_code(code).unwrap(), "{n} day", "{n} days", n);
        assert_eq!(days("ja", 7), "7 日");
        assert_eq!(days("cs", 3), "3 dny");
        assert_eq!(days("cs", 5), "5 dní");
        assert_eq!(days("ar", 2), "يومان");
        assert_eq!(days("ar", 5), "5 أيام");
        assert_eq!(days("ar", 11), "11 يومًا");
        assert_eq!(days("ar", 100), "100 يوم");
    }

    #[test]
    fn a_po_file_gives_texts_forms_and_contexts() {
        let po = r#"
msgid ""
msgstr ""
"Plural-Forms: nplurals=2; plural=(n != 1);\n"

#: src/x.rs:1
msgid "Hello"
msgstr "Hallo"

msgctxt "month"
msgid "May"
msgstr "Mai"

#, fuzzy
msgid "Fuzzy"
msgstr "Unsicher"

msgid "Untranslated"
msgstr ""

msgid "{n} file"
msgid_plural "{n} files"
msgstr[0] "{n} Datei"
msgstr[1] "{n} Dateien"

msgid "Two "
"lines \"quoted\"\n"
msgstr "Zwei "
"Zeilen"
"#;
        let entries = super::po::parse(po);
        let key = |id: &str| (String::new(), id.to_owned());
        assert_eq!(entries[&key("Hello")], ["Hallo"]);
        assert_eq!(entries[&("month".into(), "May".into())], ["Mai"]);
        assert!(!entries.contains_key(&key("Fuzzy")));
        assert!(!entries.contains_key(&key("Untranslated")));
        assert_eq!(entries[&key("{n} file")], ["{n} Datei", "{n} Dateien"]);
        assert_eq!(entries[&key("Two lines \"quoted\"\n")], ["Zwei Zeilen"]);
        assert_eq!(entries.len(), 4);
    }

    #[test]
    fn untranslated_texts_read_in_english() {
        assert_eq!(
            tr_in(german(), "No such text anywhere"),
            "No such text anywhere"
        );
        assert_eq!(tr_in(Language::ENGLISH, "Activity"), "Activity");
        assert_eq!(
            trn_in(
                Language::ENGLISH,
                "{n} mutual friend",
                "{n} mutual friends",
                1
            ),
            "1 mutual friend"
        );
        assert_eq!(
            trn_in(
                Language::ENGLISH,
                "{n} mutual friend",
                "{n} mutual friends",
                5
            ),
            "5 mutual friends"
        );
    }

    #[test]
    fn a_pinned_language_stays_on_its_thread() {
        let german = german();
        std::thread::spawn(move || {
            pin_language(Some(german));
            assert_eq!(language(), german);
            set_language(Language::ENGLISH);
            assert_eq!(language(), Language::ENGLISH);
            set_language(german);
            assert_eq!(tr("Activity"), tr_in(german, "Activity"));
        })
        .join()
        .unwrap();
        assert_eq!(language(), Language::ENGLISH, "the process's is unchanged");
    }

    #[test]
    fn names_and_counts_fill_in() {
        // The process-wide language is left alone, since other tests read it.
        assert_eq!(fill(tr("Message @{}"), &[&"sam"]), "Message @sam");
        assert_eq!(fill(tr("Message #{}"), &[&"dev"]), "Message #dev");
        assert_eq!(fill(tr("{0} and {1}"), &[&"a", &"b"]), "a and b");
    }
}
