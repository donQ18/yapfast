//! Sound files in place of Yapfast's sounds and call tones, kept on this
//! device decoded, as 48 kHz interleaved stereo PCM: the person's own in
//! `custom-sounds/`, and Discord's, once they ask for them, in its `discord/`
//! ([`yapfast_core::client_sounds`]). Each is read as it plays, so none is
//! held between plays.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use yapfast_core::i18n::tr;

use yapfast_core::{
    client_sounds::{self, SoundEvent},
    ring::Tone,
    sounds::RATE,
    themes::media::{self, SoundSlot},
};

/// What a sound plays while the custom set is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    /// What it plays without the custom set: the theme's sound, the set's
    /// sound or the call tone.
    #[default]
    Default,
    /// The file uploaded for it.
    File,
}

/// Whose files a folder here keeps.
#[derive(Clone, Copy)]
enum Whose {
    Own,
    Discord,
}

/// Which sounds have files here, and Discord's sounds on their way.
#[derive(Default)]
pub(crate) struct CustomSounds {
    /// Yapfast's data folder.
    root: PathBuf,
    uploaded: BTreeSet<SoundSlot>,
    discord: BTreeSet<SoundSlot>,
    pub downloading: bool,
    /// The last download failed.
    pub failed: bool,
    /// The time of the year's sounds that are here.
    season: Option<Season>,
}

/// An event of Discord's whose sounds are here.
struct Season {
    event: SoundEvent,
    slots: BTreeSet<SoundSlot>,
}

impl CustomSounds {
    /// Looks for the files in Yapfast's data folder.
    pub fn open(root: &Path) -> Self {
        let mut sounds = Self {
            root: root.to_owned(),
            ..Self::default()
        };
        sounds.uploaded = found(root, Whose::Own);
        sounds.discord = found(root, Whose::Discord);
        sounds.season = Season::here(root);
        sounds
    }

    /// The time of the year's sound for `slot`, from the event's start to
    /// its end.
    pub fn seasons(&self, slot: SoundSlot) -> Option<PathBuf> {
        let season = self.season.as_ref()?;
        (season.slots.contains(&slot) && season.event.on_at(now()))
            .then(|| slot_path(&season_folder(&self.root, &season.event.id), slot))
    }

    /// Looks again for the time of the year's sounds, once
    /// [`follow_season`] ends.
    pub fn season_followed(&mut self) {
        self.season = Season::here(&self.root);
    }

    pub fn has_own(&self, slot: SoundSlot) -> bool {
        self.uploaded.contains(&slot)
    }

    /// The person's own file for `slot`.
    pub fn own(&self, slot: SoundSlot) -> Option<PathBuf> {
        self.has_own(slot)
            .then(|| path(&self.root, slot, Whose::Own))
    }

    /// Discord's sound for `slot`.
    pub fn discords(&self, slot: SoundSlot) -> Option<PathBuf> {
        self.discord
            .contains(&slot)
            .then(|| path(&self.root, slot, Whose::Discord))
    }

    /// Any of Discord's sounds is here, so its set can be chosen.
    pub fn any_discords(&self) -> bool {
        !self.discord.is_empty()
    }

    /// Every one of Discord's sounds is here. A download from before Yapfast
    /// had one of its sounds misses that one.
    pub fn has_discords(&self) -> bool {
        client_sounds::SOUNDS
            .iter()
            .all(|(slot, ..)| self.discord.contains(slot))
    }

    /// Keeps the person's own file for `slot`.
    pub fn upload(&mut self, slot: SoundSlot, samples: &[i16]) -> io::Result<()> {
        let path = path(&self.root, slot, Whose::Own);
        let folder = path.parent().expect("a custom sound has a folder");
        fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        write(file.as_file_mut(), samples)?;
        file.persist(path).map_err(|error| error.error)?;
        self.uploaded.insert(slot);
        Ok(())
    }

    pub fn remove(&mut self, slot: SoundSlot) -> io::Result<()> {
        gone(fs::remove_file(path(&self.root, slot, Whose::Own)))?;
        self.uploaded.remove(&slot);
        Ok(())
    }

    /// Looks again for Discord's sounds, once [`download_discords`] ends.
    pub fn downloaded(&mut self) {
        self.downloading = false;
        self.failed = false;
        self.discord = found(&self.root, Whose::Discord);
    }

    pub fn remove_discords(&mut self) -> io::Result<()> {
        gone(fs::remove_dir_all(folder(&self.root, Whose::Discord)))?;
        self.discord.clear();
        Ok(())
    }
}

pub(crate) fn ring_slot(tone: Tone) -> SoundSlot {
    match tone {
        Tone::Incoming => SoundSlot::Ring,
        Tone::Outgoing => SoundSlot::Ringback,
    }
}

fn folder(root: &Path, whose: Whose) -> PathBuf {
    let own = root.join("custom-sounds");
    match whose {
        Whose::Own => own,
        Whose::Discord => own.join("discord"),
    }
}

fn path(root: &Path, slot: SoundSlot, whose: Whose) -> PathBuf {
    slot_path(&folder(root, whose), slot)
}

fn slot_path(folder: &Path, slot: SoundSlot) -> PathBuf {
    folder.join(format!("{}.pcm", slot.name()))
}

fn now() -> u64 {
    yapfast_core::clock::now_ms() / 1000
}

/// Where the events' own sounds and the list of them are.
fn seasons(root: &Path) -> PathBuf {
    folder(root, Whose::Own).join("events")
}

fn season_folder(root: &Path, id: &str) -> PathBuf {
    seasons(root).join(id)
}

/// The event going on now, as the list last downloaded has it, or the one
/// this version came with.
fn going_on(root: &Path) -> Option<SoundEvent> {
    let list = read(&seasons(root).join("events.json"), 256 << 10)
        .ok()
        .and_then(|bytes| client_sounds::parse_events(std::str::from_utf8(&bytes).ok()?).ok())
        .or_else(|| client_sounds::parse_events(client_sounds::EVENTS).ok())?;
    let now = now();
    list.into_iter().find(|event| event.on_at(now))
}

impl Season {
    fn here(root: &Path) -> Option<Self> {
        let event = going_on(root)?;
        let folder = season_folder(root, &event.id);
        let slots: BTreeSet<_> = event
            .sounds
            .iter()
            .map(|(slot, _)| *slot)
            .filter(|&slot| whole(&slot_path(&folder, slot), slot))
            .collect();
        (!slots.is_empty()).then_some(Self { event, slots })
    }
}

/// Keeps up with Discord's events: reads the list of them, downloads the
/// sounds of the one going on, and deletes those of the ones over.
pub(crate) async fn follow_season(root: PathBuf) -> anyhow::Result<()> {
    let kept = seasons(&root);
    fs::create_dir_all(&kept)?;
    match client_sounds::events_now().await {
        // A list this version can't read doesn't take the last one's place.
        Ok(list) if client_sounds::parse_events(&list).is_ok() => {
            fs::write(kept.join("events.json"), list)?;
        }
        Ok(_) => tracing::warn!("the list of sound events couldn't be read"),
        Err(error) => tracing::info!(error = format!("{error:#}"), "no new list of sound events"),
    }
    let event = going_on(&root);
    for entry in fs::read_dir(&kept)? {
        let entry = entry?;
        let current = event
            .as_ref()
            .is_some_and(|event| entry.file_name() == event.id.as_str());
        if entry.file_type()?.is_dir() && !current {
            gone(fs::remove_dir_all(entry.path()))?;
        }
    }
    let Some(event) = event else {
        return Ok(());
    };
    // Which files these are, as Discord may change one in the middle.
    let files: String = event
        .sounds
        .iter()
        .map(|(slot, file)| format!("{} {file}\n", slot.name()))
        .collect();
    let folder = season_folder(&root, &event.id);
    if fs::read_to_string(folder.join("files")).is_ok_and(|kept| kept == files) {
        return Ok(());
    }
    let sounds = client_sounds::download_event(&event).await?;
    if sounds.is_empty() {
        return Ok(());
    }
    let new = tempfile::tempdir_in(&kept)?;
    for (slot, samples) in &sounds {
        write(&mut File::create(slot_path(new.path(), *slot))?, samples)?;
    }
    // Without it, the next look tries again for those missing.
    if sounds.len() == event.sounds.len() {
        fs::write(new.path().join("files"), files)?;
    }
    gone(fs::remove_dir_all(&folder))?;
    fs::rename(new.path(), &folder)?;
    drop(new.keep());
    Ok(())
}

/// Whether a kept sound is a whole file no longer than it may last.
fn whole(path: &Path, slot: SoundSlot) -> bool {
    let most = (slot.longest() * RATE as f32) as u64 * 4;
    match fs::metadata(path) {
        Ok(file) => (1..=most).contains(&file.len()) && file.len().is_multiple_of(4),
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(?slot, %error, "could not read a custom sound");
            }
            false
        }
    }
}

/// The sounds with a whole file of `whose` that's no longer than they may
/// last.
fn found(root: &Path, whose: Whose) -> BTreeSet<SoundSlot> {
    client_sounds::SOUNDS
        .iter()
        .map(|(slot, ..)| *slot)
        .filter(|&slot| whole(&path(root, slot, whose), slot))
        .collect()
}

pub(crate) fn decode(slot: SoundSlot, file: &Path) -> Result<Arc<[i16]>, String> {
    let bytes = read(file, media::MAX_SOUND_BYTES).map_err(|error| {
        yapfast_core::i18n::fill(tr("Couldn't read the selected file. {}"), &[&error])
    })?;
    let samples = media::decode_sound(file, &bytes)
        .map_err(|error| yapfast_core::i18n::fill(tr("The selected file {}."), &[&error]))?;
    let longest = slot.longest();
    if media::seconds(&samples) > longest {
        return Err(yapfast_core::i18n::fill(
            yapfast_core::i18n::tr("Use a sound no longer than {} seconds."),
            &[&longest],
        ));
    }
    Ok(samples.into())
}

/// Downloads Discord's sounds and keeps them, all or none.
pub(crate) async fn download_discords(root: PathBuf) -> anyhow::Result<()> {
    let sounds = client_sounds::download().await?;
    tokio::task::spawn_blocking(move || keep_discords(&root, &sounds)).await??;
    Ok(())
}

/// Puts `sounds` in place of Discord's sounds kept before, once every one is
/// written.
pub(crate) fn keep_discords(root: &Path, sounds: &[(SoundSlot, Vec<i16>)]) -> io::Result<()> {
    let own = folder(root, Whose::Own);
    fs::create_dir_all(&own)?;
    let new = tempfile::tempdir_in(&own)?;
    for (slot, samples) in sounds {
        let mut file = File::create(new.path().join(format!("{}.pcm", slot.name())))?;
        write(&mut file, samples)?;
    }
    let kept = folder(root, Whose::Discord);
    gone(fs::remove_dir_all(&kept))?;
    fs::rename(new.path(), kept)?;
    // It's no longer where it would be deleted from.
    drop(new.keep());
    Ok(())
}

fn write(file: &mut File, samples: &[i16]) -> io::Result<()> {
    let mut writer = BufWriter::new(file);
    for sample in samples {
        writer.write_all(&sample.to_le_bytes())?;
    }
    writer.flush()
}

/// A removal's result, where nothing being there is as good.
fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn read(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            tr("The file is too large."),
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_sounds_survive_reopen_and_can_be_replaced_or_removed() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing/fixtures/soundboard-tone.mp3");
        let imported = decode(SoundSlot::Ring, &fixture).unwrap();
        let mut sounds = CustomSounds::open(root);
        assert!(!sounds.has_own(SoundSlot::Message));
        sounds.upload(SoundSlot::Message, &[100, -100]).unwrap();
        sounds.upload(SoundSlot::Ring, &imported).unwrap();
        sounds.upload(SoundSlot::Message, &[1, -1]).unwrap();
        let mut sounds = CustomSounds::open(root);
        let message = sounds.own(SoundSlot::Message).unwrap();
        assert_eq!(fs::read(message).unwrap(), [1, 0, 255, 255]);
        let ring = sounds.own(SoundSlot::Ring).unwrap();
        assert_eq!(fs::metadata(ring).unwrap().len(), imported.len() as u64 * 2);
        assert_eq!(sounds.discords(SoundSlot::Ring), None);

        sounds.remove(SoundSlot::Ring).unwrap();
        sounds.remove(SoundSlot::Ring).unwrap();
        let sounds = CustomSounds::open(root);
        assert!(!sounds.has_own(SoundSlot::Ring));
        assert!(sounds.has_own(SoundSlot::Message));
    }

    #[test]
    fn discords_sounds_are_kept_beside_the_persons_own() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let mut sounds = CustomSounds::open(root);
        sounds.upload(SoundSlot::Join, &[7, 7]).unwrap();
        let discords = |sample: i16| {
            client_sounds::SOUNDS
                .map(|(slot, ..)| (slot, vec![sample; 2]))
                .to_vec()
        };
        // Downloading again replaces them.
        keep_discords(root, &discords(1)).unwrap();
        keep_discords(root, &discords(2)).unwrap();
        sounds.downloaded();
        assert!(sounds.has_discords());
        let mut sounds = CustomSounds::open(root);
        assert!(sounds.has_discords());
        let discords = sounds.discords(SoundSlot::Join).unwrap();
        assert_eq!(fs::read(discords).unwrap(), [2, 0, 2, 0]);
        let own = sounds.own(SoundSlot::Join).unwrap();
        assert_eq!(fs::read(own).unwrap(), [7, 0, 7, 0]);
        let left = fs::read_dir(root.join("custom-sounds")).unwrap().count();
        assert_eq!(left, 2, "nothing half done is left");

        sounds.remove_discords().unwrap();
        sounds.remove_discords().unwrap();
        let sounds = CustomSounds::open(root);
        assert!(!sounds.any_discords());
        assert!(sounds.has_own(SoundSlot::Join));
    }

    #[test]
    fn the_seasons_sounds_play_only_while_it_lasts() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let list = |from: &str, to: &str| {
            format!(
                r#"{{"events":[{{"id":"x","from":"{from}","to":"{to}","sounds":{{"join":"b766ee70384a56ce","leave":"cf2c36fde50eb05d"}}}}]}}"#
            )
        };
        let folder = season_folder(root, "x");
        fs::create_dir_all(&folder).unwrap();
        fs::write(slot_path(&folder, SoundSlot::Join), [1, 0, 1, 0]).unwrap();
        let kept = |list: String| {
            fs::write(seasons(root).join("events.json"), list).unwrap();
            CustomSounds::open(root)
        };
        let sounds = kept(list("2020-01-01T00:00:00Z", "2100-01-01T00:00:00Z"));
        assert!(sounds.seasons(SoundSlot::Join).is_some());
        assert_eq!(sounds.seasons(SoundSlot::Leave), None, "it isn't here");
        assert_eq!(sounds.seasons(SoundSlot::Moved), None, "the event has none");
        let sounds = kept(list("2020-01-01T00:00:00Z", "2021-01-01T00:00:00Z"));
        assert_eq!(sounds.seasons(SoundSlot::Join), None, "it's over");
    }
}
