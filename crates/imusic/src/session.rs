use super::*;
fn extras_path() -> PathBuf {
    user_data::data_dir().join(EXTRAS)
}
const EXTRAS: &str = "interface.json";
/// What in there belongs to the account. Everything else is the same for all of them.
const OWN_EXTRAS: &[&str] = &["history", "played", "local_recent", "hidden_recent", "blocked_artists", "side_order", "side_hidden"];


fn restore_for_account(saved: &str, current: &str) -> bool {
    saved.is_empty() || current.is_empty() || saved.eq_ignore_ascii_case(current)
}

/// The song to open again next time, and where in it.
fn left_at(a: &PlayerState, on: &Track) -> (String, u64) {
    // A suggestion is not in its list, so the list would not be found by it.
    if let Some(own) = a.before_suggested.as_ref().filter(|_| a.is_suggested(&on.uri)) {
        return (own.clone(), 0);
    }
    let position = if a.position_ms >= a.duration_ms { 0 } else { a.position_ms };
    (on.uri.clone(), position)
}
#[test]
fn a_suggestion_leaves_its_list_to_open_again() {
    let song = |uri: &str| Track { uri: uri.into(), ..Default::default() };
    let mut a = PlayerState { position_ms: 5, duration_ms: 9, ..Default::default() };
    assert_eq!(left_at(&a, &song("a")), ("a".into(), 5));
    a.suggested = Arc::new(["x".to_string()].into());
    a.before_suggested = Some("b".into());
    assert_eq!(left_at(&a, &song("x")), ("b".into(), 0), "it is not in the list, which could not be found by it");
    assert_eq!(left_at(&a, &song("queued")), ("queued".into(), 5));
    a.position_ms = 9;
    assert_eq!(left_at(&a, &song("a")), ("a".into(), 0));
}

fn history_label(item: &RecentItem) -> Option<(String, String)> {
    (item.kind == EntityKind::Track).then(|| {
        (
            item.title.trim().to_lowercase(),
            item.subtitle.trim().to_lowercase(),
        )
    })
}

/// What was opened from a search, without what the listener took out and without songs that are there twice.
fn search_history(local: &[RecentItem], hidden: &[String]) -> Vec<RecentItem> {
    let mut seen = HashSet::new();
    let mut seen_labels = HashSet::new();
    let fresh = |item: &&RecentItem| {
        !item.uri.is_empty() && !hidden.contains(&item.uri) && seen.insert(item.uri.clone()) && history_label(item).is_none_or(|l| seen_labels.insert(l))
    };
    local.iter().filter(fresh).take(80).cloned().collect()
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
/// `ms` since 1970 as Yandex writes a time.
pub fn iso(ms: u64) -> String {
    let (day, s) = (ms / 86_400_000 + 719_468, ms / 1000 % 86_400);
    // Years that begin in March have their leap day at the end, so months count evenly.
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let y = era * 400 + year + (m < 3) as u64;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Presses that seek, one soon after the other.
#[derive(Clone, Default)]
struct SeekRun {
    song: String,
    to: u64,
    /// Time of the last press, and of the last request.
    at: f64,
    sent: f64,
    /// The target still has to be sent.
    waits: bool,
}
/// Stops a second before the end, so a key that is held down does not run into the next song.
fn seek_target(from: u64, by: i64, duration: u64) -> u64 {
    from.saturating_add_signed(by).min(duration.saturating_sub(1000))
}

/// What was asked to play. The player fades out the song before it first, and tells of the new one a
/// moment later. Until then the interface shows it as if it had begun, and no stop in between.
pub struct Starts {
    track: Track,
    label: String,
    uri: String,
    /// Of the player when it was asked.
    generation: u64,
    errors: u64,
    at: Instant,
}
impl Starts {
    /// After this the player is believed, whatever it says.
    const LIMIT: Duration = Duration::from_secs(2);

    /// Whether the player tells of it by itself now, or of what went wrong.
    fn is_over(&self, now: &PlayerState, waited: Duration) -> bool {
        let begun = now.playback_generation != self.generation
            && now.context_uri == self.uri
            && now.now_playing.as_ref().is_some_and(|t| t.uri == self.track.uri);
        begun || now.error_serial != self.errors || waited > Self::LIMIT
    }
    /// `now` with it on.
    fn over(&self, now: &PlayerState) -> PlayerState {
        PlayerState {
            now_playing: Some(self.track.clone()),
            context_uri: self.uri.clone(),
            context_label: self.label.clone(),
            audio_loading: true,
            playing: false,
            paused: false,
            position_ms: 0,
            duration_ms: self.track.duration_ms,
            format_label: String::new(),
            stream_format: None,
            sample_rate: 0,
            error: None,
            ..now.clone()
        }
    }
}
#[test]
fn what_was_asked_for_is_on_until_the_player_tells_of_it() {
    let track = |uri: &str| Track { uri: uri.into(), ..Default::default() };
    let starts = Starts { track: track("b"), label: "List".into(), uri: "list".into(), generation: 4, errors: 1, at: Instant::now() };
    let old = PlayerState { now_playing: Some(track("a")), paused: true, playback_generation: 4, error_serial: 1, ..Default::default() };
    let soon = Duration::from_millis(100);
    assert!(!old.is_on() && !starts.is_over(&old, soon));
    let shown = starts.over(&old);
    assert!(shown.is_on() && !shown.is_playing() && shown.is_context_active("list"));
    // One that was asked for before it comes first.
    let other = PlayerState { playback_generation: 5, ..old.clone() };
    assert!(!starts.is_over(&other, soon));
    let begun = PlayerState { now_playing: Some(track("b")), context_uri: "list".into(), playback_generation: 6, ..old.clone() };
    assert!(starts.is_over(&begun, soon));
    assert!(starts.is_over(&PlayerState { error_serial: 2, ..old.clone() }, soon), "it failed");
    assert!(starts.is_over(&old, Duration::from_secs(3)), "nothing came");
}
/// The order of a list before the listener picks one.
fn usual_sort(liked: bool) -> PlaylistSortSetting {
    if liked { PlaylistSortSetting::new(PlaylistSort::Added) } else { PlaylistSortSetting::default() }
}
impl Desk {
    pub fn playlist_sort_for(&self, uri: &str, liked: bool) -> PlaylistSortSetting {
        if css::classic() && self.mixes(uri) {
            return PlaylistSortSetting::new(PlaylistSort::Custom);
        }
        self.extra.playlist_sort.get(uri).copied().unwrap_or_else(|| usual_sort(liked))
    }
    /// Takes the next order after a press on the name of the column `key` of this list.
    pub fn sort_by_column(&mut self, uri: &str, liked: bool, key: PlaylistSort) {
        let usual = usual_sort(liked);
        let next = self.playlist_sort_for(uri, liked).after_press(key, usual);
        if next == usual {
            self.extra.playlist_sort.remove(uri);
        } else {
            self.extra.playlist_sort.insert(uri.into(), next);
        }
        self.save()
    }
    /// The order of the songs of a record, where the listener picked one.
    pub fn album_order(&self, a: &AlbumPage) -> Option<Vec<usize>> {
        let sort = Some(self.playlist_sort_for(&a.uri, false))
            .filter(|s| css::studio() && !self.mixes(&a.uri) && s.key != PlaylistSort::Custom)?;
        Some(playlist_sort_order(&a.tracks, sort))
    }
    pub fn playlist_order(&self, l: &PlaylistPage) -> Vec<usize> {
        let liked = l.uri == LIKED;
        playlist_sort_order(&l.tracks, self.playlist_sort_for(&l.uri, liked))
    }
    pub fn playlist_tracks_ordered(&self, l: &PlaylistPage) -> Vec<Track> {
        let order = self.playlist_order(l);
        if order.iter().enumerate().all(|(i, &j)| i == j) {
            l.tracks.clone()
        } else {
            order
                .into_iter()
                .filter_map(|i| l.tracks.get(i).cloned())
                .collect()
        }
    }
    pub fn new(s: AuthSession) -> Self {
        let mut prefs = user_data::load_preferences(s.folder());
        let mut extra: Extras = match user_data::read_settings_of(s.folder(), EXTRAS, OWN_EXTRAS) {
            Some(bytes) => match serde_json::from_slice(&bytes) {
                Ok(extra) => extra,
                Err(_) => {
                    let _ = std::fs::write(extras_path().with_extension("json.bak"), &bytes);
                    Extras {
                        lyric_size: 1,
                        ..Default::default()
                    }
                }
            },
            None => Extras {
                lyric_size: 1,
                ..Default::default()
            },
        };
        if user_data::OWN_NAME.is_some() {
            extra.skin.get_or_insert(Skin::Studio);
        }
        let language_first = extra.language.is_none();
        if language_first {
            extra.language = Some(crate::i18n::Language::detect());
        }
        crate::i18n::set(extra.language.unwrap_or_default());
        if std::mem::take(&mut extra.no_sweep) {
            extra.lyric_mode = LyricMode::Line;
        }
        themes::convert(&mut extra);
        extra.validate_eq();
        if let Some(moved) = prefs.move_volume() {
            extra.last_volume = extra.last_volume.map(moved)
        }
        css::set_colors(extra.palette().copied().unwrap_or_default());
        css::set_backdrop(extra.theme_choice("background") == "From the theme", false);
        let skin = extra.skin.unwrap_or_default();
        let account = s.username().unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let jobs = Jobs {
            api: ApiClient::from_session(&s),
            user: account.clone(),
            tx,
            limit: Arc::new(tokio::sync::Semaphore::new(6)),
        };
        let cache = s.audio_cache().with_limit(prefs.audio_cache_limit_mb.clamp(64, 16384) * 1024 * 1024);
        let manifest = OfflineManifest::path_in(s.folder());
        let downloads = match OfflineManifest::try_load(&manifest) {
            Ok(mut downloads) => {
                if downloads.prune_missing(&cache) {
                    let _ = downloads.save(&manifest);
                }
                downloads.cleanup_orphans(&cache);
                downloads
            }
            // Keep the audio, it is reused if the playlist is downloaded again.
            Err(_) => {
                let _ = std::fs::copy(&manifest, manifest.with_extension("json.bak"));
                OfflineManifest::default()
            }
        };
        let player = Player::spawn_with(s.clone(), cache);
        player.on_playback_change(tray::wake);
        let audio = player.snapshot();
        player.set_volume(prefs.volume);
        player.normalize(extra.normalized());
        player.equalizer().configure(extra.eq_config());
        player.send(PlayerCommand::SetOutput(extra.output.clone()));
        player.set_auto_advance(prefs.auto_advance);
        player.set_autoplay(prefs.autoplay);
        player.set_blocked_artists(extra.blocked_artists.clone());
        player.set_transpose(extra.transpose.clone());
        player.set_paces(extra.paces.clone());
        player.set_shuffle(prefs.shuffle);
        player.set_smart_shuffle(prefs.shuffle && prefs.smart_shuffle && !extra.no_smart_shuffle);
        player.set_repeat(match prefs.repeat.as_str() {
            "track" => RepeatMode::Track,
            "context" => RepeatMode::Context,
            _ => RepeatMode::Off,
        });
        let mut d = Self {
            #[cfg(windows)]
            startup: None,
            #[cfg(windows)]
            setup_child: None,
            media: None,
            window_title: String::new(),
            hotkeys: None,
            pace: Default::default(),
            accounts: accounts::store().all(),
            jobs,
            rx,
            waiting: Default::default(),
            player,
            audio: audio.clone(),
            local: audio,
            prefs,
            extra,
            downloads,
            download: None,
            route: Route::home(),
            pages: Pages::new(),
            loading: HashMap::new(),
            errors: HashMap::new(),
            serial: 0,
            likes: HashSet::new(),
            dislikes: HashSet::new(),
            pending: None,
            art: Art::default(),
            mixer: Default::default(),
            themes: Default::default(),
            picture: Default::default(),
            updater: Default::default(),
            news: if user_data::OWN_NAME.is_none() { updater::News::startup() } else { None },
            v: View::default(),
            #[cfg(not(feature = "lab"))]
            look: Look::of(skin),
            #[cfg(feature = "lab")]
            look: if skin == Skin::Glass { lab::look() } else { Look::of(skin) },
            #[cfg(feature = "lab")]
            lab: Default::default(),
        };
        if language_first {
            d.save();
        }
        d.jobs.disliked();
        for r in [
            Route::home(),
            Route::Profile,
            Route::library(),
            Route::item(LIKED),
        ] {
            d.reload(r)
        }
        if restore_for_account(&d.prefs.last_account, &account)
            && !d.prefs.last_track_uri.is_empty()
        {
            let r = if local_files::is_local_uri(&d.prefs.last_track_uri) {
                Some(Route::Files)
            } else {
                Route::link(&d.prefs.last_context_uri)
                    .or_else(|| Route::link(&d.prefs.last_track_uri))
            };
            if let Some(r) = r {
                d.ensure(&r);
                d.v.restore = Some(r)
            }
        }
        if d.extra.skin == Some(Skin::Studio) {
            d.v.pane = d.extra.side_open.unwrap_or_default()
        }
        d.v.transition = Transition::Reveal;
        d.v.transition_at = -1.;
        d.v.entered = -1.;
        if user_data::OWN_NAME.is_none() {
            d.updater.check(false)
        }
        d
    }
    /// Remembers what this account is called, for the list of accounts.
    fn name_account(&mut self, name: &str) {
        let id = self.jobs.api.session().id();
        if let Some(a) = self.accounts.iter_mut().find(|a| a.id == id && a.name != name && !name.is_empty()) {
            a.name = name.into();
            let name = name.to_owned();
            tokio::task::spawn_blocking(move || accounts::store().rename(&id, &name));
        }
    }
    pub fn history_items(&self) -> Vec<RecentItem> {
        search_history(&self.extra.local_recent, &self.extra.hidden_recent)
    }
    pub fn remember_history(&mut self, item: RecentItem) {
        if item.uri.is_empty() || local_files::is_local_uri(&item.uri) {
            return;
        }
        self.extra.hidden_recent.retain(|u| u != &item.uri);
        let label = history_label(&item);
        self.extra
            .local_recent
            .retain(|x| x.uri != item.uri && label.as_ref().is_none_or(|l| history_label(x).as_ref() != Some(l)));
        self.extra.local_recent.insert(0, item);
        self.extra.local_recent.truncate(80);
        self.save();
    }
    pub fn remove_history_item(&mut self, uri: &str) {
        let label = self.extra.local_recent.iter().find(|x| x.uri == uri).and_then(history_label);
        let (out, rest) = std::mem::take(&mut self.extra.local_recent).into_iter().partition::<Vec<_>, _>(|x| x.uri == uri || label.is_some() && history_label(x) == label);
        self.extra.local_recent = rest;
        self.extra.hide_recent(if out.is_empty() { vec![uri.to_string()] } else { out.into_iter().map(|x| x.uri).collect() });
        self.save();
    }
    pub fn clear_history(&mut self) {
        // The newest comes last, where it stays longest.
        let all = self.history_items().into_iter().rev().map(|it| it.uri).collect();
        self.extra.hide_recent(all);
        self.extra.local_recent.clear();
        self.extra.history.clear();
        self.save();
    }
    pub fn save(&mut self) {
        // Headless playback tests use a muted player and a temporary queue.
        if cfg!(test) {
            return;
        }
        let a = self.player.snapshot();
        let p = &mut self.prefs;
        if self.v.snapshot_ready {
            p.volume = a.volume;
            p.autoplay = a.autoplay;
            p.shuffle = a.shuffle;
            p.smart_shuffle = a.smart_shuffle;
            p.auto_advance = a.auto_advance;
            p.repeat = format!("{:?}", a.repeat).to_lowercase();
        }
        if let Some(t) = a.now_playing.as_ref() {
            if !self.jobs.user.is_empty() {
                p.last_account = self.jobs.user.clone();
            }
            (p.last_track_uri, p.last_position_ms) = left_at(&a, t);
            p.last_context_uri = a.context_uri.clone();
            p.last_context_label = a.context_label.clone();
        }
        self.v.unsaved = user_data::save_preferences(self.jobs.folder(), p).is_err();
        if let Ok(bytes) = serde_json::to_vec(&self.extra) {
            let _ = user_data::write_settings_of(self.jobs.folder(), EXTRAS, OWN_EXTRAS, &bytes);
        }
    }
    pub fn shutdown(&mut self, ctx: &mut Context) {
        // Signing out stops playback but keeps the listening position for the
        // same account, just like closing and reopening the app.
        self.save();
        self.player.stop();
        // It would go on with the old login and the old proxy, and nobody would save its result.
        if let Some(download) = self.download.take() {
            download.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            ctx.toast(Some(Icon::Info), tr("Download canceled"))
        }
        if self.v.export.take().is_some() {
            ctx.toast(Some(Icon::Info), tr("Download canceled"))
        }
        self.art.clear(ctx);
        self.extra.history.clear();
        if let Ok(b) = serde_json::to_vec(&self.extra) {
            let _ = user_data::write_settings_of(self.jobs.folder(), EXTRAS, OWN_EXTRAS, &b);
        }
    }
    pub fn reload(&mut self, r: Route) {
        if matches!(r, Route::Themes | Route::Theme(_)) {
            return;
        }
        if r == Route::Settings {
            self.jobs.cache(false);
            if self.extra.output.is_some() && self.v.outputs.is_none() {
                self.jobs.outputs();
            }
            self.reload(Route::Profile);
            return;
        }
        if studio::Place::of(&r).is_some() {
            // Made of what is here already, so Yandex is not asked for it.
            self.pages.insert(r, Arc::new(Page::Cards(CardPage::default())));
            return;
        }
        self.serial += 1;
        self.errors.remove(&r);
        self.loading.insert(r.clone(), self.serial);
        self.jobs.load(r, self.serial)
    }
    pub fn ensure(&mut self, r: &Route) {
        if !r.is_local()
            && !self.pages.contains_key(r)
            && !self.loading.contains_key(r)
            && !self.errors.contains_key(r)
        {
            self.reload(r.clone())
        }
    }
    pub fn go(&mut self, r: Route) {
        if r != self.route {
            self.v.past.push(self.route.clone());
            if self.v.past.len() > 100 {
                self.v.past.remove(0);
            }
            self.v.forward.clear();
            self.switch(r)
        } else {
            self.v.expanded = false;
            self.uncover(&r)
        }
    }
    /// Closes the lyrics where they lie over the page that opens. In the Studio version the settings
    /// have their switches at the edge that the sheet takes, so they close whatever lies there.
    fn uncover(&mut self, r: &Route) {
        let settings = css::studio() && *r == Route::Settings;
        if self.v.pane == Pane::Lyrics && css::classic() || settings {
            self.v.pane = Pane::None;
            // Not sliding away over the settings.
            self.v.pane_at_once = settings
        }
    }
    pub fn switch(&mut self, r: Route) {
        // The page that is left lies under the lyrics or the big player. It does not show up again
        // only to go.
        let covered = self.v.expanded || css::classic() && self.v.pane == Pane::Lyrics;
        self.v.menu = None;
        self.v.cover_view = None;
        self.v.selecting = false;
        self.v.selected_tracks.clear();
        self.v.selection_uri.clear();
        self.v.selection_anchor = None;
        self.v.studio.line = None;
        self.v.studio.mark = None;
        (self.v.list_look, self.v.list_old) = (None, None);
        if r == Route::Files {
            // It begins with the downloads on each visit of the Music version.
            if css::studio() {
                self.v.files_tab = 1
            }
        }
        self.v.search_history_open = false;
        self.v.suggest_open = false;
        self.v.editing = false;
        self.v.expanded = false;
        // What it says about itself is short again on each visit.
        self.v.opened.remove(r.uri());
        self.uncover(&r);
        // The field may be gone from the next page, and only it could clear this.
        self.v.searching = false;
        self.v.search_at = None;
        self.v.query = if let Route::Search(q) = &r {
            q.clone()
        } else {
            String::new()
        };
        let old_route = self.route.clone();
        let old_page = self.pages.get(&old_route).cloned();
        if self.v.edit_when_ready.as_deref() != Some(r.uri()) {
            self.v.edit_when_ready = None;
        }
        let transition = self
            .v
            .next_transition
            .take()
            .filter(|t| !covered || match t {
                Transition::None => true,
                // A cover may still fly in from the library.
                Transition::Morph => self.v.cover_morph.as_ref().is_some_and(|m| !m.reverse),
                _ => false,
            })
            .unwrap_or(Transition::Reveal);
        // Music does not slide its pages or fly covers; pages hold and cross-dissolve.
        let transition = match transition {
            Transition::Slide(_) | Transition::SlideX(_) | Transition::Morph if css::studio() => {
                Transition::Reveal
            }
            t => t,
        };
        self.v.transition = transition;
        self.v.transition_at = -1.;
        self.v.loading_since = None;
        self.v.loading_out_from = 0.;
        self.v.page_in_at = 0.;
        self.v.hero_current = None;
        self.v.hero_stand = None;
        self.v.rendering_old = false;
        if matches!(
            transition,
            Transition::Slide(_) | Transition::SlideX(_) | Transition::Morph | Transition::Unfold
        ) && !covered
        {
            self.v.prev_route = Some(old_route.clone());
            self.v.prev_page = old_page;
        } else if css::studio() && !covered && matches!(transition, Transition::Reveal) {
            // The page that is left stays until the next one is there. One that never came does not
            // take the place of what is still seen.
            if old_page.is_some()
                || old_route == Route::Settings
                || studio::Place::of(&old_route).is_some()
                || self.v.prev_route.is_none()
            {
                self.v.studio.held = 1.;
                self.v.prev_route = Some(old_route.clone());
                self.v.prev_page = old_page;
            }
        } else {
            self.v.prev_route = None;
            self.v.prev_page = None;
        }
        if !matches!(transition, Transition::Unfold) {
            self.v.flight = None;
        }
        if !matches!(transition, Transition::Morph) {
            self.v.cover_morph = None;
            self.v.morph_back = None;
        }
        if matches!(transition, Transition::Reveal) {
            self.v.entered = -1.;
        }
        if let Some(index) = sidebar_index(&r) {
            self.v.side_index = index;
        }
        if r == Route::Settings {
            self.jobs.cache(false)
        }
        if matches!(r, Route::Library(_)) {
            self.v.library_plays.remove(&r);
            self.v.found[2] = None
        }
        // The way back from there leads to the cards.
        if matches!(r, Route::Theme(_)) {
            self.themes.adjusting = false
        }
        self.ensure(&r);
        self.route = r;
        if matches!(self.route, Route::Recents(_))
            && self.pages.contains_key(&self.route)
            && !self.loading.contains_key(&self.route)
            && !self.errors.contains_key(&self.route)
        {
            let recents = self.route.clone();
            self.reload(recents);
        }
    }
    /// Switching from the sidebar moves the page vertically in the direction
    /// of the sidebar item (`1.0` from below, `-1.0` from above).
    pub fn navigate_side(&mut self, r: Route, index: usize) {
        if r == Route::Themes {
            self.themes.from_top |= std::mem::take(&mut self.themes.adjusting)
        }
        if r == self.route {
            self.v.next_transition = None;
            self.go(r);
            return;
        }
        let old = self.v.side_index;
        let dir = if index > old {
            1.
        } else if index < old {
            -1.
        } else {
            1.
        };
        self.v.side_index = index;
        self.v.next_transition = Some(Transition::Slide(dir));
        self.go(r);
    }
    fn reverse_morph_for(&self, target: &Route, old: &Route) -> Option<CoverMorph> {
        if css::studio() {
            return None;
        }
        let b = self
            .v
            .morph_back
            .as_ref()
            .filter(|b| b.dest == *old && b.origin == *target)?
            .clone();
        let from = self
            .v
            .hero_current
            .as_ref()
            .filter(|(r, _)| *r == *old)
            .map(|(_, r)| *r)
            .or(b.hero)?;
        Some(CoverMorph {
            art: b.art,
            round: [b.round[1], b.round[0]],
            fallback: b.fallback,
            from,
            to: b.card,
            dest_route: target.clone(),
            at: -1.,
            reverse: true,
        })
    }
    fn forward_morph_for(&self, target: &Route, old: &Route) -> Option<CoverMorph> {
        if css::studio() {
            return None;
        }
        let b = self
            .v
            .morph_back
            .as_ref()
            .filter(|b| b.origin == *old && b.dest == *target)?
            .clone();
        Some(CoverMorph {
            art: b.art,
            round: b.round,
            fallback: b.fallback,
            from: b.card,
            to: Rect::default(),
            dest_route: target.clone(),
            at: -1.,
            reverse: false,
        })
    }
    /// The flight between the page `all` with the cards of a shelf and the page `shelf`.
    fn flight(&self, all: &Route, shelf: &Route, back: bool) -> Option<Flight> {
        let Some(Page::Cards(p)) = self.pages.get(all).map(|p| &**p) else { return None };
        let (_, places) = p.from.as_ref().filter(|(r, _)| r == shelf)?;
        Some(Flight { page: all.clone(), title: p.title.clone(), shelf: places.clone(), back })
    }
    pub fn history_back(&mut self) {
        let Some(r) = self.v.past.pop() else {
            return;
        };
        self.v.forward.push(self.route.clone());
        if self.step_artist(&r, false) {
            return;
        }
        let old = self.v.side_index;
        let target = sidebar_index(&r);
        if let Some(index) = target {
            self.v.side_index = index;
        }
        let dir = match target {
            Some(index) if index < old => -1.,
            Some(index) if index > old => 1.,
            _ => -1.,
        };
        let same_home = matches!((&self.route, &r), (Route::Home(_), Route::Home(_)));
        let reverse = self
            .reverse_morph_for(&r, &self.route)
            .filter(|_| !same_home);
        let flight = self.flight(&self.route, &r, true);
        self.v.next_transition = Some(if let Some(m) = reverse {
            self.v.cover_morph = Some(m);
            Transition::Morph
        } else if flight.is_some() {
            self.v.flight = flight;
            Transition::Unfold
        } else if same_home {
            Transition::SlideX(-1.)
        } else {
            Transition::Slide(dir)
        });
        self.switch(r);
    }
    pub fn history_forward(&mut self) {
        let Some(r) = self.v.forward.pop() else {
            return;
        };
        self.v.past.push(self.route.clone());
        if self.step_artist(&r, true) {
            return;
        }
        let old = self.v.side_index;
        let target = sidebar_index(&r);
        if let Some(index) = target {
            self.v.side_index = index;
        }
        let dir = match target {
            Some(index) if index < old => -1.,
            Some(index) if index > old => 1.,
            _ => 1.,
        };
        let same_home = matches!((&self.route, &r), (Route::Home(_), Route::Home(_)));
        let forward = self
            .forward_morph_for(&r, &self.route)
            .filter(|_| !same_home);
        let flight = self.flight(&r, &self.route, false);
        self.v.next_transition = Some(if let Some(m) = forward {
            self.v.cover_morph = Some(m);
            Transition::Morph
        } else if flight.is_some() {
            self.v.flight = flight;
            Transition::Unfold
        } else if same_home {
            Transition::SlideX(1.)
        } else {
            Transition::Slide(dir)
        });
        self.switch(r);
    }
    pub fn open(&mut self, ctx: &mut Context, u: &str) {
        if let Some(r) = Route::link(u) {
            self.go(r)
        } else if u == LOCAL {
            self.go_local()
        } else {
            ctx.toast(
                Some(Icon::Info),
                tr("This link isn’t available in the catalog"),
            )
        }
    }
    /// Moves a list that starts to play to the front of Recents.
    fn touch_library(&mut self) {
        if self.audio.is_playing() && self.audio.context_uri != self.v.library_last {
            self.v.library_last = self.audio.context_uri.clone();
            self.v.library_played.insert(self.v.library_last.clone(), iso(now_ms()));
            self.mark_played()
        }
    }
    /// Yandex does not say when a list was played, so every load of the library is told again.
    fn mark_played(&mut self) {
        let Some(page) = self.pages.get_mut(&Route::library()).filter(|_| !self.v.library_played.is_empty()) else { return };
        if let Page::Library(l) = Arc::make_mut(page) {
            for i in &mut l.items {
                let at = library::item_route(i).and_then(|r| self.v.library_played.get(r.uri()));
                if let Some(at) = at.filter(|at| **at > i.played_at) {
                    i.played_at = at.clone()
                }
            }
        }
    }
    pub fn library(&self) -> &[LibraryItem] {
        match self.pages.get(&Route::library()).map(AsRef::as_ref) {
            Some(Page::Library(l)) => &l.items,
            _ => &[],
        }
    }
    pub fn saved(&self, u: &str) -> bool {
        if let Some(value) = self.v.membership.get(u) {
            return *value;
        }
        if u.starts_with("ym:track:") {
            self.likes.contains(u)
        } else {
            self.pages.iter().any(|(r, p)| {
                matches!(r, Route::Library(_))
                    && matches!(p.as_ref(),Page::Library(l) if l.items.iter().any(|i|i.uri==u))
            })
        }
    }
    pub fn artist_blocked(&self, uri: &str) -> bool {
        self.extra.blocked_artists.iter().any(|u| u == uri)
    }
    pub fn track_blocked(&self, track: &Track) -> bool {
        track.artists.iter().any(|a| self.artist_blocked(&a.uri))
    }
    pub fn sleep_status(&self) -> Option<String> {
        match self.v.sleep.as_ref()? {
            SleepTimer::Minutes { until, .. } => {
                let secs = until
                    .saturating_duration_since(Instant::now())
                    .as_secs()
                    .max(1);
                Some(format!("{}:{:02}", secs / 60, secs % 60))
            }
            SleepTimer::EndOfTrack { .. } => Some(tr("End of track").into()),
        }
    }
    pub fn set_sleep_minutes(&mut self, ctx: &mut Context, minutes: u64) {
        let until = Instant::now() + Duration::from_secs(minutes * 60);
        self.v.sleep = Some(SleepTimer::Minutes { until, minutes });
        ctx.toast(
            Some(Icon::Sleep),
            &tf(
                "Sleep timer set for {count} minutes",
                &[("count", &minutes.to_string())],
            ),
        );
        ctx.request_repaint();
    }
    pub fn set_sleep_end_of_track(&mut self, ctx: &mut Context) {
        let Some(uri) = self.audio.now_playing.as_ref().map(|t| t.uri.clone()) else {
            ctx.toast(Some(Icon::Info), tr("Nothing is playing."));
            return;
        };
        self.v.sleep = Some(SleepTimer::EndOfTrack { uri });
        ctx.toast(
            Some(Icon::Sleep),
            tr("Sleep timer set for the end of this track"),
        );
        ctx.request_repaint();
    }
    pub fn clear_sleep(&mut self, ctx: Option<&mut Context>) {
        self.v.sleep = None;
        if let Some(c) = ctx {
            c.toast(Some(Icon::Sleep), tr("Sleep timer turned off"));
            c.request_repaint();
        }
    }

    fn pause_active(&mut self) {
        self.player.send(PlayerCommand::SetPaused(true));
    }
    pub fn seek_active(&mut self, ms: u64) {
        self.player.seek_ms(ms);
    }
    /// Seeks `by` milliseconds from here, or from the last target while presses follow each other:
    /// the player reports its position late, and another device much later. Runs every frame, with
    /// 0 when nothing was pressed.
    pub fn seek_by(&mut self, ctx: &mut Context, by: i64) {
        let duration = self.audio.duration_ms;
        let Some(song) = self.audio.now_playing.as_ref().map(|t| &t.uri).filter(|_| duration > 0) else { return };
        let id = Id::new("seek-run");
        let mut run: SeekRun = ctx.take(id);
        if run.song != *song || ctx.time - run.at > 2. {
            if by == 0 {
                return;
            }
            run = SeekRun { song: song.clone(), to: self.audio.position_ms, at: ctx.time, sent: f64::NEG_INFINITY, waits: false }
        }
        if by != 0 {
            let played = if self.audio.is_playing() { ((ctx.time - run.at) * 1000. * self.audio.speed() as f64) as u64 } else { 0 };
            run.to = seek_target(run.to + played, by, duration);
            run.at = ctx.time;
            run.waits = true
        }
        // Whatever else was pressed may move the song too.
        let over = by == 0 && (ctx.input.pressed || !ctx.input.keys.is_empty());
        if run.waits {
            self.seek_active(run.to);
            run.sent = ctx.time;
            run.waits = false
        }
        if !over {
            ctx.set(id, run)
        }
    }
    pub fn set_volume_active(&mut self, volume: f32) {
        self.player.set_volume(volume);
    }
    /// Off, shuffle, Smart Shuffle and off again, or only the first two if the listener wants that.
    pub fn toggle_shuffle_active(&mut self) {
        let smart = !self.extra.no_smart_shuffle;
        if smart && self.audio.shuffle && !self.audio.smart_shuffle {
            self.player.set_smart_shuffle(true)
        } else {
            self.set_shuffle_active(!self.audio.shuffle)
        }
    }
    /// Symbol and name of the button for that. `on` is whether it belongs to what plays.
    pub fn shuffle_look(&self, on: bool) -> (Icon, &'static str) {
        if on && self.audio.smart_shuffle { (Icon::SmartShuffle, tr("Smart Shuffle")) } else { (Icon::Shuffle, tr("Shuffle")) }
    }
    pub fn set_shuffle_active(&mut self, on: bool) {
        if on && css::classic() && self.mixes(&self.audio.context_uri) {
            self.mixer.confirm = Some(mixer::MixAction::Shuffle);
        } else {
            self.player.set_shuffle(on);
        }
    }
    pub fn set_repeat_active(&mut self, mode: RepeatMode) {
        self.player.set_repeat(mode);
    }
    pub fn cycle_repeat_active(&mut self) {
        let mode = match self.audio.repeat {
            RepeatMode::Off => RepeatMode::Context,
            RepeatMode::Context => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Off,
        };
        self.set_repeat_active(mode);
    }
    pub fn queue_track_active(&mut self, track: &Track, next: bool) {
        if next {
            self.player.play_next(track.clone());
        } else {
            self.player.add_to_queue(track.clone());
        }
    }
    pub fn sleep_poll(&mut self, ctx: Option<&mut Context>) {
        let Some(timer) = self.v.sleep.take() else {
            return;
        };
        let mut ended = false;
        match timer {
            SleepTimer::Minutes { until, minutes } => {
                if Instant::now() >= until {
                    if self.audio.is_playing() {
                        self.pause_active();
                    }
                    ended = true;
                } else {
                    self.v.sleep = Some(SleepTimer::Minutes { until, minutes });
                }
            }
            SleepTimer::EndOfTrack { uri } => {
                let now_uri = self.audio.now_playing.as_ref().map(|t| t.uri.clone());
                if now_uri.as_deref() == Some(uri.as_str()) {
                    if self.audio.is_playing()
                        && self.audio.duration_ms > 0
                        && self.audio.position_ms + 900 >= self.audio.duration_ms
                    {
                        self.pause_active();
                        ended = true;
                    } else {
                        self.v.sleep = Some(SleepTimer::EndOfTrack { uri });
                    }
                } else if let Some(new_uri) = now_uri {
                    self.v.sleep = Some(SleepTimer::EndOfTrack { uri: new_uri });
                } else {
                    ended = true;
                }
            }
        }
        if ended {
            if let Some(c) = ctx {
                c.toast(Some(Icon::Sleep), tr("Sleep timer ended"));
                c.request_repaint();
            }
        }
    }
    pub fn check_saved(&mut self, u: &str) {
        if self.v.membership.contains_key(u) || self.pending.is_some() {
            return;
        }
        self.v.membership.insert(u.into(), self.saved(u));
    }
    pub fn scan(&mut self) {
        if !self.v.scanning {
            self.v.scanning = true;
            let paths = self.prefs.local_folders.iter().chain(&self.prefs.local_files);
            self.jobs.scan(paths.cloned().collect())
        }
    }
    /// Adds one audio file, unless its folder is scanned anyway.
    pub fn add_file(&mut self, path: &std::path::Path) {
        if self.v.scanning {
            self.v.rescan = true
        }
        if self.prefs.add_local_file(path) {
            self.save()
        }
        self.scan()
    }
    pub fn add_folder(&mut self, path: String) {
        if self.v.scanning {
            self.v.rescan = true
        }
        if self.prefs.add_local_folder(path) {
            self.save()
        }
        self.scan()
    }
    pub fn sync_tray(&mut self) {
        let a = &self.audio;
        let tip = match a.now_playing.as_ref().filter(|_| a.playing || a.paused) {
            Some(t) => {
                let artists = t.artist_names.trim();
                if artists.is_empty() {
                    format!("CielMusic — {}", t.title)
                } else {
                    format!("CielMusic — {} — {}", t.title, artists)
                }
            }
            None => "CielMusic".into(),
        };
        tray::status(&tip, a.is_playing());
        let liked = a
            .now_playing
            .as_ref()
            .filter(|t| t.uri.starts_with("ym:track:"))
            .map(|t| self.saved(&t.uri));
        tray::liked(liked);
    }
    /// On Wayland a covered window may get no draw callbacks. Process transport
    /// events without replacing the state used by the next frame's transition.
    pub fn transport_woken(&mut self) {
        self.player.acknowledge_playback_change();
        self.local = self.player.snapshot();
        self.mix_tick();
        if self.v.starts.as_ref().is_some_and(|s| s.is_over(&self.local, s.at.elapsed())) {
            self.v.starts = None;
        }
        let current = self.with_start(self.local.clone());
        if let Some(media) = &mut self.media {
            self.v.media_error = media.sync(&current).is_err();
        }
        let shown = std::mem::replace(&mut self.audio, current);
        self.sync_tray();
        self.audio = shown;
    }
    /// `state`, or what it will be as soon as the player begins with what was asked for.
    fn with_start(&self, state: Arc<PlayerState>) -> Arc<PlayerState> {
        self.v.starts.as_ref().map_or(state.clone(), |s| Arc::new(s.over(&state)))
    }
    fn expect_start(&mut self, label: &str, uri: &str, track: &Track) {
        let now = self.player.snapshot();
        self.v.starts = Some(Starts {
            track: track.clone(),
            label: label.to_owned(),
            uri: uri.to_owned(),
            generation: now.playback_generation,
            errors: now.error_serial,
            at: Instant::now(),
        })
    }
    pub fn start(&mut self, label: &str, uri: &str, ts: &[Track], idx: usize) {
        if ts.is_empty() {
            return;
        }
        let tracks: Vec<Track> = if self.extra.blocked_artists.is_empty() {
            ts.to_vec()
        } else {
            ts.iter()
                .filter(|t| !self.track_blocked(t))
                .cloned()
                .collect()
        };
        self.v.started = true;
        self.v.pending_play = None;
        self.v.restore = None;
        if tracks.is_empty() {
            return;
        }
        // By place, not by song: a list may have the same one twice.
        let start = ts.iter().take(idx).filter(|t| !self.track_blocked(t)).count().min(tracks.len() - 1);
        self.expect_start(label, uri, &tracks[start]);
        self.player
            .play_context(label.into(), uri.into(), tracks, start);
    }
    pub fn single(&mut self, t: &Track) {
        if self.track_blocked(t) {
            return;
        }
        self.v.started = true;
        self.v.pending_play = None;
        self.v.restore = None;
        self.expect_start("Single", "", t);
        self.player.play_track(t.clone());
    }
    pub fn choose_playlist_cover(&mut self, ctx: &mut Context, uri: &str) {
        if self.can_pick(ctx) {
            self.jobs.pick_cover(uri.into())
        }
    }

    /// Says what is missing when there is no file dialog.
    pub fn can_pick(&self, ctx: &mut Context) -> bool {
        let can = native::can_pick();
        if !can {
            ctx.toast(Some(Icon::Warning), tr("Install zenity or kdialog to choose files."))
        }
        can
    }

    pub fn set_playlist_cover(&mut self, ctx: &mut Context, uri: &str, source: Option<&str>) {
        if !uri.starts_with("ym:") {
            return;
        }
        let covers = user_data::data_dir().join("covers");
        let remove_old = |old: String, covers: &std::path::Path| {
            use std::path::Component;
            let path = PathBuf::from(old);
            if path.starts_with(covers)
                && path.components().all(|c| !matches!(c, Component::ParentDir))
            {
                let _ = std::fs::remove_file(path);
            }
        };
        if let Some(source) = source {
            use std::hash::{Hash, Hasher};
            use std::io::Cursor;
            use std::time::{SystemTime, UNIX_EPOCH};
            let bytes = match std::fs::read(source) {
                Ok(bytes) if !bytes.is_empty() && bytes.len() <= 8 * 1024 * 1024 => bytes,
                _ => {
                    ctx.toast(Some(Icon::Warning), tr("Couldn't use this image"));
                    return;
                }
            };
            let valid = image::ImageReader::new(Cursor::new(&bytes))
                .with_guessed_format()
                .ok()
                .is_some_and(|mut reader| {
                    let mut limits = image::Limits::default();
                    limits.max_image_width = Some(4096);
                    limits.max_image_height = Some(4096);
                    limits.max_alloc = Some(64 * 1024 * 1024);
                    reader.limits(limits);
                    reader.decode().is_ok()
                });
            if !valid {
                ctx.toast(Some(Icon::Warning), tr("Couldn't use this image"));
                return;
            }
            if std::fs::create_dir_all(&covers).is_err() {
                ctx.toast(Some(Icon::Warning), tr("Couldn't use this image"));
                return;
            }
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            uri.hash(&mut hasher);
            let path = covers.join(format!("{:016x}-{stamp}.img", hasher.finish()));
            if std::fs::write(&path, &bytes).is_err() {
                ctx.toast(Some(Icon::Warning), tr("Couldn't use this image"));
                return;
            }
            if let Some(old) = self.extra
                .playlist_covers
                .insert(uri.to_owned(), path.to_string_lossy().into_owned())
            {
                remove_old(old, &covers);
            }
        } else if let Some(old) = self.extra.playlist_covers.remove(uri) {
            remove_old(old, &covers);
        }
        let had_library = self.pages.contains_key(&Route::library());
        self.v.found = Default::default();
        self.pages.clear();
        self.loading.clear();
        self.errors.clear();
        if had_library {
            self.reload(Route::library());
        }
        let current = self.route.clone();
        if !current.is_local() {
            self.ensure(&current);
        }
        self.save();
        ctx.request_repaint();
    }

    pub fn play_route(&mut self, ctx: &mut Context, r: Route) {
        // The second press of a double click.
        if self.v.recent_start.as_ref().is_some_and(|(uri, at)| uri == r.uri() && ctx.time - *at < 0.45) {
            return;
        }
        // Its button says Pause while the page loads.
        if self.v.pending_play.as_ref() == Some(&r) {
            self.v.pending_play = None;
            return;
        }
        if self.audio.is_context_active(r.uri()) && self.audio.error.is_none() {
            self.toggle();
            return;
        }
        self.v.recent_start = Some((r.uri().to_owned(), ctx.time));
        self.v.restore = None;
        self.v.pending_play = Some(r.clone());
        if self.errors.contains_key(&r) {
            self.reload(r.clone())
        } else {
            self.ensure(&r)
        }
        self.resolve(ctx)
    }
    /// Opens the wave of an artist, a song, a record or a playlist.
    pub fn open_radio(&mut self, seed: &str) {
        if let Some(wave) = imusic_core::wave::wave_for(seed) {
            self.go(Route::item(&wave))
        }
    }
    pub fn toggle(&mut self) {
        self.v.starts = None;
        // What waits for its page has not begun yet, so there is only the song before it to stop.
        if self.v.pending_play.take().is_some() && !self.audio.is_on() {
            return;
        }
        if self.audio.now_playing.is_some() {
            self.player.toggle_pause()
        } else if let Some(p) = self.pages.get(&Route::item(LIKED)).cloned() {
            if let Page::List(l) = p.as_ref() {
                let ts = self.playlist_tracks_ordered(l);
                self.start(&l.title, &l.uri, &ts, 0)
            } else if let Some((l, u, ts)) = p.playback() {
                self.start(l, u, ts, 0)
            }
        }
    }
    fn resolve(&mut self, ctx: &mut Context) {
        if self.v.restore.is_some() && self.player.snapshot().now_playing.is_some() {
            self.v.restore = None;
        }
        let restore = self.v.restore.is_some() && !self.v.started;
        let Some(r) = self
            .v
            .pending_play
            .clone()
            .or_else(|| self.v.restore.clone())
        else {
            return;
        };
        if self.loading.contains_key(&r) {
            return;
        }
        self.v.pending_play = None;
        self.v.restore = None;
        let p = self.pages.get(&r).cloned();
        let data = match p.as_deref() {
            Some(Page::List(l)) => Some((
                l.title.clone(),
                l.uri.clone(),
                self.playlist_tracks_ordered(l),
            )),
            Some(other) => other
                .playback()
                .map(|(l, u, ts)| (l.to_string(), u.to_string(), ts.to_vec())),
            None => None,
        };
        if restore {
            if let Some((_, _, ts)) = data.as_ref() {
                if let Some(idx) = ts.iter().position(|t| t.uri == self.prefs.last_track_uri) {
                    let position_ms = self.prefs.last_position_ms.min(ts[idx].duration_ms);
                    let (label, uri, ts) = data.expect("checked above");
                    self.player.send(PlayerCommand::Restore {
                        label,
                        uri,
                        tracks: ts,
                        index: idx,
                        position_ms,
                        volume: self.prefs.volume,
                    });
                    return;
                }
            }
            if let Some(other) = Route::link(&self.prefs.last_track_uri).filter(|k| *k != r) {
                self.ensure(&other);
                self.v.restore = Some(other)
            }
        } else if let Some((l, u, ts)) = data.filter(|x| !x.2.is_empty()) {
            self.start(&l, &u, &ts, 0)
        } else {
            ctx.toast(
                Some(Icon::Info),
                self.errors
                    .get(&r)
                    .copied()
                    .unwrap_or(tr("No audio available for this item")),
            )
        }
    }
    /// Pictures are as large as they are shown, and would wait in memory for a window that is closed.
    pub fn drop_pictures(&mut self) {
        if !self.art.away {
            return;
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Art(url, ..) => self.art.forget(&url),
                event => self.waiting.push_back(event),
            }
        }
    }
    pub fn tick(&mut self, ctx: &mut Context) {
        self.art.away = false;
        self.themes_tick(ctx);
        #[cfg(windows)]
        setup::handoff(ctx, &mut self.setup_child);
        if self.v.loading_since.is_none() && self.loading.contains_key(&self.route) {
            self.v.loading_since = Some(ctx.time);
        }
        let local = self.player.snapshot();
        self.local = local.clone();
        self.mix_tick();
        if self.v.starts.as_ref().is_some_and(|s| s.is_over(&local, s.at.elapsed())) {
            self.v.starts = None
        }
        let display = self.with_start(local);
        self.track_transition(ctx, &display);
        self.audio = display;
        self.touch_library();
        self.remember_played();
        self.sleep_poll(Some(ctx));
        ctx.quality = if self.extra.eco || self.pace.simple() && !self.extra.no_tune {
            Quality::Low
        } else {
            Quality::Reduced
        };
        ctx.theme.reduce_motion = self.extra.reduce;
        for _ in 0..10 {
            let Some(evt) = self.waiting.pop_front().or_else(|| self.rx.try_recv().ok()) else { break };
            match evt {
                Event::Outputs(list) => self.v.outputs = Some(list),
                Event::SearchMore(r, group, offset, result) => {
                    let key = (r, group);
                    self.v.search_loading.remove(&key);
                    match result {
                        Ok(more) => {
                            // Skip a reply for a page that was loaded again since.
                            if let Some(page) = self.pages.get_mut(&key.0).filter(|p| {
                                matches!(p.as_ref(), Page::Search(s)
                                    if s.next.get(&group) == Some(&offset))
                            }) {
                                let page = Arc::make_mut(page);
                                if let Page::Search(s) = page {
                                    s.extend(group, more);
                                    if group == SearchGroup::Playlists && !self.extra.playlist_covers.is_empty() {
                                        apply_playlist_covers(page, &self.extra.playlist_covers);
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            self.v.search_errors.insert(key, e);
                        }
                    }
                    ctx.request_repaint();
                }
                Event::Page(r, id, result) => {
                    if self.loading.get(&r) != Some(&id) {
                        continue;
                    }
                    self.loading.remove(&r);
                    match result {
                        Ok(p) => {
                            if r == self.route && self.pages.contains_key(&r) && matches!(r, Route::Home(_)) {
                                self.v.loading_since = None;
                                continue;
                            }
                            if matches!(
                                p.as_ref(),
                                Page::Artist(_) | Page::Album(_)
                            ) {
                                self.check_saved(r.uri())
                            }
                            if let Page::List(l) = p.as_ref() {
                                if l.owner != "You" && l.uri != LIKED {
                                    self.check_saved(&l.uri)
                                }
                            }
                            if let Page::Profile(user) = p.as_ref() {
                                self.name_account(&user.display_name);
                                self.art.preload_avatar(ctx, &self.jobs, &user.avatar, self.extra.artwork);
                                if self.jobs.user != user.username && !user.username.is_empty() {
                                    self.jobs.user = user.username.clone();
                                    self.reload(Route::library())
                                }
                            }
                            if r.uri() == LIKED {
                                if let Page::List(l) = p.as_ref() {
                                    self.likes = l.tracks.iter().map(|t| t.uri.clone()).collect()
                                }
                            }
                            if self.pages.len() > 32 {
                                // The way back is short: those are the last to go.
                                let near = |k: &Route| self.v.past.iter().rev().chain(self.v.forward.iter().rev()).take(12).any(|r| r == k);
                                self.pages.retain(|k, _| {
                                    *k == self.route
                                        || near(k)
                                        || *k == Route::Profile
                                        || matches!(k, Route::Home(_) | Route::Library(_))
                                        || k.uri() == LIKED
                                        || (matches!(k, Route::Search(_))
                                            && (self.v.past.contains(k)
                                                || self.v.forward.contains(k)))
                                        || Some(k) == self.v.restore.as_ref()
                                        || Some(k) == self.v.pending_play.as_ref()
                                        || self.v.studio.wants.contains(k)
                                });
                            }
                            if self.v.edit_when_ready.as_deref() == Some(r.uri()) && self.route == r
                            {
                                if let Page::List(l) = p.as_ref() {
                                    if l.owner == "You" {
                                        self.popup(
                                            ctx,
                                            menus::Menu::Edit {
                                                uri: l.uri.clone(),
                                                name: l.title.clone(),
                                            },
                                        );
                                    }
                                }
                                self.v.edit_when_ready = None;
                            }
                            if r == self.route {
                                if !self.pages.contains_key(&r) {
                                    let out = self.v.loading_since.map_or(0., |t| {
                                        let v = ((ctx.time - t) / SPINNER_FADE).clamp(0., 1.) as f32;
                                        1. - (1. - v).powi(3)
                                    });
                                    self.v.entered = ctx.time;
                                    self.v.page_in_at = ctx.time;
                                    self.v.loading_done = Some(ctx.time);
                                    self.v.loading_out_from = out;
                                }
                                self.v.loading_since = None;
                            }
                            let mut p = p;
                            if !self.extra.playlist_covers.is_empty() {
                                apply_playlist_covers(Arc::make_mut(&mut p), &self.extra.playlist_covers);
                            }
                            // A search shows folders too, so any of them can change it.
                            let (library, any) = (r == Route::library(), matches!(r, Route::Library(_)));
                            // The way back to the shelf that it was opened from.
                            let from = match self.pages.get(&r).map(|p| &**p) {
                                Some(Page::Cards(c)) => c.from.clone(),
                                _ => None,
                            };
                            if from.is_some() {
                                if let Page::Cards(c) = Arc::make_mut(&mut p) {
                                    c.from = from
                                }
                            }
                            self.pages.insert(r, p);
                            if any {
                                self.v.found = Default::default()
                            }
                            if library {
                                self.mark_played()
                            }
                        }
                        Err(e) => {
                            if self.v.edit_when_ready.as_deref() == Some(r.uri()) {
                                self.v.edit_when_ready = None;
                            }
                            if self.pages.contains_key(&r) {
                                ctx.toast(
                                    Some(Icon::Warning),
                                    tr("Couldn’t refresh. Showing the previous result."),
                                )
                            }
                            if r == self.route {
                                let out = self.v.loading_since.map_or(0., |t| {
                                    let v = ((ctx.time - t) / SPINNER_FADE).clamp(0., 1.) as f32;
                                    1. - (1. - v).powi(3)
                                });
                                self.v.loading_since = None;
                                self.v.loading_done = Some(ctx.time);
                                self.v.loading_out_from = out;
                            }
                            if !self.pages.contains_key(&r) {
                                self.errors.insert(r, e);
                            }
                        }
                    }
                }
                Event::Art(u, img, cached) => self.art.insert_with(ctx, u, img, cached),
                Event::Suggestions(found) => {
                    // An answer to what is not in the field any more comes too late.
                    if found.query == self.v.query.trim() {
                        self.v.suggest_pick = None;
                        self.v.suggestions = found
                    }
                }
                Event::Disliked(uris) => self.dislikes = uris.into_iter().collect(),
                Event::Changed(result) => self.finish_change(ctx, result),
                Event::Picked(Some(path)) => self.add_folder(path),
                Event::Picked(None) => (),
                Event::Forgotten(gone) => {
                    for list in [&mut self.prefs.local_folders, &mut self.prefs.local_files] {
                        list.retain(|p| !gone.contains(p))
                    }
                    self.save();
                    self.jobs.send(Event::Scanned(!self.v.unsaved))
                }
                Event::Scanned(ok) => {
                    self.v.scanning = false;
                    if std::mem::take(&mut self.v.rescan) {
                        self.scan()
                    } else if ok {
                        self.reload(Route::Files);
                        ctx.toast(Some(Icon::Check), tr("Local files updated"))
                    } else {
                        // The folders that could be read are up to date all the same.
                        self.reload(Route::Files);
                        ctx.toast(
                            Some(Icon::Warning),
                            tr("Scan failed. Check your music folders."),
                        )
                    }
                }
                Event::Cache(b) => {
                    self.v.cache_bytes = b;
                    if b.is_none() {
                        ctx.toast(Some(Icon::Warning), tr("Couldn’t access the audio cache"))
                    }
                }
                Event::Readings(uri, found) => {
                    self.v.readings.insert(uri, Some(Arc::new(found)));
                    ctx.request_repaint()
                }
                Event::Played(songs) => {
                    for i in self.extra.played.iter_mut().filter(|i| i.artists.is_empty()) {
                        if let Some(t) = songs.iter().find(|t| t.uri == i.uri) {
                            i.artists = recent_item_from_track(t).artists
                        }
                    }
                    self.save()
                }
                Event::DownloadProgress(uri, title, done, total) => {
                    self.download_progress(ctx, &uri, &title, done, total);
                }
                Event::DownloadDone(uri, outcome) => {
                    self.download_done(ctx, &uri, outcome);
                }
                Event::ExportProgress(id, title, done, total) => {
                    self.export_progress(ctx, id, &title, done, total);
                }
                Event::ExportDone(id, outcome) => {
                    self.export_done(ctx, id, outcome);
                }
                Event::PickedCover(playlist, path) => {
                    if path.is_some() {
                        self.set_playlist_cover(ctx, &playlist, path.as_deref())
                    }
                }
                Event::PickedDownloadFolder(path) => {
                    self.picked_download_folder(ctx, path);
                }
            }
        }
        self.art.trim(ctx);
        self.resolve(ctx);
        if self.v.starts.is_some() {
            // The page came in this frame, which shows the new song already.
            let display = self.with_start(self.audio.clone());
            self.track_transition(ctx, &display);
            self.audio = display;
            ctx.request_repaint()
        }
        if self.local.error_serial != self.v.error_serial {
            self.v.error_serial = self.local.error_serial;
            ctx.toast(
                Some(Icon::Warning),
                friendly(self.local.error.as_deref().unwrap_or_default()),
            );
        }
        if self.local.finished_serial != self.v.finished {
            self.v.finished = self.local.finished_serial;
            self.v.seek = None
        }
        self.sync_tray();
        if ctx.time > 0.5 {
            self.v.snapshot_ready = true
        }
        if ctx.time - self.v.saved_at > 6. && self.local.is_playing() {
            self.save();
            self.v.saved_at = ctx.time
        }
        let busy = !self.loading.is_empty()
            || !self.v.search_loading.is_empty()
            || self.pending.is_some()
            || !self.art.idle()
            || self.v.pending_play.is_some()
            || self.audio.audio_loading;
        let delay = if !ctx.input.keys.is_empty() || ctx.input.released {
            20
        } else if busy {
            35
        } else if self.audio.is_playing() {
            125
        } else {
            420
        };
        ctx.request_repaint_after(Duration::from_millis(delay))
    }
    /// The name of the window: the song and artist while something plays.
    pub fn sync_window_title(&mut self, win: &Window) {
        let title = window_title(self.audio.now_playing.as_ref());
        if self.window_title != title {
            win.set_title(&title);
            self.window_title = title;
        }
    }
    pub fn windows(&mut self, win: Option<&Window>) {
        let Some(w) = win else { return };
        self.sync_window_title(w);
        if self.extra.no_keys {
            self.media = None;
            self.v.media_tried = false
        } else if !self.v.media_tried {
            self.v.media_tried = true;
            self.media = media::Media::start(w, &self.player)
        }
        if let Some(m) = &mut self.media {
            self.v.media_error = m.sync(&self.audio).is_err()
        }
        // macOS shows a still picture of the window while it goes to the whole screen or back. The player has
        // to be in that picture, and this runs before the frame is shown, so one more has to follow.
        let waits = css::studio() && self.v.player_rests < 2;
        if !waits {
            let (to, has) = self.v.screen.step(self.v.fullscreen, w.fullscreen().is_some());
            self.v.fullscreen = has;
            if let Some(whole) = to {
                #[cfg(not(target_os = "macos"))]
                chrome::native_frame(w, !whole);
                w.set_fullscreen(whole.then_some(Fullscreen::Borderless(None)))
            }
        }
        self.v.whole_screen = w.fullscreen().is_some()
    }
}

/// The name of the window: the song and artist while something plays.
fn window_title(track: Option<&Track>) -> String {
    let app = user_data::OWN_NAME.unwrap_or(tr("CielMusic"));
    let Some(t) = track else { return app.into() };
    let name = if t.title.is_empty() { tr("Untitled") } else { item_title(&t.uri, &t.title) };
    let artists = t.artist_names.trim();
    if artists.is_empty() { name.to_string() } else { format!("{name} - {artists}") }
}

#[cfg(test)]
mod tests {
    use super::{iso, search_history, restore_for_account, seek_target, window_title, RecentItem, Track, tr, user_data};

    #[test]
    fn the_window_title_names_the_song_and_artist_and_nothing_else() {
        let track = Track {
            uri: "ym:track:0123456789abcdefghijkL".into(),
            title: "deathmarrried".into(),
            artist_names: "satn".into(),
            ..Default::default()
        };
        assert_eq!(window_title(Some(&track)), "deathmarrried - satn");
        let alone = Track { artist_names: " ".into(), ..track.clone() };
        assert_eq!(window_title(Some(&alone)), "deathmarrried");
        let unnamed = Track { title: String::new(), artist_names: "satn".into(), ..track };
        assert_eq!(window_title(Some(&unnamed)), format!("{} - satn", tr("Untitled")));
        assert_eq!(window_title(None), user_data::OWN_NAME.unwrap_or(tr("CielMusic")));
    }

    #[test]
    fn times_are_written_as_iso_8601() {
        for (ms, text) in [(0, "1970-01-01T00:00:00Z"), (946_684_799_000, "1999-12-31T23:59:59Z"), (1_709_164_800_000, "2024-02-29T00:00:00Z"), (1_797_966_000_000, "2026-12-22T19:00:00Z"), (4_107_542_400_000, "2100-03-01T00:00:00Z")] {
            assert_eq!(iso(ms), text);
        }
    }
    #[test]
    fn seeking_stays_inside_the_song() {
        assert_eq!(seek_target(74_000, 5000, 197_000), 79_000);
        assert_eq!(seek_target(3000, -5000, 197_000), 0);
        assert_eq!(seek_target(194_000, 5000, 197_000), 196_000);
        assert_eq!(seek_target(0, 5000, 400), 0);
    }

    fn recent(uri: &str) -> RecentItem {
        RecentItem {
            uri: uri.into(),
            title: uri.into(),
            ..Default::default()
        }
    }

    #[test]
    fn playback_snapshot_follows_the_same_account() {
        assert!(restore_for_account("listener", "listener"));
        assert!(restore_for_account("Listener", "listener"));
        assert!(restore_for_account("", "listener"));
        assert!(restore_for_account("listener", ""));
        assert!(!restore_for_account("first", "second"));
    }

    #[test]
    fn search_history_leaves_out_what_was_removed() {
        let local = vec![recent("ym:track:a"), recent("ym:track:hidden"), recent("ym:album:x"), recent("ym:track:a")];
        let uris: Vec<_> = search_history(&local, &["ym:track:hidden".to_string()]).into_iter().map(|i| i.uri).collect();
        assert_eq!(uris, ["ym:track:a", "ym:album:x"]);
    }
}
