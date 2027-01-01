#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod appearance;
mod studio;
mod studio_devices;
mod artist_modal;
#[cfg(windows)]
mod autostart;
mod chrome;
mod cover_cache;
mod cover_view;
mod css;
mod debug_info;
mod devices;
mod equalizer;
mod glass;
mod hotkeys;
mod i18n;
mod icons;
mod instance;
#[cfg(feature = "lab")]
mod lab;
mod media;
mod mini;
mod mixer;
mod mix_all;
mod mix_ui;
mod model;
mod stage;
mod sung;
mod verse;
use rust_glass::winit::window::{Fullscreen, Window};
mod changes;
mod library;
mod memory;
mod menus;
mod motion;
mod native;
mod offline;
mod pace;
mod pages;
mod picture;
mod playback;
mod proxy;
mod quick;
mod session;
#[cfg(windows)]
mod setup;
mod shell;
mod shortcuts;
mod sidebar;
mod skin;
mod sparks;
#[cfg(test)]
mod smoke;
mod classic;
mod themes;
mod toolbar;
mod song_tempo;
mod transpose;
mod tray;
mod ui_kit;
mod updater;
mod wave;
mod worker;
mod yandex_login;

use motion::Move;
use i18n::{format_count, format_duration_long, tf, tr};
use model::*;
use rust_glass::{context::HostCommand, input::Key, prelude::*, widgets::press::PressEffect};
use imusic_core::{
    actions,
    catalog::*,
    downloads::{canonical_uri, OfflineKind, OfflineManifest, OfflinePlaylist},
    local_files, login, lyrics,
    user_data::{self, Preferences},
    ApiClient, AudioCache, AuthSession, ApiError,
};
use imusic_player::{Player, PlayerCommand, PlayerState, RepeatMode, EQ_BANDS, EQ_MAX_DB};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use ui_kit::*;
use worker::{DownloadOutcome, Event, Jobs};

enum Auth {
    Checking,
    Start(&'static str),
    /// Yandex's page is open, in a window of its own or in the browser.
    Waiting(&'static str),
    Ready(AuthSession),
    Approved(login::StoredSession),
}
struct CielMusic {
    #[cfg(windows)]
    start_minimized: bool,
    window: Option<Arc<Window>>,
    auth: Auth,
    /// Whether the last connect attempt was a new sign-in, not a check of the saved one.
    signing: bool,
    /// The link that was pasted from the browser.
    link: String,
    rx: mpsc::Receiver<Auth>,
    task: Option<tokio::task::JoinHandle<()>>,
    desk: Option<Desk>,
    glow: Option<ImageId>,
    logo: Option<ImageId>,
    login_since: Option<f64>,
    /// The proxy form of the sign-in screen, while it is open.
    proxy: Option<proxy::Form>,
    css: css::CssWatcher,
    /// See [`display_scale`]. `None` until there was a monitor to measure.
    display: Option<f32>,
    /// Saved interface settings used before the account session is ready.
    stored_zoom: i8,
    stored_reduce: bool,
    stored_skin: Skin,
    mini: mini::MiniWindow,
}
/// The smallest window the layout is made for, in points.
const MIN_SIZE: (f32, f32) = (760., 540.);
/// The interface at 100 %, compared to the points its layout is counted in.
const USUAL: f32 = 1.07;
/// How much larger that is on a monitor with `points` along its short side. Monitors grow with
/// their resolution, but only about half as fast: 1.15 for QHD and 1.41 for 4K without scaling.
fn display_scale(points: f32) -> f32 {
    (points / 1080.).sqrt().clamp(1., 1.5)
}
fn signed_out() -> PathBuf {
    user_data::data_dir().join("signed-out")
}
impl CielMusic {
    /// Measures the monitor of the window. Returns whether that changes how large things are.
    fn measure_display(&mut self) -> bool {
        let Some(w) = &self.window else { return false };
        // Wayland tells which monitor a window is on once it is there, so the first look guesses.
        let guess = cfg!(target_os = "linux") && self.display.is_none();
        let monitor = w.current_monitor().or_else(|| guess.then(|| w.available_monitors().next())?);
        // On Windows winit panics when asked for the size of a monitor that was just unplugged.
        let Some(m) = monitor.filter(|m| !cfg!(windows) || m.refresh_rate_millihertz().is_some()) else { return false };
        let size = m.size();
        let display = display_scale(size.width.min(size.height) as f32 / w.scale_factor() as f32);
        self.display.replace(display) != Some(display)
    }
    fn on_screen(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.is_visible() != Some(false) && w.is_minimized() != Some(true))
    }
    fn sync_tray_visibility(&self) {
        tray::set_visible(self.on_screen());
    }
    fn pump_tray(&mut self, ctx: &mut Context) {
        let mut show = false;
        let mut hide = false;
        let mut quit = false;
        while let Some(command) = tray::next() {
            match command {
                tray::Command::Show => show = true,
                tray::Command::Hide => hide = true,
                tray::Command::Quit => quit = true,
                tray::Command::Toggle => {
                    if let Some(d) = self.desk.as_mut() {
                        d.toggle()
                    }
                }
                tray::Command::ToggleLike => {
                    if let Some(d) = self.desk.as_mut() {
                        if let Some(t) = d.audio.now_playing.clone() {
                            d.like(ctx, &t)
                        }
                    }
                }
                tray::Command::Next => {
                    if let Some(d) = self.desk.as_mut() {
                        d.skip(1)
                    }
                }
                tray::Command::Previous => {
                    if let Some(d) = self.desk.as_mut() {
                        d.skip(-1)
                    }
                }
            }
        }
        if let Some(d) = self.desk.as_mut() {
            d.pump_hotkeys(ctx)
        }
        if quit {
            ctx.host_commands.push(HostCommand::Close);
        } else if show {
            let there = self.on_screen();
            ctx.show_window();
            tray::set_visible(true);
            if there {
                // A click in the Dock only brings it to the front.
            } else if let Some(d) = self.desk.as_mut() {
                d.v.transition = Transition::Reveal;
                d.v.transition_at = -1.;
                d.v.entered = -1.;
                d.v.prev_route = None;
                d.v.prev_page = None;
                d.v.loading_done = None;
                d.v.loading_since = None;
            } else {
                self.login_since = None;
            }
        } else if hide {
            ctx.hide_window();
            tray::set_visible(false);
        }
    }
    /// Everything that is quick. The slow rest is in `closed`, once the window is gone.
    fn shutdown(&mut self) {
        if let Some(d) = self.desk.as_mut() {
            d.save();
            d.player.stop();
            d.media = None;
            d.hotkeys = None;
        }
        tray::shutdown();
    }
    fn poll_auth(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Auth::Ready(s) => {
                    self.desk = Some(Desk::new(s));
                    self.login_since = None;
                    self.proxy = None;
                    self.auth = Auth::Checking;
                }
                Auth::Approved(s) => {
                    if login::save_stored_session(&s).is_ok() {
                        let _ = std::fs::remove_file(signed_out());
                        self.connect();
                    } else {
                        self.auth =
                            Auth::Start(tr("Can’t save the session. Check disk permissions."))
                    }
                }
                e => self.auth = e,
            }
        }
    }
    /// Does `work` in place of what was going on, and shows its result.
    fn start_auth(&mut self, signing: bool, now: Auth, work: impl std::future::Future<Output = Auth> + Send + 'static) {
        // Only a new sign-in is cut off. A check of the saved one ends by itself.
        if let Some(t) = self.task.take().filter(|_| self.signing) {
            t.abort()
        }
        self.signing = signing;
        let (tx, rx) = mpsc::channel();
        self.rx = rx;
        self.auth = now;
        self.task = Some(tokio::spawn(async move {
            let _ = tx.send(work.await);
        }));
    }
    /// Checks the saved sign-in.
    fn connect(&mut self) {
        self.start_auth(false, Auth::Checking, async {
            match AuthSession::from_default().await {
                Ok(s) => Auth::Ready(s),
                // A saved login that merely couldn't be checked is still good.
                Err(e) if login::is_retryable(&e) && login::load_stored_session().is_some() => Auth::Start(tr("Couldn’t reach Yandex Music. Check your connection.")),
                Err(_) => Auth::Start(tr("Sign in to your Yandex account to get started.")),
            }
        });
    }
    /// Opens Yandex's page.
    fn sign_in(&mut self) {
        self.link.clear();
        if yandex_login::WINDOW {
            let hint = tr("Finish signing in in the window that opened.");
            self.start_auth(true, Auth::Waiting(hint), async {
                match yandex_login::ask().await {
                    yandex_login::Outcome::Token(token) => Self::accept(token).await,
                    yandex_login::Outcome::Closed => Auth::Start(tr("Sign in when you’re ready.")),
                    yandex_login::Outcome::Failed => Auth::Waiting(tr("The sign-in window didn’t open. Use your browser.")),
                }
            })
        } else {
            self.auth = Auth::Waiting(tr("Sign in on Yandex’s page in your browser."))
        }
    }
    async fn accept(token: String) -> Auth {
        match login::sign_in(token).await {
            Ok(session) => Auth::Approved(session),
            Err(e) if login::is_retryable(&e) => Auth::Start(tr("Couldn’t reach Yandex Music. Check your connection.")),
            Err(_) => Auth::Start(tr("Yandex didn’t accept this sign-in. Try again.")),
        }
    }
    fn login_screen(&mut self, ctx: &mut Context) {
        use updater::{update_primary, update_secondary};
        let t = if ctx.theme.reduce_motion {
            1.
        } else {
            stage::phase(ctx.time, *self.login_since.get_or_insert(ctx.time), 0.36)
        };
        if t < 1. {
            ctx.request_repaint();
        }
        let logo = *self.logo.get_or_insert_with(|| logo(ctx));
        welcome_panel("sign", ctx.screen, t, 0.).show(ctx, |ui| {
            let a = ui.available();
            let w = a.width();
            let start = self.proxy.is_none() && matches!(self.auth, Auth::Start(_));
            let (secondary, primary) = updater::two_buttons(ui, a, if start { tr("Retry") } else { tr("Cancel") });
            if let Some(form) = &mut self.proxy {
                welcome_header(ui, tr("Proxy settings"), "", t, false);
                text_snug(ui, sub(a, 0., 124., w - 276., 36.), tr("Proxy type"), 15., Weight::Medium, WHITE);
                form.mode(ui, sub(a, w - 266., 124., 266., 36.));
                // Escape first leaves the field. That happens while it is drawn, so ask before.
                let typing = form.typing;
                ui.in_rect("proxy", sub(a, 0., 172., w, 122.), |ui| form.fields(ui));
                let applied = ui.add_enabled(form.ready(), |ui| update_primary(ui, primary, tr("Apply and reconnect"), false, 0., false)) && form.apply(ui.ctx);
                if applied || update_secondary(ui, secondary, tr("Cancel")) || !typing && ui.ctx.input.take_key(Key::Escape) {
                    self.proxy = None
                }
                if applied && !(signed_out().exists() && matches!(self.auth, Auth::Start(_))) {
                    // A saved login may only have needed a way to Yandex.
                    if login::load_stored_session().is_some() { self.connect() }
                }
                return;
            }
            match self.auth {
                Auth::Waiting(hint) => {
                    welcome_header(ui, tr("Sign in with Yandex"), hint, t, false);
                    center_snug(ui, sub(a, 0., 150., w, 26.), tr("Signed in in your browser?"), 15., Weight::Semibold, WHITE);
                    center_snug(ui, sub(a, 0., 176., w, 24.), tr("Paste the link of the page you ended up on."), 14., Weight::Regular, MUTED);
                    let field = sub(a, 40., 212., w - 80., 36.);
                    let typing = ui.in_rect("login-link", field, |ui| ui.add(TextEdit::new(&mut self.link).password().hint("https://music.yandex.ru/#access_token=…").width(field.width())).focused);
                    let token = login::token_from_url(&self.link);
                    if self.link.trim().is_empty() {
                        if update_primary(ui, primary, tr("Open in browser"), false, 0., false) {
                            ui.ctx.host_commands.push(HostCommand::OpenUrl(login::LOGIN_URL.into()))
                        }
                    } else {
                        if token.is_none() {
                            center_snug(ui, sub(a, 0., 256., w, 24.), tr("There is no sign-in in this link."), 13., Weight::Medium, MUTED)
                        }
                        let go = ui.add_enabled(token.is_some(), |ui| update_primary(ui, primary, tr("Continue"), false, 0., false));
                        if let Some(token) = token.filter(|_| go) {
                            self.link.clear();
                            self.start_auth(true, Auth::Checking, Self::accept(token));
                            return;
                        }
                    }
                    if update_secondary(ui, secondary, tr("Cancel")) || !typing && ui.ctx.input.take_key(Key::Escape) {
                        if let Some(task) = self.task.take() {
                            task.abort()
                        }
                        self.link.clear();
                        self.rx = mpsc::channel().1;
                        self.auth = Auth::Start(tr("Sign in when you’re ready."));
                    }
                }
                Auth::Start(msg) => {
                    logo_header(ui, logo, None, msg, t, false);
                    let retry = !signed_out().exists() && login::load_stored_session().is_some();
                    center_snug(ui, sub(a, 0., 178., w, 32.), tr("Sign in on Yandex’s page"), 18., Weight::Semibold, WHITE);
                    center_snug(ui, sub(a, 0., 213., w, 28.), tr("CielMusic never sees your password."), 14., Weight::Regular, MUTED);
                    let slot = if retry { primary } else { sub(a, 0., 306., w, 58.) };
                    if update_primary(ui, slot, tr("Sign in with Yandex"), false, 0., false) {
                        self.sign_in()
                    } else if retry && update_secondary(ui, secondary, tr("Retry")) {
                        self.connect()
                    }
                }
                _ => {
                    logo_header(ui, logo, None, tr("Connecting to Yandex Music…"), t, true);
                    ui.in_rect("busy", sub(a, w * 0.5 - 14., 210., 28., 28.), |ui| {
                        ui.spinner();
                    });
                    ui.ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            if !matches!(self.auth, Auth::Waiting(_)) {
                let label = tr("Proxy settings");
                let size = ui.ctx.measure(label, 14., Weight::Semibold).x + 36.;
                if pill(ui, "proxy-settings", sub(a, (w - size) * 0.5, 255., size, 34.), label, None, false) {
                    self.proxy = Some(proxy::Form::default())
                }
            }
        });
    }
}
impl CielMusic {
    /// The chosen version of the interface.
    fn skin(&self) -> Skin {
        self.desk.as_ref().map_or(self.stored_skin, |d| d.extra.skin.unwrap_or_default())
    }
    fn apply_skin(&self, ctx: &mut Context) {
        let skin = self.skin();
        css::set_skin(skin);
        fonts(ctx, skin);
        Look::of(skin).apply(ctx)
    }
}
/// The least time between two frames that the listener wants.
fn chosen_limit(d: &Desk) -> Option<Duration> {
    if d.extra.eco { Some(Duration::from_micros(33333)) } else { d.extra.fps_limit.interval() }
}
impl App for CielMusic {
    fn zoom(&self) -> f32 {
        // The mini player is small whatever the size of everything else.
        if self.mini.active() {
            return 1.;
        }
        // Spotify's 100 % is about a step smaller than the glass layout's usual size.
        let usual = match self.skin() {
            Skin::Classic => USUAL * 0.9,
            // As large as everything else on a Mac.
            Skin::Studio => 1.,
            _ => USUAL,
        };
        usual
            * self.display.unwrap_or(1.)
            * self
                .desk
                .as_ref()
                .map_or_else(|| zoom(self.stored_zoom), |d| zoom(d.extra.zoom))
    }
    fn decorations(&self) -> bool {
        !chrome::OWN_FRAME
    }
    fn corner_radius(&self) -> f32 {
        // DWM rounds the window on Windows.
        if cfg!(any(windows, target_os = "macos")) {
            0.
        } else {
            14.
        }
    }
    fn see_through(&self) -> bool {
        // Keep the window itself opaque; macOS Studio uses a split transparent
        // sidebar layer via `see_through_left` so the main Metal layer stays opaque.
        false
    }
    fn see_through_left(&self) -> (f32, bool) {
        if !cfg!(target_os = "macos") || self.mini.active() {
            return (0.0, true);
        }
        match self.desk.as_ref() {
            Some(d) if css::studio() => (studio::SIDE, !d.v.studio.bright),
            None if self.stored_skin == Skin::Studio => (studio::SIDE, true),
            _ => (0.0, true),
        }
    }
    fn minimized_interval(&self) -> Option<Duration> {
        Some(Duration::from_millis(400))
    }
    fn minimized_update(&mut self) {
        self.poll_auth();
        self.sync_tray_visibility();
        let window = self.window.clone();
        if let Some(d) = &mut self.desk {
            let a = d.player.snapshot();
            d.local = a.clone();
            d.mix_tick();
            if let Some(media) = &mut d.media {
                d.v.media_error = media.sync(&a).is_err();
            }
            d.audio = a;
            d.sleep_poll(None);
            d.sync_tray();
            if let Some(w) = window.as_deref() {
                d.sync_window_title(w)
            }
            d.drop_pictures()
        }
    }
    fn rest(&mut self, ctx: &mut Context) {
        if let Some(d) = &mut self.desk {
            d.art.rest(ctx);
        }
    }
    fn sleep(&mut self, ctx: &mut Context) {
        self.glow = None;
        self.logo = None;
        if let Some(d) = &mut self.desk {
            d.v.app_icons = None;
            d.v.logo = None;
            if let Some(news) = &mut d.news {
                news.logo = None;
            }
            d.v.mini_artwork.clear(ctx);
            d.art.sleep();
        }
        memory::give_back()
    }
    fn awake(&mut self, ctx: &mut Context) {
        self.glow = Some(glow(ctx))
    }
    fn loading(&self) -> bool {
        self.desk.as_ref().is_some_and(|d| !d.art.settled())
    }
    fn frame_limit(&self) -> Option<Duration> {
        // `None` is the least of all.
        self.desk.as_ref().and_then(|d| chosen_limit(d).max(d.pace.interval().filter(|_| !d.extra.no_tune && !d.extra.eco)))
    }
    fn host_window(&mut self, w: Arc<Window>) {
        chrome::native_frame(&w, true);
        chrome::follow_screen(&w);
        chrome::window_menu();
        icons::follow(&w);
        tray::init(w.clone());
        tray::set_visible(true);
        #[cfg(windows)]
        if self.start_minimized {
            chrome::show_minimized(&w);
        }
        self.css.set_window(w.clone());
        self.window = Some(w);
        self.measure_display();
    }
    fn window_dropped(&mut self) {
        self.window = None;
        self.css.clear_window();
        self.mini = mini::MiniWindow::default();
        tray::set_visible(false);
    }
    fn woken(&mut self, ctx: &mut Context) {
        self.pump_tray(ctx);
        // A covered window gets no frames, and the next song still needs its transition.
        if let Some(d) = self.desk.as_mut() {
            d.transport_woken();
            if let Some(w) = self.window.as_deref() {
                d.sync_window_title(w)
            }
        }
    }

    fn popup(&self) -> Option<rust_glass::Popup> {
        let open = self.desk.as_ref().is_some_and(|d| d.quick.open);
        open.then(|| rust_glass::Popup { title: tr("Quick search").into(), size: quick::SIZE })
    }
    fn popup_setup(&mut self, ctx: &mut Context, fresh: bool) {
        if fresh {
            load_fonts(ctx);
        }
        ctx.theme.accent = ACCENT;
        let glow = glow(ctx);
        if let Some(d) = self.desk.as_mut() {
            d.quick.set_glow(glow)
        }
    }
    fn popup_update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        if let Some(d) = self.desk.as_mut() {
            d.quick_ui(ctx)
        }
    }
    fn popup_window(&mut self, window: &Window) {
        Desk::quick_window(window)
    }
    fn popup_closed(&mut self) {
        if let Some(d) = self.desk.as_mut() {
            d.quick.closed()
        }
    }
    fn setup(&mut self, ctx: &mut Context) {
        tray::set_waker(ctx.waker());
        ctx.theme.dark = true;
        ctx.theme.accent = ACCENT;
        ctx.theme.body_size = 15.;
        ctx.theme.scroll_bars = true;
        load_fonts(ctx);
        self.apply_skin(ctx);
        ctx.theme.reduce_motion = self.stored_reduce;
        ctx.quality = Quality::Reduced;
        self.css.poll();
        css::apply_to_context(ctx, ACCENT);
        self.glow = Some(glow(ctx));
        if !signed_out().exists() {
            self.connect()
        }
    }
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        ctx.request_repaint_after(Duration::from_millis(400));
        ctx.text.set_locale(i18n::current().glyphs());
        if self.measure_display() {
            ctx.request_repaint()
        }
        self.sync_tray_visibility();
        self.poll_auth();
        if let Some(d) = self.desk.as_mut() {
            d.pump_hotkeys(ctx);
            let limit = chosen_limit(d);
            d.pace.feed(info, limit, ctx.time);
        }
        self.css
            .set_enabled(self.desk.as_ref().is_some_and(|d| d.extra.custom_css));
        self.css.poll();
        css::apply_to_context(ctx, ACCENT);
        ctx.clear_color = ctx.clear_color.alpha(1.);
        ctx.set(Id::new("studio-sheet-right"), 0.0f32);
        if let Some(w) = self.window.as_deref() {
            icons::follow(w);
            self.mini.observe(w);
            if !self.mini.active() {
                chrome::match_skin(w)
            }
        }
        let mut drew_mini = false;
        if let Some(d) = self.desk.as_mut() {
            d.tick(ctx);
            if self.mini.active() && !d.can_mini_player() {
                if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                d.v.mini_artwork.clear(ctx);
                d.v.mini_lyrics.clear();
            }
            if self.mini.active() {
                drew_mini = true;
                if let Some(w) = self.window.as_deref() {
                    if !ctx.input.down {
                        chrome::compact_controls(w, mini::on_corner(ctx))
                    }
                    if self.mini.settle(w) {
                        ctx.request_repaint_after(Duration::from_millis(50))
                    }
                }
                d.apply_look(ctx);
                if let Some(action) = d.mini_ui(ctx, self.glow.unwrap(), self.mini.lyrics_open()) {
                    if action == mini::MiniAction::Restore {
                        if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                        d.v.mini_artwork.clear(ctx);
                        d.v.mini_lyrics.clear();
                        ctx.set_focus(None);
                        ctx.request_repaint();
                    } else if action == mini::MiniAction::Move {
                        if let Some(w) = self.window.as_deref().filter(|_| ctx.hand_off_press()) {
                            let _ = w.drag_window();
                        }
                    } else if let mini::MiniAction::Pull(corner) = action {
                        if let Some(w) = self.window.as_deref() { self.mini.pull(w, corner) }
                    } else if action == mini::MiniAction::Lyrics {
                        if let Some(w) = self.window.as_deref() { self.mini.toggle_lyrics(w); }
                        ctx.request_repaint();
                    } else {
                        d.mini_action(action);
                    }
                }
            } else {
                d.shell(ctx, self.glow.unwrap());
                if std::mem::take(&mut d.v.mini_requested) && d.can_mini_player() {
                    if let Some(w) = self.window.as_deref() {
                        if self.mini.enter(w) {
                            d.v.search_history_open = false;
                            d.v.editing = false;
                            ctx.set_focus(None);
                            ctx.request_repaint();
                        }
                    }
                }
            }
            d.windows(self.window.as_deref());
            d.copy_debug_info(ctx, self.window.as_deref(), info);
            d.share(ctx, self.window.as_deref());
            if d.v.logout {
                if std::fs::write(signed_out(), b"").is_ok() && login::logout().is_ok() {
                    yandex_login::forget();
                    if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
                    d.v.mini_artwork.clear(ctx);
                    d.v.mini_lyrics.clear();
                    self.stored_zoom = d.extra.zoom;
                    self.stored_reduce = d.extra.reduce;
                    self.stored_skin = d.extra.skin.unwrap_or_default();
                    d.extra.local_recent.clear();
                    d.extra.hidden_recent.clear();
                    d.shutdown(ctx);
                    self.desk = None;
                    #[cfg(windows)]
                    tray::thumbnail::status(None);
                    self.auth = Auth::Start(tr("Sign in to listen on this device."));
                } else {
                    d.v.logout = false;
                    let _ = std::fs::remove_file(signed_out());
                    ctx.toast(Some(Icon::Warning), tr("Couldn’t sign out. Try again."))
                }
            }
            if let Some(d) = self.desk.as_mut().filter(|d| d.v.reconnect) {
                self.stored_zoom = d.extra.zoom;
                self.stored_reduce = d.extra.reduce;
                self.stored_skin = d.extra.skin.unwrap_or_default();
                d.shutdown(ctx);
                self.desk = None;
                self.connect();
            }
        } else {
            if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
            self.apply_skin(ctx);
            background(ctx, self.glow.unwrap(), 0x8056fa);
            self.login_screen(ctx)
        }
        if drew_mini {
            chrome::no_controls()
        } else if let Some(w) = &self.window {
            chrome::controls(ctx, w)
        }
        self.mini.finish_frame(ctx, drew_mini);
    }
    fn file_dropped(&mut self, ctx: &mut Context, p: &std::path::Path) {
        if let Some(d) = self.desk.as_mut() {
            if p.is_dir() {
                d.add_folder(p.to_string_lossy().into_owned());
                d.go_local()
            } else if local_files::is_audio_file(p) {
                d.add_file(p);
                d.go_local()
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("css")) {
                d.add_theme(ctx, p)
            } else {
                ctx.toast(Some(Icon::Warning), tr("This file type can’t be played"))
            }
        }
    }
    fn close_requested(&mut self, ctx: &mut Context) -> bool {
        if self.mini.active()
            && !tray::exiting()
            && self.desk.as_ref().is_none_or(|d| !d.updater.installed && !d.updater.restarting())
        {
            if let Some(w) = self.window.as_deref() { self.mini.exit(w); }
            if let Some(d) = self.desk.as_mut() {
                d.v.mini_artwork.clear(ctx);
                d.v.mini_lyrics.clear();
            }
            ctx.set_focus(None);
            ctx.request_repaint();
            return false;
        }
        let minimize = self.desk.as_ref().is_none_or(|d| {
            d.extra.close_behavior == CloseBehavior::MinimizeToTray
                && !d.updater.installed
                && !d.updater.restarting()
        });
        if tray::enabled() && !tray::exiting() && minimize {
            ctx.hide_window();
            tray::set_visible(false);
            return false;
        }
        self.shutdown();
        true
    }
}
/// The name of the desktop file and the icon on Linux. Wayland finds both by the id of the window.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const APP_ID: &str = "io.github.ctyzc.IMusic";

fn run_app() -> Result<(), String> {
    if let Some(result) = yandex_login::startup() {
        return result;
    }
    #[cfg(windows)]
    if let Some(result) = setup::startup() {
        return result;
    }
    let handoff = std::env::args_os()
        .skip(1)
        .any(|arg| arg.to_str() == Some("--replace-instance"));
    #[cfg(windows)]
    let startup = autostart::Mode::from_arg(
        std::env::args_os()
            .nth(1)
            .as_deref()
            .and_then(std::ffi::OsStr::to_str),
    );
    #[cfg(windows)]
    let background = startup != autostart::Mode::Off;
    #[cfg(not(windows))]
    let background = false;
    let instance = match instance::acquire(handoff, background) {
        instance::Start::First(guard) => guard,
        instance::Start::Existing => return Ok(()),
    };
    // The old copy is closed by now, so its file and its place at the start of Windows are free.
    #[cfg(windows)]
    let _ = std::thread::Builder::new().name("old-name".into()).spawn(|| {
        if let Ok(exe) = std::env::current_exe() {
            let _ = autostart::adopt(&exe);
            setup::install::retire_old(&exe)
        }
    });
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let entered = rt.enter();
    let mut stored = std::fs::read(user_data::data_dir().join("interface.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<model::Extras>(&b).ok());
    icons::set(stored.as_ref().map_or_else(Default::default, |e| e.icon));
    icons::prepare();
    if let Some(e) = &mut stored {
        themes::convert(e);
        css::set_colors(e.palette().copied().unwrap_or_default());
        css::set_backdrop(e.theme_choice("background") == "From the theme", false);
        themes::start(e)
    }
    let app = CielMusic {
        #[cfg(windows)]
        start_minimized: startup == autostart::Mode::Minimized,
        window: None,
        auth: Auth::Start(tr("Sign in to listen on this device.")),
        signing: false,
        link: String::new(),
        rx: mpsc::channel().1,
        task: None,
        desk: None,
        glow: None,
        logo: None,
        login_since: None,
        proxy: None,
        css: css::CssWatcher::new(css::default_css_path()),
        display: None,
        stored_zoom: stored.as_ref().map_or(0, |e| e.zoom),
        stored_reduce: stored.as_ref().is_some_and(|e| e.reduce),
        stored_skin: stored.as_ref().and_then(|e| e.skin).or(user_data::OWN_NAME.map(|_| Skin::Studio)).unwrap_or_default(),
        mini: mini::MiniWindow::default(),
    };
    let result = run(
        Options {
            #[cfg(windows)]
            visible: !app.start_minimized,
            title: user_data::OWN_NAME.unwrap_or(tr("CielMusic")).into(),
            app_id: APP_ID.into(),
            icon: Some(icons::chosen().picture(64)),
            size: (1340. * USUAL, 844. * USUAL),
            min_size: MIN_SIZE,
            ..Default::default()
        },
        app,
    );
    drop(entered);
    // Dropping the runtime would wait for a running file scan or an open folder dialog.
    rt.shutdown_timeout(Duration::from_millis(250));
    drop(instance);
    result
}

fn report_startup_error(error: &str) {
    let dir = user_data::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("startup-error.log"), format!("{error}\n"));
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let body: Vec<u16> = format!("{}\n\n{error}", tr("CielMusic couldn’t start:"))
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let title: Vec<u16> = tr("CielMusic").encode_utf16().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(
                None,
                PCWSTR(body.as_ptr()),
                PCWSTR(title.as_ptr()),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("CielMusic couldn’t start: {error}");
}

#[test]
fn larger_monitors_get_a_larger_interface() {
    let at = |points: f32| (display_scale(points) * 100.).round() / 100.;
    assert_eq!([1080., 1440., 2160.].map(at), [1., 1.15, 1.41]);
    assert_eq!(at(768.), 1., "a small one keeps its points");
    assert_eq!(at(0.), 1., "and so does one of unknown size");
    assert_eq!(at(8640.), 1.5);
}

fn main() {
    native::tune_allocator();
    let _ = i18n::init_for_launch();
    if let Err(error) = run_app() {
        report_startup_error(&error);
    }
}

struct Desk {
    #[cfg(windows)]
    startup: Option<(Instant, autostart::Mode)>,
    #[cfg(windows)]
    setup_child: Option<std::process::Child>,
    media: Option<media::Media>,
    /// What the window title last said, so it only changes when the song does.
    window_title: String,
    hotkeys: Option<hotkeys::Hotkeys>,
    pace: pace::Pace,
    jobs: Jobs,
    rx: mpsc::Receiver<Event>,
    /// Events that arrived while nobody saw the window.
    waiting: VecDeque<Event>,
    player: Player,
    audio: Arc<PlayerState>,
    local: Arc<PlayerState>,
    prefs: Preferences,
    extra: Extras,
    downloads: OfflineManifest,
    download: Option<offline::ActiveDownload>,
    route: Route,
    pages: Pages,
    loading: HashMap<Route, u64>,
    errors: HashMap<Route, &'static str>,
    serial: u64,
    likes: HashSet<String>,
    /// Songs that the listener does not want to hear.
    dislikes: HashSet<String>,
    pending: Option<changes::Undo>,
    art: Art,
    quick: quick::Quick,
    mixer: mixer::Mixer,
    themes: themes::Themes,
    picture: picture::Picture,
    updater: updater::Updater,
    news: Option<updater::News>,
    v: View,
    look: Look,
    #[cfg(feature = "lab")]
    lab: lab::Lab,
}
