//! What was heard of the current song, for Yandex and for the history on this computer.
use super::*;
use imusic_core::history::{self, Played};
use imusic_core::wave::{self, Play};
use std::sync::atomic::AtomicU32;

pub(super) struct Listening {
    play: Play,
    id: String,
    track: Track,
    label: String,
    started: u64,
    at: u64,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
fn new_id() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    format!("{:012x}-{:04x}-{:04x}", now_ms(), std::process::id() & 0xffff, COUNT.fetch_add(1, Ordering::Relaxed) & 0xffff)
}

impl Engine {
    /// The current song has begun to sound. To go on with it after a new output is the same listening.
    pub(super) fn listening_begins(&mut self) {
        let Some(track) = self.state.now_playing.clone() else { return };
        if self.listening.as_ref().is_some_and(|l| l.track.uri == track.uri) {
            return;
        }
        self.listening_ends(false);
        let play = Play { track: track.uri.clone(), context: self.queue.context_uri.clone(), duration_ms: track.duration_ms, played_ms: 0, position_ms: 0, finished: false };
        let new = Listening { play, id: new_id(), label: self.queue.context_label.clone(), started: now_ms(), at: self.state.position_ms, track };
        let (api, play, id) = (self.loader.api.clone(), new.play.clone(), new.id.clone());
        self.loader.spawn(async move { wave::report_start(&api, &play, &id).await });
        self.listening = Some(new);
    }

    /// Counts the time that was heard. A jump is not heard.
    pub(super) fn listening_at(&mut self, position: u64) {
        let Some(l) = &mut self.listening else { return };
        l.play.played_ms += position.checked_sub(l.at).filter(|d| *d < 2_000).unwrap_or(0);
        l.at = position;
    }

    pub(super) fn listening_ends(&mut self, finished: bool) {
        let Some(mut l) = self.listening.take() else { return };
        l.play.finished = finished;
        l.play.position_ms = l.at;
        if l.play.counts() && !cfg!(test) {
            let played = Played { track: l.track, context: l.play.context.clone(), label: l.label, at: l.started, played_ms: l.play.played_ms };
            // The folder of this account, even if another one is open by the time it is written.
            let folder = self.loader.api.session().folder().to_owned();
            std::thread::spawn(move || history::add(&folder, played));
        }
        let (api, play, id) = (self.loader.api.clone(), l.play, l.id);
        self.loader.spawn(async move { wave::report_end(&api, &play, &id).await });
    }

    /// Before a song is loaded: the one before it is over, unless it is the same one at another place.
    pub(super) fn listening_changes(&mut self, uri: &str) {
        let same = self.pending_seek.is_some() && self.listening.as_ref().is_some_and(|l| l.track.uri == uri);
        if !same {
            self.listening_ends(false)
        }
    }
}
