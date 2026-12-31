//! Discord's own sounds, for Settings → Sounds → Discord's sounds: which of
//! its web client's files each of Yapfast's sounds and call tones is, and
//! downloading them. Yapfast ships none of them. They come from Discord's own
//! site, on this device, once the person asks.

use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use tokio::task::JoinSet;
use yapfast_discord::api::Api;

use crate::themes::media::{SoundSlot, seconds};

/// Each slot's sound, as Discord's client names it, and its file under
/// `https://discord.com/assets/`, named by a hash of what's in it: it only
/// changes when Discord changes the sound. The web bundle has them as
/// `"./user_join.mp3"`. Mentions play the message sound, as there; its
/// `mention1` isn't used.
pub const SOUNDS: [(SoundSlot, &str, &str); 22] = [
    (SoundSlot::Join, "user_join", "b135ff6c8e091b43"),
    (SoundSlot::Leave, "user_leave", "7b9a183742515fc2"),
    (SoundSlot::Disconnect, "disconnect", "dd0911025fe00b2e"),
    (SoundSlot::Moved, "user_moved", "4003230e4086b680"),
    (SoundSlot::Mute, "mute", "2d3b4ba32c34c862"),
    (SoundSlot::Unmute, "unmute", "e74c4a06134a20e4"),
    (SoundSlot::Deafen, "deafen", "529ff198eac567af"),
    (SoundSlot::Undeafen, "undeafen", "b150f03c89944403"),
    (SoundSlot::CameraOn, "camera_on", "855607d0932ea396"),
    (SoundSlot::CameraOff, "camera_off", "b1dd204729fe78b4"),
    (SoundSlot::Message, "message1", "3ed22d14f3c30bc4"),
    (SoundSlot::CurrentChannel, "message3", "4f53c2f31ea0cdd8"),
    (SoundSlot::Mention, "message1", "3ed22d14f3c30bc4"),
    (
        SoundSlot::ViewerJoin,
        "stream_user_joined",
        "3d2af2764581bb2e",
    ),
    (
        SoundSlot::ViewerLeave,
        "stream_user_left",
        "24ae9dc0184bd570",
    ),
    (SoundSlot::StreamStart, "stream_started", "abe52a3c92953edb"),
    (SoundSlot::StreamStop, "stream_ended", "cbff07b5a83e0321"),
    (
        SoundSlot::ActivityStart,
        "activity_launch",
        "a71f183dc4de32a3",
    ),
    (SoundSlot::PttActivate, "ptt_start", "f5c8ec31889c5317"),
    (SoundSlot::PttDeactivate, "ptt_stop", "34b5969be3a063ba"),
    (SoundSlot::Ring, "call_ringing", "c2a7111bb44b8da0"),
    (SoundSlot::Ringback, "call_calling", "5146737af413d88e"),
];

/// How loud Discord's client plays its sounds, and its ringing, against the
/// files.
const EVENT_VOLUME: f32 = 0.4;
const RING_VOLUME: f32 = 1.0;

/// Where Yapfast's own sounds peak, so that twice the volume still fits.
const EVENT_PEAK: f32 = 0.25;

/// The largest file taken; the largest there is is 128 KiB.
const MOST_BYTES: usize = 1 << 20;

/// Downloads them all, each as 48 kHz interleaved stereo as loud as Discord's
/// client plays it. One that doesn't come, or doesn't play, fails them all.
pub async fn download() -> Result<Vec<(SoundSlot, Vec<i16>)>> {
    download_all(
        SOUNDS
            .iter()
            .map(|(slot, name, file)| (*slot, *name, (*file).to_owned()))
            .collect(),
    )
    .await?
    .into_iter()
    .collect()
}

async fn download_all(
    files: Vec<(SoundSlot, &'static str, String)>,
) -> Result<Vec<Result<(SoundSlot, Vec<i16>)>>> {
    let api = Arc::new(Api::anonymous()?);
    let count = files.len();
    let mut downloads = JoinSet::new();
    for (slot, name, file) in files {
        let api = api.clone();
        downloads.spawn(async move {
            let data = api
                .web_asset(&format!("{file}.mp3"), MOST_BYTES)
                .await
                .with_context(|| format!("could not download {name}"))?;
            let samples = tokio::task::spawn_blocking(move || decode(slot, &data))
                .await?
                .with_context(|| format!("could not read {name}"))?;
            anyhow::Ok((slot, samples))
        });
    }
    let mut sounds = Vec::with_capacity(count);
    while let Some(sound) = downloads.join_next().await {
        sounds.push(sound?);
    }
    Ok(sounds)
}

/// Discord's sounds for a time of the year, such as Halloween's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundEvent {
    /// Names the folder its sounds are kept in.
    pub id: String,
    /// When it starts and ends, in Unix seconds.
    pub from: u64,
    pub to: u64,
    pub sounds: Vec<(SoundSlot, String)>,
}

impl SoundEvent {
    pub fn on_at(&self, now: u64) -> bool {
        (self.from..self.to).contains(&now)
    }
}

/// The events this version knows of, for when the list can't be reached.
pub const EVENTS: &str = include_str!("../../../assets/sound-events.json");

/// The same list as it is now: a new event, or a date Discord moved, needs
/// no new version of Yapfast.
const EVENTS_NOW: &str =
    "https://raw.githubusercontent.com/donQ18/yapfast/mod/assets/sound-events.json";

/// Reads a list of events. One that names a sound or a file this version
/// can't take is left out; a file is only ever one of Discord's own assets,
/// by its hash.
pub fn parse_events(json: &str) -> Result<Vec<SoundEvent>> {
    #[derive(serde::Deserialize)]
    struct List {
        events: Vec<Listed>,
    }
    #[derive(serde::Deserialize)]
    struct Listed {
        id: String,
        from: String,
        to: String,
        sounds: std::collections::BTreeMap<String, String>,
    }
    let list: List = serde_json::from_str(json)?;
    let time = |text: &str| yapfast_discord::message::iso_ms(text).map(|ms| ms / 1000);
    let plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    Ok(list
        .events
        .into_iter()
        .filter_map(|listed| {
            let sounds: Option<Vec<_>> = listed
                .sounds
                .into_iter()
                .map(|(slot, file)| {
                    let hash = (8..=64).contains(&file.len())
                        && file.bytes().all(|byte| byte.is_ascii_hexdigit());
                    let slot = SoundSlot::named(&slot).filter(|slot| !slot.interface())?;
                    hash.then_some((slot, file))
                })
                .collect();
            let named = (1..=40).contains(&listed.id.len()) && listed.id.bytes().all(plain);
            Some(SoundEvent {
                from: time(&listed.from)?,
                to: time(&listed.to)?,
                sounds: sounds.filter(|sounds| named && !sounds.is_empty())?,
                id: listed.id,
            })
        })
        .collect())
}

/// Downloads the list of events as it is now.
pub async fn events_now() -> Result<String> {
    let data = Api::anonymous()?.own_file(EVENTS_NOW, 256 << 10).await?;
    Ok(String::from_utf8(data)?)
}

/// Downloads an event's sounds: those that come, as one Discord moved
/// shouldn't take the others with it.
pub async fn download_event(event: &SoundEvent) -> Result<Vec<(SoundSlot, Vec<i16>)>> {
    download_all(
        event
            .sounds
            .iter()
            .map(|(slot, file)| (*slot, slot.name(), file.clone()))
            .collect(),
    )
    .await?
    .into_iter()
    .filter_map(|sound| {
        sound
            .inspect_err(|error| {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "a sound of the event is missing"
                );
            })
            .ok()
            .map(Ok)
    })
    .collect()
}

fn decode(slot: SoundSlot, data: &[u8]) -> Result<Vec<i16>> {
    let mut samples = crate::soundboard::decode(data)?;
    ensure!(seconds(&samples) <= slot.longest(), "it is too long");
    let peak = samples
        .iter()
        .map(|sample| sample.unsigned_abs())
        .max()
        .unwrap_or(0);
    let gain = if matches!(slot, SoundSlot::Ring | SoundSlot::Ringback) {
        RING_VOLUME
    } else {
        let peak = f32::from(peak.max(1)) / f32::from(i16::MAX);
        EVENT_VOLUME.min(EVENT_PEAK / peak)
    };
    for sample in &mut samples {
        *sample = (f32::from(*sample) * gain) as i16;
    }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ring::Tone, sounds::Sound};

    #[test]
    fn every_sound_and_tone_has_discords() {
        let slots: std::collections::BTreeSet<_> = SOUNDS.iter().map(|sound| sound.0).collect();
        assert_eq!(slots.len(), SOUNDS.len());
        for sound in Sound::ALL {
            assert!(slots.contains(&SoundSlot::of_sound(sound)), "{sound:?}");
        }
        assert!(slots.contains(&SoundSlot::Ring) && slots.contains(&SoundSlot::Ringback));
        assert_eq!(slots.len(), Sound::ALL.len() + Tone::ALL.len());
    }

    #[test]
    fn the_seasons_sounds_are_on_in_their_dates_and_come_only_from_discord() {
        let events = parse_events(EVENTS).unwrap();
        assert_eq!(events.len(), 2, "every one listed can be read");
        let at = |text: &str| yapfast_discord::message::iso_ms(text).unwrap() / 1000;
        let on = |text: &str| {
            let now = at(text);
            events
                .iter()
                .find(|event| event.on_at(now))
                .map(|event| &event.id[..])
        };
        assert_eq!(on("2026-12-14T16:59:59Z"), None);
        assert_eq!(on("2026-12-31T23:00:00Z"), Some("winter-2026"));
        assert_eq!(on("2027-01-04T17:00:00Z"), None);
        assert_eq!(on("2027-10-31T20:00:00Z"), Some("halloween-2027"));
        // Anything but one of Discord's assets by its hash is left out.
        for file in ["../../evil", "https://example.com/a", "abc"] {
            let list = format!(
                r#"{{"events":[{{"id":"x","from":"2026-01-01T00:00:00Z","to":"2027-01-01T00:00:00Z","sounds":{{"join":"{file}"}}}}]}}"#
            );
            assert_eq!(parse_events(&list).unwrap(), []);
        }
    }

    #[test]
    fn events_leave_room_for_twice_the_volume() {
        let tone = include_bytes!("../../../testing/fixtures/soundboard-tone.mp3");
        let peak = |slot| {
            let samples = decode(slot, tone).unwrap();
            samples.iter().map(|s| s.unsigned_abs()).max().unwrap()
        };
        let most = (EVENT_PEAK * f32::from(i16::MAX)) as u16 + 1;
        assert!(peak(SoundSlot::Message) <= most);
        assert!(peak(SoundSlot::Message) < peak(SoundSlot::Ring));
        assert!(decode(SoundSlot::Message, b"<!doctype html>").is_err());
    }
}
