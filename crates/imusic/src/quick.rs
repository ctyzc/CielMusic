//! Quick search: a small window above all others, opened by a shortcut from any program. A song that is
//! chosen there starts at once, and "My Wave" from it goes on after it.
use super::*;
use rust_glass::winit::window::Window;

/// Size of the window, in points: as high as all the rows and the line of help below them take.
pub const SIZE: (f32, f32) = (640., LIST_TOP + ROWS as f32 * ROW + UNDER);
/// Where the rows begin, and what is left below them.
const LIST_TOP: f32 = 104.;
const UNDER: f32 = 44.;
/// Songs that are shown.
const ROWS: usize = 6;
const ROW: f32 = 52.;
/// Seconds after the last letter before the server is asked.
const PAUSE: f64 = 0.22;
const OPENING: f64 = 0.28;
const LEAVING: f64 = 0.3;

#[derive(Default)]
pub struct Quick {
    pub open: bool,
    query: String,
    /// What the server was asked for last, and the number of that request.
    asked: String,
    serial: u64,
    loading: bool,
    /// When the listener typed last.
    typed: f64,
    found: Vec<Track>,
    error: Option<&'static str>,
    /// What was played lately, shown before anything is typed.
    recent: Vec<Track>,
    selected: usize,
    /// Whether the keyboard was here once the window was up, so that losing it counts.
    had_focus: bool,
    /// Where the pointer was in the frame before.
    pointer: Option<Vec2>,
    /// When the window appeared, and when the list changed.
    since: Option<f64>,
    listed: f64,
    /// When a song was chosen, and which row it was.
    leaving: Option<(f64, usize)>,
    /// Enter was pressed before the results came.
    enter: bool,
    /// The window that had the keyboard before.
    previous: isize,
    inbox: Option<mpsc::Receiver<Reply>>,
    outbox: Option<mpsc::Sender<Reply>>,
    /// Covers of this window, which has images of its own.
    art: Art,
    covers: Option<(Jobs, mpsc::Receiver<Event>)>,
    picture: picture::Picture,
    glow: Option<ImageId>,
}

enum Reply {
    Found(u64, Result<Vec<Track>, &'static str>),
    Recent(Vec<Track>),
}

impl Quick {
    /// Forgets the images, which went with the window.
    pub fn closed(&mut self) {
        self.open = false;
        self.art = Art::default();
        self.picture = Default::default();
        self.covers = None;
        self.inbox = None;
        self.outbox = None;
        self.glow = None;
    }
    pub fn set_glow(&mut self, glow: ImageId) {
        self.glow = Some(glow)
    }
}

/// The songs of an answer to show: the best one first, when it is a song.
fn songs(data: SearchData) -> Vec<Track> {
    let top = match data.top {
        Some(TopResult::Track(t)) => Some(t),
        _ => None,
    };
    let mut seen = HashSet::new();
    top.into_iter().chain(data.tracks).filter(|t| t.playable && seen.insert(t.uri.clone())).take(ROWS).collect()
}

/// The last songs that were played, each once.
fn lately(all: Vec<imusic_core::history::Played>) -> Vec<Track> {
    let mut seen = HashSet::new();
    let songs = all.into_iter().map(|p| p.track);
    songs.filter(|t| t.playable && t.uri.starts_with("ym:track:") && seen.insert(t.uri.clone())).take(ROWS).collect()
}

fn ease(time: f64, start: f64, duration: f64, reduce: bool) -> f32 {
    if reduce { 1. } else { stage::phase(time, start, duration) }
}

impl Desk {
    /// Opens quick search, or closes it when it is open.
    pub fn quick_toggle(&mut self) {
        if self.quick.open {
            return self.quick_close();
        }
        let (tx, rx) = mpsc::channel();
        let (cover_tx, cover_rx) = mpsc::channel();
        let previous = chrome::foreground();
        self.quick = Quick {
            open: true,
            previous,
            inbox: Some(rx),
            outbox: Some(tx.clone()),
            covers: Some((Jobs { tx: cover_tx, ..self.jobs.clone() }, cover_rx)),
            ..Default::default()
        };
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(Reply::Recent(lately(imusic_core::history::load())));
            tray::wake();
        });
    }

    /// Closes it and gives the keyboard back to the window that had it.
    pub fn quick_close(&mut self) {
        chrome::set_foreground(self.quick.previous);
        self.quick.open = false;
    }

    /// Plays the song, and "My Wave" from it after it.
    fn quick_play(&mut self, track: &Track) {
        let Some(wave) = imusic_core::wave::wave_for(&track.uri) else { return };
        // A repeated song or list would never get to the wave.
        if self.audio.repeat != RepeatMode::Off {
            self.player.set_repeat(RepeatMode::Off)
        }
        let label = tf("Wave from “{title}”", &[("title", &track.title)]);
        self.start(&label, &wave, std::slice::from_ref(track), 0);
        let api = self.jobs.api.clone();
        tokio::spawn(async move {
            let _ = imusic_core::wave::started(&api, &wave).await;
        });
    }

    fn quick_listed(&self) -> &[Track] {
        if self.quick.query.trim().is_empty() { &self.quick.recent } else { &self.quick.found }
    }

    /// Takes what came back, and asks the server when the listener stopped typing.
    fn quick_work(&mut self, ctx: &mut Context) {
        let now = ctx.time;
        while let Some(reply) = self.quick.inbox.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match reply {
                Reply::Recent(mut songs) => {
                    // What plays now is not in the history yet.
                    if let Some(on) = self.audio.now_playing.as_ref().filter(|t| t.uri.starts_with("ym:track:")) {
                        songs.retain(|t| t.uri != on.uri);
                        songs.insert(0, on.clone());
                        songs.truncate(ROWS);
                    }
                    self.quick.recent = songs;
                    self.quick.listed = now
                }
                Reply::Found(serial, result) if serial == self.quick.serial => {
                    self.quick.loading = false;
                    self.quick.listed = now;
                    self.quick.selected = 0;
                    match result {
                        Ok(mut songs) => {
                            songs.retain(|t| !self.track_blocked(t));
                            self.quick.found = songs;
                            self.quick.error = None
                        }
                        Err(e) => {
                            self.quick.found.clear();
                            self.quick.error = Some(e)
                        }
                    }
                }
                Reply::Found(..) => {}
            }
        }
        while let Some(event) = self.quick.covers.as_ref().and_then(|c| c.1.try_recv().ok()) {
            if let Event::Art(url, image, cached) = event {
                self.quick.art.insert_with(ctx, url, image, cached)
            }
        }
        let query = self.quick.query.trim().to_owned();
        if query == self.quick.asked {
            return;
        }
        if query.is_empty() {
            self.quick.asked = query;
            self.quick.serial += 1;
            (self.quick.loading, self.quick.error, self.quick.listed) = (false, None, now);
            self.quick.found.clear();
            return;
        }
        self.quick.loading = true;
        let wait = self.quick.typed + PAUSE - now;
        if wait > 0. && !self.quick.enter {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
            return;
        }
        self.quick.asked = query.clone();
        self.quick.serial += 1;
        let (serial, jobs, Some(tx)) = (self.quick.serial, self.jobs.clone(), self.quick.outbox.clone()) else { return };
        let waker = ctx.waker();
        tokio::spawn(async move {
            let data = tokio::time::timeout(Duration::from_secs(20), jobs.fetch(&Route::Search(query))).await;
            let result = match data {
                Ok(Ok(Page::Search(data))) => Ok(songs(data)),
                Ok(Ok(_)) => Ok(Vec::new()),
                Ok(Err(e)) => Err(friendly(&e.to_string())),
                Err(_) => Err(tr("Request timed out. Try again.")),
            };
            let _ = tx.send(Reply::Found(serial, result));
            if let Some(waker) = waker {
                waker.wake()
            }
        });
    }

    /// The whole window, each frame.
    pub fn quick_ui(&mut self, ctx: &mut Context) {
        if !self.quick.open {
            return;
        }
        let now = ctx.time;
        let pointer = ctx.input.pointer;
        let since = *self.quick.since.get_or_insert(now);
        ctx.theme.dark = true;
        ctx.theme.body_size = 15.;
        ctx.theme.scroll_bars = false;
        ctx.theme.reduce_motion = self.extra.reduce;
        ctx.quality = if self.extra.eco { Quality::Low } else { Quality::Reduced };
        ctx.text.set_locale(i18n::current().glyphs());
        let skin = self.extra.skin.unwrap_or_default();
        fonts(ctx, skin);
        self.apply_look(ctx);
        // This window has images of its own.
        std::mem::swap(&mut self.art, &mut self.quick.art);
        std::mem::swap(&mut self.picture, &mut self.quick.picture);
        if let Some((jobs, _)) = &mut self.quick.covers {
            std::mem::swap(&mut self.jobs, jobs)
        }
        self.quick_ground(ctx);
        // A window manager may take the keyboard and give it again while the window appears.
        self.quick.had_focus |= ctx.input.focused && now - since > 0.25;
        let lost = !ctx.input.focused && self.quick.had_focus;
        let escape = ctx.input.take_key(Key::Escape);
        self.quick_panel(ctx, since);
        if let Some((jobs, _)) = &mut self.quick.covers {
            std::mem::swap(&mut self.jobs, jobs)
        }
        std::mem::swap(&mut self.picture, &mut self.quick.picture);
        std::mem::swap(&mut self.art, &mut self.quick.art);
        self.quick.pointer = pointer;
        self.quick_work(ctx);
        if !self.quick.covers.is_none() && (self.quick.loading || !self.quick.art.idle()) {
            ctx.request_repaint_after(Duration::from_millis(40))
        }
        let left = self.quick.leaving.is_some_and(|(at, _)| now - at >= if self.extra.reduce { 0. } else { LEAVING });
        if left || escape {
            self.quick_close()
        } else if lost {
            // The listener is in another window already.
            self.quick.open = false
        }
    }

    /// What is below the panel: the same as below the main window.
    fn quick_ground(&mut self, ctx: &mut Context) {
        let all = ctx.screen;
        if css::classic() {
            ctx.background().fill(all, 0., css::active().bg_top.unwrap_or(Color::BLACK));
            self.theme_picture(ctx);
        } else if css::studio() {
            let bright = self.light(ctx.time);
            ctx.set_negative(bright);
            css::set_light(bright);
            // Again, now that it is known which side it is: glass without a graphics card goes by that.
            self.apply_look(ctx);
            let ground = css::active().bg_top.unwrap_or(Color::gray(if bright { 0.93 } else { 0.18 }));
            ctx.clear_color = ground;
            ctx.background().fill(all, 0., ground);
        } else if let Some(glow) = self.quick.glow {
            self.backdrop(ctx, glow);
            if self.extra.theme_choice("background") == "From the theme" {
                self.theme_picture(ctx)
            }
        }
    }

    fn quick_panel(&mut self, ctx: &mut Context, since: f64) {
        let a = ctx.screen;
        let now = ctx.time;
        let reduce = self.extra.reduce;
        let opened = ease(now, since, OPENING, reduce);
        let leaving = self.quick.leaving.map(|(at, row)| (ease(now, at, LEAVING, reduce), row));
        if opened < 1. || leaving.is_some() {
            ctx.request_repaint()
        }
        // The field lies on the background, and the songs on a panel of the theme below it.
        let dy = (1. - opened) * -14.;
        let below = rect(a.left() + 10., a.top() + 68. + (1. - opened) * 18., a.width() - 20., a.height() - 78.);
        let corner = self.look.radius.min(18.);
        let (x, w) = (a.left() + 18., a.width() - 36.);
        let field = rect(a.left() + 10., a.top() + 12. + dy, a.width() - 20., 44.);
        let (enter, typed_now) = region(ctx, "quick", a, |ui| {
            let count = self.quick_listed().len();
            // Before the field, which has a use for these keys too.
            if ui.ctx.input.take_key(Key::Down) && count > 0 {
                self.quick.selected = (self.quick.selected + 1) % count
            }
            if ui.ctx.input.take_key(Key::Up) && count > 0 {
                self.quick.selected = (self.quick.selected + count - 1) % count
            }
            let enter = ui.ctx.input.take_key(Key::Enter);
            let before = self.quick.query.clone();
            ui.in_rect("quick-field", field, |ui| {
                let edit = TextEdit::new(&mut self.quick.query).search().hint(tr("What to play?")).width(field.width());
                // Flat like the rest of Music.
                let flat = css::studio();
                if flat {
                    // Just inside the field itself, which is 36 points high.
                    ui.painter().fill(rect(field.left() + 2., field.top() + 2., field.width() - 4., 32.), Corner::Capsule, Color::white(0.08));
                }
                let r = ui.add(if flat { edit.bare() } else { edit });
                ui.ctx.access_label(r.id, tr("Search"));
                ui.ctx.set_focus(Some(r.id));
            });
            (enter, self.quick.query != before)
        });
        if typed_now {
            self.quick.typed = now;
            self.quick.selected = 0;
            self.quick.enter = false;
            ctx.request_repaint();
        }
        let songs_and_help = |ui: &mut Ui| {
            let typed = !self.quick.query.trim().is_empty();
            let stale = typed && (self.quick.query.trim() != self.quick.asked || self.quick.loading);
            if enter && self.quick.leaving.is_none() {
                self.quick.enter = true;
            }
            let songs = self.quick_listed().to_vec();
            self.quick.selected = self.quick.selected.min(songs.len().saturating_sub(1));

            let top = below.top() + 12.;
            let head = rect(x + 6., top, w - 12., 20.);
            let title = if typed { tr("Songs") } else { tr("Recently played") };
            if !songs.is_empty() {
                text(ui, head, title, 12.5, Weight::Semibold, muted_color());
            }
            if stale {
                sized_spinner(ui, vec2(head.right() - 8., head.center().y), 0.8, 8.);
            }
            let list = rect(x, below.top() + LIST_TOP - 68., w, ROWS as f32 * ROW);
            let mut chosen = None;
            if songs.is_empty() {
                let line = match (typed, stale, self.quick.error) {
                    (true, false, Some(error)) => error,
                    (true, false, None) => tr("Nothing found"),
                    (true, true, _) => tr("Searching…"),
                    _ => tr("Type the name of a song or an artist"),
                };
                center(ui, sub(list, 0., 90., w, 28.), line, 14.5, Weight::Medium, muted_color());
            } else {
                // The mark of the selected line glides to it.
                let at = ui.ctx.animate(Id::new("quick-selected"), self.quick.selected as f32, Tuning::SNAP);
                let mark = rect(list.left(), list.top() + at * ROW + 2., w, ROW - 4.);
                let radius = self.look.radius.min(12.);
                let flash = leaving.map_or(0., |(t, _)| (1. - t * 1.6).clamp(0., 1.));
                ui.painter().fill(mark, radius, accent_color().fade(0.18 + 0.42 * flash));
                ui.painter().stroke(mark, radius, 1., accent_color().fade(0.45));
                for (n, t) in songs.iter().enumerate() {
                    let shown = ease(now, self.quick.listed.max(since) + n as f64 * 0.028, 0.26, reduce);
                    if shown < 1. {
                        ui.ctx.request_repaint()
                    }
                    let row = rect(list.left() + (1. - shown) * 22., list.top() + n as f32 * ROW, w, ROW);
                    let r = ui.interact(ui.make_id(("quick-row", n)), row, Sense::Click);
                    if let Some(node) = ui.access(r.id, rust_glass::accessibility::Role::Button, row) {
                        node.label(&format!("{}, {}", t.title, t.artist_names));
                    }
                    if r.hovered {
                        ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
                        let at = ui.ctx.input.pointer;
                        // Not for a pointer that rests where the list came to be.
                        if self.quick.pointer.is_some_and(|before| Some(before) != at) {
                            self.quick.selected = n
                        }
                    }
                    if r.clicked() {
                        chosen = Some(n)
                    }
                    let fade = shown * leaving.map_or(1., |(t, row)| if row == n { 1. } else { 1. - t });
                    let cover = sub(row, 10., 6., 40., 40.);
                    self.cover_squashed(ui, cover, &t.art, false, Icon::Music, fade, 0.);
                    let words = w - 136.;
                    text(ui, sub(row, 62., 7., words, 20.), &t.title, 14.5, Weight::Semibold, text_color().fade(fade));
                    text(ui, sub(row, 62., 27., words, 18.), &t.artist_names, 12.5, Weight::Regular, muted_color().fade(fade));
                    right(ui, sub(row, w - 66., 16., 54., 20.), &format_ms(t.duration_ms), 12., Weight::Regular, muted_color().fade(fade));
                }
            }
            let foot = rect(x + 6., below.bottom() - 26., w - 12., 20.);
            let help = match leaving {
                Some(_) => tr("Playing. A wave from this song goes on after it."),
                None => tr("Enter plays the song and then a wave from it   ·   ↑ ↓ to choose   ·   Esc to close"),
            };
            center_snug(ui, foot, help, 12., Weight::Regular, if leaving.is_some() { text_color() } else { faint_color() });

            // Enter that came before the results waits for them.
            if self.quick.enter && !stale && !songs.is_empty() {
                chosen = Some(self.quick.selected)
            }
            if let Some(n) = chosen.filter(|_| self.quick.leaving.is_none()) {
                self.quick.enter = false;
                self.quick.selected = n;
                self.quick.leaving = Some((now, n));
                self.quick_play(&songs[n]);
                ui.ctx.request_repaint();
            }
        };
        // Music is flat here, and its glass turns grey on the light side without a graphics card.
        if css::studio() {
            region(ctx, "quick-songs", below, songs_and_help)
        } else {
            Panel::new("quick-songs", below).padding(0.).corner(corner).show(ctx, songs_and_help);
        }
    }

    /// Where the window opens, and how the system draws it.
    pub fn quick_window(window: &Window) {
        chrome::popup_frame(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str, playable: bool) -> Track {
        Track { uri: uri.into(), playable, ..Default::default() }
    }

    #[test]
    fn the_best_song_comes_first_and_only_once() {
        let data = SearchData { top: Some(TopResult::Track(song("b", true))), tracks: vec![song("a", true), song("b", true), song("c", false)], ..Default::default() };
        let found = songs(data);
        assert_eq!(found.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["b", "a"]);
    }

    #[test]
    fn recent_songs_are_there_once() {
        let played = |uri: &str| imusic_core::history::Played { track: song(uri, true), context: String::new(), label: String::new(), at: 0, played_ms: 1 };
        let all = ["ym:track:1", "ym:track:1", "ym:local:x", "ym:track:2"].map(played).to_vec();
        assert_eq!(lately(all).len(), 2);
    }
}
