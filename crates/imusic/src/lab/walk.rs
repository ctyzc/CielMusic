//! Scripted walks through the app: fixtures in, PNGs out. `LAB_OUT` names the folder.
//!
//! Widgets are found by their accessible name, so the scripts survive changes of layout, and
//! a control that loses its name fails them.
use super::*;
pub(crate) mod audit;
use crate::menus::Menu;
use imusic_player::{EqBlend, EqEffect, FilterBlend, VolumeBlend};
use fixture::{BAD_EMPTY, BAD_ENDLESS, BAD_FIELDS, BAD_OFFLINE};
use rust_glass::{accessibility::{Node, Role}, headless::Headless, input::{Event as E, Modifiers}};

const NORMAL: (u32, u32) = (1340, 844);
const SMALL: (u32, u32) = (760, 540);
const WIDE: (u32, u32) = (1904, 1026);

/// The app, its glow, and the most zoom its window has room for.
struct Demo(Desk, ImageId, f32);
impl App for Demo {
    fn zoom(&self) -> f32 {
        zoom(self.0.extra.zoom).min(self.2)
    }
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        ctx.text.set_locale(i18n::current().glyphs());
        self.0.pump_hotkeys(ctx);
        self.0.tick(ctx);
        self.0.shell(ctx, self.1);
        if chrome::AS_ELSEWHERE.get() && (css::studio() || css::classic()) {
            chrome::strip_in_line(ctx, false, false, true);
        }
        self.0.copy_debug_info(ctx, None, info);
        self.0.share(ctx, None);
    }
}
/// The mini player, in a window as small as that.
struct Small<'a>(&'a mut Desk, ImageId, bool);
impl App for Small<'_> {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.0.tick(ctx);
        self.0.mini_ui(ctx, self.1, self.2);
    }
}
/// The app with the playback it was given, which a tick would take from the player again.
struct Still<'a>(&'a mut Demo);
impl App for Still<'_> {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.0.0.shell(ctx, self.0.1);
    }
}
struct Walk {
    host: Headless,
    app: Demo,
    size: (u32, u32),
    out: PathBuf,
}
fn list(id: &str) -> Route {
    Route::item(&format!("ym:playlist:{id}"))
}
impl Desk {
    /// Nothing finds out the tempo of a song by itself, so a scenario says it.
    fn give_tempo(&mut self, uri: &str) {
        self.mixer.tempos.insert(uri.into(), imusic_core::mix::Tempo { bpm: 108., key: "8A".into(), color: Some(0x55c0a0) });
    }
}
impl Walk {
    async fn new(size: (u32, u32)) -> Self {
        Self::scaled(size, 1.).await
    }
    /// Walks count in points, so the interface is a little smaller there than in the app. This
    /// one is drawn with as many pixels per point as asked for.
    async fn scaled(size: (u32, u32), ppp: f32) -> Self {
        Self::hosted(size, Headless::new(size.0, size.1, ppp).expect("a GPU")).await
    }
    async fn hosted(size: (u32, u32), mut host: Headless) -> Self {
        std::env::set_var("IMUSIC_TOKEN", "fixture");
        assert!(fixture::active(), "set IMUSIC_FIXTURE, or this test would sign in for real");
        // The same look as `CielMusic::setup`.
        host.ctx.theme.dark = true;
        host.ctx.theme.accent = ACCENT;
        host.ctx.theme.body_size = 15.;
        host.ctx.theme.scroll_bars = false;
        load_fonts(&mut host.ctx);
        fonts(&mut host.ctx, Skin::Glass);
        host.ctx.set_accessibility(true);
        let mut desk = Desk::new(AuthSession::from_default().await.expect("fixture session"));
        desk.v.restore = None;
        desk.news = None;
        desk.player.set_volume(0.);
        let glow = glow(&mut host.ctx);
        let out = PathBuf::from(std::env::var("LAB_OUT").unwrap_or("target/ui-lab/shots".into()));
        std::fs::create_dir_all(&out).expect("output folder");
        let mut walk = Self { host, app: Demo(desk, glow, f32::MAX), size, out };
        walk.events(&[E::Focus(true)]);
        walk.wait().await;
        walk
    }
    /// A window with the second song of an album paused at 1:14.
    async fn playing(size: (u32, u32)) -> Self {
        let mut w = Self::new(size).await;
        w.play("water", 1, 74_000, true).await;
        w
    }
    fn desk(&mut self) -> &mut Desk {
        &mut self.app.0
    }
    fn desk_ref(&self) -> &Desk {
        &self.app.0
    }
    fn events(&mut self, events: &[E]) {
        self.host.step(&mut self.app, 1. / 60., events);
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.events(&[]);
        }
    }
    /// Steps until pages and covers have arrived and motion has settled.
    async fn wait(&mut self) {
        let start = Instant::now();
        loop {
            self.frames(3);
            tokio::time::sleep(Duration::from_millis(15)).await;
            let d = &self.app.0;
            let loading = d.loading.keys().any(|r| r.uri() != BAD_ENDLESS);
            if start.elapsed().as_millis() > 450 && !loading && d.art.idle() && !d.audio.audio_loading {
                break;
            }
            assert!(start.elapsed().as_secs() < 20, "still loading: {:?}", d.loading.keys());
        }
        self.host.settle(&mut self.app, 1.2);
    }
    async fn go(&mut self, r: Route) {
        self.app.0.go(r);
        self.wait().await;
    }
    /// Opens the tab with the settings of the theme.
    async fn adjust(&mut self) {
        self.app.0.adjust_theme();
        self.wait().await;
    }
    /// Plays a fixture album and freezes it at `ms`, so the seek line is the same on every run.
    async fn play(&mut self, album: &str, index: usize, ms: u64, paused: bool) {
        let r = Route::item(&format!("ym:album:{album}"));
        self.app.0.ensure(&r);
        self.wait().await;
        let page = self.app.0.pages[&r].clone();
        let (label, uri, tracks) = page.playback().expect("a playable page");
        self.app.0.start(label, uri, tracks, index);
        self.wait().await;
        self.app.0.player.seek_ms(ms);
        self.wait().await;
        assert!(self.app.0.audio.now_playing.is_some(), "playback did not start: {:?}", self.app.0.audio.error);
        if paused {
            self.app.0.player.send(PlayerCommand::SetPaused(true));
            self.wait().await;
        }
    }
    fn node(&self, label: &str) -> Option<&Node> {
        self.host.ctx.access_nodes().iter().rev().find(|n| n.label == label && n.role != Role::Heading && self.host.ctx.screen.contains(n.rect.center()))
    }
    /// Center of the topmost widget with this accessible name. The player is drawn after the page.
    fn find(&self, label: &str) -> Option<Vec2> {
        self.node(label).map(|n| n.rect.center())
    }
    /// Center of the uppermost widget with this name.
    fn top(&self, label: &str) -> Vec2 {
        // What is scrolled out of view does not count.
        let all = self.host.ctx.access_nodes().iter().filter(|n| n.label == label && n.role != Role::Heading && n.rect.center().y > 0.);
        all.map(|n| n.rect.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no widget named {label:?}"))
    }
    fn at(&mut self, p: Vec2) {
        self.events(&[E::PointerMoved(p)]);
    }
    fn press(&mut self, p: Vec2) {
        self.at(p);
        self.events(&[E::PointerDown]);
        self.events(&[E::PointerUp]);
    }
    fn right_press(&mut self, p: Vec2) {
        self.at(p);
        self.events(&[E::SecondaryDown]);
        self.frames(2);
    }
    fn click(&mut self, label: &str) {
        let p = self.find(label).unwrap_or_else(|| panic!("no widget named {label:?}"));
        self.press(p);
    }
    fn key(&mut self, key: Key, command: bool, shift: bool) {
        self.events(&[E::Modifiers(Modifiers { ctrl: command && !cfg!(target_os = "macos"), command, shift, ..Default::default() }), E::Key(key)]);
        self.events(&[E::Modifiers(Modifiers::default())]);
    }
    fn tap(&mut self, key: Key) {
        self.key(key, false, false)
    }
    /// Drags the edge of the library by `dx`, bit by bit like a hand does.
    async fn pull(&mut self, dx: f32) {
        let p = self.find("Library width").expect("an edge to drag");
        self.at(p);
        self.events(&[E::PointerDown]);
        for n in 1..=12 {
            self.at(p + vec2(dx * n as f32 / 12., 0.))
        }
        self.events(&[E::PointerUp]);
        self.wait().await;
    }
    /// The width of the page, as the line above it.
    fn page(&self) -> Rect {
        let [_, back, _, me, _] = self.app.0.v.floating;
        Rect { min: back.min, max: me.max }
    }
    /// Names in the library column, in reading order.
    fn shelf(&mut self) -> Vec<String> {
        let names: HashSet<String> = self.desk().library().iter().map(|i| i.name.clone()).collect();
        let (edge, player) = (self.desk().v.library_edge, self.desk().v.floating[0]);
        let mut out: Vec<_> = self.host.ctx.access_nodes().iter().filter(|n| n.rect.right() <= edge.right() && !player.contains(n.rect.center()) && names.contains(&n.label)).map(|n| (n.rect.top() as i32, n.rect.left() as i32, n.label.clone())).collect();
        out.sort();
        out.dedup();
        out.into_iter().map(|n| n.2).collect()
    }
    /// The edge of the page, where no slider takes the wheel.
    fn margin(&self) -> Vec2 {
        vec2(if css::classic() { self.app.0.v.library_edge.right() + 14. } else if css::studio() { studio::SIDE + studio::PAD + 10. } else { self.page().left() + 2. }, 200.)
    }
    /// Scrolls the page until the control is `y` below the top of the window.
    async fn scroll_to(&mut self, label: &str, y: f32) {
        self.at(self.margin());
        // What is far below is not drawn yet.
        for _ in 0..20 {
            if self.host.ctx.access_nodes().iter().any(|n| n.label == label) {
                break;
            }
            self.events(&[E::Scroll(vec2(0., -300.))]);
            self.frames(30);
        }
        let nodes = self.host.ctx.access_nodes();
        let top = nodes.iter().rev().find(|n| n.label == label).unwrap_or_else(|| panic!("no widget named {label:?}")).rect.top();
        self.events(&[E::Scroll(vec2(0., y - top))]);
        self.wait().await;
        self.at(Vec2::ZERO);
        self.wait().await;
    }
    /// Scrolls the page back to its beginning.
    async fn scroll_up(&mut self) {
        self.at(self.margin());
        self.events(&[E::Scroll(vec2(0., 50_000.))]);
        self.wait().await;
        self.at(Vec2::ZERO);
        self.wait().await;
    }
    /// Name of what the keyboard is on.
    fn on(&self) -> String {
        let id = self.host.ctx.key_focus();
        self.host.ctx.access_nodes().iter().rev().find(|n| Some(n.id) == id).map(|n| n.label.clone()).unwrap_or_default()
    }
    fn text(&mut self, s: &str) {
        self.events(&[E::Text(s.into())]);
    }
    fn uri(&mut self) -> String {
        self.desk().route.uri().to_owned()
    }
    fn save(&self, name: &str) {
        let image = image::RgbaImage::from_raw(self.size.0, self.size.1, self.host.pixels()).expect("a full frame");
        image.save(self.out.join(format!("{name}.png"))).expect("a writable folder");
    }
    /// What is seen in this place, in every `step`th of so many frames, one next to the other. Returns
    /// how many of the pictures differ from the one before.
    fn strip(&mut self, name: &str, at: Rect, frames: usize, step: usize) -> usize {
        let k = self.size.0 as f32 / self.host.ctx.screen.width();
        let (x, y, w, h) = ((at.left() * k) as u32, (at.top() * k) as u32, (at.width() * k) as u32, (at.height() * k) as u32);
        let mut all: Vec<image::RgbaImage> = Vec::new();
        for n in 0..frames {
            self.frames(1);
            if n % step == 0 {
                let image = image::RgbaImage::from_raw(self.size.0, self.size.1, self.host.pixels()).expect("a full frame");
                all.push(image::imageops::crop_imm(&image, x, y, w, h).to_image());
            }
        }
        let row = 12;
        let mut out = image::RgbaImage::new((w + 4) * row, (h + 4) * (all.len() as u32).div_ceil(row));
        for (n, i) in all.iter().enumerate() {
            image::imageops::replace(&mut out, i, ((n as u32 % row) * (w + 4)) as i64, ((n as u32 / row) * (h + 4)) as i64)
        }
        out.save(self.out.join(format!("{name}.png"))).expect("a writable folder");
        all.windows(2).filter(|p| p[0] != p[1]).count()
    }
    /// Named rows that start left of `x` and react to the pointer at both their top and bottom
    /// edge, so a row that is cut off, or lies under the player, does not count.
    fn seen(&mut self, labels: &HashSet<String>, x: f32) -> usize {
        let nodes = self.host.ctx.access_nodes();
        let rows: HashMap<i32, Rect> = nodes
            .iter()
            .filter(|n| labels.contains(&n.label) && n.rect.left() < x && n.rect.height() > 30.)
            .map(|n| (n.rect.top() as i32, n.rect))
            .collect();
        let player = self.app.0.v.floating[0];
        rows.into_values()
            .filter(|r| !r.intersects(&player))
            .filter(|r| {
                [r.top() + 3., r.bottom() - 3.].into_iter().all(|y| {
                    self.at(vec2(r.left() + 20., y));
                    self.frames(2);
                    self.host.ctx.cursor == rust_glass::context::Cursor::Pointer
                })
            })
            .count()
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn every_language() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    for language in i18n::Language::ALL {
        i18n::set(language);
        w.desk().extra.language = Some(language);
        let tag = format!("70-{:02}-{language:?}", language.index());
        for (name, route) in [("home", Route::home()), ("playlist", list("m_road")), ("album", Route::item("ym:album:water")), ("settings", Route::Settings)] {
            w.go(route).await;
            w.save(&format!("{tag}-{name}"));
        }
        // The list opens at the language that is on.
        let name = language.native_name();
        w.click(name);
        w.wait().await;
        w.save(&format!("{tag}-picker"));
        let nodes = w.host.ctx.access_nodes();
        let items: Vec<_> = nodes.iter().filter(|n| n.role == Role::MenuItem).collect();
        let (first, last) = (items.first().unwrap().rect.top(), items.last().unwrap().rect.bottom());
        let on = items.iter().find(|n| n.label == name).unwrap_or_else(|| panic!("no {name} in the list")).rect;
        let button = nodes.iter().find(|n| n.role == Role::ComboBox && n.label == name).unwrap().rect;
        assert!((on.center().y - button.center().y).abs() < 260., "{name} is out of sight: {on:?}, {first} to {last}, {button:?}");
        w.tap(Key::Escape);
        w.wait().await;
    }
    i18n::set(i18n::Language::English);
    css::set_skin(Skin::Glass);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn every_size() {
    let titles: HashSet<String> = fixture::all_tracks().into_iter().map(|t| t.title).collect();
    for (size, tag, rows) in [(SMALL, "small", 2), ((1000, 640), "medium", 4), (NORMAL, "normal", 9), (WIDE, "wide", 13), ((2560, 1400), "huge", 21)] {
        let mut w = Walk::playing(size).await;
        w.save(&format!("30-{tag}-home"));
        w.go(list("m_road")).await;
        let seen = w.seen(&titles, f32::MAX);
        assert!(seen >= rows, "{tag}: {seen} tracks are in view, {rows} have to be");
        w.at(Vec2::ZERO);
        w.save(&format!("31-{tag}-playlist"));
        w.desk().v.pane = Pane::Queue;
        w.wait().await;
        w.save(&format!("32-{tag}-queue"));
        // Somebody else's playlist has the most buttons in its head.
        w.go(list("m_rain")).await;
        let more = w.node("More options").expect("the menu of the page").rect;
        assert!(more.right() <= size.0 as f32 - w.desk().look.side - w.desk().look.gap, "{tag}: the menu of the page is under the queue");
        w.save(&format!("39-{tag}-someones-playlist"));
        w.desk().v.pane = Pane::None;
        w.go(Route::item("ym:artist:juno")).await;
        w.save(&format!("33-{tag}-artist"));
        w.go(Route::Search("vera".into())).await;
        w.save(&format!("34-{tag}-search"));
        w.go(Route::Settings).await;
        w.save(&format!("35-{tag}-settings"));
        w.desk().expand_player();
        w.wait().await;
        w.save(&format!("36-{tag}-stage"));
        w.tap(Key::Char('l'));
        w.wait().await;
        w.save(&format!("37-{tag}-stage-lyrics"));
        w.tap(Key::F(11));
        w.wait().await;
        w.save(&format!("38-{tag}-full-screen"));
        w.tap(Key::Escape);
        w.tap(Key::Escape);
        w.wait().await;
        assert!(!w.desk().v.expanded && !w.desk().v.fullscreen);
    }
}
/// In the Classic version Mix stands behind the three dots, and the order of a list does not lie on the
/// arrow behind it, however long its name is.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn mix_stands_with_the_buttons() {
    use crate::i18n;
    for language in [i18n::Language::English, i18n::Language::Russian] {
        for (skin, size, tag) in [(Skin::Classic, NORMAL, "sp"), (Skin::Classic, SMALL, "sp-small"), (Skin::Glass, NORMAL, "glass"), (Skin::Glass, SMALL, "glass-small")] {
            let mut w = Walk::new(size).await;
            w.app.0.set_skin(&mut w.host.ctx, skin);
            i18n::set(language);
            for (name, route) in [("liked", Route::item(LIKED)), ("own", list("m_road")), ("other", list("m_rain"))] {
                w.go(route).await;
                w.wait().await;
                w.save(&format!("mix-row-{tag}-{name}-{language:?}"));
                let page = |w: &Walk, labels: [&str; 2]| w.host.ctx.access_nodes().iter().filter(|n| labels.contains(&n.label.as_str()) && n.rect.left() > 60.).map(|n| n.rect).collect::<Vec<_>>();
                if name != "show" {
                    let mix = page(&w, [i18n::tr("Mix"); 2]);
                    assert_eq!(mix.len(), 1, "{tag} {name}: {mix:?}");
                    let dots = page(&w, [i18n::tr("More options"); 2]);
                    let beside = dots.iter().any(|d| (d.center().y - mix[0].center().y).abs() < 1. && d.right() <= mix[0].left());
                    assert!(skin != Skin::Classic || size != NORMAL || beside, "{tag} {name}: {mix:?} and {dots:?}");
                }
                let combos: Vec<Rect> = w.host.ctx.access_nodes().iter().filter(|n| matches!(n.role, rust_glass::accessibility::Role::ComboBox)).map(|n| n.rect).collect();
                let arrows = page(&w, [i18n::tr("Descending"), i18n::tr("Ascending")]);
                let mix = page(&w, [i18n::tr("Mix"); 2]);
                for c in &combos {
                    assert!(arrows.iter().chain(&mix).all(|a| !a.intersects(c)), "{tag} {name}: {c:?} lies on {arrows:?} or {mix:?}")
                }
            }
        }
    }
    i18n::set(i18n::Language::English);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn albums_can_mix_in_every_theme() {
    i18n::set(i18n::Language::English);
    let album = "ym:album:water";
    for (skin, size, tag) in [
        (Skin::Classic, NORMAL, "classic"),
        (Skin::Glass, SMALL, "glass-small"),
        (Skin::Studio, NORMAL, "studio"),
    ] {
        let mut w = Walk::new(size).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.desk().extra.mixes.remove(album);
        w.go(Route::item(album)).await;
        w.click("Mix");
        w.wait().await;
        assert!(w.desk().mixes(album), "{tag}");
        assert!(!w.desk().mixes("ym:playlist:m_road"), "{tag}");
        w.save(&format!("album-mix-{tag}"));
        if size == SMALL {
            w.at(vec2(size.0 as f32 * 0.6, 200.));
            w.events(&[E::Scroll(vec2(0., -240.))]);
            w.wait().await;
        }
        let transition = w.top("Transition: Auto");
        w.press(transition);
        w.wait().await;
        assert_eq!(w.desk().mixer.editor.as_ref().map(|e| e.list.as_str()), Some(album));
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn songs_are_mixed() {
    for (skin, size, tag) in [(Skin::Classic, NORMAL, "sp"), (Skin::Glass, NORMAL, "glass"), (Skin::Classic, SMALL, "sp-small"), (Skin::Glass, SMALL, "glass-small")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.desk().extra.mixes.remove("ym:playlist:m_road");
        w.go(list("m_road")).await;
        w.click("Mix");
        w.wait().await;
        w.save(&format!("mix-40-{tag}-list"));
        if size == SMALL {
            w.at(vec2(size.0 as f32 * 0.6, 200.));
            w.events(&[E::Scroll(vec2(0., -240.))]);
            w.wait().await;
        }
        let first = w.top("Transition: Auto");
        w.press(first);
        w.wait().await;
        w.save(&format!("mix-41-{tag}-editor"));
        let current = |w: &mut Walk| w.desk().mixer.editor.as_ref().and_then(|e| e.draft);
        assert_eq!(current(&mut w), None);
        if size == SMALL {
            w.tap(Key::Escape);
            w.wait().await;
            w.desk().toggle_mix("ym:playlist:m_road");
            w.wait().await;
            continue;
        }
        // The same word names an equalizer further down.
        let rise = w.top("Rise");
        w.press(rise);
        w.wait().await;
        let t = current(&mut w).unwrap_or_else(|| panic!("{tag}: a draft transition"));
        assert_eq!((t.volume, t.eq, t.filter, t.shift), (VolumeBlend::Overlap, EqBlend::BassSwap, FilterBlend::None, [0, 0]));
        w.click("Save");
        w.wait().await;
        let stored = |w: &mut Walk| w.desk().extra.mixes.get("ym:playlist:m_road").and_then(|m| m.pairs.values().next().copied());
        assert_eq!(stored(&mut w).map(|t| (t.volume, t.eq, t.filter)), Some((VolumeBlend::Overlap, EqBlend::BassSwap, FilterBlend::None)), "{tag}");
        w.save(&format!("mix-43-{tag}-rise"));
        // A line that is pointed at can be changed, which its control says in the same color.
        let wave = w.host.ctx.access_nodes().iter().find(|n| n.role == Role::Slider && n.rect.height() > 40. && n.rect.width() > 100.).expect("a waveform").rect;
        let found = (0..wave.height() as u32).any(|y| {
            w.at(vec2(wave.center().x, wave.top() + y as f32));
            w.desk().mixer.editor.as_ref().is_some_and(|e| e.hover_curve.is_some())
        });
        assert!(found, "{tag}: no line in {wave:?}");
        w.frames(30);
        w.save(&format!("mix-45-{tag}-customise"));
        // The first song leaves four beats earlier, moved by keys instead of the hand.
        let song = match &w.desk().pages[&list("m_road")].playback().unwrap().2[0] {
            t => t.title.clone(),
        };
        let nodes = w.host.ctx.access_nodes();
        let lane = nodes
            .iter()
            .find(|n| n.role == rust_glass::accessibility::Role::Slider && n.label == song)
            .or_else(|| nodes.iter().find(|n| n.role == rust_glass::accessibility::Role::Slider && n.rect.height() > 40.))
            .expect("a waveform")
            .rect;
        // Beside the card: in the middle of it a press takes the curve of the volume.
        let lane = vec2(lane.left() + 20., lane.center().y);
        let before = w.desk().mixer.editor.as_ref().unwrap().songs.clone();
        let prior = w.desk().planned(before.each_ref(), Some(&t)).unwrap();
        // The wave follows the hand, and one undo takes that back.
        w.at(lane);
        w.events(&[E::PointerDown]);
        for n in 1..=8 {
            w.at(lane + vec2(n as f32 * 6., 0.));
        }
        w.events(&[E::PointerUp]);
        w.wait().await;
        let start = current(&mut w).and_then(|t| t.start_ms[0]);
        assert!(start.is_some_and(|ms| ms < prior.leave_ms), "{start:?} after {}", prior.leave_ms);
        w.key(Key::Char('z'), true, false);
        w.wait().await;
        assert_eq!(current(&mut w), Some(t));
        // The buttons between the two waves are above them.
        w.at(Vec2::ZERO);
        w.wait().await;
        w.click("Stop transition preview");
        w.wait().await;
        w.click("Play transition preview");
        w.wait().await;
        w.press(lane);
        for _ in 0..4 {
            w.tap(Key::Left)
        }
        w.wait().await;
        let moved = current(&mut w).unwrap();
        let edited = w.desk().planned(before.each_ref(), Some(&moved)).unwrap();
        let grid = w.desk().grid(&before[0].uri).unwrap();
        let expected = if prior.bars > 0 {
            grid.beats.iter().rev().filter(|b| u64::from(b.0) < prior.leave_ms).nth(3).unwrap().0 as u64
        } else { prior.leave_ms - 4000 };
        assert_eq!(edited.leave_ms, expected);
        assert_eq!(edited.enter_ms, prior.enter_ms);
        assert_eq!(stored(&mut w), Some(t));
        // What the player opens takes the place of the editor, after a question.
        w.click("Queue");
        w.wait().await;
        assert!(w.desk().v.pane == Pane::None && w.desk().mixer.confirm.is_some());
        w.save(&format!("mix-44-{tag}-question"));
        w.click("Keep editing");
        w.wait().await;
        assert_eq!(current(&mut w), Some(moved));
        w.click("Save");
        w.wait().await;
        w.save(&format!("mix-42-{tag}-custom"));
        let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
        assert!(nameless.is_empty(), "{tag}: controls without a name at {nameless:?}");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.find("Transition: Custom").is_some() && w.desk().route == list("m_road"), "{tag}: only the panel closes");
        let custom = w.top("Transition: Custom");
        w.press(custom);
        w.wait().await;
        let auto = w.top("Auto");
        w.press(auto);
        w.wait().await;
        w.click("Save");
        w.wait().await;
        assert_eq!(w.desk().extra.mixes.get("ym:playlist:m_road").and_then(|m| m.pairs.values().next().copied()), None, "{tag}: nothing is kept for an automatic transition");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.find("Transition: Auto").is_some());
        w.desk().toggle_mix("ym:playlist:m_road");
        w.wait().await;
        assert!(w.find("Transition: Auto").is_none());
    }
}
/// The whole way: a list with Mix on, the tempos, the plan, and the player that follows it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_mix_plays_through() {
    let mut w = Walk::new(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.desk().extra.reduce = true;
    let route = list("m_road");
    w.go(route.clone()).await;
    let page = w.desk().pages[&route].clone();
    let (label, uri, tracks) = page.playback().expect("a playable page");
    w.desk().extra.mixes.remove(uri);
    w.desk().toggle_mix(uri);
    let short = imusic_core::mix::Transition { bars: 2, ..Default::default() };
    w.desk().extra.mixes.get_mut(uri).unwrap().pairs.insert(format!("{} {}", tracks[0].uri, tracks[1].uri), short);
    w.desk().start(label, uri, tracks, 0);
    w.wait().await;
    let (_, songs, blend) = w.desk().mixer.sent.clone().expect("the player knows how the first song ends");
    assert_eq!(songs, [tracks[0].uri.clone(), tracks[1].uri.clone()]);
    assert!(blend.length_ms > 3_000 && blend.length_ms < 4_500, "{blend:?}");
    w.desk().player.seek_ms(blend.leave_ms - 3_000);
    let (start, mut mixed) = (Instant::now(), false);
    loop {
        w.frames(1);
        tokio::time::sleep(Duration::from_millis(10)).await;
        let a = w.desk().local.clone();
        mixed |= a.mixing;
        assert!(!a.audio_loading || !mixed, "the next song has to be there already");
        if a.now_playing.as_ref().is_some_and(|t| t.uri == tracks[1].uri) {
            assert!(mixed, "the songs were never heard together");
            // The incoming song becomes current as soon as it starts over the outgoing tail.
            assert!(a.position_ms.abs_diff(blend.enter_ms) < 400, "at {} instead of {}", a.position_ms, blend.enter_ms);
            break;
        }
        assert!(start.elapsed().as_secs() < 15, "still at {} of the first song, blend {blend:?}", a.position_ms);
    }
    // The bar has switched to B, yet the editor for A -> B must still change
    // the sounding overlap. A separate preview would pause the main clock.
    let before = w.desk().local.clone();
    w.press(w.top("Transition: Custom"));
    w.frames(2);
    w.click("Fade");
    assert_ne!(blend.eq, EqBlend::None);
    for (expected, discard) in [(EqBlend::None, false), (blend.eq, true)] {
        if discard {
            w.tap(Key::Escape);
            w.frames(2);
            w.click("Discard");
        }
        loop {
            w.frames(1);
            let a = w.desk().local.clone();
            assert!(start.elapsed().as_secs() < 15 && a.mixing && a.is_playing() && a.mix_preview.is_none(), "lost the live mix while setting {expected:?}");
            assert_eq!(a.playback_generation, before.playback_generation);
            assert_eq!(a.finished_serial, before.finished_serial);
            if a.mixing_from.as_ref().is_some_and(|(from, b)| from == &tracks[0].uri && b.eq == expected)
                && a.position_ms > before.position_ms {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        if !discard {
            w.save("mix-50-playing");
        }
    }
    assert_eq!(w.desk().chosen(uri, &tracks[0].uri, &tracks[1].uri), Some(short));
    w.wait().await;
    let next = w.desk().mixer.sent.clone().expect("and how the second one does").1;
    assert_eq!(next, [tracks[1].uri.clone(), tracks[2].uri.clone()]);
    // Whoever wants to fall asleep at the end of a song gets to hear that.
    w.desk().v.sleep = Some(SleepTimer::EndOfTrack { uri: tracks[1].uri.clone() });
    w.wait().await;
    assert!(w.desk().mixer.sent.is_none());
    w.desk().v.sleep = None;
    w.desk().player.set_repeat(RepeatMode::Context);
    w.desk().start(label, uri, tracks, tracks.len() - 1);
    w.wait().await;
    assert_eq!(w.desk().local.repeat, RepeatMode::Context);
    assert_eq!(w.desk().local.duration_ms, tracks.last().unwrap().duration_ms);
    assert!(w.desk().mixer.sent.is_none(), "repeat does not invent a transition back to the first row");
    w.desk().player.set_repeat(RepeatMode::Off);
    w.desk().toggle_mix(uri);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_version_at_every_size() {
    let titles: HashSet<String> = fixture::all_tracks().into_iter().map(|t| t.title).collect();
    for (size, tag, rows) in [(SMALL, "small", 2), ((1000, 640), "medium", 3), (WIDE, "wide", 9), ((2560, 1400), "huge", 16)] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
        w.wait().await;
        w.save(&format!("am-60-{tag}-home"));
        w.go(list("m_rain")).await;
        let seen = w.seen(&titles, f32::MAX);
        assert!(seen >= rows, "{tag}: {seen} tracks are in view, {rows} have to be");
        w.at(Vec2::ZERO);
        w.wait().await;
        w.save(&format!("am-61-{tag}-playlist"));
        w.desk().v.pane = Pane::Queue;
        w.wait().await;
        w.save(&format!("am-62-{tag}-queue"));
        w.desk().v.pane = Pane::None;
        w.go(Route::item("ym:artist:juno")).await;
        w.save(&format!("am-63-{tag}-artist"));
        w.go(studio::Place::Artists.route()).await;
        w.save(&format!("am-64-{tag}-artists"));
        w.go(Route::Search("vera".into())).await;
        w.save(&format!("am-65-{tag}-search"));
        w.desk().expand_player();
        w.wait().await;
        w.save(&format!("am-66-{tag}-stage"));
        w.tap(Key::Char('l'));
        w.wait().await;
        w.save(&format!("am-67-{tag}-stage-lyrics"));
        let screen = w.host.ctx.screen;
        let outside: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && !screen.expand(1.).contains(n.rect.max) && n.rect.top() < screen.bottom() && n.rect.right() > screen.right() + 1.).map(|n| n.label.clone()).collect();
        assert!(outside.is_empty(), "{tag}: {outside:?} are cut off");
    }
}
/// An artist and an album open from their cards on Home, and close again, frame by frame.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_pages_open() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.wait().await;
    for (name, tag) in [("Juno Vale", "artist"), ("Long Way Down to Water", "album")] {
        let card = w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.height() > 200.).expect("a card").rect.center();
        w.press(card);
        for n in 0..30 {
            // The network answers after a moment.
            tokio::time::sleep(Duration::from_millis(12)).await;
            w.frames(2);
            w.save(&format!("am-80-{tag}-open-{n:02}"));
        }
        w.wait().await;
        w.click("Back");
        for n in 0..20 {
            w.frames(2);
            w.save(&format!("am-80-{tag}-back-{n:02}"));
        }
        w.wait().await;
    }
}
/// Shelves of Home with a single card stand in one row.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_single_cards() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Light;
    w.wait().await;
    let Page::Home(mut home) = (*w.desk().pages[&Route::home()]).clone() else { panic!("Home is there") };
    let cards = home.sections.remove(1).cards;
    for (n, title) in ["Made for you", "More like Sqwore", "Made for you"].into_iter().enumerate() {
        home.sections.insert(1 + n, HomeSection { title: title.into(), cards: vec![cards[n].clone()], ..Default::default() })
    }
    w.desk().pages.insert(Route::home(), Arc::new(Page::Home(home)));
    w.wait().await;
    w.at(vec2(700., 600.));
    w.events(&[E::Scroll(vec2(0., -560.))]);
    w.wait().await;
    w.save("am-84-single-cards");
    assert!(w.find("More like Sqwore").is_none());
    // What was played last is there once: as the server gives it, or from the history without that.
    let Page::Home(mut home) = (*w.desk().pages[&Route::home()]).clone() else { panic!("Home is there") };
    w.events(&[E::Scroll(vec2(0., 5000.))]);
    w.wait().await;
    assert!(w.find("Recently played").is_some());
    let cards = home.sections.iter().find(|s| s.cards.len() > 2).expect("a shelf").cards.clone();
    home.sections.insert(1, HomeSection { title: "Recents".into(), cards, recent: true, ..Default::default() });
    w.desk().pages.insert(Route::home(), Arc::new(Page::Home(home)));
    w.wait().await;
    w.save("am-84-recents");
    assert!(w.find("Recents").is_some() && w.find("Recently played").is_none());
}
/// All artists are a grid first, and a click on one shows the records.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_artists() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Light;
    w.go(studio::Place::Artists.route()).await;
    w.save("am-85-all-artists");
    let face = w.host.ctx.access_nodes().iter().find(|n| n.label == "Juno Vale" && n.rect.left() > 500.).expect("an artist in the grid").rect.center();
    w.press(face);
    w.wait().await;
    assert!(w.find("Glass Arcade").is_some(), "the records of the artist");
    w.save("am-85-one-artist");
    // The songs and then the cover get narrower next to the sheet, without a jump.
    let screen = w.host.ctx.screen.right();
    let title = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| n.label == "Glass Arcade" && n.rect.height() < 30.).expect("the title of a record").rect.left();
    let mut last = title(&w);
    for (way, step) in [("open", 40), ("shut", 40)] {
        w.desk().flip(Pane::Queue);
        for n in 0..step {
            w.frames(1);
            let now = title(&w);
            assert!((now - last).abs() < 16., "{way}, step {n}: from {last} to {now}");
            last = now
        }
        w.wait().await;
        w.save(&format!("am-85-one-artist-{way}"));
        if way == "open" {
            let sheet = screen - w.desk().look.side;
            let out: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.label == "More options" && n.rect.left() < sheet && n.rect.right() > sheet).map(|n| n.rect).collect();
            assert!(out.is_empty(), "below the sheet: {out:?}")
        }
    }
    w.click("All artists");
    w.wait().await;
    assert!(w.find("Glass Arcade").is_none(), "the grid again");
    // The column is as wide as its line is pulled, and a double click puts it back.
    let line = |w: &Walk| w.node("All artists").expect("the first line").rect;
    let usual = line(&w);
    let edge = vec2(usual.right() + 10., 500.);
    for (by, name) in [(120., "wide"), (-600., "narrow")] {
        let from = vec2(line(&w).right() + 10., 500.);
        w.at(from);
        w.events(&[E::PointerDown]);
        w.at(from + vec2(by, 0.));
        w.frames(3);
        w.events(&[E::PointerUp]);
        w.wait().await;
        w.save(&format!("am-85-column-{name}"));
        let now = line(&w).width();
        let want = if by > 0. { usual.width() + by } else { 130. };
        assert!((now - want).abs() < 2., "{name}: {now} instead of {want}");
        assert!(w.desk().extra.artists_width > 0.);
    }
    let from = vec2(line(&w).right() + 10., 500.);
    w.press(from);
    w.press(from);
    w.wait().await;
    assert!((line(&w).right() + 10. - edge.x).abs() < 1., "the usual width again");
}
/// The cover of a page opens large over a dark window, leans to the pointer and goes away again.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_cover_view() {
    let mut w = Walk::new((1200, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (n, look) in [Appearance::Dark, Appearance::Light].into_iter().enumerate() {
        w.desk().extra.appearance = look;
        for (tag, route) in [("album", Route::item("ym:album:water")), ("list", list("m_road"))] {
            w.go(route).await;
            w.click("Open cover");
            w.frames(6);
            w.save(&format!("am-cover-{tag}-{n}-opens"));
            w.wait().await;
            assert!(w.desk().v.cover_view.is_some());
            w.save(&format!("am-cover-{tag}-{n}"));
            // The upper left and the lower right corner.
            for (corner, at) in [("left", vec2(340., 180.)), ("right", vec2(860., 690.))] {
                w.at(at);
                w.wait().await;
                w.save(&format!("am-cover-{tag}-{n}-{corner}"));
            }
            // A press on the cover itself leaves it there.
            w.press(vec2(600., 430.));
            w.wait().await;
            assert!(w.desk().v.cover_view.is_some());
            match tag {
                "album" => w.click("Close"),
                _ if n == 0 => w.tap(Key::Escape),
                _ => w.press(vec2(60., 500.)),
            }
            w.wait().await;
            assert!(w.desk().v.cover_view.is_none(), "{tag}");
        }
    }
}
/// The plays in the discography go below the titles when the sheet opens, and do not jump there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_plays_below() {
    for wide in [1000, 1100, 1200, 1300] {
        let mut w = Walk::new((wide, 939)).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(Route::Records("ym:artist:juno".into())).await;
        w.save(&format!("am-plays-{wide}-shut"));
        for tag in ["opens", "shuts"] {
            w.desk().flip(Pane::Queue);
            for n in 0..30 {
                w.frames(1);
                if n % 3 == 2 {
                    w.save(&format!("am-plays-{wide}-{tag}-{n:02}"))
                }
            }
            w.wait().await;
            w.save(&format!("am-plays-{wide}-{tag}-end"))
        }
    }
}
/// A window that lets the desktop show below the sidebar is drawn in other formats than those of the
/// other checks here. On the usual color behind it both look the same.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_see_through() {
    const SIZE: (u32, u32) = (1496, 939);
    let mut seen = Vec::new();
    for clear in [false, true] {
        let host = if clear { Headless::new_see_through(SIZE.0, SIZE.1, 1.) } else { Headless::new(SIZE.0, SIZE.1, 1.) };
        let mut w = Walk::hosted(SIZE, host.expect("a GPU")).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        for (name, look, route) in [
            ("home", Appearance::Dark, Route::home()),
            ("home-light", Appearance::Light, Route::home()),
            ("artist", Appearance::Dark, Route::item("ym:artist:juno")),
            ("album", Appearance::Light, Route::item("ym:album:arcade")),
        ] {
            w.desk().extra.appearance = look;
            w.go(route).await;
            let behind = w.host.ctx.clear_color;
            let mut pixels = w.host.pixels();
            let mut open = 0;
            for p in pixels.chunks_exact_mut(4) {
                let left = 1. - p[3] as f32 / 255.;
                open += (left > 0.05) as usize;
                for (v, c) in p.iter_mut().zip([behind.r, behind.g, behind.b, 1.]) {
                    *v = (*v as f32 + left * c * 255.).round().min(255.) as u8
                }
            }
            assert_eq!(open > 0, clear, "{name}: the desktop shows in {open} pixels");
            image::RgbaImage::from_raw(SIZE.0, SIZE.1, pixels.clone()).unwrap().save(w.out.join(format!("am-clear-{name}-{clear}.png"))).unwrap();
            seen.push((name, pixels))
        }
    }
    let (opaque, clear) = seen.split_at(seen.len() / 2);
    for ((name, a), (_, b)) in opaque.iter().zip(clear) {
        let off = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 6)).count();
        assert!(off < a.len() / 4 / 500, "{name}: {off} pixels are not the same")
    }
}
/// The page with all records of an artist gets narrower just as they do next to the column of the artists.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_records_narrow() {
    // The first record: its cover, its title, and the title and the menu of its first song, from the left
    // end of the records.
    let seen = |w: &Walk, from: f32| {
        let nodes = w.host.ctx.access_nodes();
        let find = |label: &str, ok: &dyn Fn(Rect) -> bool| nodes.iter().find(|n| n.label == label && n.rect.left() > from && ok(n.rect)).map(|n| n.rect).unwrap_or_else(|| panic!("no {label}"));
        let cover = find("Glass Arcade", &|r| r.height() > 90.);
        let title = find("Glass Arcade", &|r| r.height() < 30.);
        let song = find("Coin Slot", &|r| r.height() == 46.);
        let dots = find("Song options", &|r| song.contains(r.center()));
        [cover.left() - from, cover.width(), title.left() - from, title.top() - cover.top(), song.left() - from, song.top() - cover.top(), song.width(), dots.left() - from]
    };
    // The page of artists has a column of 300 and a line in front of them. On the other page both ends
    // keep the same distance to the edge, which is 5 more on the right.
    for wide in [1240., 1440., 1496., 1700.] {
        let mut ways = Vec::new();
        for (tag, window, route) in [("tab", wide, studio::Place::Artists.route()), ("page", wide - 296., Route::Records("ym:artist:juno".into()))] {
            let mut w = Walk::new((window as u32, 939)).await;
            w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
            w.desk().extra.appearance = Appearance::Dark;
            w.go(route).await;
            let mut from = studio::SIDE + 5.;
            if tag == "tab" {
                let face = w.host.ctx.access_nodes().iter().find(|n| n.label == "Juno Vale" && n.rect.left() > 500.).expect("an artist in the grid").rect.center();
                w.press(face);
                w.wait().await;
                from += 301.
            }
            let mut way = vec![seen(&w, from)];
            w.desk().flip(Pane::Queue);
            for _ in 0..40 {
                w.frames(1);
                way.push(seen(&w, from))
            }
            w.wait().await;
            way.push(seen(&w, from));
            w.save(&format!("am-narrow-{wide}-{tag}"));
            w.desk().flip(Pane::Queue);
            for n in 0..40 {
                w.frames(1);
                if wide == 1240. && [6, 9, 12].contains(&n) {
                    w.save(&format!("am-narrow-{wide}-{tag}-{n}"))
                }
                way.push(seen(&w, from))
            }
            // Neither way has a step, and the songs are never on the cover.
            for (n, p) in way.windows(2).enumerate().filter(|(n, _)| ![40, 41].contains(n)) {
                let most = (p[1][1] - p[0][1]).abs();
                assert!(most < 24., "{wide}, {tag}, step {n}: the cover goes from {} to {}", p[0][1], p[1][1]);
                assert!((p[1][5] - p[0][5]).abs() < 40., "{wide}, {tag}, step {n}: the songs go from {} to {}", p[0][5], p[1][5])
            }
            for p in &way {
                assert!(p[4] >= p[0] + p[1] || p[5] >= p[1], "{wide}, {tag}: a song on the cover, {p:?}")
            }
            ways.push(way)
        }
        for (n, (tab, page)) in ways[0].iter().zip(&ways[1]).enumerate() {
            let off = tab.iter().zip(page).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
            assert!(off <= 1.5, "{wide}, step {n}: {tab:?} on the tab and {page:?} on the page")
        }
        println!("{wide}: {:?} to {:?}", ways[1][0], ways[1][41])
    }
}
/// The sheet on the right is there again after the settings, the big player and the whole screen, and
/// stays closed where it was closed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_sheet_returns() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (song, pane) in [(false, Pane::Queue), (true, Pane::Queue), (false, Pane::Lyrics), (false, Pane::None)] {
        w.desk().extra.set_theme_setting("wide-player", Some(song.into()));
        w.go(list("m_road")).await;
        w.desk().v.pane = pane;
        w.wait().await;
        w.go(Route::Settings).await;
        assert!(w.desk().v.pane == Pane::None, "{song}: it is over the settings");
        w.go(list("m_road")).await;
        assert!(w.desk().v.pane == pane, "{song}: not there after the settings");
        w.desk().full_screen();
        w.wait().await;
        assert!(w.desk().v.expanded && w.desk().v.pane == Pane::None);
        w.tap(Key::Escape);
        w.wait().await;
        w.tap(Key::Escape);
        w.wait().await;
        assert!(!w.desk().v.expanded && w.desk().v.pane == pane, "{song}: not there after the whole screen");
        w.desk().expand_player();
        w.wait().await;
        w.desk().v.pane = Pane::None;
        w.wait().await;
        w.desk().expand_player();
        w.wait().await;
        assert!(w.desk().v.pane == pane, "{song}: not there after the big player");
        assert_eq!(w.desk().extra.side_open, (pane != Pane::None).then_some(pane), "{song}: the next start would not know it");
        // Closed by hand it stays closed.
        w.desk().v.pane = Pane::None;
        w.wait().await;
        w.go(Route::Settings).await;
        w.go(list("m_road")).await;
        assert!(w.desk().v.pane == Pane::None && w.desk().extra.side_open.is_none(), "{song}: it was closed");
    }
}
/// Whether these entries of the menu that is open stand one below the other.
fn menu_order(w: &Walk, name: &str, entries: &[&str]) {
    let nodes = w.host.ctx.access_nodes();
    let at: Vec<_> = entries.iter().map(|n| (*n, nodes.iter().find(|m| m.label == *n && m.rect.height() < 40. && m.rect.width() > 120.).map_or(-1., |m| m.rect.top()))).collect();
    assert!(at[0].1 > 0. && at.windows(2).all(|p| p[0].1 < p[1].1), "{name}: {at:?}");
}
/// What was found stands below each other little by little while the sheet comes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_search_sheet() {
    for (query, tag) in [("ода", "found"), ("", "empty")] {
        let mut w = Walk::playing((1496, 939)).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(Route::Search(query.into())).await;
        w.save(&format!("am-search-{tag}-a"));
        for way in ["b", "c"] {
            w.desk().flip(Pane::Queue);
            w.strip(&format!("am-search-{tag}-{way}"), rect(800., 125., 420., 105.), 48, 2);
            w.wait().await;
            w.save(&format!("am-search-{tag}-{way}-end"));
        }
    }
}
/// The best match and the songs on every width: the card gives way first, then the space, then a column.
/// Next to the sheet they do not change their places while it moves.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_search_widths() {
    for wide in [1496, 1340, 1200, 1100, 1000] {
        let mut w = Walk::playing((wide, 860)).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(Route::Search("ода".into())).await;
        w.save(&format!("search-{wide}-a"));
        w.desk().flip(Pane::Queue);
        for n in 0..16 {
            w.frames(1);
            if n % 5 == 0 {
                w.save(&format!("search-{wide}-b{n:02}"))
            }
        }
        w.wait().await;
        w.save(&format!("search-{wide}-c"));
    }
}
/// What a button does after it is pressed: arrows that go forward, hearts and checks that pop. The heart
/// in the player at the bottom only changes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_sparks() {
    let mut w = Walk::scaled((2992, 1878), 2.).await;
    w.play("water", 1, 74_000, true).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    // A song is only kept when the list it goes to is there.
    w.go(Route::item(LIKED)).await;
    w.go(Route::item("ym:album:water")).await;
    w.desk().extra.set_theme_setting("wide-player", Some(true.into()));
    w.desk().flip(Pane::Queue);
    w.wait().await;
    w.save("am-sparks-page");
    let all = |w: &Walk, label: &[&str]| -> Vec<Rect> { w.host.ctx.access_nodes().iter().filter(|n| label.contains(&n.label.as_str())).map(|n| n.rect).collect() };
    let around = |r: Rect, z: f32| Rect::from_center_size(r.center(), vec2(z, z));
    let shuffles = all(&w, &["Shuffle"]);
    println!("shuffle {shuffles:?}");
    for (n, r) in shuffles.into_iter().enumerate() {
        for way in ["a", "b"] {
            w.press(r.center());
            w.at(vec2(700., 20.));
            let moved = w.strip(&format!("am-sparks-shuffle-{n}-{way}"), around(r, 40.), 48, 2);
            assert!(moved > 10, "shuffle {n} {way}: {moved}");
            w.wait().await;
        }
    }
    let likes = ["Add to Liked Songs", "Remove from Liked Songs"];
    // In the list, in the panel, and the one of the whole record.
    let mut hearts = all(&w, &likes);
    hearts.retain(|r| r.left() > 1200. || r.top() > 840. || r.top() < 400.);
    for (n, r) in hearts.into_iter().chain(all(&w, &["Save", "Saved"])).enumerate() {
        println!("like {n} {r:?}");
        let low = r.center().y > 840. && r.left() < 1100.;
        for way in ["a", "b"] {
            w.desk().pending = None;
            w.press(r.center());
            // Nobody answers here, and what was changed would be taken back.
            w.desk().pending = None;
            let moved = w.strip(&format!("am-sparks-like-{n}-{way}"), around(r, 60.), 48, 2);
            println!("  {way} {moved} {:?}", w.host.ctx.access_nodes().iter().find(|n| n.rect == r).map(|n| n.label.clone()));
            if low {
                assert!(moved < 16, "the player at the bottom stays quiet: {moved}")
            }
            w.wait().await;
        }
    }
}
/// The grids move covers without room next to the sheet to the lines below and back again, evenly, and the
/// others fill the page up to it. Whoever scrolled down keeps looking at the same covers.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_grids() {
    use studio::Place;
    // The second window is as wide in points as a zoomed one on a small screen.
    for (size, tag) in [((1496, 939), "wide"), ((1153, 744), "zoomed")] {
        for (page, route) in [("albums", Place::Albums.route()), ("added", Place::Added.route()), ("artists", Place::Artists.route()), ("cards", Route::Cards("cards-lab".into()))] {
            let mut w = Walk::playing(size).await;
            w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
            w.desk().extra.appearance = Appearance::Dark;
            w.go(Route::home()).await;
            let kind = if page == "artists" { LibraryKind::Artist } else { LibraryKind::Album };
            let library = w.desk().pages[&Route::library()].clone();
            let Page::Library(own) = &*library else { panic!("the library") };
            let mut own = own.clone();
            let some: Vec<LibraryItem> = own.items.iter().filter(|i| i.kind == kind).cloned().collect();
            let many: Vec<LibraryItem> = (0..60).map(|n| LibraryItem { uri: format!("{}{n:02}", some[n % some.len()].uri), name: format!("Cover {n:02}"), ..some[n % some.len()].clone() }).collect();
            if page == "cards" {
                let cards = many.iter().map(library::item_card).collect();
                w.desk().pages.insert(route.clone(), Arc::new(Page::Cards(CardPage { title: "Similar artists".into(), cards, ..Default::default() })));
            }
            // The last page has all kinds, and the first cover in view has to be one of these.
            own.items.retain(|i| i.kind != kind && page != "added");
            own.items.extend(many);
            w.desk().pages.insert(Route::library(), Arc::new(Page::Library(own)));
            w.go(route).await;
            let all = |w: &Walk| -> HashMap<String, Rect> { w.host.ctx.access_nodes().iter().filter(|n| n.label.starts_with("Cover ") && n.rect.width() > 120. && n.rect.height() > 120.).map(|n| (n.label.clone(), n.rect)).collect() };
            for deep in [false, true] {
                if deep {
                    w.at(vec2(700., 400.));
                    w.events(&[E::Scroll(vec2(0., -900.))]);
                    w.wait().await;
                }
                let name = format!("am-grid-{page}-{tag}-{}", if deep { "deep" } else { "top" });
                w.save(&format!("{name}-a"));
                let before = all(&w);
                let z = before.values().next().expect("covers").width();
                let top = before.iter().filter(|c| c.1.center().y > 53.).min_by(|a, b| (a.1.top(), a.1.left()).partial_cmp(&(b.1.top(), b.1.left())).unwrap()).map(|c| (c.0.clone(), *c.1)).unwrap();
                for way in ["b", "c"] {
                    w.desk().flip(Pane::Queue);
                    let mut last = all(&w);
                    for n in 0..45 {
                        w.frames(1);
                        let now = all(&w);
                        for (label, r) in &now {
                            assert!((r.width() / z - 1.).abs() < 0.4, "{name} {way}, step {n}: {label} is {} wide, not about {z}", r.width());
                            if let Some(was) = last.get(label) {
                                assert!((r.min - was.min).length() < 160., "{name} {way}, step {n}: {label} jumps from {was:?} to {r:?}");
                            }
                        }
                        let first = now.get(&top.0).unwrap_or_else(|| panic!("{name} {way}, step {n}: {} is gone", top.0));
                        assert!((first.top() - top.1.top()).abs() < 1.5, "{name} {way}, step {n}: the first cover goes from {:?} to {first:?}", top.1);
                        last = now;
                        if n == 5 {
                            w.save(&format!("{name}-{way}-move"));
                        }
                    }
                    w.wait().await;
                    w.save(&format!("{name}-{way}"));
                    if way == "b" {
                        let sheet = w.desk().v.floating[1].left();
                        let end = all(&w).values().map(|r| r.right()).fold(0., f32::max);
                        assert!(end < sheet && end > sheet - 40., "{name}: the covers end at {end}, and the sheet begins at {sheet}");
                    }
                }
                let after = all(&w);
                assert!(before.iter().all(|(n, r)| after.get(n).is_some_and(|a| (a.min - r.min).length() < 1.5)), "{name}: not back in place");
            }
        }
    }
}
/// A page that is left keeps its width until it is gone, also when the next one makes room for the sheet and
/// it does not, or the other way around.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_page_leaves() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.desk().flip(Pane::Queue);
    let pages = [
        ("artists", studio::Place::Artists.route()),
        ("album", Route::item("ym:album:water")),
        ("albums", studio::Place::Albums.route()),
        ("artist", Route::item("ym:artist:juno")),
        ("artists", studio::Place::Artists.route()),
        ("songs", studio::Place::Songs.route()),
        ("artists", studio::Place::Artists.route()),
        ("home", Route::home()),
    ];
    for (_, r) in &pages {
        w.go(r.clone()).await;
    }
    // What is on the page: not the sidebar, the buttons at the top, the player and the sheet.
    let all = |w: &Walk| -> HashSet<(String, [i32; 4])> {
        let page = |r: &Rect| r.left() > 200. && r.left() < 1215. && r.top() > 50. && r.bottom() < 860.;
        w.host.ctx.access_nodes().iter().filter(|n| page(&n.rect) && !n.label.is_empty()).map(|n| (n.label.clone(), [n.rect.left(), n.rect.top(), n.rect.width(), n.rect.height()].map(|v| v.round() as i32))).collect()
    };
    for pair in pages.windows(2) {
        let [(from, a), (to, b)] = pair else { unreachable!() };
        w.go(a.clone()).await;
        w.at(vec2(700., 20.));
        w.wait().await;
        let before = all(&w);
        w.app.0.go(b.clone());
        let mut frames = Vec::new();
        for n in 0..40 {
            w.frames(1);
            if n == 2 {
                w.save(&format!("am-leaves-{from}-{to}"));
            }
            frames.push(all(&w));
        }
        w.wait().await;
        let after = all(&w);
        for (n, now) in frames.iter().enumerate() {
            let odd: Vec<_> = now.iter().filter(|x| !before.contains(x) && !after.contains(x)).take(3).collect();
            assert!(odd.is_empty(), "{from} to {to}, frame {n}: neither where it was nor where it goes: {odd:?}");
        }
    }
}
/// The whole screen opens with the player in its place: nothing slides up while the window grows. The
/// window waits for a frame with the player.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_whole_screen_at_once() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.wait().await;
    let place = |w: &Walk| w.node("Close player").map(|n| n.rect.center());
    w.desk().full_screen();
    assert_eq!(w.desk().v.player_rests, 0, "the window would go before the player is there");
    w.frames(1);
    let first = place(&w).expect("the player is there with the first frame");
    assert_eq!(w.desk().v.player_rests, 1);
    w.wait().await;
    assert_eq!(place(&w), Some(first), "it slid");
    // Opened from the card with the lyrics, it closes the same way.
    w.desk().v.fullscreen_once = true;
    w.tap(Key::Escape);
    w.frames(1);
    assert!(!w.desk().v.expanded && place(&w).is_none(), "it slides down");
    // Without the whole screen it still slides.
    w.desk().expand_player();
    w.frames(2);
    assert_ne!(place(&w), Some(first), "it does not slide any more");
}
/// The names of artists in the queue and in what was played lead to their pages, in the sheet and in the
/// big player. The rest of the line still picks it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_queue_artists() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(list("m_road")).await;
    let Page::List(l) = (*w.desk().pages[&list("m_road")]).clone() else { panic!("a playlist") };
    let songs: Vec<_> = l.tracks.iter().filter(|t| t.artists.len() == 1).take(8).cloned().collect();
    w.desk().extra.played = songs.iter().map(recent_item_from_track).collect();
    w.desk().start("Road", "ym:playlist:m_road", &songs, 0);
    w.wait().await;
    w.desk().player.send(PlayerCommand::SetPaused(true));
    w.wait().await;
    for big in [false, true] {
        for tab in [0, 1] {
            w.go(Route::home()).await;
            w.desk().v.pane = Pane::Queue;
            w.desk().v.expanded = big;
            w.desk().v.queue_tab = tab;
            w.wait().await;
            let who = songs[2].artists[0].clone();
            let left = if big { 700. } else { 1150. };
            let at = w.host.ctx.access_nodes().iter().filter(|n| n.label == who.name && n.rect.left() > left && n.rect.top() > 100.).map(|n| n.rect).next().unwrap_or_else(|| panic!("no link in list {tab}, big {big}"));
            w.save(&format!("queue-artists-{tab}-{big}"));
            w.press(vec2(at.left() + 6., at.center().y));
            w.wait().await;
            assert_eq!(w.desk().route.uri(), who.uri, "list {tab}, big {big}");
            assert!(!w.desk().v.expanded, "the player covers the page");
        }
    }
}
/// A song that plays from a playlist: its title and its cover in the panel lead to its own record, and only the
/// line above them to the playlist.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_song_leads() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.set_theme_setting("wide-player", Some(true.into()));
    w.desk().flip(Pane::Queue);
    w.go(list("m_road")).await;
    let page = w.desk().pages[&list("m_road")].clone();
    let (label, uri, tracks) = page.playback().unwrap();
    // Not one that is called like its record.
    let n = tracks.iter().position(|t| t.album.as_ref().is_some_and(|a| a.name != t.title)).unwrap();
    w.desk().start(label, uri, tracks, n);
    w.wait().await;
    let song = w.desk().audio.now_playing.clone().expect("a song");
    let record = song.album.clone().expect("a record");
    let find = |w: &Walk, label: &str, low: f32| w.host.ctx.access_nodes().iter().find(|n| n.label == label && (1200.0..1400.).contains(&n.rect.left()) && n.rect.height() >= low).map(|n| n.rect.center()).unwrap_or_else(|| panic!("no {label}"));
    for (name, low, to) in [(song.title.as_str(), 32., Route::item(&record.uri)), (record.name.as_str(), 100., Route::item(&record.uri)), ("Дорога домой", 0., list("m_road"))] {
        w.go(Route::home()).await;
        let at = find(&w, name, low);
        w.press(at);
        w.wait().await;
        w.save("song-leads");
        assert_eq!(w.desk().route, to, "{name} at {at:?}")
    }
}
/// A right click in the sheet with the song: on its title the menu of the song, on an artist that of the
/// artist, whose link and player for a page are one step further.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_side_menus() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.desk().extra.set_theme_setting("wide-player", Some(true.into()));
    w.desk().flip(Pane::Queue);
    w.wait().await;
    let song = w.desk().audio.now_playing.clone().expect("a song");
    let find = |w: &Walk, label: &str, high: std::ops::Range<f32>| w.host.ctx.access_nodes().iter().filter(|n| n.label == label && n.rect.left() > 1220. && high.contains(&n.rect.height())).map(|n| n.rect.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no {label}"));
    let title = find(&w, &song.title, 30.0..34.);
    let artist = find(&w, &song.artists[0].name, 10.0..30.);
    let of_song = |w: &Walk| {
        for name in ["Add to playlist", "Add to queue", "Don’t recommend", "Go to track radio", "Go to artist", "Go to album", "Copy link"] {
            assert!(w.node(name).is_some(), "no {name}")
        }
        assert!(w.host.ctx.access_nodes().iter().any(|n| n.label.contains("Liked Songs") && n.rect.height() < 40. && n.rect.left() > 1000.), "it cannot be liked")
    };
    w.right_press(title);
    w.wait().await;
    w.save("side-menu-title");
    of_song(&w);
    w.tap(Key::Escape);
    w.wait().await;
    w.right_press(artist);
    w.wait().await;
    for name in ["Don't play this artist", "Go to artist radio", "Copy link"] {
        assert!(w.node(name).is_some(), "no {name}")
    }
    assert!(w.node("Add to queue").is_none());
    // One menu takes the place of the other.
    w.right_press(title);
    w.wait().await;
    of_song(&w);
    w.tap(Key::Escape);
    w.wait().await;
    w.right_press(artist);
    w.wait().await;
    w.save("side-menu-artist");
    w.click("Copy link");
    w.wait().await;
    assert!(w.desk().v.menu.is_none())
}
/// The menu of the song in the big player: what belongs there, and nothing else.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_stage_menu() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.desk().expand_player();
    w.wait().await;
    w.click("More options");
    w.wait().await;
    w.save("stage-menu-1");
    for name in ["Add to playlist", "Add to queue", "Don’t recommend", "Go to track radio", "Go to artist", "Go to album", "Copy link"] {
        assert!(w.node(name).is_some(), "no {name}")
    }
    for name in ["Play next", "Sleep timer", "Download"] {
        assert!(w.node(name).is_none(), "{name} is there")
    }
    // The song goes at once, and the next one follows.
    let song = w.desk().audio.now_playing.clone().expect("a song");
    w.click("Don’t recommend");
    w.wait().await;
    assert!(w.desk().dislikes.contains(&song.uri), "it is not remembered");
    assert_ne!(w.desk().audio.now_playing.as_ref().map(|n| n.uri.clone()), Some(song.uri));
    w.click("More options");
    w.wait().await;
    w.click("Copy link");
    w.wait().await;
    w.click("More options");
    w.wait().await;
    w.click("Go to album");
    w.wait().await;
    assert!(!w.desk().v.expanded && w.desk().route.uri().starts_with("ym:album:"), "the player covers the album");
}
/// The play button of a card on Home says at once that it plays, and never of a stop on the way, also
/// when another song was paused or plays before it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_home_play() {
    let mut w = Walk::playing((1496, 1239)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.go(Route::home()).await;
    let Page::Home(home) = (*w.desk().pages[&Route::home()]).clone() else { panic!("Home is there") };
    let uris: Vec<String> = home.sections.iter().flat_map(|s| &s.cards).filter(|c| c.uri.starts_with("ym:album:") && c.uri != "ym:album:water").map(|c| c.uri.clone()).collect();
    let mut seen = HashSet::new();
    let mut tried = 0;
    for uri in uris {
        if tried == 3 || !seen.insert(uri.clone()) {
            continue;
        }
        let title = home.sections.iter().flat_map(|s| &s.cards).find(|c| c.uri == uri).unwrap().title.clone();
        let Some(card) = w.host.ctx.access_nodes().iter().find(|n| n.label == title && n.rect.left() > studio::SIDE && n.rect.right() < 1400. && n.rect.top() > 60. && n.rect.height() > 150. && n.rect.bottom() < 1140.).map(|n| n.rect) else { continue };
        tried += 1;
        w.at(card.center());
        w.frames(30);
        let face = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| (n.label == "Play" || n.label == "Pause") && card.expand(2.).contains(n.rect.center())).map(|n| (n.rect.center(), n.label.clone()));
        let (at, label) = face(&w).expect("a play button on the card");
        assert_eq!(label, "Play", "{title}");
        w.press(at);
        let start = Instant::now();
        let (mut said, mut frames) = (Vec::new(), 0);
        while start.elapsed().as_millis() < 1500 {
            w.frames(1);
            let label = face(&w).expect("the button stays").1;
            // The player is drawn after the page.
            let below = w.host.ctx.access_nodes().iter().rev().find(|n| (n.label == "Play" || n.label == "Pause") && n.rect.top() > 1150.).map(|n| n.label.clone());
            let now = (label, below, w.desk().playing(&uri));
            if said.last() != Some(&now) {
                said.push(now)
            }
            frames += 1;
            if frames == 12 {
                w.save(&format!("am-home-play-{tried}"));
            }
            tokio::time::sleep(Duration::from_millis(8)).await;
        }
        println!("{title}: {said:?}");
        assert_eq!(said, [("Pause".into(), Some("Pause".into()), true)], "{title}");
        assert!(w.desk().audio.is_playing() && w.desk().v.starts.is_none(), "{title}");
        // The next one starts while this one plays, and the last one while it is paused.
        if tried == 2 {
            w.desk().toggle();
            w.wait().await;
        }
    }
    assert_eq!(tried, 3, "albums on Home to press");
}
/// The name of an album in a list of songs has the menu of the album, and the rest of the line that of the song.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_album_in_a_list() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    let road = list("m_road");
    w.go(road.clone()).await;
    let page = w.desk().pages[&road].clone();
    let Page::List(l) = &*page else { panic!("a playlist") };
    let head = w.find("Album").expect("the column");
    let (al, at) = l.tracks.iter().filter_map(|t| t.album.as_ref()).find_map(|al| {
        let n = w.host.ctx.access_nodes().iter().find(|n| n.label == al.name && n.rect.top() > head.y && (n.rect.left() - head.x).abs() < 60.)?.rect.center();
        Some((al.clone(), n))
    }).expect("the name of an album");
    w.right_press(at);
    w.wait().await;
    w.save("am-list-album-menu");
    assert!(matches!(&w.desk().v.menu, Some(menus::Menu::Record(i)) if i.uri == al.uri));
    let save = if w.desk().saved(&al.uri) { "Remove from library" } else { "Add to library" };
    menu_order(&w, "an album in a list", &[save, "Add to queue", "Go to artist radio", "Add to playlist", "Download", "Copy link"]);
    let more = w.find("Add to playlist").unwrap();
    w.at(more);
    w.wait().await;
    w.save("am-list-album-playlists");
    assert!(matches!(w.desk().v.submenu, Some(menus::Submenu::Pick(_))));
    for _ in 0..2 {
        w.tap(Key::Escape);
        w.wait().await
    }
    w.right_press(vec2(at.x + 160., at.y));
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(menus::Menu::Song(..))), "the line has its own")
}
/// The records of an artist with buttons for their kinds, on the page of the artist and on one of their
/// own, and the menus there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_discography() {
    let route = Route::item("ym:artist:juno");
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(route.clone()).await;
    w.save("am-disc-artist");
    w.click("More options");
    w.wait().await;
    w.save("am-disc-menu-artist");
    menu_order(&w, "the artist", &["Unfollow", "Don't play this artist", "Go to artist radio", "Copy link"]);
    w.tap(Key::Escape);
    w.wait().await;
    w.at(vec2(900., 700.));
    w.events(&[E::Scroll(vec2(0., -420.))]);
    w.wait().await;
    w.save("am-disc-shelf");
    let title = w.find("Discography").expect("the shelf").y;
    assert!(w.find("Popular releases").is_some_and(|p| p.y > title));
    assert!(w.find("Song options").is_some_and(|p| p.y < title), "below the newest record and the top songs");
    let covers = |w: &Walk| {
        let row = w.find("Popular releases").expect("the buttons").y;
        let mut all: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.rect.top() > row && n.rect.top() < row + 60. && n.rect.height() > 150. && n.rect.left() > studio::SIDE).map(|n| (n.rect.left() as i32, n.label.clone())).collect();
        all.sort();
        all.into_iter().map(|c| c.1).collect::<Vec<_>>()
    };
    let popular = covers(&w);
    w.click("Albums");
    w.wait().await;
    w.save("am-disc-albums");
    assert_eq!(covers(&w), ["Glass Arcade", "Violet Towers"]);
    assert_ne!(popular, covers(&w));
    let cover = w.host.ctx.access_nodes().iter().find(|n| n.label == "Violet Towers" && n.rect.height() > 150.).unwrap().rect.center();
    w.right_press(cover);
    w.wait().await;
    w.save("am-disc-menu-album");
    let save = if w.desk().saved("ym:album:towers") { "Remove from library" } else { "Add to library" };
    menu_order(&w, "a record", &[save, "Add to queue", "Go to artist radio", "Add to playlist", "Download", "Copy link"]);
    let queued = |w: &mut Walk| w.desk().audio.upcoming.iter().filter(|u| u.track.album.as_ref().is_some_and(|a| a.uri == "ym:album:towers")).count();
    assert_eq!(queued(&mut w), 0);
    w.click("Add to queue");
    w.wait().await;
    assert_eq!(queued(&mut w), 5, "all songs of the record");
    // The songs below it. Their button leads to the others on a song only.
    let page = w.desk().pages[&route].clone();
    let Page::Artist(p) = &*page else { panic!("an artist") };
    let dots: Vec<Rect> = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Song options" && n.rect.right() < 1490.).map(|n| n.rect).collect();
    assert!(!dots.is_empty(), "the top songs are in view");
    let mut both = [false; 2];
    for (n, t) in p.top_tracks.iter().enumerate() {
        let Some(row) = w.host.ctx.access_nodes().iter().find(|m| m.label == t.title && m.rect.height() == 56.).map(|m| m.rect) else { continue };
        let Some(dot) = dots.iter().find(|d| row.contains(d.center())) else { continue };
        w.press(dot.center());
        w.wait().await;
        let more = t.artists.len() > 1;
        let like = if w.desk().saved(&t.uri) { "Remove from Liked Songs" } else { "Add to Liked Songs" };
        menu_order(&w, &t.title, &["Add to playlist", like, "Add to queue", "Go to track radio", "Go to album", "Copy link"]);
        assert_eq!(w.find("Go to artist").is_some(), more, "{}", t.title);
        if !std::mem::replace(&mut both[more as usize], true) {
            w.save(&format!("am-disc-menu-song-{n}"));
        }
        w.tap(Key::Escape);
        w.wait().await;
    }
    assert!(both[0] || both[1]);
    // The big button does not tell of a stop while the next song loads.
    w.desk().start(&p.name, &p.uri, &p.top_tracks, 0);
    w.wait().await;
    w.events(&[E::Scroll(vec2(0., 3000.))]);
    w.wait().await;
    let face = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| n.rect.width() == 72. && n.rect.height() == 72.).map(|n| n.label.clone());
    assert_eq!(face(&w).as_deref(), Some("Pause"));
    let mut loads = false;
    for n in 1..4 {
        w.desk().start(&p.name, &p.uri, &p.top_tracks, n);
        for _ in 0..40 {
            w.frames(1);
            loads |= w.desk().audio.audio_loading;
            assert_eq!(face(&w).as_deref(), Some("Pause"), "song {n}");
        }
    }
    assert!(loads, "no song was seen while it loads");
    // All of them with their songs.
    w.click("Discography");
    w.wait().await;
    w.wait().await;
    assert_eq!(w.desk().route, Route::Records("ym:artist:juno".into()));
    w.save("am-disc-page");
    assert!(w.find("Coin Slot").is_some(), "the songs of a record");
    // The same rows as next to the column of the artists: nothing takes the room of the titles.
    assert!(!w.host.ctx.access_nodes().iter().any(|n| n.label == "Juno Vale" && n.rect.left() > 700. && n.rect.top() < 860.), "no column with the artist");
    let records = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Glass Arcade" && n.rect.height() > 150.).count();
    assert_eq!(records(&w), 1);
    // Only the menu and the order at the top, and only the menu at each record.
    for gone in ["Play", "Pause", "Shuffle", "Save", "Saved"] {
        assert!(!w.host.ctx.access_nodes().iter().any(|n| n.label == gone && n.rect.width() < 26. && n.rect.left() > 700. && n.rect.top() > 60. && n.rect.bottom() < 860.), "{gone} is still there")
    }
    let titles = |w: &Walk| {
        let mut all: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.rect.height() > 150. && n.rect.left() > studio::SIDE && !n.label.is_empty() && n.rect.width() > 150. && n.rect.height() - n.rect.width() < 60. && n.rect.width() <= n.rect.height()).map(|n| (n.rect.top() as i32, n.rect.left() as i32, n.label.clone())).collect();
        all.sort();
        all.into_iter().map(|c| c.2).collect::<Vec<_>>()
    };
    let newest = titles(&w);
    w.click("Sort");
    w.wait().await;
    w.save("am-disc-sort");
    menu_order(&w, "the order", &["Release date", "Name", "Ascending", "Descending", "List", "Grid"]);
    w.click("Grid");
    w.wait().await;
    let grid = titles(&w);
    assert!(grid.len() > newest.len() && grid[0] == newest[0], "{grid:?}");
    w.click("Sort");
    w.wait().await;
    w.click("Name");
    w.wait().await;
    w.save("am-disc-grid");
    let named = titles(&w);
    assert!(named.windows(2).all(|p| p[0].to_lowercase() <= p[1].to_lowercase()), "{named:?}");
    for pick in ["List", "Release date"] {
        w.click("Sort");
        w.wait().await;
        w.click(pick);
        w.wait().await;
    }
    assert_eq!(titles(&w), newest);
    w.click("Singles & EPs");
    w.wait().await;
    w.save("am-disc-page-singles");
    assert_eq!(records(&w), 0, "only the singles");
    w.click("All");
    w.wait().await;
    w.desk().flip(Pane::Queue);
    w.wait().await;
    w.save("am-disc-page-sheet");
    w.desk().flip(Pane::Queue);
    w.desk().extra.appearance = Appearance::Light;
    w.wait().await;
    w.save("am-disc-page-light");
}
/// The menu that is open has its entries in their order, and no others of a song.
fn short_menu(w: &Walk, name: &str) {
    let nodes = w.host.ctx.access_nodes();
    let order = ["Add to playlist", "Add to queue", "Go to track radio", "Go to artist", "Go to album", "Copy link"].map(|n| {
        let y = nodes.iter().find(|m| m.label == n && m.rect.height() < 45. && m.rect.width() > 120.).map(|m| m.rect.top());
        (n, y.unwrap_or(-1.))
    });
    assert!(order[0].1 > 0. && order.windows(2).all(|p| p[0].1 < p[1].1), "{name}: {order:?}");
    assert!(w.find("Sleep timer").is_none(), "{name}: the whole menu");
}
/// The song on the sheet with the queue.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_song_tab() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.host.ctx.theme.scroll_bars = true;
    w.desk().extra.appearance = Appearance::Dark;
    w.play("water", 1, 74_000, true).await;
    w.go(list("m_road")).await;
    w.desk().flip(Pane::Queue);
    w.wait().await;
    assert!(w.find("Show more").is_none() && w.find("Recently played").is_some(), "only when it is asked for");
    w.desk().flip(Pane::Queue);
    w.wait().await;
    // The search of the settings finds what belongs to the theme.
    w.go(Route::Settings).await;
    const SWITCH: &str = "Player along the whole bottom edge";
    w.desk().v.settings_query = "whole bottom edge".into();
    w.wait().await;
    w.save("am-98-setting");
    w.click(SWITCH);
    w.wait().await;
    assert!(w.desk().extra.theme_switch("wide-player"));
    w.desk().v.settings_query.clear();
    w.go(list("m_road")).await;
    w.click("Queue");
    w.wait().await;
    w.at(vec2(1360., 300.));
    w.wait().await;
    w.save("am-98-song");
    assert!(w.find("Hide Now Playing view").is_none(), "the pointer is further down");
    // One below the other: the lyrics, the two switches, the artist and the credits, and the lists.
    let top = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().filter(|n| n.label == name && n.rect.left() > 1200.).map(|n| n.rect.top()).fold(f32::MIN, f32::max);
    let order = ["Share", "Show more", "AutoPlay", "About the artist", "Recently played"].map(|n| (n, top(&w, n)));
    assert!(order[0].1 > 0. && order.windows(2).all(|p| p[0].1 < p[1].1), "{order:?}");
    assert_eq!(top(&w, "AutoPlay"), top(&w, "Mix"));
    assert!(!w.host.ctx.access_nodes().iter().any(|n| n.label == "Now playing"), "only two lists");
    // The wheel on the card moves the page, and the button makes it 2.5 times as tall.
    let more = w.node("Show more").unwrap().rect;
    let page = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| n.label == "Long Way Down to Water" && n.rect.left() > 1200. && n.rect.height() > 200.).map(|n| n.rect.top());
    let was = page(&w).unwrap();
    w.at(more.center() - vec2(60., 40.));
    w.events(&[E::Scroll(vec2(0., -120.))]);
    w.wait().await;
    let moved = was - page(&w).unwrap();
    assert!(moved > 60., "the page moved by {moved}");
    // Its lines cannot be pressed until it is tall.
    let lines = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.label.starts_with("I fold it small") && n.rect.left() > 1200.).count();
    assert_eq!(lines(&w), 0, "a line of the small card can be pressed");
    let foot = |w: &Walk, name: &str| w.node(name).unwrap().rect.bottom();
    let before = foot(&w, "Show more");
    w.save("am-98-scrolled");
    w.click("Show more");
    w.wait().await;
    w.save("am-98-more");
    let after = w.host.ctx.access_nodes().iter().find(|n| n.label == "Show less").expect("the button of the tall card").rect.bottom();
    assert!((after - before - 159. * 1.5).abs() < 2., "{before} to {after}");
    assert_eq!(lines(&w), 1, "a line of the tall card can be pressed");
    let sung = w.host.ctx.access_nodes().iter().find(|n| n.label.starts_with("I fold it small") && n.rect.left() > 1200.).unwrap().rect.center().y;
    assert!((after + 13.7 - 397.5 * 0.5 - sung).abs() < 30., "the line that is sung is at {sung}, the card ends at {after}");
    // It is the page that moves there too, and not the lines.
    let was_tall = page(&w).unwrap();
    w.at(vec2(1340., after - 200.));
    for (by, name) in [(80., "up"), (-80., "down")] {
        let from = page(&w).unwrap();
        w.events(&[E::Scroll(vec2(0., by))]);
        w.wait().await;
        let moved = page(&w).unwrap() - from;
        assert!(moved * by > 0. && moved.abs() > 40., "{name}: the page moved by {moved}");
    }
    assert!((page(&w).unwrap() - was_tall).abs() < 1.);
    // The rest of it.
    w.at(vec2(1230., 200.));
    for n in 0..3 {
        w.events(&[E::Scroll(vec2(0., -420.))]);
        w.wait().await;
        w.save(&format!("am-98-rest-{n}"));
    }
    let tab = w.find("Recently played");
    w.click("Recently played");
    w.wait().await;
    assert_eq!((w.desk().v.queue_tab, w.find("Recently played")), (1, tab), "the tabs stay where they are");
    w.save("am-98-played");
    w.click("Queue");
    w.wait().await;
    assert_eq!(w.desk().v.queue_tab, 0);
    w.at(vec2(1230., 200.));
    w.events(&[E::Scroll(vec2(0., 3000.))]);
    w.wait().await;
    assert_eq!(page(&w), Some(was), "the cover is there again");
    // Its menu has the usual order.
    w.right_press(vec2(1360., was + 120.));
    w.wait().await;
    w.save("am-98-menu");
    short_menu(&w, "the cover");
    w.tap(Key::Escape);
    w.wait().await;
    // So has that of the button above it, and that of a liked song.
    w.press(vec2(1437., 82.));
    w.wait().await;
    w.save("am-98-menu-top");
    short_menu(&w, "the button");
    w.tap(Key::Escape);
    w.wait().await;
    w.go(studio::Place::Songs.route()).await;
    w.right_press(vec2(700., 460.));
    w.wait().await;
    w.save("am-98-menu-liked");
    short_menu(&w, "a liked song");
    w.tap(Key::Escape);
    w.wait().await;
    w.go(list("m_road")).await;
    w.right_press(vec2(700., 460.));
    w.wait().await;
    assert!(w.find("Sleep timer").is_some(), "other lists have the whole menu");
    w.tap(Key::Escape);
    w.wait().await;
    // The title leads to the album of the song, and so does the cover.
    let name = w.host.ctx.access_nodes().iter().find(|n| n.label == "Long Way Down to Water" && n.rect.left() > 1200. && n.rect.height() == 32.).expect("the title").rect.center();
    w.press(name);
    w.wait().await;
    assert_eq!((w.desk().route.clone(), w.desk().v.expanded), (Route::item("ym:album:water"), false));
    w.go(list("m_road")).await;
    assert_eq!(w.desk().route, list("m_road"));
    w.press(vec2(1360., was + 120.));
    w.wait().await;
    assert_eq!((w.desk().route.clone(), w.desk().v.expanded, w.desk().v.pane == Pane::Queue), (Route::item("ym:album:water"), false, true));
    w.save("am-98-source");
    // Those in the players lead to the album of the song, whatever it plays from.
    w.go(list("m_road")).await;
    let begun = w.desk().audio.clone();
    let radio = Arc::new(PlayerState { context_uri: "ym:album:ferry".into(), ..(*begun).clone() });
    let name = w.host.ctx.access_nodes().iter().find(|n| n.label == "Long Way Down to Water" && n.rect.top() > 860. && n.rect.left() < 1200.).expect("the title in the player").rect.center();
    w.desk().audio = radio;
    w.press(name);
    w.wait().await;
    assert_eq!(w.desk().route, Route::item("ym:album:water"));
    // The lyrics take the whole window, and the sheet is there again after them.
    w.click("Lyrics");
    w.wait().await;
    assert!(w.desk().v.expanded && w.desk().v.stage.mode == 1 && w.desk().v.pane == Pane::None);
    w.save("am-98-lyrics");
    w.click("Close player");
    w.wait().await;
    assert!(!w.desk().v.expanded && w.desk().v.pane == Pane::Queue);
    // Only pages without a cover are light.
    w.desk().extra.appearance = Appearance::Light;
    w.go(Route::home()).await;
    w.at(vec2(1230., 90.));
    w.events(&[E::Scroll(vec2(0., -240.))]);
    w.wait().await;
    w.save("am-98-light");
    // The two buttons on the lyrics open them in the big player, and one of them on the whole screen.
    for (name, full) in [("Full screen", true), ("Expand player", false)] {
        // They are only there while the pointer is on the card.
        let less = w.host.ctx.access_nodes().iter().find(|n| n.label == "Show less").expect("the button of the tall card").rect;
        assert!(w.find("Full screen").is_none(), "{name}: the buttons wait for the pointer");
        w.at(vec2(less.right() - 60., less.top() - 60.));
        w.wait().await;
        w.save("am-98-hover");
        let at = w.host.ctx.access_nodes().iter().filter(|n| n.label == name && n.rect.width() < 40. && n.rect.left() > 1200.).map(|n| n.rect.center()).max_by(|a, b| a.y.total_cmp(&b.y)).expect(name);
        w.press(at);
        w.wait().await;
        assert_eq!((w.desk().v.expanded, w.desk().v.fullscreen, w.desk().v.stage.mode), (true, full, 1), "{name}");
        assert!(w.desk().v.player_rests > 1, "{name}: the window can change now");
        // Esc leads back to the card from both.
        w.tap(Key::Escape);
        w.frames(1);
        assert_eq!(w.desk().v.player_rests > 0, full, "{name}: at once from the whole screen, otherwise it slides");
        w.wait().await;
        w.at(vec2(1230., 90.));
        w.wait().await;
        assert!(!w.desk().v.expanded && !w.desk().v.fullscreen && w.desk().v.pane == Pane::Queue, "{name}: the sheet is back");
    }
}
/// The volume opens in the player under the pointer and closes when that leaves.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_volume() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (tag, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        w.desk().extra.appearance = look;
        w.desk().player.set_volume(0.6);
        w.wait().await;
        assert!(w.find("Queue").is_some());
        let speaker = w.find("Volume").expect("the speaker");
        w.at(speaker);
        w.wait().await;
        assert!(w.find("Queue").is_some() && w.find("Mute  ·  M").is_none(), "the pointer alone does not open it");
        w.press(speaker);
        for n in 0..8 {
            w.frames(2);
            w.save(&format!("am-88-{tag}-{n}"));
        }
        w.wait().await;
        w.save(&format!("am-88-{tag}-open"));
        let line = w.node("Volume").expect("the line of the volume").rect;
        w.press(vec2(line.left() + line.width() * 0.25, line.center().y));
        w.wait().await;
        assert!((w.desk().audio.volume - 0.25).abs() < 0.02, "{}", w.desk().audio.volume);
        w.at(vec2(700., 300.));
        w.frames(20);
        assert!(w.find("Mute  ·  M").is_none() && w.find("Queue").is_some(), "closed again");
        assert!((w.desk().audio.volume - 0.25).abs() < 0.02, "opening it does not mute");
        w.click("Volume");
        w.wait().await;
        w.click("Mute  ·  M");
        w.wait().await;
        assert_eq!(w.desk().audio.volume, 0.);
        w.save(&format!("am-88-{tag}-muted"));
        w.at(vec2(700., 300.));
        w.wait().await;
    }
}
/// The lines of songs: a click picks one, a second one plays it, the heart is in front of the number, and
/// the columns are dragged. The song in the player has a heart too, and leads to where it plays from.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_song_lines() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    let line = |w: &Walk, n: usize| {
        let h = if w.desk_ref().route.uri().starts_with("ym:album:") { 46. } else { 52. };
        w.host.ctx.access_nodes().iter().filter(|x| x.rect.height() == h && x.rect.width() > 700.).nth(n).expect("a line").rect
    };
    let song = |w: &Walk| w.desk_ref().audio.now_playing.clone().expect("a song").uri;
    for (tag, light) in [("dark", false), ("light", true)] {
        w.desk().extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        for (page, route) in [("list", list("m_road")), ("album", Route::item("ym:album:ferry"))] {
            w.go(route.clone()).await;
            let before = song(&w);
            let a = line(&w, 2);
            w.press(a.center() + vec2(-120., 0.));
            w.wait().await;
            w.save(&format!("am-90-{page}-{tag}-picked"));
            assert_eq!(song(&w), before, "{page}: one click plays");
            assert!(w.desk().v.studio.line_is(2), "{page}: the line is not picked");
            w.press(vec2(a.left() + 500., 60.));
            assert!(w.desk().v.studio.line.is_none(), "{page}: a click on nothing leaves the line");
            w.press(a.center() + vec2(-120., 0.));
            w.wait().await;
            assert!(w.desk().v.studio.line_is(2), "{page}: it cannot be picked again");
            w.go(Route::home()).await;
            w.go(route.clone()).await;
            assert!(w.desk().v.studio.line.is_none(), "{page}: another page leaves the line");
            // Not a second click on the same place.
            w.press(a.center() + vec2(-120., 0.));
            w.wait().await;
            w.press(a.center() + vec2(-120., 0.));
            w.press(a.center() + vec2(-120., 0.));
            w.wait().await;
            assert!(w.desk().audio.context_uri == route.uri() && song(&w) != before, "{page}: two clicks do not play");
            w.save(&format!("am-90-{page}-{tag}-plays"));
            // Next to a cover the number only picks the line. In an album it is the button.
            let a = line(&w, 3);
            let before = song(&w);
            w.at(vec2(a.left() + 300., a.center().y));
            w.wait().await;
            w.save(&format!("am-90-{page}-{tag}-over"));
            w.press(vec2(a.left() + 20., a.center().y));
            w.wait().await;
            w.save(&format!("am-90-{page}-{tag}-number"));
            if page == "album" {
                assert_ne!(song(&w), before, "{page}: the button does not play");
            } else {
                assert!(song(&w) == before && w.desk().v.studio.line_is(3), "{page}: the number plays");
                let a = line(&w, 4);
                w.press(vec2(a.left() + 60., a.center().y));
                w.wait().await;
                assert_ne!(song(&w), before, "{page}: the cover does not play");
            }
        }
        // From another page back to the album that plays.
        w.go(Route::home()).await;
        let name = w.desk().audio.now_playing.clone().expect("a song").title;
        let title = w.host.ctx.access_nodes().iter().rev().find(|n| n.label == name && n.rect.top() > 800.).expect("the title in the player").rect.center();
        w.at(title);
        w.wait().await;
        w.save(&format!("am-90-player-{tag}"));
        w.press(title);
        w.wait().await;
        assert_eq!(w.desk().route, Route::item("ym:album:ferry"));
    }
    // The end of the first column of a list, dragged and put back.
    w.go(list("m_road")).await;
    let a = line(&w, 0);
    let free = a.width() - 237.;
    let edge = vec2(a.left() + 92. + free * 0.6 + 8., a.top() - 16.);
    w.at(edge);
    w.events(&[E::PointerDown]);
    w.events(&[E::PointerMoved(edge + vec2(-60., 0.))]);
    w.events(&[E::PointerMoved(edge + vec2(-120., 0.))]);
    w.events(&[E::PointerUp]);
    w.wait().await;
    w.save("am-90-columns");
    let cut = w.desk().extra.song_columns[0][0];
    assert!((cut - (0.6 - 120. / free)).abs() < 0.01, "{cut}");
    let edge = edge + vec2(-120., 0.);
    tokio::time::sleep(Duration::from_millis(400)).await;
    w.frames(40);
    w.press(edge);
    w.press(edge);
    w.wait().await;
    assert_eq!(w.desk().extra.song_columns[0], [0.; 2]);
    // Where it is known when the songs were added there is a column for that.
    let route = list("m_road");
    let Some(Page::List(mut p)) = w.desk().pages.get(&route).map(|p| (**p).clone()) else { panic!("a playlist") };
    for (n, t) in p.tracks.iter_mut().enumerate() {
        t.added_at = format!("2025-{:02}-11T08:00:00Z", 1 + n % 12)
    }
    w.desk().pages.insert(route, Arc::new(Page::List(p)));
    // One list is downloaded, and an album is on its way.
    if let Some(Page::List(p)) = w.desk().pages.get(&Route::item("ym:playlist:m_road")).map(|p| (**p).clone()) {
        w.desk().downloads.insert(imusic_core::downloads::OfflinePlaylist::from(&p))
    }
    w.wait().await;
    w.save("am-90-dates");
    w.go(Route::item("ym:album:mikro")).await;
    let Some(Page::Album(a)) = w.desk().pages.get(&Route::item("ym:album:mikro")).map(|p| (**p).clone()) else { panic!("an album") };
    let songs = imusic_core::downloads::OfflinePlaylist::from_album(&a).download_uris();
    w.desk().download = Some(offline::ActiveDownload { uri: a.uri, title: a.title, done: 2, total: songs.len(), canceling: false, cancel: Default::default(), songs });
    w.frames(30);
    w.save("am-90-loads");
    w.go(studio::Place::Albums.route()).await;
    w.frames(30);
    w.save("am-90-loads-albums");
    w.desk().download = None;
    w.desk().downloads = Default::default();
    // How often a song was played is a column like the others.
    w.go(Route::item("ym:album:water")).await;
    let a = line(&w, 0);
    let free = a.width() - 203.;
    let edge = vec2(a.left() + 58. + free * 0.86 + 24., a.top() - 16.);
    w.at(edge);
    w.events(&[E::PointerDown]);
    w.events(&[E::PointerMoved(edge + vec2(-60., 0.))]);
    w.events(&[E::PointerMoved(edge + vec2(-120., 0.))]);
    w.events(&[E::PointerUp]);
    w.wait().await;
    w.save("am-90-plays-moved");
    let cut = w.desk().extra.song_columns[1][1];
    assert!((cut - (0.86 - 120. / free)).abs() < 0.01, "{cut}");
}
/// The buttons next to the field at the top, with their menus, and what the pages show for them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_tools() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (tag, light) in [("dark", false), ("light", true)] {
        w.desk().extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        w.desk().extra.album_order = None;
        // Albums: the menu, the one next to it, and an order.
        w.go(studio::Place::Albums.route()).await;
        w.click("Sort");
        w.wait().await;
        assert!(w.find("All albums").is_some() && w.find("Only favourites").is_none());
        let options = w.find("Sort options").expect("the orders");
        w.at(options);
        w.wait().await;
        w.save(&format!("am-92-albums-{tag}"));
        // "Year" is there twice: also for what decides next.
        w.click("Date added");
        w.wait().await;
        assert_eq!(w.desk().extra.album_order.map(|o| (o.key, o.desc)), Some((LibrarySort::Added, true)));
        w.save(&format!("am-92-by-day-{tag}"));
        w.click("Find in albums");
        w.wait().await;
        w.text("crossing");
        w.wait().await;
        w.save(&format!("am-92-found-{tag}"));
        // A list: only its button has the orders, and they are saved for that list.
        w.go(list("m_road")).await;
        assert!(w.find("Custom order").is_none(), "the old list of orders is gone");
        w.click("Sort");
        w.wait().await;
        let options = w.find("Sort options").expect("the orders");
        w.at(options);
        w.wait().await;
        w.save(&format!("am-93-list-{tag}"));
        w.click("Plays");
        w.wait().await;
        assert_eq!(w.desk().extra.playlist_sort["ym:playlist:m_road"], PlaylistSortSetting::new(PlaylistSort::Plays));
        w.desk().extra.playlist_sort.clear();
        // An album with two discs, how often its songs were played, and the shelves below them.
        w.go(Route::item("ym:album:ferry")).await;
        w.at(vec2(700., 600.));
        w.events(&[E::Scroll(vec2(0., 5000.))]);
        w.wait().await;
        w.save(&format!("am-94-discs-{tag}"));
        w.click("Share");
        w.wait().await;
        assert!(w.desk().v.share.is_none());
        let more = w.top("More options");
        w.press(more);
        w.wait().await;
        w.save(&format!("am-94-more-{tag}"));
        assert!(matches!(w.desk().v.menu, Some(menus::Menu::Whole { .. })), "at {more:?}");
        w.tap(Key::Escape);
        w.wait().await;
        w.at(vec2(700., 600.));
        w.events(&[E::Scroll(vec2(0., -900.))]);
        w.wait().await;
        w.save(&format!("am-94-shelves-{tag}"));
        // An artist with a banner, and one without.
        for who in ["vera", "teo"] {
            w.go(Route::item(&format!("ym:artist:{who}"))).await;
            w.at(vec2(700., 600.));
            w.events(&[E::Scroll(vec2(0., 5000.))]);
            w.wait().await;
            w.save(&format!("am-95-{who}-{tag}"));
            w.click("About the artist");
            w.wait().await;
            w.save(&format!("am-95-{who}-{tag}-about"));
            w.tap(Key::Escape);
            w.wait().await;
            w.at(vec2(700., 600.));
            w.events(&[E::Scroll(vec2(0., -700.))]);
            w.wait().await;
            w.save(&format!("am-95-{who}-{tag}-below"));
        }
        // The field offers something while one types, and searches with Enter.
        w.desk().extra.local_recent = fixture::all_tracks().iter().take(3).map(recent_item_from_track).collect();
        w.go(Route::Search(String::new())).await;
        let field = w.desk().v.search_rect.center();
        w.press(field);
        w.wait().await;
        w.save(&format!("am-97-recent-{tag}"));
        w.text("la");
        w.wait().await;
        assert!(w.desk().v.suggest_open && !w.desk().v.suggestions.items.is_empty());
        assert_eq!(w.desk().route, Route::Search(String::new()), "nothing is searched yet");
        w.tap(Key::Down);
        w.wait().await;
        assert_eq!(w.desk().v.suggest_pick, Some(0));
        w.save(&format!("am-97-offers-{tag}"));
        w.tap(Key::Up);
        w.tap(Key::Enter);
        w.wait().await;
        assert_eq!(w.desk().route, Route::Search("la".into()));
        assert!(!w.desk().v.suggest_open);
        // The cards of Home go left and right.
        w.go(Route::home()).await;
        w.at(vec2(700., 300.));
        w.events(&[E::Scroll(vec2(3000., 0.))]);
        w.wait().await;
        w.events(&[E::Scroll(vec2(-300., 0.))]);
        w.wait().await;
        assert!(w.find("Scroll left").is_some() && w.find("Scroll right").is_some(), "there is more on both sides");
        w.save(&format!("am-96-cards-{tag}"));
    }
}
/// The Classic version has the window buttons in the line with the search, and nothing lies below them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn classic_window_buttons() {
    chrome::AS_ELSEWHERE.set(true);
    for (size, tag) in [(WIDE, "wide"), ((1440, 844), "usual"), (NORMAL, "normal"), ((1000, 640), "medium"), (SMALL, "small")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.wait().await;
        let line = |w: &Walk, what: &str| {
            let all = w.host.ctx.access_nodes();
            let place = |name: &str| all.iter().find(|n| n.label == name).unwrap_or_else(|| panic!("{tag} {what}: no {name}")).rect;
            let corner = Rect { min: place("Minimize window").min, max: place("Close window").max };
            assert_eq!(corner.max.x, size.0 as f32);
            for n in all.iter().filter(|n| n.role.clickable() && !n.label.ends_with(" window")) {
                assert!(!n.rect.intersects(&corner), "{tag} {what}: {} at {:?} lies below the buttons {corner:?}", n.label, n.rect);
            }
        };
        line(&w, "home");
        w.save(&format!("sp-win-{tag}"));
        let place = |name: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == name).unwrap_or_else(|| panic!("no {name}")).rect;
        let (home, me) = (place("Home"), place("Profile and settings"));
        assert_eq!(home.center().y, place("Close window").center().y, "{tag}: they are in one row");
        assert!(place("Local files").right() <= me.left(), "{tag}: the pictures end before the listener");
        assert!(home.left() >= 84., "{tag}: the way back has room");
        let files = place("Local files").center();
        w.at(files);
        w.wait().await;
        w.save(&format!("sp-win-{tag}-name"));
        w.at(w.find("Close window").unwrap());
        w.wait().await;
        w.save(&format!("sp-win-{tag}-hover"));
        w.desk().v.pane = Pane::Queue;
        w.desk().v.expanded = true;
        w.wait().await;
        line(&w, "player");
        w.save(&format!("sp-win-{tag}-player"));
    }
    chrome::AS_ELSEWHERE.set(false)
}
/// Pages in the color of their covers are lighter in the light look, and as they were in the dark one.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_page_colors() {
    let mut w = Walk::playing((1200, 760)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (page, route) in [
        ("liked", Route::item(LIKED)),
        ("water", Route::item("ym:album:water")),
        ("oda", Route::item("ym:album:oda")),
        ("lime", Route::item("ym:album:lime")),
        ("list", list("m_road")),
        ("teo", Route::item("ym:artist:teo")),
        ("juno", Route::item("ym:artist:juno")),
    ] {
        let mut seen = [0.; 2];
        for (n, look, name) in [(0, Appearance::Dark, "dark"), (1, Appearance::Light, "light")] {
            w.desk().extra.appearance = look;
            w.go(route.clone()).await;
            let c = w.desk().v.studio.tint.unwrap_or_else(|| panic!("{page} has a color"));
            seen[n] = c.r + c.g + c.b;
            w.save(&format!("am-color-{page}-{name}"));
        }
        assert!(seen[1] > seen[0] * 1.15, "{page}: {seen:?}");
    }
}
/// The big player comes up from the lower edge, and covers go on below the sidebar.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_moves() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (tag, light) in [("dark", false), ("light", true)] {
        w.desk().extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        w.go(Route::home()).await;
        w.at(vec2(300., 700.));
        for _ in 0..3 {
            w.events(&[E::Scroll(vec2(0., -80.))]);
        }
        w.wait().await;
        for _ in 0..3 {
            w.events(&[E::Scroll(vec2(-45., 0.))]);
        }
        w.wait().await;
        w.save(&format!("am-91-below-{tag}"));
        // The tall cards go there as a whole, that of an artist without its circle.
        w.go(Route::home()).await;
        w.at(vec2(700., 300.));
        w.events(&[E::Scroll(vec2(0., 5000.))]);
        w.wait().await;
        for n in 0..4 {
            w.events(&[E::Scroll(vec2(-230., 0.))]);
            w.wait().await;
            w.save(&format!("am-91-cards-{tag}-{n}"));
        }
        // A round cover is as soft all around.
        w.go(Route::item("ym:artist:vera")).await;
        w.at(vec2(700., 500.));
        w.events(&[E::Scroll(vec2(0., -5000.))]);
        w.wait().await;
        let route = Route::item("ym:artist:vera");
        let Some(Page::Artist(mut p)) = w.desk().pages.get(&route).map(|p| (**p).clone()) else { panic!("an artist") };
        p.related = p.related.iter().cycle().take(24).cloned().collect();
        w.desk().pages.insert(route, Arc::new(Page::Artist(p)));
        w.wait().await;
        w.events(&[E::Scroll(vec2(0., -5000.))]);
        w.wait().await;
        w.save(&format!("am-91-artist-{tag}"));
        let faces = w.find("Similar artists").expect("the last shelf");
        w.at(faces + vec2(300., 100.));
        w.events(&[E::Scroll(vec2(-130., 0.))]);
        w.wait().await;
        w.save(&format!("am-91-faces-{tag}"));
        w.desk().expand_player();
        for n in 0..10 {
            let t = Instant::now();
            w.frames(2);
            eprintln!("FRAME up {tag} {n} {:?}", t.elapsed() / 2);
            w.save(&format!("am-91-up-{tag}-{n}"));
        }
        w.wait().await;
        w.save(&format!("am-91-up-{tag}-end"));
        w.click("Queue");
        w.wait().await;
        w.save(&format!("am-91-queue-{tag}"));
        assert!(w.find("Clear").is_none());
        w.click("Close player");
        for n in 0..6 {
            let t = Instant::now();
            w.frames(2);
            eprintln!("FRAME down {tag} {n} {:?}", t.elapsed() / 2);
            w.save(&format!("am-91-down-{tag}-{n}"));
        }
        w.desk().v.pane = Pane::None;
        w.wait().await;
    }
}
/// The picture of an artist, and what becomes of it while the page is scrolled.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_artist_photo() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Light;
    w.go(Route::item("ym:artist:juno")).await;
    w.save("am-86-photo-0");
    w.at(vec2(700., 300.));
    for n in 1..=3 {
        w.events(&[E::Scroll(vec2(0., -80.))]);
        w.wait().await;
        w.save(&format!("am-86-photo-{n}"));
    }
    // The energy saver has simpler glass. The names in the sidebar stay on soft ground.
    w.desk().extra.eco = true;
    w.events(&[E::Scroll(vec2(0., 240.))]);
    w.wait().await;
    w.save("am-86-photo-eco");
}
/// The lyrics slide over a page that stays as it is, before the first line is sung and in the middle
/// of the song. The player makes room for them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_lyrics_open() {
    let mut w = Walk::new((1496, 939)).await;
    w.host.ctx.theme.scroll_bars = true;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.play("water", 1, 0, true).await;
    let cards = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.rect.height() > 200. && n.rect.left() > 200. && n.rect.right() < 1100.).map(|n| (n.label.clone(), n.rect)).collect::<Vec<_>>();
    for (ms, tag) in [(0, "start"), (74_000, "middle")] {
        w.desk().player.seek_ms(ms);
        w.wait().await;
        let before = cards(&w);
        assert!(!before.is_empty(), "covers to compare");
        w.click("Lyrics");
        for n in 0..24 {
            tokio::time::sleep(Duration::from_millis(8)).await;
            w.frames(2);
            assert_eq!(cards(&w), before, "the page moves in step {n}");
            w.save(&format!("am-81-{tag}-{n:02}"));
        }
        w.wait().await;
        w.save(&format!("am-81-{tag}-end"));
        let [bar, sheet, ..] = w.desk().v.floating;
        assert!(sheet.is_positive() && bar.right() < sheet.left(), "{bar:?} is below {sheet:?}");
        w.click("Lyrics");
        w.wait().await;
    }
    for (tag, light, route) in [("artist", false, Route::item("ym:artist:juno")), ("light", true, Route::home()), ("light-list", true, list("m_road"))] {
        w.desk().extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        w.go(route).await;
        w.click("Lyrics");
        w.wait().await;
        w.save(&format!("am-81-{tag}"));
        w.click("Lyrics");
        w.wait().await;
    }
    // The page of an artist, step by step, alone and next to the sheet.
    w.desk().extra.appearance = Appearance::Dark;
    w.go(Route::home()).await;
    w.go(Route::item("ym:artist:juno")).await;
    for (tag, wide) in [("alone", 1296.), ("sheet", 1020.)] {
        if wide < 1296. {
            w.at(vec2(700., 500.));
            w.events(&[E::Scroll(vec2(0., 5000.))]);
            w.wait().await;
            w.click("Lyrics");
            w.wait().await;
        }
        let play = w.host.ctx.access_nodes().iter().find(|n| (n.label == "Play" || n.label == "Pause") && n.rect.width() == 72.).expect("the button on the picture").rect.center();
        assert!((play - vec2(200. + wide * 0.5, wide * 0.3446 + 168.5)).length() < 1.5, "{tag}: {play:?}");
        for y in (0..=400).step_by(20) {
            w.save(&format!("am-92-{tag}-{y:03}"));
            w.at(vec2(700., 500.));
            w.events(&[E::Scroll(vec2(0., -20.))]);
            w.wait().await;
        }
    }
    w.click("Lyrics");
    w.wait().await;
    // The lyrics go down to the edge, and at their end nothing can be scrolled further than a rest of the panel.
    w.desk().extra.appearance = Appearance::Dark;
    w.desk().player.seek_ms(60_000);
    w.click("Lyrics");
    w.wait().await;
    w.save("am-81-long");
    let sheet = w.desk().v.floating[1];
    w.at(sheet.center());
    w.events(&[E::Scroll(vec2(0., -9000.))]);
    w.frames(4);
    w.save("am-81-pulled");
    w.host.settle(&mut w.app, 2.);
    w.save("am-81-bottom");
    let lines: Vec<Rect> = w.host.ctx.access_nodes().iter().filter(|n| n.rect.left() >= sheet.left() && n.rect.width() > 200. && n.rect.height() < 160. && n.label != "Seek").map(|n| n.rect).collect();
    let last = lines.iter().map(|r| r.bottom()).fold(0., f32::max);
    let part = (last - sheet.top()) / sheet.height();
    assert!((0.62..0.74).contains(&part), "the last line ends at {part} of {sheet:?}: {lines:?}");
    w.click("Lyrics");
    w.wait().await;
    // A song without lyrics says so.
    let song = w.desk().audio.now_playing.clone().expect("a song").uri;
    w.desk().pages.remove(&Route::Lyrics(song.clone()));
    w.desk().errors.insert(Route::Lyrics(song.clone()), "none");
    for (tag, look) in [("light", Appearance::Light), ("dark", Appearance::Dark)] {
        w.desk().extra.appearance = look;
        w.desk().v.pane = Pane::Lyrics;
        w.go(Route::home()).await;
        w.save(&format!("am-81-none-{tag}"));
    }
    w.desk().v.pane = Pane::None;
    w.desk().errors.remove(&Route::Lyrics(song));
    w.desk().player.seek_ms(0);
    w.desk().expand_player();
    w.desk().show_mode(1);
    w.wait().await;
    w.save("am-81-stage-start");
}
/// The words that are sung move as evenly while the sheet or the big player comes as they do later.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_words_while_opening() {
    let mut w = Walk::scaled((2992, 1878), 2.).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.desk().extra.lyric_mode = LyricMode::Fill;
    w.desk().extra.zoom = 1;
    w.play("water", 1, 0, true).await;
    let uri = w.desk().audio.now_playing.as_ref().unwrap().uri.clone();
    w.desk().pages.insert(Route::Lyrics(uri), Arc::new(sung_page()));
    // Each is opened again when the song is at another line than before.
    for (big, ms, words) in [(false, 6_350, "Every lamp"), (false, 21_050, "꽃피는"), (true, 6_350, "Every lamp"), (true, 21_050, "꽃피는")] {
        w.desk().player.seek_ms(ms);
        w.desk().player.send(PlayerCommand::SetPaused(false));
        tokio::time::sleep(Duration::from_millis(80)).await;
        w.frames(1);
        if big {
            w.desk().v.stage.mode = 1;
            w.desk().expand_player()
        } else {
            w.desk().v.pane = Pane::Lyrics
        }
        // Where the line is on what brings it, and how wide it is.
        let mut seen: Vec<[f32; 3]> = Vec::new();
        for _ in 0..50 {
            let at = Instant::now();
            w.frames(1);
            let line = w.host.ctx.access_nodes().iter().rev().find(|n| n.label.starts_with(words)).map(|n| n.rect);
            let from = if big { w.node("Close player").map(|n| n.rect.min) } else { Some(vec2(w.desk_ref().v.studio.sheet, 0.)) };
            if let (Some(line), Some(from)) = (line, from) {
                seen.push([line.left() - from.x, line.top() - from.y, line.width()])
            }
            tokio::time::sleep(Duration::from_micros(16_667).saturating_sub(at.elapsed())).await
        }
        assert!(seen.len() > 30, "{big} {ms}: the line is seen in {} frames", seen.len());
        // The places are only whole pixels.
        let end = seen[seen.len() - 1];
        for now in &seen {
            assert!(now.iter().zip(&end).all(|(a, b)| (a - b).abs() < 0.8), "{big} {ms}: {now:?} is not where it stays: {end:?}")
        }
        assert!(seen.iter().all(|s| (s[2] - end[2]).abs() < 0.01), "{big} {ms}: the lines change their width");
        w.desk().player.send(PlayerCommand::SetPaused(true));
        w.desk().v.pane = Pane::None;
        w.desk().v.expanded = false;
        w.wait().await;
    }
}
/// The page of an artist and that of an album make room for the sheet, evenly and back again, and shelves stay
/// at the card they were scrolled to. In the queue only the cover plays a song.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_sheet_room() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    let route = Route::item("ym:artist:juno");
    w.go(route.clone()).await;
    let Some(Page::Artist(mut p)) = w.desk().pages.get(&route).map(|p| (**p).clone()) else { panic!("an artist") };
    p.singles = p.singles.iter().cycle().take(16).cloned().collect();
    w.desk().pages.insert(route, Arc::new(Page::Artist(p)));
    w.wait().await;
    w.at(vec2(700., 600.));
    w.events(&[E::Scroll(vec2(0., -420.))]);
    w.wait().await;
    let shelf = w.find("Singles & EPs").expect("a shelf");
    w.at(vec2(700., shelf.y + 100.));
    // Three cards further, where six are in view.
    let pitch = (1226. - 2.) / 6.;
    w.events(&[E::Scroll(vec2(-3. * pitch, 0.))]);
    w.wait().await;
    // The covers of that shelf from the left to the right.
    let covers = |w: &Walk| {
        let top = w.find("Singles & EPs").expect("a shelf").y;
        let mut all: Vec<Rect> = w.host.ctx.access_nodes().iter().map(|n| n.rect).filter(|r| r.width() > 150. && r.width() < 300. && r.height() > r.width() && r.top() > top && r.top() < top + 60. && r.left() > 200.).collect();
        all.sort_by(|a, b| a.left().total_cmp(&b.left()));
        all
    };
    let before = covers(&w);
    assert!((before[0].left() - 235.).abs() < 1.5, "{before:?}");
    w.save("am-97-artist-shut");
    let mut last = before[0].width();
    for (way, grows) in [("open", true), ("shut", false)] {
        w.desk().flip(Pane::Queue);
        for n in 0..30 {
            w.frames(1);
            let now = covers(&w);
            let wide = now[0].width();
            let by = if grows { wide - last } else { last - wide };
            assert!((-0.01..12.).contains(&by), "{way}, step {n}: {last} to {wide}");
            assert!((now[0].left() - 235.).abs() < 1.5, "{way}, step {n}: the first card is at {}", now[0].left());
            last = wide;
            if n % 3 == 0 {
                w.save(&format!("am-97-artist-{way}-{n:02}"))
            }
        }
        w.wait().await;
        w.save(&format!("am-97-artist-{way}-end"));
        last = covers(&w)[0].width();
    }
    assert!((last - before[0].width()).abs() < 0.1, "{last} was {:?}", before[0]);

    // An album, whose times stay in view.
    for (size, tag) in [((1496, 939), "wide"), ((1200, 800), "small")] {
        w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(Route::item("ym:album:ferry")).await;
        let lines = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.rect.height() == 46. && n.rect.width() > 300.).map(|n| n.rect).collect::<Vec<_>>();
        let before = lines(&w)[0];
        let mut last = before.right();
        for (way, sign) in [("open", 1.), ("shut", -1.)] {
            w.desk().flip(Pane::Queue);
            for n in 0..30 {
                w.frames(1);
                let right = lines(&w)[0].right();
                assert!((-0.01..40.).contains(&((last - right) * sign)), "{tag} {way}, step {n}: {last} to {right}");
                last = right;
                if n % 3 == 0 {
                    w.save(&format!("am-97-album-{tag}-{way}-{n:02}"))
                }
            }
            w.wait().await;
            w.save(&format!("am-97-album-{tag}-{way}-end"));
            let sheet = w.desk().v.floating[1];
            assert!(sign < 0. || lines(&w)[0].right() < sheet.left(), "{tag}: the sheet is on the songs");
        }
        assert_eq!(lines(&w)[0], before, "{tag}: as wide as before");
    }

    // The queue.
    w.desk().flip(Pane::Queue);
    w.wait().await;
    let sheet = w.desk().v.floating[1];
    let song = |w: &Walk| w.desk_ref().audio.now_playing.clone().expect("a song").uri;
    // Rows have no name of their own there, so this goes by where they are.
    let at = |n: usize| rect(sheet.left() + 14., 272. + 50. * n as f32, sheet.width() - 28., 48.);
    let (first, second) = (at(0), at(1));
    // The song that plays is above them, and its cover pauses it and lets it go on.
    w.at(vec2(700., 500.));
    w.frames(30);
    w.save("am-97-queue-now");
    for _ in 0..2 {
        let plays = w.desk().audio.is_playing();
        w.press(vec2(sheet.left() + 37., first.top() - 68.));
        w.wait().await;
        assert_ne!(w.desk().audio.is_playing(), plays, "the cover of the song that plays does nothing");
    }
    let before = song(&w);
    w.press(second.center());
    w.wait().await;
    w.save("am-97-queue-picked");
    assert_eq!(song(&w), before, "one click on a line of the queue plays");
    assert!(w.desk().v.studio.line_is(1), "the line is not picked");
    w.at(first.min + vec2(23., 24.));
    w.wait().await;
    w.save("am-97-queue-cover");
    w.press(first.min + vec2(23., 24.));
    w.wait().await;
    let now = song(&w);
    assert_ne!(now, before, "the cover does not play");
    w.press(second.center());
    w.press(second.center());
    w.wait().await;
    assert_ne!(song(&w), now, "two clicks do not play");
    let now = song(&w);
    // What was played, with the same clicks.
    w.click("Recently played");
    w.frames(3);
    w.save("am-97-played-comes");
    w.wait().await;
    w.save("am-97-played");
    assert!(w.desk().extra.played.len() > 1, "nothing was played");
    let line = |n: f32| vec2(sheet.left() + 150., 170. + 50. * n);
    w.press(line(1.));
    w.wait().await;
    w.save("am-97-played-picked");
    assert!(song(&w) == now && w.desk().v.studio.line_is(1), "one click only picks");
    w.press(vec2(sheet.left() + 37., line(1.).y));
    w.wait().await;
    assert_ne!(song(&w), now, "the cover does not play");
    w.click("Queue");
    w.wait().await;
    assert_eq!(w.desk().v.queue_tab, 0);
    w.save("am-97-queue-again");
}
/// The newest record of an artist and the top songs next to it. A swipe ends at the start of a column, up
/// and down moves only the page, and the mouse drags nothing. With room for one column only the record is
/// the first of them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_artist_swipes() {
    let route = Route::item("ym:artist:juno");
    // The songs from the left to the right, and the start of the page.
    let songs = |w: &Walk| {
        let mut all: Vec<Rect> = w.host.ctx.access_nodes().iter().map(|n| n.rect).filter(|r| r.height() == 56. && r.width() > 200.).collect();
        all.sort_by(|a, b| a.left().total_cmp(&b.left()));
        all
    };
    for (size, tag, beside) in [((1870, 1100), "large", true), ((1496, 939), "wide", true), ((1000, 760), "one", false)] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(route.clone()).await;
        let Some(Page::Artist(mut p)) = w.desk().pages.get(&route).map(|p| (**p).clone()) else { panic!("an artist") };
        p.top_tracks = p.top_tracks.iter().cycle().take(20).cloned().collect();
        w.desk().pages.insert(route.clone(), Arc::new(Page::Artist(p)));
        if !beside {
            w.desk().flip(Pane::Queue)
        }
        w.wait().await;
        // They are below the records.
        let newest = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| n.rect.height() == 160. && n.rect.width() > 200.).map(|n| n.rect.top());
        w.at(vec2(500., 400.));
        for _ in 0..3 {
            let by = newest(&w).map_or(300., |y| y - 450.);
            w.events(&[E::Scroll(vec2(0., -by))]);
            w.wait().await;
        }
        w.save(&format!("am-96-{tag}-0"));
        let first = |w: &Walk| songs(w).first().map(|r| r.left());
        let start = first(&w);
        let spot = if beside { songs(&w)[0].center() + vec2(40., 0.) } else { vec2(500., 520.) };
        let playing = w.desk().audio.now_playing.clone().expect("a song").uri;
        let same = |w: &Walk| match (first(w), start) {
            (Some(a), Some(b)) => (a - b).abs() < 1.,
            (a, b) => a.is_some() == b.is_some(),
        };
        w.at(spot);
        // Up and down with a bit to the side.
        for _ in 0..6 {
            w.events(&[E::Scroll(vec2(-4., -9.))])
        }
        w.wait().await;
        assert!(same(&w), "{tag}: it goes sideways too");
        for _ in 0..6 {
            w.events(&[E::Scroll(vec2(4., 9.))])
        }
        w.wait().await;
        // The mouse.
        w.events(&[E::PointerDown]);
        for n in 1..8 {
            w.at(spot - vec2(20. * n as f32, 0.))
        }
        w.events(&[E::PointerUp]);
        w.wait().await;
        assert!(same(&w), "{tag}: the mouse drags it");
        assert!(w.desk().route == route && w.desk().audio.now_playing.clone().expect("a song").uri == playing, "{tag}: a drag is a click");
        // A swipe that ends somewhere in a column.
        w.at(spot);
        for n in 0..10 {
            w.events(&[E::Scroll(vec2(-16., 1.))]);
            if n % 3 == 0 {
                w.save(&format!("am-96-{tag}-1-swipe-{n}"))
            }
        }
        w.frames(40);
        w.wait().await;
        w.save(&format!("am-96-{tag}-2-settled"));
        let left = if beside { start.expect("songs") } else { 235. };
        let at = |w: &Walk, left: f32| songs(w).iter().any(|r| (r.left() - left).abs() < 1.);
        assert!(at(&w, left), "{tag}: no column at {left}: {:?}", songs(&w));
        // Back to the start, where one can open the record.
        for _ in 0..10 {
            w.events(&[E::Scroll(vec2(18., 1.))])
        }
        w.frames(40);
        w.wait().await;
        w.save(&format!("am-96-{tag}-3-back"));
        assert!(same(&w), "{tag}: not back");
        // The sheet comes and goes, with the songs one column further.
        for _ in 0..10 {
            w.events(&[E::Scroll(vec2(-16., 1.))])
        }
        w.frames(40);
        for way in ["a", "b"] {
            w.desk().flip(Pane::Queue);
            for n in 0..24 {
                w.frames(1);
                if n % 4 == 0 {
                    w.save(&format!("am-96-{tag}-4-{way}-{n:02}"))
                }
            }
            w.wait().await;
            w.save(&format!("am-96-{tag}-5-{way}"));
        }
        // With room for both the first songs were next to the record, so that is where it begins again.
        assert!(at(&w, left) || !beside && same(&w), "{tag}: not in place after the sheet: {:?}", songs(&w));
        // The record is clicked at the start.
        for _ in 0..14 {
            w.events(&[E::Scroll(vec2(30., 0.))])
        }
        w.frames(40);
        w.wait().await;
        w.press(vec2(235. + 200., spot.y));
        w.wait().await;
        assert!(w.desk().route != route, "{tag}: the record does not open");
    }
}
/// On every width of the window, with the sheet and without it, each button at the top of a page, of the
/// page itself and of the player is there or in the menu next to it, and none lies on another.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_tools_stay() {
    let pages = [
        ("liked", Route::item(LIKED), "Find in playlist", &["Sort", "Shuffle", "Download", "More options", "Mix"][..]),
        ("list", list("m_road"), "Find in playlist", &["Sort", "Shuffle", "Mix"]),
        ("rain", list("m_rain"), "Find in playlist", &["Sort", "Shuffle", "Mix"]),
        ("album", Route::item("ym:album:ferry"), "Find in album", &["Shuffle"]),
        ("albums", studio::Place::Albums.route(), "Find in albums", &["Sort"]),
        ("artists", studio::Place::Artists.route(), "Find in artists", &[]),
        ("search", Route::Search("ода".into()), "Search", &[]),
    ];
    for wide in [712, 760, 940, 1072, 1496] {
        let mut w = Walk::playing((wide, 760)).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        for (name, route, field, buttons) in &pages {
            w.go(route.clone()).await;
            for forward in [false, true] {
                if forward {
                    w.go(Route::home()).await;
                    w.desk().history_back();
                    w.wait().await
                }
                for sheet in [false, true] {
                    if sheet {
                        w.desk().flip(Pane::Queue);
                        for n in 0..24 {
                            w.frames(1);
                            if [1072, 940].contains(&wide) && *name == "list" && !forward && n % 3 == 0 {
                                w.save(&format!("tools-{name}-{wide}-move-{n:02}"))
                            }
                        }
                        w.wait().await
                    }
                    let tag = format!("{name}-{wide}{}{}", if sheet { "-sheet" } else { "" }, if forward { "-forward" } else { "" });
                    w.save(&format!("tools-{tag}"));
                    let free = wide as f32 - if sheet { 276. } else { 0. };
                    let line: Vec<(String, Rect)> = w.host.ctx.access_nodes().iter().filter(|n| (n.rect.center().y - 26.).abs() < 4. && n.rect.left() > 200. && n.rect.right() < free && n.rect.height() > 25. && n.rect.width() < 445.).map(|n| (n.label.clone(), n.rect)).collect();
                    let there = |label: &str| line.iter().find(|n| n.0 == label);
                    let f = there(field).unwrap_or_else(|| panic!("{tag}: no {field:?} among {line:?}")).1;
                    println!("{tag}: the field is {} wide", f.width());
                    assert!(*name == "search" || [36., 214.].contains(&f.width().round()), "{tag}: neither the field nor its symbol, {}", f.width());
                    assert!(there("Back").is_some(), "{tag}: no way back, {line:?}");
                    for (i, a) in line.iter().enumerate() {
                        for b in &line[i + 1..] {
                            assert!(a.1.right() <= b.1.left() + 3. || b.1.right() <= a.1.left() + 3., "{tag}: {a:?} is on {b:?}")
                        }
                    }
                    let all = w.host.ctx.access_nodes();
                    for b in *buttons {
                        let seen = all.iter().find(|n| n.label == *b && n.rect.right() <= wide as f32 && n.rect.top() < 400.);
                        assert!(seen.is_some(), "{tag}: no {b:?}")
                    }
                    if sheet {
                        w.desk().flip(Pane::Queue);
                        w.wait().await
                    }
                }
            }
        }
    }
}
/// The field to find something opens from its symbol and closes again, and what a narrow player has no room for
/// is in its menu.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_tools_open() {
    // Where only its symbol is there, a click opens the field with the keyboard in it, over the buttons next
    // to it. They are back when it is empty again.
    let mut w = Walk::playing((760, 760)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(list("m_road")).await;
    w.desk().flip(Pane::Queue);
    w.wait().await;
    let lines = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Cabin 412").count();
    assert!(lines(&w) > 0);
    w.click("Find in playlist");
    w.strip("tools-opens", rect(200., 0., 290., 56.), 24, 3);
    w.wait().await;
    w.text("zzz");
    w.wait().await;
    w.save("tools-open");
    assert_eq!(w.desk().v.studio.find, "zzz");
    assert!(w.find("Sort").is_none() && lines(&w) == 0, "the field lies over the others, and finds");
    w.click("Clear text");
    w.wait().await;
    assert!(w.find("Sort").is_none(), "it is still there to type in");
    w.tap(Key::Escape);
    w.wait().await;
    w.save("tools-closed");
    assert!(w.find("Sort").is_some() && w.find("Share").is_some() && w.find("Find in playlist").is_some());
    // With more room the buttons next to it move over.
    let mut w = Walk::playing((1000, 760)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.desk().flip(Pane::Queue);
    w.wait().await;
    w.go(Route::item(LIKED)).await;
    w.save("tools-pushes-a");
    let was = w.top("Sort").x;
    w.click("Find in playlist");
    w.strip("tools-pushes", rect(200., 0., 290., 56.), 24, 3);
    w.wait().await;
    w.save("tools-pushes-b");
    assert!(w.top("Sort").x < was - 60.);
    w.tap(Key::Escape);
    w.wait().await;
    assert!((w.top("Sort").x - was).abs() < 0.6);
    w.desk().flip(Pane::Queue);
    w.wait().await;
    // The menu of the player has what is not in it.
    let mut w = Walk::playing((940, 760)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().flip(Pane::Queue);
    w.wait().await;
    let low = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Shuffle" && n.rect.top() > 600.).count();
    assert_eq!(low(&w), 0);
    w.click("More controls");
    w.wait().await;
    w.save("tools-controls");
    let was = w.desk().audio.shuffle;
    w.click("Shuffle");
    w.wait().await;
    assert_ne!(w.desk().audio.shuffle, was)
}
/// The button goes from shuffle to Smart Shuffle and off again, and what that brings has a mark.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn smart_shuffle() {
    for (skin, name) in Skin::ALL {
        let mut w = Walk::playing((1340, 844)).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.desk().flip(Pane::Queue);
        w.go(Route::home()).await;
        for (label, now) in [("Shuffle", (true, false)), ("Shuffle", (true, true)), ("Smart Shuffle", (false, false)), ("Shuffle", (true, false)), ("Shuffle", (true, true))] {
            w.click(label);
            w.wait().await;
            assert_eq!((w.desk().audio.shuffle, w.desk().audio.smart_shuffle), now, "{name}");
        }
        // Who does not want it has two steps again.
        w.go(Route::Settings).await;
        w.scroll_to("Auto-advance", 420.).await;
        w.save(&format!("smart-shuffle-setting-{}", name.replace(' ', "-").to_lowercase()));
        // The button of the player has the same name.
        let switch = w.top("Smart Shuffle");
        w.press(switch);
        w.wait().await;
        assert!(w.desk().extra.no_smart_shuffle && w.desk().audio.shuffle && !w.desk().audio.smart_shuffle, "{name}");
        for on in [false, true, false] {
            w.desk().toggle_shuffle_active();
            w.wait().await;
            assert_eq!((w.desk().audio.shuffle, w.desk().audio.smart_shuffle), (on, false), "{name}");
        }
        w.desk().extra.no_smart_shuffle = false;
        for _ in 0..2 {
            w.desk().toggle_shuffle_active();
            w.wait().await;
        }
        w.go(Route::home()).await;
        // There is no network that would bring any.
        let mut audio = (*w.desk().audio).clone();
        let playing = audio.now_playing.iter().map(|t| t.uri.clone());
        audio.suggested = Arc::new(playing.chain(audio.upcoming.iter().skip(1).step_by(4).map(|u| u.track.uri.clone())).collect());
        w.desk().audio = Arc::new(audio);
        w.host.step(&mut Still(&mut w.app), 1. / 60., &[]);
        w.save(&format!("smart-shuffle-{}", name.replace(' ', "-").to_lowercase()));
    }
}
/// All songs play equally loud unless the listener wants them as they were made.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn equally_loud() {
    for (skin, name) in Skin::ALL {
        let mut w = Walk::playing((1340, 844)).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(Route::Settings).await;
        w.scroll_to("Normalize volume", 300.).await;
        w.save(&format!("equally-loud-{}", name.replace(' ', "-").to_lowercase()));
        assert_eq!(w.desk().extra.normalized(), Some(VolumeLevel::Normal));
        for (label, now) in [("Quiet", Some(VolumeLevel::Quiet)), ("Loud", Some(VolumeLevel::Loud)), ("Normalize volume", None)] {
            w.click(label);
            w.wait().await;
            assert_eq!(w.desk().extra.normalized(), now, "{name}");
        }
        assert!(w.find("Volume level").is_none() && w.find("Quiet").is_none());
        w.click("Normalize volume");
        w.wait().await;
        assert_eq!(w.desk().extra.normalized(), Some(VolumeLevel::Loud), "it comes back as it was");
    }
}
/// Entries of the sidebar are hidden with the right button, and come back from the plus of their part, which
/// is not there while nothing is hidden.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_side_hides() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(Route::home()).await;
    let spot = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.right() < 200. && n.rect.height() == 32.).map(|n| n.rect.center());
    assert!(w.node("Hidden").is_none(), "a plus with nothing hidden");
    // One from the very top, one of the library, a playlist and an artist.
    for (n, name) in ["Waves", "Albums", "All playlists", "Kitchen radio", "Night Ferry"].into_iter().enumerate() {
        let at = spot(&w, name).unwrap_or_else(|| panic!("no entry {name}"));
        w.at(at);
        w.events(&[E::SecondaryDown]);
        w.wait().await;
        w.save(&format!("side-hides-{n}-menu"));
        w.click("Hide");
        w.wait().await;
        assert!(spot(&w, name).is_none(), "{name} is still there");
    }
    w.save("side-hides-5-hidden");
    let saved = serde_json::to_string(&w.desk().extra).expect("settings");
    w.desk().extra = serde_json::from_str(&saved).expect("settings");
    assert_eq!(w.desk().extra.side_hidden.len(), 5);
    // Both of the upper parts are behind the plus of the library.
    let plus = |w: &Walk| {
        let mut all: Vec<Vec2> = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Hidden").map(|n| n.rect.center()).collect();
        all.sort_by(|a, b| a.y.total_cmp(&b.y));
        all
    };
    for name in ["Albums", "Waves"] {
        assert_eq!(plus(&w).len(), 2);
        let at = plus(&w)[0];
        w.press(at);
        w.wait().await;
        w.save(&format!("side-hides-6-plus-{name}"));
        w.click(name);
        w.wait().await;
        assert!(spot(&w, name).is_some(), "{name} did not come back");
    }
    for name in ["Kitchen radio", "All playlists"] {
        w.click("Create playlist");
        w.wait().await;
        w.save("side-hides-7-lists");
        assert!(w.node("New playlist").is_some());
        w.click(name);
        w.wait().await;
        assert!(spot(&w, name).is_some(), "{name} did not come back");
    }
    // Now only the plus of the artists is left.
    assert_eq!(plus(&w).len(), 1);
    w.click("Hidden");
    w.wait().await;
    w.click("Night Ferry");
    w.wait().await;
    assert!(spot(&w, "Night Ferry").is_some() && w.node("Hidden").is_none());
    assert!(w.desk().extra.side_hidden.is_empty() && w.desk().route == Route::home());
}
/// On Home the sheet lies over the shelves. Their last card can be pulled out from below it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_shelves_end() {
    for (size, tag) in [((1496, 939), "wide"), ((1000, 939), "small")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(Route::home()).await;
        w.click("Queue");
        w.wait().await;
        let sheet = w.desk().v.floating[1].left();
        // The right edge of the last card in the line at this height.
        let last = |w: &Walk, y: f32| {
            let cards = w.host.ctx.access_nodes().iter().map(|n| n.rect).filter(|r| r.width() > 120. && r.width() < 320. && r.height() > r.width() && r.left() > 200. && r.top() < y && r.bottom() > y);
            cards.map(|r| r.right()).fold(0., f32::max)
        };
        for (n, y) in [420., 740.].into_iter().enumerate() {
            w.at(vec2(400., y));
            for _ in 0..12 {
                w.events(&[E::Scroll(vec2(-400., 0.))])
            }
            w.wait().await;
            w.save(&format!("shelves-end-{tag}-{n}"));
            let right = last(&w, y);
            assert!(right > 0. && right < sheet, "{tag}: the last card ends at {right}, the sheet begins at {sheet}");
        }
        // Without the sheet the shelves end at the edge of the page again.
        w.desk().flip(Pane::Queue);
        w.wait().await;
        w.save(&format!("shelves-end-{tag}-shut"));
        let right = last(&w, 420.);
        assert!((right - (size.0 as f32 - 35.)).abs() < 2., "{tag}: {right}");
    }
}
/// The entries of the sidebar are dragged into another order, which stays. A drag that is shorter than an
/// entry is tall changes nothing.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_side_order() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(Route::home()).await;
    let spot = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.right() < 200. && n.rect.height() == 32.).unwrap_or_else(|| panic!("no entry {name}")).rect.center();
    let order = |w: &Walk, names: &[&str]| {
        let mut all: Vec<(f32, String)> = names.iter().map(|n| (spot(w, n).y, n.to_string())).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|a| a.1).collect::<Vec<_>>()
    };
    let mine = ["Liked Songs", "Recently added", "Artists", "Albums"];
    assert_eq!(order(&w, &mine), mine, "the songs one likes are on top");
    w.save("am-99-0");
    let drag = |w: &mut Walk, from: Vec2, by: f32, shot: &str| {
        w.at(from);
        w.events(&[E::PointerDown]);
        for n in 1..=12 {
            w.at(from + vec2(0., by * n as f32 / 12.))
        }
        w.save(&format!("am-99-{shot}-carried"));
        w.events(&[E::PointerUp]);
        w.frames(4);
        w.save(&format!("am-99-{shot}-lands"));
    };
    let from = spot(&w, "Liked Songs");
    let here = w.desk().route.clone();
    drag(&mut w, from, 30., "short");
    w.wait().await;
    assert!(order(&w, &mine) == mine && w.desk().extra.side_order.is_empty(), "moved by a short drag");
    let from = spot(&w, "Liked Songs");
    drag(&mut w, from, 34., "one");
    w.wait().await;
    assert_eq!(order(&w, &mine), ["Recently added", "Liked Songs", "Artists", "Albums"], "one place");
    let from = spot(&w, "Liked Songs");
    drag(&mut w, from, -40., "back");
    w.wait().await;
    assert_eq!(order(&w, &mine), mine);
    let from = spot(&w, "Albums");
    drag(&mut w, from, -80., "library");
    w.wait().await;
    let wanted = ["Liked Songs", "Albums", "Recently added", "Artists"];
    assert_eq!(order(&w, &mine), wanted);
    assert!(w.desk().route == here, "it opened a page");
    // The playlists too, and it is as before after a page was opened and the settings were read again.
    let lists = ["Rain on the window", "Kitchen radio", "Past midnight"];
    let before = order(&w, &lists);
    let from = spot(&w, &before[0]);
    drag(&mut w, from, 90., "lists");
    w.wait().await;
    let after = order(&w, &lists);
    assert_ne!(after, before);
    let saved = serde_json::to_string(&w.desk().extra).expect("settings");
    w.desk().extra = serde_json::from_str(&saved).expect("settings");
    w.click("Albums");
    w.wait().await;
    assert!(w.desk().route != here, "a click opens a page again");
    assert!(order(&w, &mine) == wanted && order(&w, &lists) == after);
    w.save("am-99-end");
}
/// A song of the queue that is dragged stays where it is let go, whatever the pointer does next.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_queue_drag() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(Route::home()).await;
    w.click("Queue");
    w.wait().await;
    let sheet = w.desk().v.floating[1];
    let at = |n: f32| vec2(sheet.left() + 120., 296. + 50. * n);
    let order = |w: &Walk| w.desk_ref().audio.upcoming.iter().map(|i| i.track.title.clone()).collect::<Vec<_>>();
    let mut wanted = order(&w);
    w.save("am-98-0-rest");
    w.at(at(0.));
    w.events(&[E::PointerDown]);
    for n in 1..=20 {
        w.at(at(n as f32 * 0.12));
        tokio::time::sleep(Duration::from_millis(4)).await;
    }
    w.save("am-98-1-carried");
    w.events(&[E::PointerUp]);
    let song = wanted.remove(0);
    wanted.insert(2, song);
    for n in 0..36 {
        // Up and to the side again, without a button.
        w.at(at(2.4 - n as f32 / 12.) - vec2(n as f32 * 4., 0.));
        tokio::time::sleep(Duration::from_millis(4)).await;
        if n < 12 || n % 4 == 0 {
            w.save(&format!("am-98-2-moved-{n:02}"))
        }
    }
    w.wait().await;
    assert_eq!(order(&w), wanted);
    // Another one is dragged before the first has landed.
    let drag = |w: &mut Walk, from: f32| {
        w.at(at(from));
        w.events(&[E::PointerDown]);
        for n in 1..=8 {
            w.at(at(from + n as f32 * 0.16))
        }
    };
    drag(&mut w, 0.);
    w.events(&[E::PointerUp]);
    w.at(at(3.));
    w.events(&[E::PointerDown]);
    for n in 0..12 {
        w.at(at(3. - n as f32 * 0.28));
        w.save(&format!("am-98-3-second-{n:02}"))
    }
    w.events(&[E::PointerUp]);
    w.wait().await;
    w.save("am-98-4-end");
    let before = wanted.clone();
    assert_ne!(order(&w), before, "both were moved");
    // Put back where it was, it is neither played nor picked.
    let (song, before) = (w.desk().audio.now_playing.clone().expect("a song").uri, order(&w));
    w.at(at(1.));
    w.events(&[E::PointerDown]);
    for y in [0.1, 0.3, 0.2, 0.] {
        w.at(at(1. + y) - vec2(20., 0.))
    }
    w.events(&[E::PointerUp]);
    w.wait().await;
    assert!(order(&w) == before && w.desk().audio.now_playing.clone().expect("a song").uri == song && w.desk().v.studio.line.is_none());
}
/// What the pointer does in the bars: the line of the player grows, the field of the search shows what
/// was searched only when it is clicked, and the parts of the sidebar fold.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_bars() {
    let mut w = Walk::playing((1496, 939)).await;
    w.host.ctx.theme.scroll_bars = true;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.wait().await;
    w.save("am-82-line");
    let line = w.host.ctx.access_nodes().iter().find(|n| n.label == "Seek").expect("the seek line").rect;
    w.at(line.center());
    for n in 0..6 {
        w.frames(2);
        w.save(&format!("am-82-line-grows-{n}"));
    }
    w.wait().await;
    w.save("am-82-line-grown");
    // On a plain page the song is still seen a little behind the time.
    w.go(Route::Search(String::new())).await;
    for (tag, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        w.desk().extra.appearance = look;
        w.at(line.center());
        w.wait().await;
        w.save(&format!("am-82-line-plain-{tag}"));
    }
    w.desk().extra.appearance = Appearance::Dark;
    w.go(Route::home()).await;
    w.at(Vec2::ZERO);
    w.wait().await;
    assert!(w.find("Expand player").is_some(), "the song comes back");

    // The one in the sidebar, not the field above the page.
    let row = w.host.ctx.access_nodes().iter().find(|n| n.label == "Search" && n.rect.right() < 200.).expect("the search in the sidebar").rect;
    w.press(row.center());
    w.wait().await;
    assert!(!w.desk().v.search_history_open, "the recent searches wait for a click");
    w.save("am-82-search");
    let field = w.desk().v.search_rect.center();
    w.press(field);
    w.wait().await;
    assert!(w.desk().v.search_history_open, "a click into the field shows them");

    w.go(Route::home()).await;
    let fold = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| n.label == "Playlists" && n.rect.left() < 200.).expect("the title of the playlists").rect.center();
    let at = fold(&w);
    w.press(at);
    w.wait().await;
    assert!(w.find("All playlists").is_none(), "folded");
    w.save("am-82-folded");
    let at = fold(&w);
    w.press(at);
    w.wait().await;
    assert!(w.find("All playlists").is_some(), "open again");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn classic_sidebar() {
    // Pixels and points of a maximized window on a 2560 by 1440 screen.
    let mut w = Walk::scaled((2560, 1440), 1.112).await;
    w.host.ctx.theme.scroll_bars = true;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.play("water", 1, 74_000, true).await;
    w.go(list("m_road")).await;
    w.desk().v.pane = Pane::Details;
    w.wait().await;
    w.save("sb-1-song");
    assert!(w.find("Share").is_none(), "the buttons wait for the pointer");
    let art = w.node("Show album art").or(w.node("About the artist")).expect("the artist").rect.center();
    w.at(art);
    w.frames(40);
    w.save("sb-2-song-hover");
    for name in ["Share", "Song options", "Hide Now Playing view", "Open queue"] {
        assert!(w.find(name).is_some(), "{name} is missing");
    }
    w.events(&[E::Scroll(vec2(0., -2000.))]);
    w.wait().await;
    w.save("sb-3-song-end");
    // The panel fades from one view to the next.
    w.click("Open queue");
    w.frames(5);
    w.save("sb-4-switch");
    w.wait().await;
    w.save("sb-5-queue");
    let row = w.desk().audio.upcoming[1].track.title.clone();
    let row = w.find(&row).map(|p| vec2(2100., p.y)).unwrap_or(vec2(2100., 420.));
    w.at(row);
    w.frames(40);
    w.save("sb-6-queue-hover");
    w.click("Recently played");
    w.wait().await;
    w.save("sb-7-played");
    // Songs that played are made up. A pause does not list one again.
    for (song, playing) in [(0, true), (1, false), (1, true), (1, true), (0, true)] {
        let now_playing = Some(w.desk().audio.upcoming[song].track.clone());
        let before = w.desk().audio.clone();
        w.desk().audio = Arc::new(PlayerState { now_playing, playing, paused: false, ..(*before).clone() });
        w.desk().remember_played();
        w.desk().audio = before;
    }
    let titles: Vec<_> = w.desk().extra.played.iter().map(|p| p.title.clone()).collect();
    let next: Vec<_> = w.desk().audio.upcoming.iter().map(|u| u.track.title.clone()).collect();
    assert_eq!(titles[..3], [&*next[0], &*next[1], &*next[0]]);
    w.wait().await;
    w.save("sb-7-played-here");
    // Lyrics take the place of the page, and the panel closes at once.
    w.desk().v.pane = Pane::Lyrics;
    w.frames(2);
    assert!(w.find("Recently played").is_none() && w.find("Show Now Playing view").is_some());
    w.wait().await;
    w.save("sb-9-lyrics");
}
/// Lyrics with held and quick words, a pause, and lines that not everybody can read.
fn sung_page() -> Page {
    let line = |start_ms: u64, words: &str, cues: &[(usize, u64, u64)]| lyrics::LyricLine {
        start_ms,
        words: words.into(),
        syllables: cues.iter().map(|&(start, from, until)| lyrics::Syllable { start, start_ms: from, end_ms: Some(until) }).collect(),
        ..Default::default()
    };
    let lines = vec![
        line(6_000, "Every lamp along the harbour", &[(0, 6_000, 6_300), (6, 6_300, 7_500), (11, 7_600, 7_900), (17, 7_900, 8_050), (21, 8_050, 9_200)]),
        line(10_000, "春が来た　山に来た", &[(0, 10_000, 10_800), (3, 10_800, 11_000), (6, 11_000, 11_400), (9, 11_400, 12_000), (15, 12_600, 13_200), (18, 13_200, 13_400), (21, 13_400, 13_800), (24, 13_800, 14_600)]),
        line(15_000, "東京の大きい空を見上げて、もう一度だけ歌いたいと思った夜のこと", &[]),
        line(21_000, "꽃피는 산골", &[(0, 21_000, 21_600), (10, 21_700, 22_800)]),
        line(32_000, "And start again from two", &[]),
    ];
    Page::Lyrics(lyrics::Lyrics { sync_type: "SYLLABLE_SYNCED".into(), lines, provider_display_name: Some("CielMusic fixtures".into()), ..Default::default() })
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn lyrics_are_sung() {
    for (skin, tag) in [(Skin::Classic, "flat"), (Skin::Glass, "glass")] {
        let mut w = Walk::scaled((1700, 1060), 1.25).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.play("water", 1, 0, true).await;
        let uri = w.desk().audio.now_playing.as_ref().unwrap().uri.clone();
        w.desk().pages.insert(Route::Lyrics(uri.clone()), Arc::new(sung_page()));
        w.desk().extra.lyric_mode = LyricMode::Fill;
        (w.desk().extra.no_furigana, w.desk().extra.lyric_latin) = (false, false);
        w.desk().v.pane = if skin == Skin::Classic { Pane::Lyrics } else { Pane::None };
        w.desk().v.expanded = skin == Skin::Glass;
        w.desk().v.stage.mode = 1;
        w.wait().await;
        w.wait().await;
        let read = w.desk().v.readings[&uri].clone().expect("readings");
        assert_eq!(read[1].ruby.len(), 4);
        w.desk().player.seek_ms(12_900);
        w.wait().await;
        w.save(&format!("ly-{tag}-0-furigana"));
        w.click("Romanization");
        assert!(w.desk().extra.lyric_latin && !w.desk().extra.no_furigana);
        for (n, ms) in [2_500, 6_900, 8_600, 10_500, 12_900, 17_600, 22_100, 26_500, 33_000].into_iter().enumerate() {
            w.desk().player.seek_ms(ms);
            w.wait().await;
            w.save(&format!("ly-{tag}-{}-{ms}", n + 1));
        }
        w.click("Furigana");
        w.click("Romanization");
        w.wait().await;
        assert!(!w.desk().extra.lyric_latin && w.desk().extra.no_furigana);
        w.save(&format!("ly-{tag}-10-words-only"));
        w.desk().extra.no_furigana = false
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn classic_version_at_every_size() {
    let titles: HashSet<String> = fixture::all_tracks().into_iter().map(|t| t.title).collect();
    // The title bar of macOS leaves no room for a song in the smallest window.
    for (size, tag, rows) in [(SMALL, "small", !cfg!(target_os = "macos") as usize), ((1000, 640), "medium", 2), (WIDE, "wide", 7), ((2560, 1400), "huge", 14)] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.wait().await;
        w.save(&format!("sp-30-{tag}-home"));
        w.go(list("m_late")).await;
        w.save(&format!("sp-31-{tag}-playlist"));
        let seen = w.seen(&titles, f32::MAX);
        assert!(seen >= rows, "{tag}: {seen} tracks are in view, {rows} have to be");
        w.at(Vec2::ZERO);
        w.desk().v.pane = Pane::Details;
        w.wait().await;
        w.save(&format!("sp-32-{tag}-now-playing"));
        // The buttons in the head of the page stand next to one another, not on top of each other.
        let nodes: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable()).map(|n| (n.label.clone(), n.rect)).collect();
        let first = nodes.iter().filter(|n| n.0 == "Shuffle").map(|n| n.1).min_by(|a, b| a.top().total_cmp(&b.top())).expect("a button to shuffle");
        let line: Vec<_> = nodes.iter().filter(|(_, r)| (first.left()..first.left() + 400.).contains(&r.left()) && (first.top()..first.bottom()).contains(&r.center().y) && r.height() < 60.).collect();
        for (n, a) in line.iter().enumerate() {
            for b in &line[n + 1..] {
                assert!(a.1.right() <= b.1.left() + 1. || b.1.right() <= a.1.left() + 1., "{tag}: {a:?} and {b:?}");
            }
        }
        w.desk().v.pane = Pane::Lyrics;
        w.wait().await;
        w.save(&format!("sp-33-{tag}-lyrics"));
        w.desk().v.pane = Pane::None;
        w.go(Route::Settings).await;
        w.save(&format!("sp-34-{tag}-settings"));
        w.desk().expand_player();
        w.wait().await;
        w.save(&format!("sp-35-{tag}-stage"));
        w.tap(Key::Char('l'));
        w.wait().await;
        w.save(&format!("sp-36-{tag}-stage-lyrics"));
        let screen = w.host.ctx.screen;
        let outside: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && !screen.expand(1.).contains(n.rect.max) && n.rect.top() < screen.bottom() && n.rect.right() > screen.right() + 1.).map(|n| n.label.clone()).collect();
        assert!(outside.is_empty(), "{tag}: {outside:?} are cut off");
    }
}
/// The page keeps its smallest width next to a wide library and the open panel.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_page_keeps_its_width_between_two_panels() {
    for width in [1140, 1200, 1340] {
        let mut w = Walk::playing((width, 844)).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.desk().extra.library_width = 700.;
        w.desk().v.library_open = true;
        w.desk().v.pane = Pane::Details;
        w.wait().await;
        let library = w.desk().v.library_edge;
        let panel = w.node("Panel width").expect("the edge of the panel").rect;
        w.save(&format!("np-9-{width}-between"));
        assert!(!w.desk().v.rail && library.left() >= 279.);
        assert!((panel.left() - library.right() - shell::PAGE_MIN).abs() < 1.5, "{width}: {library:?} {panel:?}");
    }
}

/// In Liquid Glass a cover rises a little below the pointer, and its page opens from there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn covers_rise() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(Route::home()).await;
    let (page, player) = (w.page(), w.desk().v.floating[0].top());
    let card = |n: &&Node| (n.rect.height() - n.rect.width() - 46.).abs() < 1. && n.rect.left() >= page.left() && n.rect.right() <= page.right() && n.rect.bottom() < player;
    let b = w.host.ctx.access_nodes().iter().find(card).expect("a card on the page").rect;
    let play = |w: &Walk| w.host.ctx.access_nodes().iter().find(|n| n.label == "Play" && b.contains(n.rect.center())).expect("its button").rect.top();
    w.at(Vec2::ZERO);
    w.wait().await;
    let rest = play(&w);
    w.save("94-cover-rests");
    w.at(b.min + vec2(30., 30.));
    w.strip("94-cover-rises", b.expand(12.), 16, 2);
    w.wait().await;
    w.save("94-cover-risen");
    assert!((rest - play(&w) - 4.).abs() < 0.1, "{rest} {}", play(&w));
    w.press(b.min + vec2(30., 30.));
    let from = w.desk().v.cover_morph.as_ref().expect("it opens from the card").from;
    assert!((b.top() - from.top() - 4.).abs() < 0.1, "{b:?} {from:?}");
    // Who wants less movement has none.
    w.go(Route::home()).await;
    w.desk().extra.reduce = true;
    w.at(b.min + vec2(32., 30.));
    w.frames(30);
    assert!((rest - play(&w)).abs() < 0.1);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn search_answers_twice() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    w.desk().extra.local_recent = vec![recent_item_from_track(&fixture::all_tracks()[0])];
    w.click("Search");
    w.wait().await;
    assert!(w.desk().v.search_history_open);
    w.save("40-recent-searches");
    // Typing searches Yandex a moment later, and leaves the library as it is.
    let shelf = w.shelf();
    w.text("ve");
    w.frames(4);
    assert!(!w.desk().v.search_history_open, "a query replaces the recent searches");
    assert_eq!(w.uri(), "ym:playlist:m_rain");
    w.text("ra");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("vera".into()));
    assert_eq!(w.shelf(), shelf);
    w.save("41-typed");
    // What is opened from the library ends the search.
    let p = w.host.ctx.access_nodes().iter().find(|n| n.label == shelf[1] && n.rect.left() < 320.).expect("an entry of the library").rect.center();
    w.press(p);
    w.wait().await;
    assert!(w.desk().v.query.is_empty() && !matches!(w.desk().route, Route::Search(_)));
    w.go(Route::item("ym:artist:vera")).await;
    // Ctrl+K keeps the page until something is typed, and Esc on the results returns to it.
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert_eq!(w.uri(), "ym:artist:vera");
    w.text("ода");
    w.wait().await;
    w.click("Tracks");
    w.wait().await;
    w.save("42-only-songs");
    assert!(w.find("Artists").is_some_and(|p| p.x > 320.), "found kinds stay in reach");
    w.click("All");
    w.key(Key::Char('k'), true, false);
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(w.uri(), "ym:artist:vera");
    // A pasted link opens at once.
    w.click("Search");
    w.text("https://music.yandex.ru/album/oda?utm=x");
    w.wait().await;
    assert_eq!(w.uri(), "ym:album:oda");
    assert!(w.desk().v.query.is_empty() && !w.desk().v.searching);
    // The field is there in the smallest window too.
    let mut w = Walk::playing(SMALL).await;
    w.key(Key::Char('k'), true, false);
    w.text("ода");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("ода".into()), "the field keeps the focus while results change");
    w.save("43-small-search");
    // Esc returns to the page, and then closes other things again.
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!matches!(w.desk().route, Route::Search(_)) && !w.desk().v.searching);
    w.tap(Key::Char('q'));
    w.wait().await;
    w.tap(Key::Escape);
    assert!(w.desk().v.pane == Pane::None, "Esc closes the queue after a search");
    // The shortcut leaves the big player, which hides the field.
    w.go(Route::Search("vera".into())).await;
    w.desk().expand_player();
    w.wait().await;
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert!(!w.desk().v.expanded && w.desk().v.searching);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_keyboard_stays_in_an_open_menu() {
    let mut w = Walk::playing(SMALL).await;
    w.go(list("m_rain")).await;
    let from = w.node("Next").expect("a player").id;
    w.host.ctx.focus_with_keys(from);
    w.frames(1);
    // More artists than fit, all of one name.
    let mut song = fixture::all_tracks()[0].clone();
    let artist = |n: usize| ArtistRef { uri: format!("ym:artist:{n}"), name: "Same Name".into(), ..Default::default() };
    song.artists = (0..30).map(artist).collect();
    song.artists.push(ArtistRef { uri: "ym:artist:vera".into(), name: "Same Name".into(), ..Default::default() });
    w.app.0.popup(&mut w.host.ctx, menus::Menu::track(song.clone(), None));
    w.wait().await;
    let mut seen = HashSet::new();
    for _ in 0..40 {
        w.tap(Key::Tab);
        let name = w.on();
        assert!(!["", "Next", "Previous", "Search"].contains(&name.as_str()), "Tab left the menu for {name:?}");
        seen.insert(name);
    }
    assert!(seen.contains("Go to artist") && seen.contains("Sleep timer"), "{seen:?}");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().v.menu.is_none() && w.host.ctx.key_focus() == Some(from), "back to {:?}", w.on());

    w.app.0.popup(&mut w.host.ctx, menus::Menu::track(song, None));
    w.wait().await;
    // The pointer often lies on the menu. It has a say only when it moves.
    let resting = w.find("Play next").expect("a menu");
    w.at(resting);
    for _ in 0..40 {
        if w.on() != "Go to artist" {
            w.tap(Key::Down);
        }
    }
    w.tap(Key::Enter);
    w.wait().await;
    w.save("57-artists");
    for n in 0..31 {
        w.tap(Key::Down);
        w.frames(20);
        assert_eq!(w.on(), "Same Name", "line {n}");
        let id = w.host.ctx.key_focus();
        let line = w.host.ctx.access_nodes().iter().find(|n| Some(n.id) == id).unwrap().rect;
        assert!(line.top() > 0. && line.bottom() < w.size.1 as f32, "line {n} is at {line:?}");
    }
    w.save("57-last-artist");
    w.tap(Key::Enter);
    w.wait().await;
    assert_eq!(w.uri(), "ym:artist:vera", "the line that was chosen, not the first of that name");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn recent_searches_without_a_mouse() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    let songs: Vec<_> = fixture::all_tracks()[..12].iter().map(recent_item_from_track).collect();
    w.desk().extra.local_recent = songs;
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    assert!(w.desk().v.search_history_open);
    let names: Vec<String> = w.desk().history_items().iter().map(|i| i.title.clone()).collect();
    for name in &names {
        w.tap(Key::Down);
        w.frames(20);
        assert_eq!(&w.on(), name);
    }
    w.save("44-recent-with-keys");
    for _ in &names {
        w.tap(Key::Up);
        w.frames(20);
    }
    assert!(w.desk().v.search_history_open && w.desk().v.searching, "back in the field");
    // Tab goes the same way, and past the button that removes one.
    w.tap(Key::Tab);
    assert_eq!(w.on(), names[0]);
    w.tap(Key::Tab);
    assert_eq!(w.on(), "Remove from recent searches");
    w.tap(Key::Enter);
    w.wait().await;
    assert!(w.desk().v.search_history_open && w.desk().v.searching);
    assert!(!w.desk().history_items().iter().any(|i| i.title == names[0]));
    w.tap(Key::Down);
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!w.desk().v.search_history_open);
    w.key(Key::Char('k'), true, false);
    w.wait().await;
    w.tap(Key::Down);
    w.tap(Key::Enter);
    w.wait().await;
    assert!(!w.desk().v.search_history_open && w.uri() != "ym:playlist:m_rain", "Enter opens it: {}", w.uri());
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_card_is_dragged_to_the_library() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "sp")] {
        for fold in [false, true] {
            let mut w = Walk::playing(NORMAL).await;
            w.app.0.set_skin(&mut w.host.ctx, skin);
            w.desk().extra.compact = fold;
            w.go(Route::home()).await;
            let card = w.find("Daily Mix 2").expect("a card");
            let has = |w: &mut Walk| w.desk().saved("ym:playlist:mix1");
            assert!(!has(&mut w));
            let go = |w: &mut Walk, from: Vec2, to: Vec2| {
                for n in 1..=16 {
                    w.at(from + (to - from) * (n as f32 / 16.));
                }
                w.frames(30);
            };
            // Let go of on the page, it does nothing, and it does not open either.
            w.at(card);
            w.events(&[E::PointerDown]);
            go(&mut w, card, card + vec2(90., 40.));
            w.save(&format!("67-card-{tag}-{fold}-drag"));
            w.events(&[E::PointerUp]);
            w.wait().await;
            assert!(!has(&mut w) && w.desk().route == Route::home(), "{tag}: {:?}", w.desk().route);
            // The row stays where it was: a drag moves the card and not what it lies in.
            assert_eq!(w.find("Daily Mix 2"), Some(card), "{tag}");
            let shelf = vec2(40., 420.);
            w.at(card);
            w.events(&[E::PointerDown]);
            go(&mut w, card, shelf);
            w.save(&format!("67-card-{tag}-{fold}-over"));
            w.events(&[E::PointerUp]);
            w.frames(6);
            w.save(&format!("67-card-{tag}-{fold}-dropped"));
            // The made-up server keeps nothing, so the list has it only for a moment.
            assert!(has(&mut w) && w.desk().route == Route::home(), "{tag}: it is in the library");
            w.wait().await;
            w.click("Daily Mix 3");
            w.wait().await;
            assert!(w.desk().route != Route::home(), "{tag}: a click still opens a card");
        }
    }
    css::set_skin(Skin::Glass);
}
/// What the other two themes can do with the panel on the right and with cards, in Music.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_sheet_resizes_and_cards_are_dragged() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.go(Route::item("ym:artist:juno")).await;
    assert!(w.find("Panel width").is_none(), "nothing to drag while it is closed");
    w.desk().v.pane = Pane::Queue;
    w.wait().await;
    let drag = |w: &mut Walk, dx: f32| {
        let p = w.find("Panel width").expect("an edge to drag");
        w.at(p);
        w.events(&[E::PointerDown]);
        for n in 1..=12 {
            w.at(p + vec2(dx * n as f32 / 12., 0.))
        }
        w.events(&[E::PointerUp]);
    };
    assert_eq!(w.desk().v.studio.sheet, 1496. - 276.);
    w.at(w.find("Panel width").unwrap());
    w.wait().await;
    w.save("am-98-sheet-edge");
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::ResizeHorizontal);
    for (dx, width, name) in [(-60., 336., "some"), (-900., 420., "wide"), (900., 276., "usual")] {
        drag(&mut w, dx);
        w.wait().await;
        assert!((w.desk().extra.side_width - width).abs() < 1.5, "{name}: {}", w.desk().extra.side_width);
        assert!((w.desk().v.studio.sheet - (1496. - width)).abs() < 1.5, "{name}");
        for (route, tag) in [(Route::item("ym:artist:juno"), "artist"), (list("m_rain"), "list"), (Route::home(), "home"), (studio::Place::Albums.route(), "albums")] {
            w.go(route).await;
            w.save(&format!("am-98-sheet-{name}-{tag}"));
        }
        w.desk().v.pane = Pane::Lyrics;
        w.wait().await;
        w.save(&format!("am-98-sheet-{name}-lyrics"));
        w.desk().v.pane = Pane::Queue;
        w.wait().await;
    }
    // A window without room for a wider one keeps the usual width.
    drag(&mut w, -900.);
    let mut small = Walk::playing(SMALL).await;
    small.app.0.set_skin(&mut small.host.ctx, Skin::Studio);
    small.desk().extra.side_width = 420.;
    small.go(Route::home()).await;
    small.desk().v.pane = Pane::Queue;
    small.wait().await;
    assert_eq!(small.desk().v.studio.sheet, SMALL.0 as f32 - 276.);
    small.save("am-98-sheet-small");
    drop(small);

    w.desk().v.pane = Pane::None;
    w.go(Route::home()).await;
    w.scroll_to("Daily Mix 2", 450.).await;
    let card = w.find("Daily Mix 2").expect("a card");
    let has = |w: &mut Walk| w.desk().saved("ym:playlist:mix1");
    assert!(!has(&mut w));
    for (to, name) in [(card + vec2(90., 40.), "page"), (vec2(100., 420.), "side")] {
        w.at(card);
        w.events(&[E::PointerDown]);
        for n in 1..=16 {
            w.at(card + (to - card) * (n as f32 / 16.));
        }
        w.frames(30);
        w.save(&format!("am-98-card-{name}"));
        w.events(&[E::PointerUp]);
        w.frames(6);
        assert!(has(&mut w) == (name == "side") && w.desk().route == Route::home(), "{name}");
        w.wait().await;
    }
    w.click("Daily Mix 3");
    w.wait().await;
    assert!(w.desk().route != Route::home(), "a click still opens a card");
    css::set_skin(Skin::Glass);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_page_under_the_lyrics_does_not_come_back() {
    for (skin, tag) in [(Skin::Classic, "sp"), (Skin::Glass, "glass"), (Skin::Studio, "am")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        for back in [false, true] {
            w.go(Route::home()).await;
            w.go(list("m_rain")).await;
            if skin == Skin::Classic {
                w.desk().v.pane = Pane::Lyrics
            } else {
                w.desk().v.expanded = true
            }
            w.wait().await;
            w.save(&format!("71-covered-{tag}-{back}-0"));
            if back {
                w.desk().history_back()
            } else {
                w.desk().navigate_side(Route::home(), 0)
            }
            assert!(w.desk().v.prev_route.is_none() && w.desk().v.prev_page.is_none(), "{tag} {back}");
            for n in 1..=6 {
                w.frames(2);
                w.save(&format!("71-covered-{tag}-{back}-{n}"));
            }
            w.wait().await;
            assert!(w.desk().route == Route::home() && !w.desk().v.expanded && w.desk().v.pane != Pane::Lyrics);
        }
        if skin == Skin::Studio {
            continue;
        }
        // One that is in sight still goes as it did.
        w.go(list("m_rain")).await;
        w.desk().navigate_side(Route::home(), 0);
        assert!(w.desk().v.prev_route == Some(list("m_rain")), "{tag}");
        w.wait().await;
    }
    css::set_skin(Skin::Glass);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_library_resizes() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    let usual = w.desk().look.side;
    w.at(w.find("Library width").expect("an edge to drag"));
    w.wait().await;
    w.save("64-library-edge");
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::ResizeHorizontal);
    w.pull(140.).await;
    assert_eq!(w.desk().extra.library_width, usual + 140., "it follows the pointer");
    w.save("65-library-wider");
    w.pull(1200.).await;
    assert_eq!(w.page().width(), 420., "and leaves the page its share");
    w.pull(-1200.).await;
    assert!(w.desk().extra.compact && w.desk().v.rail, "far to the left it folds to covers");
    w.pull(60.).await;
    assert!(w.desk().extra.compact, "a nudge is not enough to open it");
    w.pull(160.).await;
    assert!(!w.desk().extra.compact && w.desk().extra.library_width == 280.);
    // Folded there is nothing but places and covers. A press on the edge opens it as wide as it was.
    w.desk().extra.library_width = 360.;
    w.wait().await;
    w.click("Library width");
    w.wait().await;
    assert!(w.desk().v.rail && ["Search in Library", "Playlists", "Albums"].iter().all(|n| w.find(n).is_none()));
    w.at(w.find("Library width").expect("an edge to press"));
    w.wait().await;
    w.save("66-library-folded");
    w.click("Library width");
    w.wait().await;
    assert!(!w.desk().v.rail && w.desk().extra.library_width == 360.);
    // The same without a mouse.
    w.desk().extra.library_width = 280.;
    w.wait().await;
    let edge = w.node("Library width").expect("an edge").id;
    w.host.ctx.set_focus(Some(edge));
    for (key, compact, width) in [(Key::Right, false, 300.), (Key::Left, false, 280.), (Key::Left, true, 280.), (Key::Right, false, 280.)] {
        w.tap(key);
        w.frames(2);
        assert_eq!((w.desk().extra.compact, w.desk().extra.library_width), (compact, width), "{key:?}");
    }
    // With a side panel the page still keeps its share.
    let mut w = Walk::playing((1100, 700)).await;
    w.desk().v.pane = Pane::Queue;
    w.desk().extra.library_width = 420.;
    w.wait().await;
    w.pull(200.).await;
    assert!(w.page().width() >= 420., "{:?}", w.page());
    w.save("66-library-and-queue");
    // A small window folds it by itself. It opens there too, but that is not what a wide one remembers.
    let mut w = Walk::playing(SMALL).await;
    w.desk().extra.library_width = 450.;
    assert!(w.desk().v.rail);
    w.click("Library width");
    w.wait().await;
    assert!(!w.desk().v.rail && w.find("Profile and settings").is_some() && w.page().width() >= 420.);
    assert_eq!(w.desk().extra.library_width, 450.);
    w.save("67-small-library");
    w.tap(Key::Char('q'));
    w.wait().await;
    assert!(w.desk().v.rail && w.find("Library width").is_none(), "the queue takes the room, so there is nothing to drag");
    w.tap(Key::Char('q'));
    w.wait().await;
    w.click("Library width");
    w.wait().await;
    assert!(w.desk().v.rail && !w.desk().extra.compact);
    // A tile that never has room for it keeps the way to Settings and back above the page.
    let mut w = Walk::playing((632, 900)).await;
    assert!(w.find("Library width").is_none());
    w.click("Profile and settings");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Settings);
    w.save("67-narrow-tile");
    w.click("Back");
    w.wait().await;
    assert_eq!(w.desk().route, Route::home());
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_library_sorts_and_searches() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    let pins = ["Liked Songs", "Дорога домой"];
    let lower = |names: &[String]| names.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>();
    let recent = w.shelf();
    assert_eq!(&recent[..5], [pins[0], pins[1], "Long Way Down to Water", "Rain on the window", "Kitchen radio"], "what plays comes first, then what played last");
    w.click("Sort and view");
    w.wait().await;
    w.save("68-library-menu");
    w.click("Alphabetical");
    w.wait().await;
    let names = w.shelf();
    assert_eq!(names[..2], pins, "pins stay on top");
    assert!(lower(&names[2..]).is_sorted(), "{names:?}");
    w.click("Creator");
    w.wait().await;
    assert_eq!(&w.shelf()[2..4], ["Kitchen radio", "Новый плейлист"], "your own come first");
    w.click("Recently added");
    w.wait().await;
    assert_ne!(w.shelf(), recent);
    // The menu stays open, so views can be compared.
    for (n, view) in ["Compact list", "Compact grid", "Default grid", "Default list"].into_iter().enumerate() {
        w.click(view);
        w.wait().await;
        assert_eq!(w.shelf()[..2], pins, "{view}");
        w.save(&format!("68-library-view-{n}"));
    }
    w.click("Recents");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.find("Alphabetical").is_none() && w.shelf() == recent);
    // Covers alone are walked with four arrows, and wrap to more in a line when there is room.
    w.desk().extra.library_view = LibraryView::CompactGrid;
    w.desk().extra.library_width = 520.;
    w.wait().await;
    w.save("69-wide-compact-grid");
    let top = w.host.ctx.access_nodes().iter().find(|n| n.label == pins[0] && n.rect.left() < 320.).expect("the first cover").id;
    w.host.ctx.set_focus(Some(top));
    for (key, at) in [(Key::Right, 1), (Key::Down, 7), (Key::Left, 6), (Key::Up, 0)] {
        w.tap(key);
        w.frames(2);
        assert_eq!(w.desk().v.shelf_row, at, "{key:?}");
    }
    w.desk().extra.library_view = LibraryView::Grid;
    w.wait().await;
    w.save("69-wide-grid");
    // The search of the library leaves the page alone, and stays while its matches are opened.
    w.desk().extra.library_view = LibraryView::List;
    w.desk().extra.library_width = 0.;
    w.wait().await;
    w.click("Search in Library");
    w.wait().await;
    w.text("vera");
    w.wait().await;
    assert_eq!(w.uri(), "ym:playlist:m_rain", "it does not search the catalog");
    assert_eq!(w.shelf(), ["Long Way Down to Water", "Vera Lund"], "names and creators match");
    w.save("69-library-search");
    let p = w.host.ctx.access_nodes().iter().find(|n| n.label == "Vera Lund" && n.rect.right() < 320.).expect("a match").rect.center();
    w.press(p);
    w.wait().await;
    assert_eq!((w.uri().as_str(), w.shelf().len()), ("ym:artist:vera", 2));
    // Folded there is no field, so nothing may stay filtered by it.
    w.click("Library width");
    w.wait().await;
    assert!(w.desk().found(false).is_some_and(|f| f.len() > 10));
    w.click("Library width");
    w.wait().await;
    // Closed and opened again it starts empty.
    w.click("Cancel search");
    w.wait().await;
    w.click("Search in Library");
    w.wait().await;
    // Playing an entry moves it to the front of Recents.
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!w.desk().v.library_search && w.shelf() == recent, "Esc shows everything again");
    w.play("mikro", 0, 1_000, false).await;
    assert_eq!(w.shelf()[2], "Études for Small Rooms");
    // The server learns that later, so a load in between must not undo it. A like brings one, for example.
    w.desk().reload(Route::library());
    w.wait().await;
    assert_eq!(w.shelf()[2], "Études for Small Rooms");
    // On its page nothing moves away from under the pointer. The next visit has it in front.
    let tiles = |w: &Walk| {
        let mut at: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.rect.left() > 330. && n.rect.height() > 150.).map(|n| (n.rect.top() as i32, n.rect.left() as i32, n.label.clone())).collect();
        at.sort();
        at.into_iter().map(|n| n.2).collect::<Vec<_>>()
    };
    w.go(Route::library()).await;
    let before = tiles(&w);
    assert_eq!(before[2], "Études for Small Rooms");
    w.save("69-library-page");
    w.play("water", 0, 1_000, false).await;
    assert_eq!((w.shelf()[2].as_str(), tiles(&w)), ("Long Way Down to Water", before), "the column moves, the page does not");
    w.go(list("m_rain")).await;
    w.go(Route::library()).await;
    assert_eq!(tiles(&w)[2], "Long Way Down to Water");
    // What was just saved is the latest of all, before the server has answered.
    let new = LibraryItem { uri: "ym:album:lime".into(), name: "LOOP 04".into(), kind: LibraryKind::Album, ..Default::default() };
    w.app.0.change(&mut w.host.ctx, crate::changes::Change::Save(new, true));
    w.events(&[]);
    assert_eq!(w.shelf()[2], "LOOP 04");
    w.wait().await;
    // Lists in folders are found, and only once.
    w.click("Search in Library");
    w.text("rain");
    w.wait().await;
    assert_eq!(w.shelf().iter().filter(|n| *n == "Rain on the window").count(), 1);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn zoom_by_keys() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    for (key, scale) in [('+', 1.1), ('=', 1.2), ('+', 1.3), ('+', 1.3)] {
        w.key(Key::Char(key), true, key == '+');
        w.frames(2);
        assert_eq!(w.host.ctx.pixels_per_point, scale);
    }
    w.wait().await;
    w.save("76-zoom-in");
    // It works while something is typed, and types nothing.
    w.key(Key::Char('0'), true, false);
    w.wait().await;
    assert_eq!(w.host.ctx.pixels_per_point, 1.);
    w.click("Search");
    for _ in 0..4 {
        w.key(Key::Char('-'), true, false);
    }
    w.frames(2);
    assert_eq!((w.host.ctx.pixels_per_point, w.desk().v.query.as_str()), (0.7, ""), "and stops at the smallest size");
    w.tap(Key::Escape);
    w.wait().await;
    w.save("77-zoom-out");
    // What an older version saved is as small as it gets, and one press leads away from it.
    w.desk().extra.zoom = -5;
    w.frames(2);
    assert_eq!(w.host.ctx.pixels_per_point, 0.7);
    w.key(Key::Char('+'), true, true);
    w.frames(2);
    assert_eq!(w.host.ctx.pixels_per_point, 0.8);
    // Another step would leave less than the smallest window.
    let mut w = Walk::playing((900, 640)).await;
    for scale in [1.1, 1.1] {
        w.key(Key::Char('+'), true, true);
        w.frames(2);
        assert_eq!(w.host.ctx.pixels_per_point, scale);
    }
    assert!(w.host.ctx.screen.width() >= MIN_SIZE.0 && w.host.ctx.screen.height() >= MIN_SIZE.1);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn keyboard_alone() {
    let mut w = Walk::playing(NORMAL).await;
    // Past the buttons, the places and the kinds to the list, which is one stop.
    let names: HashSet<String> = w.desk().library().iter().map(|i| i.name.clone()).filter(|n| n != "Liked Songs").collect();
    let mut stops = 0;
    while !names.contains(&w.on()) {
        w.tap(Key::Tab);
        w.frames(1);
        stops += 1;
        assert!(stops < 40, "Tab never gets to the list");
    }
    for _ in 0..16 {
        w.tap(Key::Down);
        w.frames(2);
    }
    w.wait().await;
    w.save("60-list-by-key");
    w.tap(Key::Enter);
    w.wait().await;
    assert!(w.uri().starts_with("ym:"), "Enter opens the entry");
    for _ in 0..6 {
        w.tap(Key::Tab);
    }
    w.wait().await;
    w.save("61-tab-in-page");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_song_in_the_history_pauses() {
    let mut w = Walk::new(NORMAL).await;
    w.play("water", 1, 74_000, false).await;
    w.go(Route::Recents(0)).await;
    w.save("62-recents-playing");
    // The song is there three times. The pointer wakes only the one below it.
    let song = |w: &Walk, n: usize| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Long Way Down to Water" && n.rect.left() > 320. && n.rect.height() > 50.).nth(n).expect("the song and its album").rect;
    let last = song(&w, 0);
    w.at(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    w.save("63-recents-hover");
    let list = w.desk().audio.context_uri.clone();
    w.press(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    let audio = w.desk().audio.clone();
    assert!(audio.paused && audio.context_uri == list, "the button says Pause");
    w.press(vec2(last.right() - 28., last.center().y));
    w.wait().await;
    assert!(w.desk().audio.is_playing() && w.desk().audio.context_uri == list && w.desk().audio.position_ms > 70_000);
}
/// Fast and out-of-order input. Nothing here waits for motion or loading to finish.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn impatient() {
    let mut w = Walk::new(NORMAL).await;
    w.play("water", 0, 1_000, false).await;
    for n in 0..6 {
        w.click("Next");
        if n == 3 {
            w.frames(5);
            w.save("70-cover-turns");
        }
    }
    w.wait().await;
    assert_eq!(w.desk().audio.now_playing.as_ref().map(|t| t.uri.as_str()), Some("ym:track:water6"), "six presses, six songs");
    // Panels, faster than they open.
    for key in ['q', 'l', 'q', 'q', 'l', 'l', 'q'] {
        w.tap(Key::Char(key));
    }
    assert!(w.desk().v.pane == Pane::Queue, "the last key wins");
    w.wait().await;
    w.tap(Key::Escape);
    assert!(w.desk().v.pane == Pane::None);
    // Pages, before the previous one has loaded.
    for r in ["ym:album:oda", "ym:artist:teo", "ym:playlist:m_gym"] {
        w.desk().go(Route::item(r));
        w.frames(1);
    }
    w.desk().history_back();
    w.frames(1);
    w.desk().history_back();
    w.desk().history_forward();
    w.wait().await;
    assert_eq!(w.uri(), "ym:artist:teo");
    // The cover flies from the card to the head, there and back, also when interrupted.
    w.go(Route::home()).await;
    w.click("Daily Mix 3");
    w.frames(6);
    w.save("71-cover-flies");
    w.desk().history_back();
    w.frames(4);
    w.save("72-cover-returns");
    w.desk().history_forward();
    w.wait().await;
    w.save("73-cover-landed");
    assert!(w.desk().v.cover_morph.is_none(), "the flight ends");
    // An artist is square in the top grid and a circle on the page.
    w.go(Route::home()).await;
    let tile = w.host.ctx.access_nodes().iter().find(|n| n.label == "Juno Vale" && n.rect.left() > 320.).expect("an artist in the grid").rect.center();
    w.press(tile);
    w.frames(5);
    w.save("75-artist-flies");
    w.wait().await;
    // A query typed letter by letter, replaced and submitted before any answer.
    w.key(Key::Char('k'), true, false);
    for s in ["н", "о", "ч", "ь"] {
        w.text(s);
    }
    w.key(Key::Char('a'), true, false);
    w.text("glass");
    w.tap(Key::Enter);
    assert_eq!(w.desk().route, Route::Search("glass".into()), "at once, not after the pause in typing");
    w.wait().await;
    assert_eq!(w.desk().route, Route::Search("glass".into()));
    // The big player in and out.
    for _ in 0..3 {
        w.tap(Key::F(11));
        w.frames(4);
    }
    for _ in 0..3 {
        w.tap(Key::Escape);
    }
    w.wait().await;
    assert!(!w.desk().v.expanded);
    w.save("74-after-all");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn tuner_changes_the_layout_while_it_runs() {
    let mut w = Walk::playing(NORMAL).await;
    assert!(w.find("Glass blur").is_none(), "closed until asked for");
    w.key(Key::Char('t'), true, true);
    w.wait().await;
    w.save("80-tuner");
    let row = w.find("Row height").expect("a named slider");
    w.at(row);
    w.events(&[E::PointerDown]);
    w.at(row + vec2(60., 0.));
    w.events(&[E::PointerUp]);
    w.wait().await;
    assert!(w.desk().look.row > Look::default().row);
    w.click("Reset");
    w.frames(2);
    assert_eq!(w.desk().look, Look::default());
    // The far ends of the sliders still give a usable window.
    w.key(Key::Char('t'), true, true);
    w.desk().look = Look { side: 240., gap: 28., row: 64., card: 260., radius: 40., ..Default::default() };
    w.go(list("m_rain")).await;
    w.save("81-loose");
    w.desk().look = Look { side: 420., gap: 4., row: 38., card: 120., radius: 8., ..Default::default() };
    w.go(Route::home()).await;
    w.save("82-tight");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn classic_library_header() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.desk().extra.library_width = 360.;
    w.at(vec2(900., 500.));
    w.wait().await;
    w.save("lib-0-rest");
    let title = w.find("Collapse Your Library").expect("the name of the library");
    w.at(title + vec2(0., 300.));
    for n in 1..=4 {
        w.frames(5);
        w.save(&format!("lib-1-near-{n}"));
    }
    w.at(title);
    w.frames(40);
    w.save("lib-2-fold-hover");
    w.click("Create");
    w.frames(40);
    w.save("lib-3-create");
    w.tap(Key::Escape);
    w.wait().await;
    w.click("Sort and view");
    w.wait().await;
    w.save("lib-4-sort");
    w.tap(Key::Escape);
    w.wait().await;
    w.click("Expand Your Library");
    w.wait().await;
    assert_eq!(w.desk().route, Route::library());
    w.save("lib-5-whole");
    w.click("Collapse Your Library");
    w.wait().await;
    assert!(w.desk().v.rail);
    w.at(vec2(900., 500.));
    w.frames(40);
    w.save("lib-6-rail");
    let open = w.find("Open library").expect("the way back");
    w.at(open);
    w.frames(40);
    w.save("lib-7-rail-hover");
    w.press(open);
    w.wait().await;
    assert!(!w.desk().v.rail);
    i18n::set(i18n::Language::Russian);
    w.at(title);
    w.wait().await;
    w.save("lib-8-russian");
    w.desk().extra.library_width = 320.;
    w.wait().await;
    w.save("lib-8-russian-320");
    i18n::set(i18n::Language::English);
    // In the narrowest column the words give way to the icons.
    w.desk().extra.library_width = 280.;
    w.at(title);
    w.wait().await;
    w.save("lib-8-narrow");
    assert!(w.find("Create playlist").is_some() || w.find("Create").is_some());
}
/// Two lines timed to overlap are drawn and animated together as two voices.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn two_voices_are_sung_together() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    let uri = w.desk().audio.now_playing.as_ref().unwrap().uri.clone();
    let line = |start_ms: u64, end_ms: u64, words: &str| lyrics::LyricLine {
        start_ms,
        end_ms: Some(end_ms),
        words: words.into(),
        ..Default::default()
    };
    let page = lyrics::Lyrics {
        sync_type: "LINE_SYNCED".into(),
        lines: vec![
            line(6_000, 10_000, "I will follow the river"),
            line(7_500, 11_500, "Follow the river home"),
            line(12_000, 15_000, "And the lights are calling"),
        ],
        provider_display_name: Some("CielMusic fixtures".into()),
        ..Default::default()
    };
    w.desk().pages.insert(Route::Lyrics(uri.clone()), Arc::new(Page::Lyrics(page)));
    w.desk().extra.lyric_mode = LyricMode::Fill;
    w.desk().v.pane = Pane::Lyrics;
    for (n, ms) in [6_500, 8_000, 9_500, 11_000, 12_500].into_iter().enumerate() {
        w.desk().player.seek_ms(ms);
        w.wait().await;
        w.save(&format!("duet-{n}-{ms}"));
    }
}
/// What people see on Full HD, QHD and 4K without scaling, in a full screen window.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn every_monitor() {
    for (size, tag) in [((1920, 1080), "full-hd"), ((2560, 1440), "qhd"), ((3840, 2160), "4k")] {
        let mut w = Walk::scaled(size, USUAL * display_scale(size.1 as f32)).await;
        w.play("water", 1, 74_000, true).await;
        w.go(Route::home()).await;
        w.save(&format!("78-{tag}-home"));
        w.go(list("m_road")).await;
        w.save(&format!("78-{tag}-playlist"));
    }
}
/// Plays noise and a few tones under the cover of an album: the songs of the fixture are silent,
/// and nothing but sound moves the bars.
async fn play_sound(w: &mut Walk, album: &str) {
    let uri = "ym:local:sound";
    let path = local_files::registry_path().with_file_name("sound.wav");
    let (rate, len) = (44_100u32, 44_100 * 300u32);
    let mut wav = Vec::with_capacity(len as usize * 2 + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend((len * 2 + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend([rate, rate * 2].map(u32::to_le_bytes).concat());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend((len * 2).to_le_bytes());
    let (mut seed, mut low) = (1u32, 0f32);
    for n in 0..len {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = seed as f32 / u32::MAX as f32 - 0.5;
        low = low * 0.985 + noise * 0.05;
        let t = n as f64 / rate as f64;
        let tones: f64 = [(55., 0.2), (110., 0.12), (330., 0.05), (880., 0.03), (2_640., 0.012)].map(|(hz, k)| k * (t * hz * std::f64::consts::TAU).sin()).iter().sum();
        wav.extend((((low + noise * 0.03 + tones as f32) * 24_000.) as i16).to_le_bytes());
    }
    std::fs::write(&path, wav).expect("a profile to write to");
    let r = Route::item(&format!("ym:album:{album}"));
    w.desk().ensure(&r);
    w.wait().await;
    let page = w.desk().pages[&r].clone();
    let mut track = page.playback().expect("a playable page").2[1].clone();
    (track.uri, track.duration_ms) = (uri.into(), len as u64 * 1000 / rate as u64);
    let file = local_files::LocalFile { uri: uri.into(), path, title: track.title.clone(), artist: String::new(), album: String::new(), duration_ms: track.duration_ms, playable: true, disk: None };
    local_files::save_registry(&[file]).expect("a profile to write to");
    w.desk().start("Sound", uri, &[track], 0);
    w.wait().await;
    assert!(w.desk().audio.is_playing(), "{:?}", w.desk().audio.error);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn player_bar_columns() {
    struct Bar(Desk, ImageId, f32);
    impl App for Bar {
        fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
            background(ctx, self.1, 0x8056fa);
            let small = self.2 < playback::SMALL_BAR;
            let a = rect(8., 8., self.2, if small { 104. } else { 84. });
            Panel::new("bar", a).padding(0.).show(ctx, |ui| self.0.player_bar(ui, a, small));
        }
    }
    let Walk { mut host, app: Demo(desk, glow, _), out, .. } = Walk::new((1060, 540)).await;
    let mut bar = Bar(desk, glow, 0.);
    for (case, title, second) in [
        ("artists", "8 миля", "VILLIAN"),
        ("long", "8 миля — a very long title with a featured artist and a remix", "The very long second artist name"),
    ] {
        Arc::make_mut(&mut bar.0.audio).now_playing = Some(Track {
            uri: "ym:track:fixture".into(), title: title.into(), explicit: true,
            artist_names: "E madk1d".into(),
            artists: ["E madk1d", second].into_iter().map(|name| ArtistRef {
                name: name.into(), uri: format!("ym:artist:{name}"),
            }).collect(),
            ..Default::default()
        });
        for width in [340, 400, 639, 640, 736, 859, 860, 1040] {
            bar.2 = width as f32;
            host.step(&mut bar, 0.05, &[]);
            let find = |s: &str| host.ctx.access_nodes().iter().find(|n| n.label == s).map(|n| n.rect);
            let heart = find("Add to Liked Songs");
            if width == 340 {
                assert!(heart.is_none());
                continue;
            }
            let heart = heart.expect("heart");
            assert!(heart.right() < find(if width < 640 { "Previous" } else { "Shuffle" }).unwrap().left());
            for label in [title, "E madk1d", second] {
                if let Some(column) = find(label) {
                    assert!(column.right() + 7. <= heart.left(), "{width}: {label}");
                }
            }
            if width == 1040 && case == "artists" {
                assert!((heart.left() - find(second).unwrap().right() - 8.).abs() < 1.);
            }
            let image = image::RgbaImage::from_raw(1060, 540, host.pixels()).unwrap();
            image::imageops::crop_imm(&image, 0, 0, width + 16, 120).to_image()
                .save(out.join(format!("bar-{case}-{width}.png"))).unwrap();
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn equalizer() {
    let band = |w: &Walk, hz: u32| w.node(&format!("{hz} Hz equalizer")).expect("a band").rect;
    let mut w = Walk::new(NORMAL).await;
    play_sound(&mut w, "water").await;
    w.go(Route::Settings).await;
    w.scroll_to("Equalizer", 110.).await;
    let rest = vec2(330., 40.);
    w.at(rest);
    w.wait().await;
    w.save("90-equalizer-off");
    assert!(w.desk().v.eq.levels.iter().any(|v| *v > 0.3), "the bars move at volume 0");
    w.click("Equalizer");
    w.click("Flat");
    w.wait().await;
    w.click("Bass Booster");
    w.at(rest);
    w.wait().await;
    assert!(w.desk().extra.eq_enabled && w.desk().extra.eq_gains[0] > 0.);
    w.save("91-equalizer-basic");
    // One band by hand: drag, arrows, double click, undo.
    let a = band(&w, 1000);
    w.at(a.center());
    w.wait().await;
    w.save("92-equalizer-hover");
    w.events(&[E::PointerDown]);
    w.at(vec2(a.center().x, a.top() + 30.));
    w.wait().await;
    w.save("93-equalizer-drag");
    w.events(&[E::PointerUp]);
    let gain = w.desk().extra.eq_gains[3];
    assert!(gain > 3., "{gain}");
    // Taken by its point, off its middle, a band stays where it is until the hand moves.
    let mid = a.center().y;
    let at = vec2(a.center().x + 5., mid - gain * (a.height() - 24. - 12.) * 0.5 / 6. + 7.);
    w.at(at);
    w.events(&[E::PointerDown]);
    w.frames(3);
    assert_eq!(w.desk().extra.eq_gains[3], gain);
    w.at(at + vec2(0., 12.));
    w.events(&[E::PointerUp]);
    w.frames(3);
    let moved = w.desk().extra.eq_gains[3];
    assert!((gain - moved - 1.).abs() < 0.25, "12 points are about one decibel: {gain} {moved}");
    w.wait().await;
    let gain = moved;
    let id = w.node("1000 Hz equalizer").expect("a band").id;
    w.host.ctx.set_focus(Some(id));
    w.tap(Key::Down);
    assert!((w.desk().extra.eq_gains[3] - gain).abs() <= 0.51 && w.desk().extra.eq_gains[3] < gain);
    w.wait().await;
    w.press(a.center() + vec2(0., 30.));
    w.press(a.center() + vec2(0., 30.));
    w.frames(2);
    assert_eq!(w.desk().extra.eq_gains[3], 0., "a double click resets");
    w.click("Undo");
    w.frames(2);
    assert_ne!(w.desk().extra.eq_gains[3], 0.);
    // Pro, with the preamp by hand and a name.
    w.click("Pro");
    w.wait().await;
    for (hz, dy) in [(30, -50.), (95, 24.), (250, -14.), (630, 40.), (4800, -36.), (8000, 60.)] {
        let p = band(&w, hz).center() + vec2(0., dy);
        w.press(p);
        w.frames(2);
    }
    w.click("Auto preamp");
    w.at(rest);
    w.wait().await;
    w.save("94-equalizer-pro");
    w.click("Equalizer");
    w.wait().await;
    w.save("94-equalizer-pro-off");
    w.click("Equalizer");
    w.click("Save as preset");
    w.wait().await;
    w.click("Preset name");
    w.text("Kitchen");
    w.wait().await;
    w.save("95-equalizer-naming");
    w.tap(Key::Enter);
    w.wait().await;
    assert_eq!(w.desk().extra.eq_name.as_deref(), Some("Kitchen"));
    // The response, by pointer and by key.
    w.click("Response");
    w.wait().await;
    let line = w.node("Frequency response").expect("the response").clone();
    w.at(line.rect.center() + vec2(-40., 0.));
    w.wait().await;
    w.save("96-equalizer-response");
    w.click("Equalizer");
    w.wait().await;
    w.save("96-equalizer-response-off");
    w.click("Equalizer");
    w.at(rest);
    w.click("Edit bands");
    w.frames(2);
    w.click("Response");
    w.frames(2);
    w.tap(Key::Tab);
    let mut presses = 0;
    while !w.host.ctx.shows_focus(line.id) {
        w.tap(Key::Tab);
        w.frames(1);
        presses += 1;
        assert!(presses < 80, "Tab never gets to the response");
    }
    w.wait().await;
    let before = w.node("Frequency response").and_then(|n| n.value.clone());
    w.tap(Key::Left);
    w.frames(2);
    assert_ne!(w.node("Frequency response").and_then(|n| n.value.clone()), before);
    w.save("97-equalizer-response-by-key");
    // Paused, the bars rest.
    w.click("Edit bands");
    w.desk().player.send(PlayerCommand::SetPaused(true));
    w.at(rest);
    w.wait().await;
    w.save("98-equalizer-paused");
    // The hardest backdrop there is.
    play_sound(&mut w, "harbor").await;
    w.save("99-equalizer-light-cover");
}
/// In Music the settings close the lyrics, which would lie over their switches, and the top of the window is left
/// to macOS, whatever has been scrolled below it. Its own buttons there are not.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn settings_and_the_title_bar() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "flat"), (Skin::Studio, "studio")] {
        let mut w = Walk::playing((1496, 939)).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(list("m_road")).await;
        let title = |w: &Walk| w.host.ctx.pressable_at_pointer().is_none_or(|o| o <= Order::Content);
        if !chrome::OWN_FRAME {
            // Rows of the page are below the title bar now.
            // Only that of Music begins at the top of the window.
            w.at(vec2(760., if skin == Skin::Studio { 24. } else { 500. }));
            for _ in 0..6 {
                w.events(&[E::Scroll(vec2(0., -80.))]);
            }
            w.wait().await;
            w.at(vec2(760., 24.));
            w.frames(2);
            assert!(w.desk().v.page_scroll > 100., "{tag}: the wheel does not reach the page from the title bar");
            assert!(title(&w), "{tag}: something of the page takes the title bar");
            let song = w.desk().audio.now_playing.clone().expect("a song").uri;
            w.press(vec2(760., 24.));
            w.press(vec2(760., 24.));
            w.wait().await;
            assert_eq!((w.desk().audio.now_playing.clone().expect("a song").uri, &w.desk().route), (song, &list("m_road")), "{tag}: a click went through the title bar");
            if skin == Skin::Studio {
                let back = w.find("Back").expect("a way back");
                assert!(back.y < studio::TOP);
                w.at(back);
                w.frames(2);
                assert!(!title(&w), "a double click on Back would change the window");
            }
        }
        w.desk().v.pane = Pane::Lyrics;
        w.wait().await;
        w.save(&format!("9e-settings-{tag}-lyrics"));
        w.click("Profile and settings");
        w.frames(2);
        if skin != Skin::Studio {
            // There the settings are a page like the others.
            assert!(w.desk().route == Route::Settings);
            continue;
        }
        assert!(w.desk().v.pane == Pane::None, "{tag}: the lyrics are still over the settings");
        let left: rust_glass::animation::Spring = w.host.ctx.get(Id::new("inspector"));
        assert!(left.value < 0.01, "{tag}: they slide away");
        w.wait().await;
        w.save(&format!("9e-settings-{tag}"));
        w.tap(Key::Char('l'));
        w.wait().await;
        assert!(w.desk().route == Route::home() && w.desk().v.pane == Pane::Lyrics, "{tag}: the lyrics open over the settings");
        w.tap(Key::Char('l'));
        w.wait().await;
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn zoom_in_settings() {
    let scale = |w: &Walk| w.host.ctx.pixels_per_point;
    let mut w = Walk::playing(NORMAL).await;
    w.desk().adjust_theme();
    w.wait().await;
    w.scroll_to("100%", 420.).await;
    for (label, expected) in [("120%", 1.2), ("70%", 0.7), ("Spacious zoom", 1.3), ("Dense zoom", 0.7), ("Default zoom", 1.), ("90%", 0.9)] {
        w.scroll_to("100%", 300.).await;
        w.click(label);
        w.wait().await;
        assert_eq!(scale(&w), expected, "{label}");
    }
    w.click("Reset zoom level");
    w.wait().await;
    assert_eq!((scale(&w), w.desk().extra.zoom), (1., 0));
    // One Tab stop, and the arrows move on from there. The focus follows the choice.
    let stop = |w: &Walk, label: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == label).expect("a stop").id;
    let id = stop(&w, "100%");
    w.host.ctx.set_focus(Some(id));
    for (key, expected) in [(Key::Right, 1.1), (Key::Right, 1.2), (Key::Left, 1.1), (Key::Left, 1.), (Key::Left, 0.9)] {
        w.tap(key);
        w.frames(3);
        assert_eq!(scale(&w), expected, "{key:?}");
    }
    w.tap(Key::Tab);
    w.key(Key::Tab, false, true);
    w.wait().await;
    let id = stop(&w, "90%");
    assert!(w.host.ctx.shows_focus(id), "Tab returns to the chosen stop");
    w.save("78-zoom-focus");
    // A step the window has no room for changes nothing and says why.
    let mut w = Walk::playing(SMALL).await;
    w.desk().adjust_theme();
    w.wait().await;
    w.scroll_to("100%", 300.).await;
    w.click("130%");
    w.frames(20);
    assert_eq!((scale(&w), w.desk().extra.zoom), (1., 0));
    w.save("79-zoom-no-room");
    // The same when the window became too small after the choice.
    let mut w = Walk::playing(SMALL).await;
    w.app.2 = 1.;
    w.desk().extra.zoom = 3;
    w.desk().adjust_theme();
    w.wait().await;
    w.scroll_to("100%", 300.).await;
    w.click("120%");
    w.frames(20);
    assert_eq!((scale(&w), w.desk().extra.zoom), (1., 2));
    w.save("79-zoom-shrunk-window");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn settings_at_every_size() {
    const CLOSE: &str = "Close button should minimize the CielMusic window";
    for (size, tag) in [(SMALL, "small"), (NORMAL, "normal"), (WIDE, "wide"), ((2560, 1400), "huge")] {
        let mut w = Walk::playing(size).await;
        w.go(Route::Settings).await;
        w.save(&format!("90-{tag}-settings"));
        for (pane, zoom, also) in [(Pane::None, 0, ""), (Pane::Queue, 0, "-queue"), (Pane::None, 3, "-130")] {
            // The smallest window has no room to zoom in.
            if size == SMALL && zoom > 0 {
                continue;
            }
            w.desk().v.pane = pane;
            w.desk().extra.zoom = zoom;
            w.wait().await;
            w.desk().adjust_theme();
            w.wait().await;
            w.scroll_to("100%", 260.).await;
            let (a, page) = (w.node("100%").expect("the usual size").rect, w.page());
            assert!(a.width() >= 30. && a.height() >= 30.);
            let first = w.node("Dense zoom").expect("a picture").rect;
            assert!(first.left() >= page.left(), "{tag}{also}: the pictures leave the page");
            w.save(&format!("91-{tag}{also}-zoom"));
            w.go(Route::Settings).await;
            w.scroll_to(CLOSE, 200.).await;
            w.save(&format!("92-{tag}{also}-window"));
        }
    }
    let mut w = Walk::playing(NORMAL).await;
    w.go(Route::Settings).await;
    w.scroll_to(CLOSE, 300.).await;
    let before = w.desk().extra.close_behavior;
    w.click(CLOSE);
    w.wait().await;
    assert_ne!(w.desk().extra.close_behavior, before);
    w.save("93-window-switched");
    w.scroll_to("Check for updates", 500.).await;
    w.save("94-shortcuts");
}
/// Never applies what it enters: that would write to the profile.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn proxy_in_settings() {
    const APPLY: &str = "Apply and reconnect";
    for (size, tag) in [(SMALL, "small"), (NORMAL, "normal")] {
        let mut w = Walk::playing(size).await;
        w.go(Route::Settings).await;
        w.scroll_to("Auto", 160.).await;
        w.save(&format!("97-{tag}-proxy-auto"));
        w.click("Auto");
        w.wait().await;
        w.save(&format!("97-{tag}-proxy-types"));
        w.click("SOCKS5");
        w.wait().await;
        w.save(&format!("97-{tag}-proxy-empty"));
        assert!(w.find(APPLY).is_none(), "there is no address yet");
        let volume = w.desk().audio.volume;
        w.click("Host");
        w.tap(Key::Char('m'));
        w.text("m.example.com");
        w.wait().await;
        assert_eq!(w.desk().audio.volume, volume, "M is a letter here");
        for (label, text) in [("Port", "1080"), ("Username", "listener"), ("Password", "secret")] {
            w.click(label);
            w.text(text);
            w.wait().await;
        }
        assert_eq!(w.node("Host").and_then(|n| n.value.clone()).as_deref(), Some("m.example.com"));
        assert!(w.find(APPLY).is_some());
        w.save(&format!("97-{tag}-proxy-filled"));
        // SOCKS4 has no login. What was typed there comes back with SOCKS5.
        w.click("SOCKS5");
        w.wait().await;
        w.click("SOCKS4");
        w.wait().await;
        assert!(w.find("Username").is_none());
        w.save(&format!("97-{tag}-proxy-socks4"));
        w.click("SOCKS4");
        w.wait().await;
        w.click("SOCKS5");
        w.wait().await;
        assert_eq!(w.node("Username").and_then(|n| n.value.clone()).as_deref(), Some("listener"));
        assert!(!w.desk().v.reconnect);
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn playback_shortcuts() {
    let mut w = Walk::playing(NORMAL).await;
    let near = |w: &mut Walk, ms: u64| {
        let at = w.desk().audio.position_ms;
        assert!(at.abs_diff(ms) < 200, "{at} instead of {ms}")
    };
    let start = w.desk().audio.position_ms;
    // Faster than the player reports where it is.
    for _ in 0..3 {
        w.key(Key::Right, false, true);
    }
    w.wait().await;
    near(&mut w, start + 15_000);
    w.key(Key::Left, false, true);
    w.wait().await;
    near(&mut w, start + 10_000);
    // A seek by other means in between counts.
    w.key(Key::Right, false, true);
    let line = w.node("Seek").expect("the seek line").rect;
    w.press(vec2(line.center().x, line.center().y));
    w.frames(4);
    tokio::time::sleep(Duration::from_millis(80)).await;
    w.frames(2);
    let middle = w.desk().audio.position_ms;
    w.key(Key::Right, false, true);
    w.wait().await;
    near(&mut w, middle + 5000);
    // In the big player and in full screen, and never out of the song.
    w.desk().expand_player();
    w.wait().await;
    let song = w.desk().audio.now_playing.clone().map(|t| t.uri);
    for _ in 0..60 {
        w.key(Key::Right, false, true);
    }
    w.wait().await;
    let end = w.desk().audio.duration_ms;
    near(&mut w, end - 1000);
    w.tap(Key::F(11));
    w.wait().await;
    for _ in 0..60 {
        w.key(Key::Left, false, true);
    }
    w.wait().await;
    near(&mut w, 0);
    assert_eq!(w.desk().audio.now_playing.clone().map(|t| t.uri), song);
    w.key(Key::Char('s'), true, false);
    w.wait().await;
    assert!(w.desk().audio.shuffle, "Ctrl S in full screen");
    w.tap(Key::Escape);
    w.tap(Key::Escape);
    w.wait().await;
    for mode in [RepeatMode::Context, RepeatMode::Track, RepeatMode::Off] {
        w.key(Key::Char('r'), true, false);
        w.wait().await;
        assert_eq!(w.desk().audio.repeat, mode);
    }
    // A text field keeps its keys.
    w.click("Search");
    w.text("ve");
    w.frames(3);
    let at = w.desk().audio.position_ms;
    w.key(Key::Char('s'), true, false);
    w.key(Key::Char('r'), true, false);
    w.key(Key::Left, false, true);
    w.key(Key::Right, false, true);
    w.wait().await;
    let audio = w.desk().audio.clone();
    assert!(audio.shuffle && audio.repeat == RepeatMode::Off && audio.position_ms == at);
    assert_eq!(w.desk().v.query, "ve");
    w.tap(Key::Escape);
    w.wait().await;
    // A focused slider keeps its plain arrows.
    let volume = w.node("Volume").expect("the volume").id;
    w.host.ctx.set_focus(Some(volume));
    w.tap(Key::Right);
    w.wait().await;
    assert!(w.desk().audio.volume > 0. && w.desk().audio.position_ms == at);
    w.desk().player.set_volume(0.);
    let page = w.desk().route.clone();
    w.go(list("m_rain")).await;
    for (key, route) in [(Key::Left, page), (Key::Right, list("m_rain"))] {
        w.events(&[E::Modifiers(Modifiers { alt: true, ..Default::default() }), E::Key(key)]);
        w.events(&[E::Modifiers(Modifiers::default())]);
        w.wait().await;
        assert_eq!(w.desk().route, route, "{key:?}");
    }
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn icon_of_the_app_in_settings() {
    use crate::icons::{chosen, AppIcon};
    for (skin, name) in Skin::ALL {
        for (size, tag) in [(SMALL, "small"), (NORMAL, "normal")] {
            let mut w = Walk::playing(size).await;
            w.app.0.set_skin(&mut w.host.ctx, skin);
            w.adjust().await;
            for (icon, look) in AppIcon::ALL {
                // The last ones are below the player in a small window.
                w.scroll_to(&format!("App icon: {look}"), 300.).await;
                w.click(&format!("App icon: {look}"));
                w.wait().await;
                assert_eq!((w.desk().extra.icon, chosen()), (icon, icon));
                let a = w.node(&format!("App icon: {look}")).expect("the icon").rect;
                let nodes: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.label.starts_with("App icon: ")).map(|n| n.rect).collect();
                assert!(nodes.len() == AppIcon::ALL.len() && w.host.ctx.screen.contains(a.min) && w.host.ctx.screen.contains(a.max), "{name} {tag}: {nodes:?}");
            }
            w.scroll_to("App icon: Dark", 300.).await;
            w.click("App icon: Dark");
            w.wait().await;
            w.save(&format!("97-icons-{name}-{tag}"));
            w.go(Route::Settings).await;
            w.desk().v.settings_query = "logo".into();
            w.wait().await;
            assert!(w.node("App icon: Classic").is_some() && w.node("Language").is_none());
            w.click("App icon: Ciel");
            w.wait().await;
        }
    }
    css::set_skin(Skin::Glass);
}
/// From issue 183: what the player and the settings gave no sign of, or could not be told apart.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn controls_answer_to_the_pointer() {
    let mut w = Walk::playing(NORMAL).await;
    let shot = |w: &Walk, a: Rect| {
        let image = image::RgbaImage::from_raw(w.size.0, w.size.1, w.host.pixels()).expect("a full frame");
        image::imageops::crop_imm(&image, a.left() as u32, a.top() as u32, a.width() as u32, a.height() as u32).to_image()
    };
    for name in ["Volume", "Seek", "Remove from Liked Songs"] {
        let bar = w.app.0.v.floating[0];
        let a = w.host.ctx.access_nodes().iter().find(|n| n.label == name && bar.contains(n.rect.center())).unwrap_or_else(|| panic!("no {name:?}")).rect;
        w.at(Vec2::ZERO);
        w.frames(40);
        let still = shot(&w, a);
        w.at(a.center());
        w.frames(40);
        let near = shot(&w, a);
        let changed = still.pixels().zip(near.pixels()).filter(|(a, b)| a.0.iter().zip(&b.0).any(|(a, b)| a.abs_diff(*b) > 24)).count();
        assert!(changed > 30, "{name}: only {changed} pixels change under the pointer");
        w.save(&format!("98-near-{}", name.split(' ').next().unwrap().to_lowercase()));
    }
    w.go(Route::Settings).await;
    for (language, name) in [(i18n::Language::Russian, "Русский"), (i18n::Language::English, "English")] {
        i18n::set(language);
        w.desk().extra.language = Some(language);
        w.wait().await;
        let button = w.node(name).expect("the language").rect;
        w.press(button.center());
        w.wait().await;
        w.save(&format!("98-languages-{name}"));
        w.press(button.center());
        w.wait().await;
        assert_eq!(i18n::current(), language, "a second click in the same place changes nothing");
    }
    css::set_theme(css::parse_css_with_stats(include_str!("../../../../themes/true-black.css")).0, false);
    w.scroll_to("Close button should minimize the CielMusic window", 300.).await;
    w.desk().extra.eco = true;
    w.wait().await;
    w.save("98-true-black");
    css::set_theme(Default::default(), false);
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn covers_and_debug_info_in_settings() {
    let mut w = Walk::playing(NORMAL).await;
    w.adjust().await;
    w.scroll_to("Library as covers only", 200.).await;
    for quality in [ArtworkQuality::Low, ArtworkQuality::Highest, ArtworkQuality::Default] {
        w.click(quality.label());
        w.wait().await;
        assert_eq!(w.desk().extra.artwork, quality);
        assert!(w.desk().art.idle(), "covers have arrived again");
        w.save(&format!("95-covers-{}", quality.label().to_lowercase()));
    }
    w.go(Route::Settings).await;
    w.scroll_to("Copy debug info", 420.).await;
    w.host.ctx.host_commands.clear();
    w.click("Copy debug info");
    w.frames(12);
    w.save("96-debug-info");
    let copied: Vec<_> = w.host.ctx.host_commands.iter().filter_map(|c| if let rust_glass::context::HostCommand::Copy(s) = c { Some(s.clone()) } else { None }).collect();
    let [text] = &copied[..] else { panic!("copied {} times", copied.len()) };
    assert!(text.starts_with(&format!("**CielMusic** {}", debug_info::build())) && text.contains("- RAM: ") && !text.contains("Mira"), "{text}");
}

/// Pages take turns without a flash: on the way it is never brighter than at either end, and one
/// that has to load first comes in bit by bit.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn pages_change_without_a_flash() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "sp")] {
        for (name, loaded) in [("Recents", true), ("Recents", false), ("Local files", true), ("Daily Mix 2", false), ("Daily Mix 2", true), ("Show all", true)] {
            let mut w = Walk::playing(NORMAL).await;
            w.app.0.set_skin(&mut w.host.ctx, skin);
            w.wait().await;
            if w.find(name).is_none() {
                continue;
            }
            let route = match name {
                "Recents" => Some(Route::Recents(0)),
                "Daily Mix 2" => Some(list("mix1")),
                _ => None,
            };
            if let Some(route) = route.filter(|_| loaded) {
                w.go(route).await;
                w.go(Route::home()).await;
                w.wait().await;
            }
            let left = w.desk().v.library_edge.right() + 30.;
            let body = Rect { min: vec2(left, 130.), max: vec2(NORMAL.0 as f32 - 60., NORMAL.1 as f32 - 120.) };
            let light = |w: &Walk| {
                let (pixels, wide) = (w.host.pixels(), w.size.0 as usize);
                let (mut sum, mut n) = (0u64, 0u64);
                for y in (body.top() as usize..body.bottom() as usize).step_by(2) {
                    for x in (body.left() as usize..body.right() as usize).step_by(2) {
                        let at = (y * wide + x) * 4;
                        sum += pixels[at..at + 3].iter().map(|c| *c as u64).sum::<u64>();
                        n += 3
                    }
                }
                sum as f32 / n as f32
            };
            let p = w.top(name);
            w.at(p);
            w.wait().await;
            let mut seen = vec![light(&w)];
            w.events(&[E::PointerDown]);
            w.events(&[E::PointerUp]);
            for n in 0..260 {
                w.host.step(&mut w.app, 1. / 120., &[]);
                seen.push(light(&w));
                if n < 24 && n % 3 == 0 {
                    w.save(&format!("98-{tag}-{}-{loaded}-{:02}", name.replace(' ', "-"), n));
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            let (first, last) = (seen[0], seen[seen.len() - 1]);
            let most = seen.iter().copied().fold(0., f32::max);
            let least = seen.iter().copied().fold(f32::MAX, f32::min);
            let step = seen.windows(2).map(|s| s[1] - s[0]).fold(0., f32::max);
            println!("{tag} {name} {loaded}: {first:.1} -> {last:.1}, {least:.1}..{most:.1}, step {step:.1}");
            // The cover that flies and the colors of the next page add a little light of their own.
            assert!(most < first.max(last) + 12., "{tag} {name} {loaded}: a flash: {seen:.1?}");
            assert!(loaded || step < ((last - least) * 0.4 + 0.6).max(4.), "{tag} {name} {loaded}: it pops in: {seen:.1?}");
        }
    }
}

/// A menu can be read without blur too: hardly anything of the page shows through it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn menus_read_without_blur() {
    use crate::glass::GlassStyle;
    let bare = GlassStyle { blur: Some(0), ..Default::default() };
    for (style, tag) in [(GlassStyle::default(), "usual"), (GlassStyle::PRESETS[0].1, "clear"), (bare, "bare"), (GlassStyle { clear: Some(100), ..bare }, "bare-clear")] {
        let mut w = Walk::playing(NORMAL).await;
        *w.desk().extra.glass_mut() = style;
        w.go(list("m_road")).await;
        w.right_press(vec2(345., 520.));
        w.wait().await;
        w.save(&format!("99-{tag}-menu"));
        // The names of the songs below lie under the empty ends of these lines.
        let lines = w.node("Move up").expect("the menu of a song").rect.union(w.node("Move down").expect("its end").rect);
        let (pixels, wide) = (w.host.pixels(), w.size.0 as usize);
        let inside = (lines.top() as usize..lines.bottom() as usize).flat_map(|y| (lines.left() as usize + 145..lines.right() as usize - 40).map(move |x| (x, y)));
        let light = inside.map(|(x, y)| pixels[(y * wide + x) * 4 + 1]).max().unwrap();
        println!("{tag}: {light}");
        assert!(light < 100, "{tag}: {light}");
        w.tap(Key::Escape);
        w.wait().await;
        w.click("Mix");
        w.wait().await;
        let first = w.top("Transition: Auto");
        w.press(first);
        w.wait().await;
        w.click("EQ");
        w.wait().await;
        w.save(&format!("99-{tag}-mix"));
        w.desk().toggle_mix("ym:playlist:m_road");
        w.desk().extra.glasses.clear();
        w.wait().await;
    }
}

/// Covers are as large in one version as in the other, and a page that is scrolled does not run
/// into the search.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn both_versions_have_one_size() {
    let mut sizes = Vec::new();
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "classic")] {
        let mut w = Walk::playing((1147, 722)).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.wait().await;
        w.save(&format!("89-size-{tag}"));
        let nodes = w.host.ctx.access_nodes();
        let of = |name: &str| nodes.iter().find(|n| n.label == name && n.rect.left() > 330.).unwrap_or_else(|| panic!("{tag}: no {name:?}")).rect;
        sizes.push((of("Daily Mix 2").width(), of("Juno Vale").height()));
        let (seek, volume, lyrics) = (w.node("Seek").unwrap().rect, w.node("Volume").expect("the volume").rect, w.node("Lyrics").unwrap().rect);
        assert!(volume.width() > 40. && lyrics.left() > seek.right(), "{tag}: {seek:?} {volume:?} {lyrics:?}");
        for n in 0..3 {
            w.at(vec2(700., 400.));
            w.events(&[E::Scroll(vec2(0., -70.))]);
            w.wait().await;
            w.save(&format!("89-size-{tag}-{n}"));
        }
    }
    assert_eq!(sizes[0], sizes[1]);
}

/// "Show all" sends the covers of a shelf to their places on the page, going back returns them, and
/// lyrics in the big player push the cover aside.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn covers_and_lyrics_move_to_their_places() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "classic")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.wait().await;
        let all = |w: &Walk, name: &str| {
            let nodes = w.host.ctx.access_nodes();
            nodes.iter().filter(|n| n.label == name && n.rect.left() > 330. && n.rect.width() > 100.).map(|n| n.rect).collect::<Vec<_>>()
        };
        let shelf = all(&w, "Daily Mix 1")[0];
        let p = w.top("Show all");
        w.press(p);
        w.at(Vec2::ZERO);
        for n in 0..5 {
            w.save(&format!("90-all-{tag}-{n}"));
            w.frames(6);
        }
        w.wait().await;
        w.save(&format!("90-all-{tag}-9"));
        let grid = all(&w, "Daily Mix 1")[0];
        assert!(grid.top() < shelf.top() && w.desk().v.flight.is_none(), "{tag}: {shelf:?} {grid:?}");
        w.desk().history_back();
        for n in 0..5 {
            w.save(&format!("91-back-{tag}-{n}"));
            w.frames(6);
        }
        w.wait().await;
        w.save(&format!("91-back-{tag}-9"));
        assert_eq!(all(&w, "Daily Mix 1"), [shelf], "{tag}: the shelf is as it was");
        w.desk().history_forward();
        w.frames(4);
        assert!(w.desk().v.flight.as_ref().is_some_and(|f| !f.back && !f.shelf.tiles.is_empty()), "{tag}");
        w.wait().await;
        assert_eq!(all(&w, "Daily Mix 1"), [grid], "{tag}");
    }
    for (size, tag) in [(NORMAL, "normal"), (SMALL, "small"), (SMALL, "narrow")] {
        let mut w = Walk::playing(size).await;
        if tag == "narrow" {
            // With no room for the cover next to the lyrics.
            w.desk().v.pane = Pane::Queue
        }
        w.desk().expand_player();
        w.wait().await;
        for (way, from) in [("in", 0), ("out", 1)] {
            assert_eq!(w.desk().v.stage.mode, from);
            // The one in the big player, not the tab of the panel.
            let p = w.host.ctx.access_nodes().iter().filter(|n| n.label == "Lyrics").map(|n| n.rect.center()).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
            w.press(p);
            w.at(Vec2::ZERO);
            for n in 0..6 {
                w.save(&format!("92-words-{tag}-{way}-{n}"));
                w.frames(5);
            }
            w.wait().await;
            w.save(&format!("92-words-{tag}-{way}-9"));
        }
    }
}

/// Keys for other windows are a list of their own, which says what the system made of them.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn keys_for_other_windows() {
    use crate::hotkeys::{Hotkeys, Status};
    use crate::shortcuts::Action;
    let mut w = Walk::playing(NORMAL).await;
    w.go(Route::Settings).await;
    w.scroll_to("Shortcuts in other windows", 200.).await;
    w.save("94-other");
    // Only quick search takes its keys while the others are off.
    let asked = w.desk().v.hotkeys_for.clone().unwrap_or_default();
    assert!(w.node("Play or pause, Ctrl+Alt+Shift+Space").is_none());
    assert_eq!(asked.iter().map(|k| k.0).collect::<Vec<_>>(), [Action::GlobalSearch]);
    w.click("Shortcuts in other windows");
    w.wait().await;
    w.save("94-other-on");
    assert!(w.node("Play or pause, Ctrl+Alt+Shift+Space").is_some() && w.desk().hotkeys.is_some());

    w.click("Mute, No keys");
    w.frames(2);
    assert!(w.desk().hotkeys.is_none(), "the old keys come here while new ones are pressed");
    w.tap(Key::Char('m'));
    w.frames(3);
    w.save("94-other-more");
    assert!(w.desk().v.recording.is_some(), "a letter alone is for typing");
    w.events(&[E::Modifiers(Modifiers { ctrl: true, command: true, shift: true, ..Default::default() }), E::Place('1'), E::Key(Key::Char('!'))]);
    w.events(&[E::Modifiers(Modifiers::default())]);
    w.wait().await;
    assert!(w.node("Mute, Ctrl+Shift+1").is_some() && w.desk().v.recording.is_none() && w.desk().hotkeys.is_some());
    // The same keys in the window would not get there any more, so they are given up.
    let count = |w: &Walk, s: &str| w.host.ctx.access_nodes().iter().filter(|n| n.label == s).count();
    assert_eq!(count(&w, "Next track, Ctrl+→"), 1);
    w.click("Next track, Ctrl+Alt+Shift+→");
    w.key(Key::Right, true, false);
    w.wait().await;
    w.save("94-other-changed");
    assert_eq!((count(&w, "Next track, Ctrl+→"), count(&w, "Next track, No keys")), (1, 1));
    // Both lists go back to what they were.
    for left in [1, 0] {
        w.scroll_to("Default keys", 500.).await;
        w.click("Default keys");
        w.wait().await;
        assert_eq!(count(&w, "Default keys"), left);
    }
    assert!(w.node("Mute, No keys").is_some() && count(&w, "Next track, Ctrl+→") == 1);

    let bound = vec![(Action::GlobalPlay, "Ctrl+Alt+Shift+Space".to_owned()), (Action::GlobalMute, "Meta+M".to_owned())];
    let lines = |w: &Walk| w.node("Mute, No keys").is_some() || w.node("Mute, Meta+M").is_some();
    for (n, (status, shown)) in [
        (Status::Ready { taken: vec![Action::GlobalPlay, Action::GlobalNext] }, true),
        (Status::Desktop(bound), true),
        (Status::Waiting, false),
        (Status::Refused, false),
        (Status::Missing, false),
    ]
    .into_iter()
    .enumerate()
    {
        w.desk().hotkeys = Some(Hotkeys::fake(status));
        w.wait().await;
        w.scroll_to("Shortcuts in other windows", 200.).await;
        w.save(&format!("94-other-status-{n}"));
        assert_eq!(lines(&w), shown, "{n}");
        if n == 1 {
            assert!(w.node("Next track, No keys").is_some());
            w.click("Mute, Meta+M");
            w.wait().await;
            assert!(w.desk().v.recording.is_none(), "they are changed at the desktop");
        }
    }
    w.desk().hotkeys = Some(Hotkeys::fake(Status::Ready { taken: vec![] }));
    for (n, query) in ["mute", "other windows"].into_iter().enumerate() {
        w.desk().v.settings_query = query.into();
        w.wait().await;
        w.save(&format!("94-other-search-{n}"));
        assert!(w.node("Mute, No keys").is_some());
        let switch = w.node("Shortcuts in other windows").is_some_and(|n| n.role == Role::Switch);
        assert_eq!((w.node("Mute, M").is_some(), switch), (n == 0, n == 1));
    }
    for (n, size) in [SMALL, WIDE].into_iter().enumerate() {
        let mut w = Walk::playing(size).await;
        if n == 1 {
            w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        }
        crate::i18n::set(crate::i18n::Language::Russian);
        w.desk().extra.hotkeys = true;
        w.go(Route::Settings).await;
        w.scroll_to(tr("Shortcuts in other windows"), 200.).await;
        w.desk().hotkeys = Some(Hotkeys::fake(Status::Ready { taken: vec![Action::GlobalLouder] }));
        w.wait().await;
        w.save(&format!("94-other-{}", size.0));
        crate::i18n::set(crate::i18n::Language::English);
    }
}

/// The search of the library opens in the line with its name and goes back the same way. The order
/// stays where it is, works on what was found, and the list does not move.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn library_search_opens_in_its_line() {
    for (size, ppp, width, tag) in [(NORMAL, 1., 0., "usual"), ((1500, 900), 1.25, 0., "125"), (NORMAL, 1., 420., "wide"), (SMALL, 1., 0., "low")] {
        let mut w = Walk::scaled(size, ppp).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
        w.desk().extra.library_width = width;
        if tag == "low" {
            w.desk().fold_library(false)
        }
        w.wait().await;
        let place = |w: &Walk, label: &str| {
            let edge = w.desk_ref().v.library_edge.right();
            w.host.ctx.access_nodes().iter().filter(|n| n.label == label && n.rect.right() <= edge).map(|n| n.rect).max_by(|a, b| a.top().total_cmp(&b.top()))
        };
        let still = |w: &Walk| ["Sort and view", "New playlist", "Albums"].map(|n| place(w, n));
        let (rest, name) = (still(&w), place(&w, "Library").expect("the name"));
        let start = place(&w, "Search in Library").expect("the magnifier");
        assert!(rest.iter().all(|r| r.is_some()), "{tag}: {rest:?}");
        w.press(start.center());
        // The field takes what is typed long before it is all there.
        w.frames(1);
        w.text("v");
        let mut last = start.left();
        for n in 0..36 {
            w.frames(1);
            let cross = place(&w, "Cancel search").expect("the cross").left();
            assert!(cross <= last && still(&w) == rest, "{tag} {n}: {cross} after {last}, {:?}", still(&w));
            last = cross;
            if n % 4 == 1 && n < 24 {
                w.save(&format!("94-find-{tag}-{:02}", n))
            }
        }
        w.text("era");
        w.wait().await;
        w.at(Vec2::ZERO);
        w.wait().await;
        w.save(&format!("94-find-{tag}-30"));
        let field = place(&w, "Library search").expect("the field");
        let cross = place(&w, "Cancel search").unwrap();
        assert!(cross.left() < name.left() + 12. && field.left() > cross.right() && field.right() < rest[0].unwrap().left(), "{tag}: {cross:?} {field:?}");
        assert!(name.top() <= field.top() && field.bottom() <= name.bottom() && place(&w, "Library").is_none(), "{tag}: in the line, in place of the name");
        assert_eq!(w.desk().v.library_query, "vera");
        // The order works on what was found.
        w.desk().v.library_query = "r".into();
        let mut found = Vec::new();
        for sort in [LibrarySort::Name, LibrarySort::Recents] {
            w.desk().extra.library_sort = sort;
            w.frames(2);
            found.push(w.desk().found(false).unwrap().iter().map(|i| i.name.clone()).collect::<Vec<_>>())
        }
        assert!(found[0].len() > 1 && found[0].len() == found[1].len() && found[0] != found[1], "{found:?}");
        w.desk().v.library_query = "vera".into();
        w.press(rest[0].unwrap().center());
        w.wait().await;
        w.save(&format!("94-find-{tag}-31"));
        assert!(w.node("Creator").is_some() && w.desk().v.library_search, "{tag}");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.desk().v.library_search, "Escape closes the menu first");
        w.press(cross.center());
        for n in 0..36 {
            w.frames(1);
            assert!(still(&w) == rest, "{tag} {n}");
            if n % 4 == 1 && n < 24 {
                w.save(&format!("95-back-{tag}-{:02}", n))
            }
        }
        w.wait().await;
        assert_eq!((place(&w, "Search in Library"), place(&w, "Library"), place(&w, "Library search")), (Some(start), Some(name), None), "{tag}: all as before");
        assert!(w.desk().v.library_query.is_empty() && w.host.ctx.key_focus().is_none() && w.desk().found(false).unwrap().len() > 10);
        // Turned around on the way.
        w.press(start.center());
        w.frames(6);
        w.tap(Key::Escape);
        w.wait().await;
        assert_eq!(place(&w, "Search in Library"), Some(start), "{tag}");
        assert_eq!(w.uri(), Route::home().uri(), "{tag}: the page is left alone")
    }
}
/// The same in the Classic version, where the magnifier is on the left and stays there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn classic_library_search_opens_in_its_line() {
    for (width, tag) in [(0., "usual"), (420., "wide"), (280., "narrow")] {
        let mut w = Walk::new(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.desk().extra.library_width = width;
        w.at(Vec2::ZERO);
        w.wait().await;
        let place = |w: &Walk, label: &str| {
            let edge = w.desk_ref().v.library_edge.right();
            w.host.ctx.access_nodes().iter().find(|n| n.label == label && n.rect.right() <= edge).map(|n| n.rect)
        };
        let start = place(&w, "Search in Library").expect("the magnifier");
        let sort = place(&w, "Sort and view").expect("the order");
        w.press(start.center());
        w.frames(1);
        w.text("v");
        let mut last = 0.;
        for n in 0..36 {
            w.frames(1);
            assert_eq!(place(&w, "Cancel search"), Some(start), "{tag}: the cross stays where the magnifier was");
            let field = place(&w, "Library search").expect("the field").width();
            assert!(field >= last, "{tag} {n}: {field} after {last}");
            last = field;
            if n % 4 == 1 && n < 24 {
                w.save(&format!("96-find-{tag}-{n:02}"))
            }
        }
        w.text("era");
        w.at(Vec2::ZERO);
        w.wait().await;
        w.save(&format!("96-find-{tag}-30"));
        let (field, now) = (place(&w, "Library search").unwrap(), place(&w, "Sort and view").unwrap());
        assert!(field.left() > start.right() && field.right() < now.left() && now.right() == sort.right(), "{tag}: {field:?} {now:?}");
        assert!(w.desk().v.library_query == "vera" && w.shelf().len() >= 2);
        w.press(start.center());
        for n in 0..36 {
            w.frames(1);
            if n % 4 == 1 && n < 24 {
                w.save(&format!("97-back-{tag}-{n:02}"))
            }
        }
        w.wait().await;
        assert_eq!((place(&w, "Search in Library"), place(&w, "Sort and view"), place(&w, "Library search")), (Some(start), Some(sort), None), "{tag}: all as before");
        assert!(w.desk().v.library_query.is_empty() && w.host.ctx.key_focus().is_none());
    }
}
/// Themes are tried, removed, written and dropped on the window. All of it happens in the folder of
/// the made-up profile.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn themes_are_a_page() {
    let folder = user_data::data_dir().join("themes");
    let _ = std::fs::remove_dir_all(&folder);
    let mut w = Walk::playing((1340, 1100)).await;
    w.desk().extra.set_color_theme(None);
    w.desk().extra.theme_colors.clear();
    w.desk().extra.theme_settings.clear();
    w.desk().extra.shapes.clear();
    css::set_backdrop(false, false);
    w.click("Themes");
    w.wait().await;
    w.save("63-themes-glass");
    let label = |w: &Walk, s: &str| w.host.ctx.access_nodes().iter().any(|n| n.label == s);
    assert!(w.desk().route == Route::Themes && label(&w, "Classic") && label(&w, "Spotify"));
    // The page of a theme has pictures, the author and the days.
    w.click("Classic");
    w.wait().await;
    assert!(w.desk().route == Route::Theme("liquid-glass".into()) && !label(&w, "Open file") && !label(&w, "Use theme"));
    w.save("63-theme-page");
    if label(&w, "Next picture") {
        w.click("Next picture");
        w.wait().await;
        w.save("63-theme-page-next");
        w.click("Picture 1");
        w.wait().await;
    }
    w.go(Route::Themes).await;
    // The button on the picture wears a theme at once.
    let usual = css::active();
    let card = w.node("Spotify").unwrap().rect;
    w.at(card.center());
    w.frames(40);
    w.save("63-themes-over");
    i18n::set(i18n::Language::Russian);
    w.frames(40);
    w.save("63-themes-over-ru");
    i18n::set(i18n::Language::English);
    w.frames(40);
    w.click("Use “Spotify”");
    w.wait().await;
    assert!(css::classic() && w.desk().route == Route::Themes);
    w.save("63-themes-classic");
    assert!(!label(&w, "From the theme"), "there is no cover behind the panels");
    let card = w.node("Classic").unwrap().rect;
    w.at(card.center());
    w.frames(40);
    w.click("Use “Classic”");
    w.wait().await;
    assert!(!css::classic() && css::active() == usual);
    // A theme without a background of its own shows the usual one instead of the music.
    w.click("From the theme");
    w.wait().await;
    assert!(css::active().wallpaper_alpha() == 0. && css::active().has_custom_bg());
    w.save("63-themes-glass-own-background");
    w.go(Route::home()).await;
    w.save("63-home-own-background");
    w.go(Route::Themes).await;
    w.click("From the music");
    w.wait().await;
    assert!(css::active() == usual);
    // A color theme needs one press, and its colors come slowly.
    w.scroll_to("Nord", 700.).await;
    w.click("Nord");
    w.frames(5);
    let between = css::active();
    w.wait().await;
    let nord = css::active();
    assert!(w.desk().route == Route::Themes && nord.accent != usual.accent && between.accent != nord.accent);
    assert!(folder.join("nord.css").is_file() && w.desk().extra.color_theme() == Some("nord"));
    // Its background comes along, and the listener can have the cover back.
    assert!(w.desk().extra.theme_choice("background") == "From the theme" && nord.wallpaper_alpha() == 0.);
    w.click("From the music");
    w.wait().await;
    assert_eq!(css::active().wallpaper_alpha(), 1.);
    w.save("63-themes-nord-music");
    w.click("From the theme");
    w.wait().await;
    assert_eq!(css::active().wallpaper_alpha(), 0.);
    w.save("63-themes-nord");
    w.go(list("m_rain")).await;
    w.desk().v.pane = Pane::Queue;
    w.wait().await;
    w.save("63-themes-nord-queue");
    w.desk().v.pane = Pane::None;
    w.go(Route::Themes).await;
    // Only those that are here.
    w.scroll_to("Colors", 300.).await;
    w.click("Installed");
    w.wait().await;
    assert!(!label(&w, "Dracula") && label(&w, "Nord") && label(&w, "New color theme"));
    // Its page is behind the dots.
    let tile = w.node("Nord").unwrap().rect;
    w.at(tile.center());
    w.frames(40);
    w.save("63-themes-colors-over");
    w.click("About this theme");
    w.wait().await;
    assert!(w.desk().route == Route::Theme("nord".into()));
    w.save("63-theme-page-colors");
    w.click("Remove theme");
    w.wait().await;
    assert!(!folder.join("nord.css").exists() && w.desk().extra.color_theme().is_none());
    assert!(label(&w, "Use theme") && !label(&w, "Open file"), "it can be had again");
    w.save("63-theme-page-use");
    w.click("Use theme");
    w.wait().await;
    w.go(Route::Themes).await;
    w.scroll_to("Colors", 300.).await;
    w.click("All");
    w.wait().await;
    // The shape of the theme in use is changed on the other tab. Its card and its page lead there. There is
    // no other theme because of that.
    w.scroll_up().await;
    let card = w.node("Classic").unwrap().rect;
    w.at(card.center());
    w.frames(40);
    w.save("63-themes-over-worn");
    w.click("Theme settings");
    w.wait().await;
    assert!(w.desk().route == Route::Themes && w.desk().themes.adjusting && !label(&w, "Nord"));
    w.save("63-appearance");
    w.click("Themes");
    w.wait().await;
    assert!(!w.desk().themes.adjusting && label(&w, "Classic"));
    w.click("Classic");
    w.wait().await;
    w.click("Theme settings");
    w.wait().await;
    assert!(w.desk().route == Route::Themes && w.desk().themes.adjusting);
    w.scroll_to("Corners of the panels", 400.).await;
    w.save("63-theme-shape");
    let slide = |w: &mut Walk, name: &str, part: f32| {
        let slider = w.host.ctx.access_nodes().iter().rev().find(|n| n.label == name && n.rect.width() > 60.).map(|n| n.rect).expect("a slider");
        w.press(vec2(slider.left() + slider.width() * part, slider.center().y));
    };
    slide(&mut w, "Corners of the panels", 0.05);
    slide(&mut w, "Height of a song", 0.8);
    w.wait().await;
    let look = w.desk().look;
    let kept = w.desk().extra.shapes["liquid-glass"].clone();
    assert!(look.radius < 6. && look.row > 60. && kept["--radius"] == look.radius && kept["--row-height"] == look.row && kept.len() == 2, "{kept:?}");
    w.save("63-theme-shape-changed");
    for (name, route, pane) in [("list", list("m_rain"), Pane::Queue), ("home", Route::home(), Pane::None), ("settings", Route::Settings, Pane::None)] {
        w.go(route).await;
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(&format!("63-own-{name}"));
        w.desk().v.pane = Pane::None;
    }
    // Classic has a shape and settings of its own. The tab changes with the theme.
    w.adjust().await;
    assert!(label(&w, "Refraction") && label(&w, "Blurred artwork") && !label(&w, "Color from the cover"));
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.wait().await;
    assert_eq!(w.desk().look, Look::usual(Skin::Classic));
    assert!(label(&w, "Color from the cover") && !label(&w, "Refraction") && !label(&w, "Blurred artwork") && !label(&w, "Reset theme settings"));
    w.scroll_up().await;
    w.save("63-appearance-classic");
    slide(&mut w, "Color from the cover", 0.02);
    w.wait().await;
    assert!(w.desk().extra.theme_number("cover-color") < 8.);
    w.scroll_to("Reset theme settings", 600.).await;
    w.go(list("m_rain")).await;
    w.save("63-classic-without-color");
    w.adjust().await;
    // The zoom level further down has a button with that name too.
    let reset = w.top("Reset");
    w.press(reset);
    w.wait().await;
    assert_eq!(w.desk().extra.theme_number("cover-color"), 100.);
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    w.wait().await;
    w.scroll_to("Corners of the panels", 400.).await;
    for _ in 0..2 {
        let reset = w.top("Reset");
        w.press(reset);
        w.wait().await;
    }
    assert!(w.desk().look == Look::usual(Skin::Glass) && w.desk().extra.shapes["liquid-glass"].is_empty());
    // A color theme of the listener's own begins with the colors that are shown, and is changed on its page.
    w.scroll_up().await;
    w.click("Themes");
    w.wait().await;
    w.scroll_to("Open folder", 500.).await;
    assert!(w.host.ctx.access_nodes().iter().filter(|n| n.label == "Open folder").count() == 1 && label(&w, "Open file"));
    w.save("63-themes-below");
    i18n::set(i18n::Language::Russian);
    w.frames(40);
    w.save("63-themes-below-ru");
    w.scroll_up().await;
    w.save("63-themes-ru");
    i18n::set(i18n::Language::English);
    w.frames(40);
    w.scroll_to("New color theme", 400.).await;
    w.click("New color theme");
    w.wait().await;
    let mine = folder.join("my-colors.css");
    let text = std::fs::read_to_string(&mine).expect("a file to write in");
    assert!(w.desk().route == Route::Theme("my-colors".into()) && w.desk().extra.color_theme() == Some("my-colors"));
    assert!(css::active().accent == nord.accent && label(&w, "Suggest for everyone") && label(&w, "Open file"));
    w.save("63-theme-page-new");
    // As long as it is as it began there is no second one.
    w.go(Route::Themes).await;
    w.scroll_to("New color theme", 400.).await;
    w.click("New color theme");
    w.wait().await;
    assert!(w.desk().route == Route::Theme("my-colors".into()) && !folder.join("my-colors-2.css").exists());
    w.scroll_to("Accent", 400.).await;
    w.save("63-theme-editor-colors");
    // The app follows the file, and says what is wrong with it. An empty one is still being written.
    w.scroll_up().await;
    let orange = format!("{text}\n:root {{ --accent: #ff8800; }}\n");
    std::fs::write(&mine, format!("{orange}\n:root {{ --shadow: 3px; --radius: 4px; --muted: #444444 }}\n")).unwrap();
    for _ in 0..3 {
        w.wait().await;
    }
    assert!(css::active().accent == Some(Color::hex(0xff8800)) && w.desk().look == Look::usual(Skin::Glass), "only its colors count");
    w.save("63-theme-page-faults");
    for content in ["", &orange] {
        std::fs::write(&mine, content).unwrap();
        for _ in 0..3 {
            w.wait().await;
        }
        assert_eq!(css::active().accent, Some(Color::hex(0xff8800)));
    }
    w.save("63-theme-page-own");
    // Its card has a way to its page.
    w.go(Route::Themes).await;
    w.scroll_to("My colors", 400.).await;
    w.save("63-themes-own");
    w.click("Dracula");
    w.wait().await;
    assert!(css::active().accent != Some(Color::hex(0xff8800)) && w.desk().route == Route::Themes);
    w.click("Default");
    w.wait().await;
    assert!(w.desk().extra.color_theme().is_none() && css::active().accent == usual.accent);
    w.click("My colors");
    w.wait().await;
    w.click("Change colors");
    w.wait().await;
    w.click("Remove theme");
    w.wait().await;
    assert!(!mine.exists() && folder.join("removed/my-colors.css").is_file(), "work of one's own is kept");
    assert!(w.desk().route == Route::Themes && w.desk().extra.color_theme().is_none());
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.wait().await;
    // A file from anywhere. Its name may be that of an official theme.
    let dropped = std::env::temp_dir().join(format!("imusic-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dropped).unwrap();
    let file = dropped.join("Classic.css");
    std::fs::write(&file, "/** @name Rainy Night */\n:root { --accent: #88aaff; --bg-top: #101828; --bg-bottom: #080c14 }").unwrap();
    {
        let Walk { app, host, .. } = &mut w;
        app.0.add_theme(&mut host.ctx, &file);
    }
    w.wait().await;
    assert!(css::active().accent == Some(Color::hex(0x88aaff)) && w.desk().extra.color_theme() == Some("classic-2"));
    // One for a newer CielMusic changes nothing. The same file with a byte order mark is still the same.
    let file = dropped.join("ivy.css");
    let mut drop = |w: &mut Walk, css: &str| {
        std::fs::write(&file, css).unwrap();
        let Walk { app, host, .. } = w;
        app.0.add_theme(&mut host.ctx, &file);
    };
    drop(&mut w, "/** @name Ivy\n * @needs 99.0.0 */\n:root { --accent: #22ff44 }");
    w.wait().await;
    assert!(css::active().accent == Some(Color::hex(0x88aaff)) && !folder.join("ivy.css").exists());
    w.save("63-themes-too-new");
    for _ in 0..2 {
        drop(&mut w, "\u{feff}/** @name Ivy */\r\n:root { --accent: #22ff44 }");
        w.wait().await;
        assert!(css::active().accent == Some(Color::hex(0x22ff44)) && w.desk().extra.color_theme() == Some("ivy"));
    }
    assert!(!folder.join("ivy-2.css").exists());
    // What once was a theme of somebody else brings its colors, and only those.
    drop(&mut w, "/** @name Ivy\n * @base glass\n * @colors nord */\n:root { --radius: 3px }");
    w.wait().await;
    assert!(w.desk().extra.color_theme() == Some("ivy-2") && css::active().accent == nord.accent);
    assert!(css::classic() && w.desk().look == Look::usual(Skin::Classic));
    drop(&mut w, "/** @name Sharp\n * @base glass */\n:root { --radius: 3px }");
    w.wait().await;
    assert!(w.desk().extra.color_theme() == Some("ivy-2") && !folder.join("ivy-3.css").exists(), "there is no color in it");
    let _ = std::fs::remove_dir_all(&dropped);
    // A new color theme changes nothing by itself.
    let shown = css::active();
    w.desk().v.pane = Pane::None;
    w.go(Route::Themes).await;
    w.scroll_to("New color theme", 700.).await;
    w.click("New color theme");
    w.wait().await;
    assert!(w.desk().route == Route::Theme("my-colors".into()) && css::active() == shown, "{}", std::fs::read_to_string(folder.join("my-colors.css")).unwrap());
    assert!(label(&w, "Suggest for everyone"));
    w.app.0.use_theme_named(&mut w.host.ctx, "classic-2");
    w.wait().await;
    assert_eq!(css::active().accent, Some(Color::hex(0x88aaff)));
    w.go(Route::home()).await;
    w.click("Themes");
    w.wait().await;
    assert!(w.desk().route == Route::Themes, "the button of the bar above");
    w.save("63-themes-classic-own");
    // The settings know the way.
    w.go(Route::Settings).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    for (query, there) in [("skin", "Themes"), ("css", "Custom CSS (hot-reload)"), ("background of", "From the theme")] {
        w.desk().v.settings_query = query.into();
        w.wait().await;
        let page = w.page();
        assert!(w.host.ctx.access_nodes().iter().any(|n| n.label == there && n.rect.top() > page.bottom()), "{query} finds {there}");
        w.save(&format!("63-themes-in-settings-{query}"));
    }
    w.desk().v.settings_query.clear();
    // The file is gone: the usual colors come back.
    std::fs::remove_file(folder.join("classic-2.css")).unwrap();
    w.host.settle(&mut w.app, 4.);
    assert!(w.desk().extra.color_theme().is_none());
    let mut w = Walk::playing(SMALL).await;
    w.adjust().await;
    w.save("63-appearance-small");
    w.click("Themes");
    w.wait().await;
    w.save("63-themes-small");
    w.scroll_to("New color theme", 300.).await;
    w.save("63-themes-small-below");
    w.go(Route::Theme("classic".into())).await;
    w.save("63-theme-page-small");
    let _ = std::fs::remove_dir_all(&folder);
    css::set_theme(Default::default(), false);
    css::set_backdrop(false, false);
}
/// One JPEG of the theme in `LAB_OUT/pictures/<theme>/<number>.jpg`.
fn save_theme_picture(w: &Walk, id: &str, n: usize) {
    let folder = w.out.join("pictures").join(id);
    std::fs::create_dir_all(&folder).unwrap();
    let image = image::RgbaImage::from_raw(w.size.0, w.size.1, w.host.pixels()).expect("a full frame");
    let mut file = std::io::BufWriter::new(std::fs::File::create(folder.join(format!("{n}.jpg"))).unwrap());
    image::DynamicImage::from(image).to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 88)).unwrap();
}

/// How much was played, for every period and in every theme.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn statistics() {
    for (skin, size, tag) in [(Skin::Glass, NORMAL, "glass"), (Skin::Classic, SMALL, "classic"), (Skin::Studio, NORMAL, "studio")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        i18n::set(if skin == Skin::Studio { i18n::Language::Russian } else { i18n::Language::English });
        w.go(Route::Recents(0)).await;
        w.save(&format!("stats-{tag}-0-history"));
        w.click(tr("Statistics"));
        w.wait().await;
        for (n, period) in ["Week", "Month", "Year", "All time"].into_iter().enumerate() {
            w.click(tr(period));
            w.wait().await;
            assert_eq!(w.desk().v.counted, n);
            w.save(&format!("stats-{tag}-{}", n + 1));
        }
        i18n::set(i18n::Language::English)
    }
}
/// The pictures of `assets/themes`, for the page of each theme.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn pictures_of_the_themes() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
    let files = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "css"));
    let mut themes: Vec<_> = files.filter(|p| std::fs::read_to_string(p).unwrap().contains("@base")).map(|p| p.file_stem().unwrap().to_str().unwrap().to_owned()).collect();
    themes.sort();
    let mut w = Walk::scaled((1280, 800), 1.15).await;
    w.play("water", 1, 74_000, true).await;
    w.go(Route::Themes).await;
    for id in &themes {
        w.app.0.use_theme_named(&mut w.host.ctx, id);
        // A background is part of the theme here. Without one the cover is seen as always.
        css::set_backdrop(css::theme_has_bg(), false);
        let mut views = vec![(list("m_rain"), Pane::None), (Route::home(), Pane::None), (Route::item("ym:artist:juno"), Pane::Queue), (Route::home(), Pane::Lyrics)];
        // That version has a light side too, and writes the name of the listener below its sidebar.
        let account = w.desk().pages.get(&Route::Profile).cloned();
        if css::studio() {
            // Home shows most of it, so that comes first.
            views.swap(0, 1);
            views.push((Route::home(), Pane::None));
            w.desk().pages.insert(Route::Profile, Arc::new(Page::Profile(Default::default())));
        }
        let count = views.len();
        for (n, (route, pane)) in views.into_iter().enumerate() {
            w.desk().extra.appearance = if n == 4 { Appearance::Light } else { Appearance::Dark };
            w.go(route.clone()).await;
            w.desk().v.pane = pane;
            w.at(Vec2::ZERO);
            w.wait().await;
            w.host.settle(&mut w.app, 1.);
            save_theme_picture(&w, id, n + 1);
            w.desk().v.pane = Pane::None;
        }
        // The page where themes and color themes are chosen.
        w.desk().extra.appearance = Appearance::Dark;
        w.desk().themes.adjusting = false;
        w.go(Route::Themes).await;
        w.scroll_up().await;
        w.at(Vec2::ZERO);
        w.wait().await;
        w.host.settle(&mut w.app, 1.);
        save_theme_picture(&w, id, count + 1);
        // The settings of the theme: corners, sizes and what belongs to the version.
        w.adjust().await;
        let (anchor, at) = if css::studio() { ("Corners of buttons", 260.) } else { ("Corners of the panels", 230.) };
        w.scroll_to(anchor, at).await;
        w.at(Vec2::ZERO);
        w.wait().await;
        w.host.settle(&mut w.app, 1.);
        save_theme_picture(&w, id, count + 2);
        w.desk().extra.appearance = Default::default();
        if let Some(account) = account {
            w.desk().pages.insert(Route::Profile, account);
        }
    }
    css::set_theme(Default::default(), false);
    css::set_backdrop(false, false);
}

/// The update offer and the release notes in every theme, dark and light.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn update_views_in_every_theme() {
    for skin in [Skin::Glass, Skin::Classic, Skin::Studio] {
        let tag = match skin {
            Skin::Glass => "glass",
            Skin::Classic => "classic",
            Skin::Studio => "studio",
        };
        for (appearance, mode) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
            if skin != Skin::Studio && appearance == Appearance::Light {
                continue;
            }
            let mut w = Walk::playing((1340, 844)).await;
            w.app.0.set_skin(&mut w.host.ctx, skin);
            w.desk().extra.appearance = appearance;
            w.go(Route::home()).await;
            w.desk().v.pane = Pane::None;
            w.at(Vec2::ZERO);
            w.desk().updater.preview_offer("0.2.2", 12_345_678);
            w.frames(45);
            w.host.settle(&mut w.app, 1.);
            w.save(&format!("update-{tag}-{mode}"));
            let now = w.host.ctx.time;
            w.desk().updater.dismiss(now);
            w.frames(45);
            w.host.settle(&mut w.app, 1.);
            w.save(&format!("chip-{tag}-{mode}"));
            w.desk().updater = Default::default();
            w.desk().news = Some(crate::updater::News::preview());
            w.frames(45);
            w.host.settle(&mut w.app, 1.);
            w.save(&format!("news-{tag}-{mode}"));
        }
    }
}

/// The screenshots of the README, in Russian. `LAB_OUT` receives `<name>.png`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn screenshots_for_readme() {
    let mut w = Walk::scaled((1480, 940), 1.1).await;
    i18n::set(i18n::Language::Russian);
    w.play("water", 1, 74_000, true).await;
    w.desk().extra.appearance = Appearance::Dark;
    let shots = [
        ("glass", Skin::Glass, Route::home(), Pane::Lyrics),
        ("classic", Skin::Glass, list("m_rain"), Pane::Queue),
        ("spotify", Skin::Classic, list("m_rain"), Pane::Queue),
        ("studio", Skin::Studio, Route::home(), Pane::None),
        ("artist", Skin::Studio, Route::item("ym:artist:juno"), Pane::None),
        ("statistics", Skin::Glass, Route::Recents(0), Pane::None),
        ("themes", Skin::Classic, Route::Themes, Pane::None),
    ];
    for (name, skin, route, pane) in shots {
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.desk().v.counting = true;
        w.desk().v.counted = 1;
        w.go(route).await;
        w.desk().v.pane = pane;
        w.at(Vec2::ZERO);
        w.wait().await;
        w.host.settle(&mut w.app, 1.);
        w.save(name);
    }
    i18n::set(i18n::Language::English);
}
/// Songs that share a word in their names are no list to listen to: the other results of a search
/// stay out of the queue, wherever on its page the song was pressed.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_song_from_the_search_comes_alone() {
    let mut w = Walk::new(NORMAL).await;
    w.go(Route::Search("vera".into())).await;
    let page = w.desk().pages[&Route::Search("vera".into())].clone();
    let Page::Search(found) = page.as_ref() else { panic!("results") };
    assert!(found.tracks.len() > 3 && page.playback().is_none());
    for filter in [0, 1] {
        w.desk().v.search_filter = filter;
        // The second song has the name of its album, which is on the page too.
        for song in [&found.tracks[0], &found.tracks[2]] {
            w.wait().await;
            let row = w.host.ctx.access_nodes().iter().find(|n| n.label.contains(&song.title) && n.rect.left() > 330. && n.rect.height() > 30.).expect("a row").rect;
            // The album in the middle of the row is a link.
            w.press(vec2(row.left() + 300., row.center().y));
            w.wait().await;
            let audio = w.desk().audio.clone();
            assert_eq!(audio.now_playing.as_ref().map(|t| &t.uri), Some(&song.uri), "filter {filter}");
            let next: Vec<_> = audio.upcoming.iter().map(|i| i.track.title.clone()).collect();
            assert!(next.is_empty() && audio.context_uri.is_empty(), "{next:?} would follow");
            assert_eq!(audio.context_label, song.title);
        }
    }
}
/// Back and forward are two halves of one button, and Home stands next to the search.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_line_above_the_page() {
    let mut w = Walk::scaled((1500, 900), 1.5).await;
    let (back, forward) = (w.node("Back").is_none(), w.node("Forward").is_none());
    assert!(back && forward, "there is nowhere to go yet");
    w.go(list("m_rain")).await;
    w.go(Route::item("ym:artist:juno")).await;
    w.desk().history_back();
    w.wait().await;
    let [back, forward, home, field] = ["Back", "Forward", "Home", "Search"].map(|n| {
        let all = w.host.ctx.access_nodes().iter().filter(|x| x.label == n && x.rect.top() < 70.);
        all.map(|x| x.rect).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("no {n:?} above the page"))
    });
    assert!(back.right() == forward.left() && back.width() == forward.width(), "{back:?} {forward:?}");
    assert!(forward.right() < home.left() && home.right() < field.left() && field.left() - home.right() < 16., "{home:?} {field:?}");
    assert!(w.host.ctx.access_nodes().iter().filter(|x| x.label == "Home").count() == 1, "it left the panel");
    w.at(vec2(700., 500.));
    w.frames(30);
    w.save("62-line-rest");
    w.at(back.center());
    w.frames(30);
    w.save("62-line-back");
    w.at(forward.center());
    for n in 0..8 {
        w.frames(2);
        w.save(&format!("62-line-flows-{n}"))
    }
    w.frames(20);
    w.save("62-line-forward");
    w.at(back.center());
    w.events(&[E::PointerDown]);
    for n in 0..4 {
        w.frames(4);
        w.save(&format!("62-line-press-{n}"))
    }
    w.events(&[E::PointerUp]);
    w.wait().await;
    assert_eq!(w.uri(), Route::home().uri(), "one step back from the playlist");
    w.save("62-line-home");
    assert!(w.host.ctx.access_nodes().iter().all(|x| x.label != "Back"));
    w.press(forward.center());
    w.wait().await;
    assert_eq!(w.uri(), "ym:playlist:m_rain");
    w.at(home.center());
    w.events(&[E::PointerDown]);
    w.frames(12);
    w.save("62-line-home-held");
    w.events(&[E::PointerUp]);
    w.wait().await;
    assert_eq!(w.uri(), Route::home().uri());
    // The narrowest page there is.
    let mut w = Walk::playing(SMALL).await;
    w.desk().v.pane = Pane::Queue;
    w.wait().await;
    w.save("62-line-small");
    let field = w.desk().v.search_rect;
    assert!(field.width() > 90., "{field:?}");
}
/// Next to the search of the Classic version a name slides out over the buttons behind it, and
/// they are still found below it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn names_slide_out_next_to_the_search() {
    const PLACES: [&str; 3] = ["Themes", "Recents", "Local files"];
    for (size, tag) in [((760, 540), "small"), (NORMAL, "normal"), (WIDE, "wide")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.wait().await;
        assert!(w.node("Mini player").is_none() && w.node("Full screen").is_none(), "{tag}: they are in the menu");
        let places = |w: &Walk| PLACES.map(|name| w.node(name).unwrap_or_else(|| panic!("{tag}: no {name:?}")).rect);
        let before = places(&w);
        let field = w.desk().v.search_rect;
        assert!(field.right() < before[0].left() && before.is_sorted_by(|a, b| (a.right() - b.left()).abs() < 0.01), "{tag}: {field:?} {before:?}");
        assert!(before.iter().all(|b| b.height() == 64. && b.width() == 58.), "{tag}: {before:?}");
        assert!(before[2].right() < w.node("Profile and settings").unwrap().rect.left(), "{tag}: {before:?}");
        w.save(&format!("64-{tag}-rest"));
        for (n, a) in before.iter().enumerate() {
            w.at(a.center());
            w.frames(7);
            w.save(&format!("64-{tag}-{n}-comes"));
            w.frames(50);
            w.save(&format!("64-{tag}-{n}-there"));
            assert_eq!(places(&w), before, "{tag}: nothing moves");
            // It goes as softly as it came: no frame takes much of it, least of all the last ones.
            let spot = (a.center() - vec2(18., 0.)) * w.host.ctx.pixels_per_point;
            let ground = |w: &Walk| w.host.pixels()[(spot.y as usize * w.size.0 as usize + spot.x as usize) * 4] as i32;
            let mut seen = vec![ground(&w)];
            w.at(vec2(before[0].left() - 300., 300.));
            for frame in 0..60 {
                seen.push(ground(&w));
                if frame % 4 == 0 && frame < 28 {
                    w.save(&format!("64-{tag}-{n}-goes-{:02}", frame));
                }
                w.frames(1);
            }
            let (from, to) = (seen[0], seen[60]);
            let most = seen.windows(2).map(|s| (s[0] - s[1]).abs()).max().unwrap();
            assert!(from - to > 20 && most * 6 <= from - to, "{tag} {n}: {most} at once, {seen:?}");
        }
        for (n, route) in [(0, Route::Themes), (1, Route::Recents(0)), (2, Route::Files)] {
            // From the button before it, whose name lies over this one, and no further than its corner.
            w.at(before[n.max(1) - 1].center());
            w.frames(50);
            w.press(before[n].min + vec2(0.5, 0.5));
            w.wait().await;
            assert_eq!(w.desk().route, route, "{tag}");
        }
    }
}
/// A panel next to the page leaves what is on the page where it is, whatever the scale.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_panel_does_not_move_the_page() {
    for ppp in [1., 1.09, 1.1, 1.25] {
        let mut w = Walk::scaled((1500, 900), ppp).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.play("water", 1, 74_000, true).await;
        for (route, name) in [(Route::home(), "Daily Mix 1"), (list("kitchen"), "The Other Shore"), (Route::Search("water".into()), "All")] {
            w.go(route).await;
            for n in 0..20 {
                w.desk().extra.library_width = 281. + n as f32 * 0.7;
                let [closed, open] = [Pane::None, Pane::Details].map(|pane| {
                    w.desk().v.pane = pane;
                    w.frames(4);
                    let page = w.desk().v.library_edge.right();
                    let all = w.host.ctx.access_nodes().iter().filter(|n| n.label == name && n.rect.left() > page);
                    all.map(|n| n.rect.left()).reduce(f32::min).unwrap_or_else(|| panic!("no widget named {name:?}"))
                });
                assert!((closed - open).abs() < 0.05, "{name} at {ppp}, library {n}: {closed} {open}");
            }
        }
    }
}
/// The cover of a card lands where the page has it, also when the page comes late, and nothing
/// about it changes at once after that.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn covers_land_without_a_jolt() {
    for (skin, ppp) in [(Skin::Classic, 1.), (Skin::Classic, 1.09), (Skin::Glass, 1.), (Skin::Glass, 1.25)] {
        for name in ["Daily Mix 3", "Juno Vale"] {
            let mut w = Walk::scaled((1500, 1000), ppp).await;
            w.app.0.set_skin(&mut w.host.ctx, skin);
            w.wait().await;
            let p = w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.left() > 330.).expect("a card").rect.center();
            w.press(p);
            w.at(Vec2::ZERO);
            let (mut old, mut landed): (Vec<u8>, _) = (Vec::new(), 0);
            for n in 0..90 {
                w.frames(1);
                tokio::time::sleep(Duration::from_millis(12)).await;
                let v = &w.desk_ref().v;
                let Some(hero) = v.hero_current.as_ref().map(|h| h.1) else { continue };
                if let Some(to) = v.cover_morph.as_ref().map(|m| m.to) {
                    // The page itself still slides in from the side by a few points, and the cover with it.
                    let by = hero.min - to.min;
                    assert!((-0.01..20.).contains(&by.x) && by.y.abs() < 0.01 && (hero.size() - to.size()).length() < 0.01, "{skin:?} {ppp} {name}: {hero:?} {to:?}");
                }
                let now = w.host.pixels();
                // Within the circle of an artist too.
                let a = Rect::from_center_size(hero.center() * ppp, hero.size() * ppp * 0.7);
                let (x, y) = (a.left() as usize..a.right() as usize, a.top() as usize..a.bottom() as usize);
                let width = w.size.0 as usize;
                let most = y.flat_map(|y| x.clone().map(move |x| (y * width + x) * 4)).filter(|_| !old.is_empty()).map(|i| (0..3).map(|c| now[i + c].abs_diff(old[i + c])).max().unwrap()).max();
                old = now;
                // The page is there and the cover has flown for longer than it takes.
                landed += 1;
                if landed > 18 {
                    assert!(most.unwrap_or(0) < 40, "{skin:?} {ppp} {name}, frame {n}: a jump of {most:?}")
                }
            }
            assert!(landed > 40 && w.desk().v.cover_morph.is_none(), "{skin:?} {ppp} {name}: {landed}")
        }
    }
}
/// The lyrics of the big player are in their place from the first frame to the last, at the line
/// that is sung, however the rest moves.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn lyrics_stay_while_the_player_moves() {
    for (skin, full, size) in [(Skin::Classic, true, NORMAL), (Skin::Glass, true, NORMAL), (Skin::Glass, false, NORMAL), (Skin::Classic, false, SMALL), (Skin::Glass, false, SMALL)] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        if full { w.desk().full_screen() } else { w.desk().expand_player() }
        w.wait().await;
        let lines = ["It's a long wa", "A long way dow", "I count the st", "And start agai", "Your coat stil", "The kettle cli", "I leave the ha", "The road is th", "The river does"];
        let words = |w: &Walk| {
            let all = w.host.ctx.access_nodes().iter().filter_map(|n| Some((lines.iter().position(|l| n.label.starts_with(l))?, n.rect)));
            all.map(|(n, r)| (n, (r.left() * 50.).round() as i32, (r.top() * 50.).round() as i32)).collect::<Vec<_>>()
        };
        for ms in [74_000, 20_000] {
            w.desk().player.seek_ms(ms);
            w.wait().await;
            let mut seen: Vec<Vec<_>> = Vec::new();
            for part in ["open", "close", "again", "leave", "enter"] {
                match part {
                    "leave" | "enter" => w.desk().v.expanded = part == "enter",
                    _ => {
                        let mode = w.desk().v.stage.mode;
                        w.desk().show_mode(1 - mode)
                    }
                }
                for _ in 0..40 {
                    w.frames(1);
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    seen.push(words(&w))
                }
                w.wait().await;
            }
            w.desk().show_mode(0);
            w.wait().await;
            seen.retain(|v| !v.is_empty());
            assert!(seen.len() > 60 && seen.iter().all(|v| *v == seen[0]), "{skin:?} {full} {size:?} {ms}: {:?}", seen.iter().collect::<HashSet<_>>());
        }
    }
}
/// Menus come out of the button or the line they belong to and flow back into it, also after a choice.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn menus_grow_and_flow_back() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "sp")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(list("m_rain")).await;
        let row = w.top("Cabin 412");
        w.at(row);
        w.wait().await;
        let dots = w.host.ctx.access_nodes().iter().find(|n| n.label == "Song options" && (n.rect.center().y - row.y).abs() < 40.).expect("three dots in the line").rect;
        w.press(dots.center());
        for n in 0..8 {
            w.frames(3);
            w.save(&format!("menu-0-{tag}-row-{n}"));
        }
        w.wait().await;
        assert_eq!(w.desk().v.menu_anchor, Some(dots), "{tag}");
        w.save(&format!("menu-1-{tag}-row"));
        let sub = w.find("Add to playlist").expect("a line with more behind it");
        w.at(sub);
        for n in 0..3 {
            w.frames(4);
            w.save(&format!("menu-2-{tag}-sub-{n}"));
        }
        w.wait().await;
        w.save(&format!("menu-3-{tag}-sub"));
        // Back over another line the submenu goes, and the menu stays.
        let next = w.find("Add to queue").expect("a line without more");
        w.at(next);
        w.wait().await;
        assert!(w.desk().v.menu.is_some() && w.desk().v.submenu.is_none(), "{tag}: only the submenu goes");
        let queued = |w: &mut Walk| w.desk().audio.upcoming.iter().filter(|u| matches!(u.source, imusic_player::UpcomingSource::UserQueue(_))).count();
        let before = queued(&mut w);
        w.click("Add to queue");
        for n in 0..4 {
            w.frames(2);
            w.save(&format!("menu-4-{tag}-chosen-{n}"));
            assert!(w.desk().menu_leaves(), "{tag}: it flows back after a choice");
        }
        // On its way out it is in nobody's way: another menu opens at once.
        w.right_press(row);
        w.frames(6);
        w.save(&format!("menu-5-{tag}-again"));
        w.wait().await;
        assert!(w.desk().v.menu.is_some() && !w.desk().menu_leaves() && w.desk().v.menu_anchor.is_none(), "{tag}: a second menu");
        assert!(w.desk().v.submenu.is_none(), "{tag}: lines that grew past the pointer open nothing");
        assert_eq!(queued(&mut w), before + 1, "{tag}: one press adds one song");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.desk().v.menu.is_none() && w.desk().v.menu_exit.is_none(), "{tag}: nothing is left");
    }
}
/// The menu of the player goes back into its button bit by bit, up to the last frame.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_menu_of_the_player_flows_back() {
    use rust_glass::widgets::popup::popup_cover;
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "sp")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.wait().await;
        w.click("More controls");
        w.wait().await;
        w.save(&format!("more-{tag}-open"));
        w.tap(Key::Escape);
        let mut covers = vec![1.];
        for n in 0..40 {
            w.save(&format!("more-{tag}-back-{n:02}"));
            covers.push(popup_cover(&mut w.host.ctx, Desk::more_id()));
            w.frames(1);
        }
        let step = covers.windows(2).map(|c| c[0] - c[1]).fold(0., f32::max);
        assert!(covers.last() == Some(&0.) && step < 0.25, "{tag}: it goes at once: {covers:?}");
        assert!(covers.windows(2).all(|c| c[1] <= c[0]), "{tag}: it comes back: {covers:?}");
        // One that is asked for on its way back does not flash.
        w.click("More controls");
        w.wait().await;
        w.tap(Key::Escape);
        w.frames(9);
        let left = popup_cover(&mut w.host.ctx, Desk::more_id());
        assert!(left > 0. && left < 1., "{tag}: {left}");
        w.click("More controls");
        for n in 0..8 {
            w.save(&format!("more-{tag}-again-{n}"));
            w.frames(1);
        }
        w.wait().await;
        assert_eq!(popup_cover(&mut w.host.ctx, Desk::more_id()), 1.);
        w.tap(Key::Escape);
        w.wait().await;
    }
}
/// The key on the player opens a menu that moves the song, or all songs, into another key.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_song_goes_into_another_key() {
    use crate::transpose::MusicKey;
    for (tag, skin) in [("glass", Skin::Glass), ("sp", Skin::Classic)] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.wait().await;
        let song = w.desk().audio.now_playing.clone().expect("a song");
        w.desk().give_tempo(&song.uri);
        w.wait().await;
        let tempo = w.desk().tempo(&song.uri).cloned().expect("a tempo");
        let own = MusicKey::camelot(&tempo.key).expect("a key");
        let on_bar = |key: MusicKey| format!("{} {}", tr("Key"), key.place());
        let shift = |w: &mut Walk| w.desk().extra.transpose.of(&song.uri);
        w.click(&on_bar(own));
        for f in 0..6 {
            w.save(&format!("key-{tag}-open-{f}"));
            w.frames(4);
        }
        w.wait().await;
        w.save(&format!("key-{tag}-0"));
        assert!(w.node(&own.name()).is_some(), "the piano names its keys");
        // A press on the bar below it closes it, also where there is nothing, and next to the key.
        let bar = w.node(&on_bar(own)).expect("the key on the bar").rect;
        let empty = |p: &Vec2| w.host.ctx.access_nodes().iter().all(|n| !n.role.clickable() || !n.rect.expand(3.).contains(*p));
        let player = w.desk_ref().v.floating[0];
        let places = (0..400).map(|n| vec2(player.left() + (n % 100) as f32 * player.width() / 100., player.bottom() - 6. - (n / 100) as f32 * 8.));
        let below = places.filter(empty).min_by(|a, b| (a.x - bar.center().x).abs().total_cmp(&(b.x - bar.center().x).abs())).expect("an empty place");
        for at in [below, bar.min + vec2(4., 4.), bar.max - vec2(6., 6.)] {
            assert!(w.host.ctx.popup_open(Desk::key_menu_id()));
            w.press(at);
            w.wait().await;
            assert!(!w.host.ctx.popup_open(Desk::key_menu_id()), "still open after a press at {at:?}, the key is at {bar:?}");
            w.click(&on_bar(own));
            w.wait().await;
        }

        w.click(&own.moved(2).name());
        w.wait().await;
        assert_eq!(shift(&mut w), 2);
        assert!(w.node(&on_bar(own.moved(2))).is_some(), "the player shows the new key");
        w.save(&format!("key-{tag}-1"));
        w.click(tr("A semitone lower"));
        w.click(tr("A semitone lower"));
        w.click(tr("A semitone lower"));
        w.wait().await;
        assert_eq!(shift(&mut w), -1);
        assert_eq!(w.desk().extra.transpose.all, 0);
        w.click(tr("For all songs"));
        w.wait().await;
        assert_eq!((w.desk().extra.transpose.all, w.desk().extra.transpose.songs.len()), (-1, 0));
        w.save(&format!("key-{tag}-2"));
        w.click(tr("A semitone higher"));
        assert_eq!((w.desk().extra.transpose.all, shift(&mut w)), (0, 0));
        w.click(&own.moved(-5).name());
        w.click(tr("Auto"));
        w.wait().await;
        assert_eq!((shift(&mut w), w.desk().extra.transpose.songs.len()), (0, 0));
        for _ in 0..14 {
            w.click(tr("A semitone higher"));
        }
        assert_eq!(shift(&mut w), 12, "an octave is the end");
        w.wait().await;
        w.save(&format!("key-{tag}-3"));
        w.tap(Key::Escape);
        for f in 0..6 {
            w.save(&format!("key-{tag}-close-{f}"));
            w.frames(4);
        }
        w.wait().await;
        assert!(w.node(tr("For all songs")).is_none());

        // The other way in, for songs whose key nobody knows.
        w.desk().mixer.tempos.clear();
        // They may be asked for once more, for a queue that has got another length.
        w.wait().await;
        w.desk().mixer.tempos.clear();
        w.click(tr("More controls"));
        w.wait().await;
        w.click(tr("Key"));
        w.wait().await;
        w.save(&format!("key-{tag}-4"));
        let (steps, piano) = (w.node(tr("A semitone lower")).is_some(), w.node(&own.name()).is_some());
        assert!(steps && !piano, "no piano without a key: {steps} {piano}, {:?}", w.desk().mixer.tempos.len());
        w.click(tr("Auto"));
        w.tap(Key::Escape);
        w.go(Route::Settings).await;
        w.scroll_to(tr("A semitone higher"), 400.).await;
        w.save(&format!("key-{tag}-5"));
    }
}
/// The BPM on the player open a menu that plays the song, or all songs, at another tempo.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_song_plays_at_another_tempo() {
    use crate::{song_tempo::percent, transpose::MusicKey};
    for (tag, skin) in [("glass", Skin::Glass), ("sp", Skin::Classic)] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.wait().await;
        let song = w.desk().audio.now_playing.clone().expect("a song");
        w.desk().give_tempo(&song.uri);
        w.wait().await;
        let tempo = w.desk().tempo(&song.uri).cloned().expect("a tempo");
        let own = tempo.bpm.round();
        let on_bar = |bpm: f32| format!("{bpm:.0} BPM");
        let key = format!("{} {}", tr("Key"), tempo.key);
        let bpm = |w: &mut Walk| (tempo.bpm * w.desk().extra.paces.of(&song.uri)).round();
        // Each of the two tells what it is for.
        for (n, (name, hint)) in [(on_bar(own), tr("Change the tempo")), (key.clone(), tr("Change the key"))].into_iter().enumerate() {
            let a = w.node(&name).unwrap_or_else(|| panic!("{name}")).rect;
            w.at(a.center());
            w.frames(70);
            w.save(&format!("bpm-{tag}-hint-{n}"));
            assert!(!hint.is_empty());
        }
        w.click(&on_bar(own));
        for f in 0..6 {
            w.save(&format!("bpm-{tag}-open-{f}"));
            w.frames(4);
        }
        w.wait().await;
        w.save(&format!("bpm-{tag}-0"));
        assert!(w.host.ctx.popup_open(Desk::tempo_menu_id()) && !w.host.ctx.popup_open(Desk::key_menu_id()));
        assert!(w.node(&MusicKey::camelot(&tempo.key).expect("a key").name()).is_none(), "no piano here");
        for _ in 0..5 {
            w.click(tr("A little faster"));
        }
        w.wait().await;
        assert_eq!(bpm(&mut w), own + 5.);
        assert!(w.node(&on_bar(own + 5.)).is_some(), "the player shows the new tempo");
        assert_eq!(w.desk().audio.speed(), w.desk().extra.paces.of(&song.uri));
        w.save(&format!("bpm-{tag}-1"));
        // The slider: its middle is the tempo of the song.
        let slider = w.host.ctx.access_nodes().iter().filter(|n| n.label == tr("Tempo")).map(|n| n.rect).next_back().expect("a slider");
        w.press(vec2(slider.left() + slider.width() * 0.75, slider.center().y));
        w.wait().await;
        w.save(&format!("bpm-{tag}-2"));
        assert!((bpm(&mut w) - tempo.bpm * 1.25).abs() < 4., "{} of {own}", bpm(&mut w));
        assert_eq!(w.desk().extra.paces.all, 1.);
        // Neither the menu nor the player moves while it is dragged, or the slider would leave the pointer.
        let still = |w: &Walk| {
            let bpm = w.host.ctx.access_nodes().iter().find(|n| n.label.ends_with(" BPM")).expect("the tempo").rect;
            let rect = |label: &str| w.node(label).unwrap_or_else(|| panic!("{label}")).rect;
            (rect(tr("Auto")), rect(&key), bpm.right())
        };
        let (places, at) = (still(&w), |k: f32| vec2(slider.left() + slider.width() * k, slider.center().y));
        w.at(at(0.75));
        w.events(&[E::PointerDown]);
        let mut before = f32::MAX;
        for n in 0..=60 {
            w.at(at(0.75 - n as f32 * 0.01));
            w.frames(2);
            assert_eq!(still(&w), places, "{tag}: step {n}");
            let now = bpm(&mut w);
            assert!(now <= before, "{tag}: from {before} to {now}");
            before = now
        }
        // The knob ends a little before the track does.
        assert!((0.58..0.66).contains(&(before / own)), "{before} of {own}");
        w.save(&format!("bpm-{tag}-2-dragged"));
        w.at(at(0.75));
        w.events(&[E::PointerUp]);
        w.wait().await;
        w.click(tr("For all songs"));
        w.wait().await;
        let pace = w.desk().extra.paces.all;
        assert!(pace > 1.2 && w.desk().extra.paces.songs.is_empty());
        w.click(tr("Auto"));
        w.wait().await;
        assert_eq!((w.desk().extra.paces.all, bpm(&mut w)), (1., own));
        w.click(tr("A little slower"));
        w.wait().await;
        assert_eq!((w.desk().extra.paces.all, bpm(&mut w), w.desk().extra.paces.songs.len()), (1., own - 1., 1));
        // The key has a menu of its own, and one closes the other.
        w.tap(Key::Escape);
        for f in 0..6 {
            w.save(&format!("bpm-{tag}-close-{f}"));
            w.frames(4);
        }
        w.wait().await;
        assert!(w.node(tr("For all songs")).is_none());
        w.click(&key);
        w.wait().await;
        w.save(&format!("bpm-{tag}-3-key"));
        assert!(w.host.ctx.popup_open(Desk::key_menu_id()) && !w.host.ctx.popup_open(Desk::tempo_menu_id()));
        // Its steps move nothing either.
        let place = |w: &Walk| (w.node(tr("Auto")).expect("the menu").rect, w.node(&on_bar(own - 1.)).expect("the tempo").rect);
        let places = place(&w);
        for n in 0..12 {
            w.click(tr("A semitone higher"));
            for _ in 0..4 {
                w.frames(1);
                assert_eq!(place(&w), places, "{tag}: semitone {n}");
            }
        }
        w.save(&format!("bpm-{tag}-3-key-moved"));
        w.click(tr("Auto"));
        w.wait().await;
        w.click(&on_bar(own - 1.));
        w.wait().await;
        w.save(&format!("bpm-{tag}-4-both"));
        assert!(!w.host.ctx.popup_open(Desk::key_menu_id()), "both are open");
        if w.host.ctx.popup_open(Desk::tempo_menu_id()) {
            w.tap(Key::Escape);
            w.wait().await;
        }

        // The other way in, for songs whose tempo nobody knows. It goes by percent.
        w.wait().await;
        w.desk().mixer.tempos.clear();
        w.click(tr("More controls"));
        w.wait().await;
        w.save(&format!("bpm-{tag}-5-more"));
        w.click(tr("Tempo"));
        w.wait().await;
        w.desk().mixer.tempos.clear();
        w.click(tr("Auto"));
        for _ in 0..3 {
            w.click(tr("A little slower"));
        }
        w.wait().await;
        w.save(&format!("bpm-{tag}-6-unknown"));
        assert_eq!(percent(w.desk().extra.paces.of(&song.uri)), "−3%");
        w.tap(Key::Escape);
        w.go(Route::Settings).await;
        w.scroll_to(tr("Tempo of all songs"), 400.).await;
        w.save(&format!("bpm-{tag}-7-settings"));
        w.click(&format!("{} (1)", tr("Reset")));
        w.wait().await;
        assert!(w.desk().extra.paces.songs.is_empty());
    }
}
/// Music has no key on its player. The menu there leads to it.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_key() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    let song = w.desk().audio.now_playing.clone().expect("a song");
    for (tag, light) in [("dark", false), ("light", true)] {
        w.desk().extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        w.wait().await;
        w.click(tr("More controls"));
        w.wait().await;
        w.save(&format!("am-key-{tag}-0-menu"));
        w.click(tr("Key"));
        w.frames(5);
        w.save(&format!("am-key-{tag}-1-opens"));
        w.wait().await;
        w.click(tr("A semitone higher"));
        w.click(tr("A semitone higher"));
        w.wait().await;
        w.save(&format!("am-key-{tag}-2"));
        assert_eq!(w.desk().extra.transpose.of(&song.uri), 2, "{tag}");
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.node(tr("For all songs")).is_none(), "{tag}: it goes away");
        w.click(tr("More controls"));
        w.wait().await;
        w.save(&format!("am-key-{tag}-3-shown"));
        w.click(tr("Key"));
        w.wait().await;
        w.click(tr("Auto"));
        w.wait().await;
        assert_eq!(w.desk().extra.transpose.of(&song.uri), 0, "{tag}");
        w.tap(Key::Escape);
        w.wait().await;
        // The tempo is the line below it.
        w.click(tr("More controls"));
        w.wait().await;
        w.click(tr("Tempo"));
        w.wait().await;
        w.click(tr("A little slower"));
        w.click(tr("A little slower"));
        w.wait().await;
        w.save(&format!("am-key-{tag}-4-tempo"));
        assert!(w.desk().extra.paces.of(&song.uri) < 1., "{tag}");
        w.click(tr("Auto"));
        w.tap(Key::Escape);
        w.wait().await;
        assert!(w.desk().extra.paces == Default::default(), "{tag}");
    }
    w.desk().extra.appearance = Default::default();
}
/// The glass of Music is chosen between its light side and the wide player, and only there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_glass() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (look, tag) in [(Appearance::Dark, "dark"), (Appearance::Light, "light")] {
        w.desk().extra.appearance = look;
        w.desk().v.pane = Pane::None;
        w.adjust().await;
        w.save(&format!("am-glass-{tag}-settings"));
        assert_eq!(w.desk().v.studio.bright, look == Appearance::Light, "the color of the playlist before is gone");
        let y = |w: &Walk, label: &str| w.host.ctx.access_nodes().iter().find(|n| n.label == label).map(|n| n.rect.top());
        let (side, clear, player) = (y(&w, "Light"), y(&w, "Clear"), y(&w, "Player along the whole bottom edge"));
        assert!(side.is_some() && side < clear && clear < player, "{side:?} {clear:?} {player:?}");
        for label in ["Transparency", "Blur", "Refraction", "Edge highlights"] {
            assert!(y(&w, label).is_some(), "{label}")
        }
        for route in [Route::Settings, Route::Theme("studio".into()), Route::Themes] {
            w.go(route.clone()).await;
            assert!(y(&w, "Player along the whole bottom edge").is_none() && y(&w, "Transparency").is_none(), "{route:?} is no place for them");
        }
        let usual = w.host.ctx.theme.glass_tint;
        for preset in ["Clear", "Default", "Tinted"] {
            w.adjust().await;
            w.scroll_to("Clear", 500.).await;
            let line = w.node("Clear").expect("the glass is there").rect.center().y;
            let at = w.host.ctx.access_nodes().iter().find(|n| n.label == preset && (n.rect.center().y - line).abs() < 1.).expect(preset).rect.center();
            w.press(at);
            w.wait().await;
            w.go(list("m_road")).await;
            w.desk().v.pane = Pane::Queue;
            w.wait().await;
            w.save(&format!("am-glass-{tag}-{}", preset.to_lowercase()));
            assert_eq!(w.host.ctx.theme.glass_tint == usual, preset == "Default", "{preset}");
            w.desk().v.pane = Pane::None
        }
        w.desk().extra.glasses.clear()
    }
    w.desk().extra.appearance = Default::default();
}
/// Music among the themes: it comes with its pictures, and its page leads to its light side.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_theme_page() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    i18n::set(i18n::Language::Russian);
    w.go(Route::home()).await;
    w.save("am-theme-0-home-ru");
    // At the top of the sidebar.
    w.click(tr("Themes"));
    w.wait().await;
    assert_eq!(w.desk().route, Route::Themes);
    w.save("am-theme-1-themes");
    w.go(Route::Theme("studio".into())).await;
    w.save("am-theme-3-music");
    w.click(tr("Theme settings"));
    w.wait().await;
    w.scroll_to(tr("Light"), 500.).await;
    w.click(tr("Light"));
    w.wait().await;
    w.save("am-theme-3-music-light");
    assert!(w.desk().extra.appearance == Appearance::Light && w.desk().v.studio.bright);
    w.scroll_up().await;
    w.click(tr("Themes"));
    w.wait().await;
    w.save("am-theme-2-themes-light");
    w.go(Route::Theme("studio".into())).await;
    w.click(tr("Next picture"));
    w.wait().await;
    w.save("am-theme-4-music-next");
    let down = [E::PointerMoved(vec2(1300., 500.)), E::Scroll(vec2(0., -500.))];
    w.events(&down);
    w.wait().await;
    w.save("am-theme-4-music-below");
    w.adjust().await;
    w.scroll_to(tr("Dark"), 300.).await;
    w.click(tr("Dark"));
    w.wait().await;
    assert!(!w.desk().v.studio.bright);
    let before = w.desk().extra.theme_switch("wide-player");
    for on in [!before, before] {
        w.click(tr("Player along the whole bottom edge"));
        w.wait().await;
        assert_eq!(w.desk().extra.theme_switch("wide-player"), on);
    }
    // The colors of a theme are dark. They go when the light side is chosen.
    w.click(tr("Light"));
    w.wait().await;
    w.app.0.use_theme_named(&mut w.host.ctx, "sakura");
    w.wait().await;
    w.save("am-theme-6-sakura");
    assert!(w.desk().extra.color_theme().is_some() && !w.desk().v.studio.bright);
    w.click(tr("Light"));
    w.wait().await;
    assert!(w.desk().extra.color_theme().is_none() && w.desk().v.studio.bright, "the light side comes");
    w.click(tr("Dark"));
    w.wait().await;
    w.save("am-theme-5-music-dark");
    i18n::set(i18n::Language::English);
    w.desk().extra.appearance = Default::default();
}
/// The mark of the chosen filter runs to the next one, and nothing else in the line lights up.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_mark_runs_between_filters() {
    for (tag, skin) in [("glass", Skin::Glass), ("sp", Skin::Classic)] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(Route::Search("vera".into())).await;
        // Where the mark is, by the color that only it has in the line.
        let mark = |w: &Walk, y: f32| {
            let (px, wide) = (w.host.pixels(), w.size.0 as usize);
            let line = &px[(y as usize - 12) * wide * 4..][..wide * 4];
            let blue: Vec<usize> = (0..wide).filter(|x| line[x * 4 + 2] > 200 && line[x * 4] < 90).collect();
            (blue.first().copied().unwrap_or(0) as f32, blue.last().copied().unwrap_or(0) as f32)
        };
        let mut before = w.node("All").expect("a filter").rect;
        for (n, name) in ["Albums", "Tracks", "Playlists", "Tracks"].iter().enumerate() {
            let a = w.node(name).expect("a filter").rect;
            w.at(a.center());
            w.frames(8);
            w.events(&[E::PointerDown]);
            w.frames(6);
            w.events(&[E::PointerUp]);
            for f in 0..8 {
                w.save(&format!("filter-{tag}-{n}-{f}"));
                w.frames(2);
                if tag == "glass" && f == 1 {
                    let (l, r) = mark(&w, a.center().y);
                    let mid = (l + r) * 0.5;
                    assert!((mid - before.center().x) * (mid - a.center().x) < 0., "{name}: it is on its way, {l} {r}");
                }
            }
            w.wait().await;
            w.save(&format!("filter-{tag}-{n}-end"));
            if tag == "glass" {
                let (l, r) = mark(&w, a.center().y);
                assert!(l > a.left() - 4. && r < a.right() + 4. && r - l > a.width() * 0.6, "{name}: it has arrived, {l} {r} in {a:?}");
            }
            before = a;
        }
    }
}
/// Only what changed is drawn again, and it looks as if everything was.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn partial_frames_match_full_ones() {
    for (tag, skin) in [("glass", Skin::Glass), ("sp", Skin::Classic)] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        for (n, route) in [Route::home(), list("m_rain"), Route::item("ym:artist:juno"), Route::library(), Route::Themes].into_iter().enumerate() {
            w.go(route).await;
            for p in [vec2(420., 240.), vec2(90., 420.), vec2(700., 400.)] {
                w.at(p);
                w.frames(9);
            }
            w.host.step(&mut w.app, 0., &[]);
            let part = w.host.pixels();
            w.host.set_full_redraw(true);
            w.host.step(&mut w.app, 0., &[]);
            let full = w.host.pixels();
            w.host.set_full_redraw(false);
            let worst = part.iter().zip(&full).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            let many = part.iter().zip(&full).filter(|(a, b)| a != b).count();
            assert!(worst <= 1, "{tag}, page {n}: {many} values differ by up to {worst}");
        }
        // While music plays only the seek line and the marks of the song move.
        w.go(list("m_rain")).await;
        w.desk().player.send(PlayerCommand::SetPaused(false));
        w.wait().await;
        let mut px = 0;
        for _ in 0..60 {
            w.frames(1);
            px += w.host.info.gpu.redrawn_px;
        }
        let share = px as f32 / 60. / (w.size.0 * w.size.1) as f32;
        assert!(share < 0.3, "{tag}: {share}");
    }
}
/// The glass of a field turns into its choices and back into the field, as one piece all the way.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn select_fields_flow_back() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "sp")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.go(Route::Settings).await;
        let fields = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.role == Role::ComboBox).map(|n| n.rect).collect::<Vec<_>>();
        // The language is the first of them.
        let field = fields(&w)[0];
        w.press(field.center());
        for n in 0..10 {
            w.save(&format!("field-{tag}-open-{n}"));
            w.frames(2);
        }
        w.wait().await;
        w.save(&format!("field-{tag}-open"));
        let rows = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.role == Role::MenuItem).map(|n| n.rect.center()).collect::<Vec<_>>();
        let choice = rows(&w)[1];
        w.press(choice);
        for n in 0..14 {
            w.save(&format!("field-{tag}-shut-{n}"));
            w.frames(2);
        }
        assert!(rows(&w).is_empty(), "{tag}: nothing can be picked on the way back");
        w.wait().await;
        assert!(!w.host.ctx.wants_repaint(), "{tag}: it comes to rest");
        w.save(&format!("field-{tag}-shut"));
        // It opens again from the middle of its way back.
        w.press(field.center());
        w.wait().await;
        w.tap(Key::Escape);
        w.frames(4);
        w.press(field.center());
        w.wait().await;
        assert!(!rows(&w).is_empty(), "{tag}: a second press opens it");
        let first = rows(&w)[0];
        w.press(first);
        w.wait().await;
        w.press(field.center());
        w.wait().await;
        // A page that is left takes its menu along.
        w.go(list("m_rain")).await;
        w.go(Route::Settings).await;
        assert!(rows(&w).is_empty(), "{tag}: it does not wait on the page");
    }
}
/// Liked Songs cannot be shared, but the button for more is at the top there as on the page of a playlist.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_liked_more() {
    for (size, tag) in [((1496, 939), "wide"), ((760, 700), "narrow")] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
        w.desk().extra.appearance = Appearance::Dark;
        w.go(Route::item(LIKED)).await;
        w.save(&format!("am-liked-{tag}-0"));
        let more: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.label == "More options").map(|n| n.rect).collect();
        assert!(more.len() == 1 && more[0].center().y < 60., "{tag}: {more:?}");
        assert!(w.find("Share").is_none(), "{tag}: nobody else can open these");
        w.click("More options");
        w.wait().await;
        w.save(&format!("am-liked-{tag}-1-menu"));
        assert!(w.find("Set custom cover").is_some(), "{tag}: the menu of the page");
    }
}
/// The editor of a transition has the place of the sheet, which gives way to it and comes back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_mix_editor() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (tag, light) in [("dark", false), ("light", true)] {
        w.desk().extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        w.desk().extra.mixes.remove("ym:playlist:m_road");
        w.go(list("m_road")).await;
        w.click("Mix");
        w.wait().await;
        w.desk().v.pane = Pane::Lyrics;
        w.wait().await;
        let chip = w.top("Transition: Auto");
        w.press(chip);
        w.frames(6);
        w.save(&format!("am-mix-{tag}-0-opens"));
        w.wait().await;
        w.save(&format!("am-mix-{tag}-1-docked"));
        let editor = w.desk().v.floating[4];
        assert!(w.desk().v.pane == Pane::None && editor.is_positive() && editor.left() > 1100., "{tag}: {editor:?}");
        w.click("Expand to fullscreen");
        w.wait().await;
        w.save(&format!("am-mix-{tag}-2-full"));
        w.click("Exit fullscreen");
        w.wait().await;
        w.click("Close");
        w.wait().await;
        w.save(&format!("am-mix-{tag}-3-closed"));
        assert!(!w.desk().editing_mix() && w.desk().v.pane == Pane::Lyrics, "{tag}: the lyrics are back");
        w.desk().v.pane = Pane::None;
        w.wait().await;
    }
    w.desk().extra.appearance = Default::default();
    w.desk().extra.mixes.remove("ym:playlist:m_road");
}
/// The editor of a transition next to the page, over it in a small window, and expanded.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn mix_editor_in_glass() {
    let mut w = Walk::playing(WIDE).await;
    w.desk().extra.mixes.remove("ym:playlist:m_road");
    w.go(list("m_road")).await;
    w.click("Mix");
    w.wait().await;
    let chip = w.top("Transition: Auto");
    w.press(chip);
    w.frames(6);
    w.save("mixglass-0-opens");
    w.wait().await;
    w.save("mixglass-1-docked");
    w.click("Expand to fullscreen");
    for n in 0..3 {
        w.frames(5);
        w.save(&format!("mixglass-2-expands-{n}"));
    }
    w.wait().await;
    w.save("mixglass-3-full");
    assert!(w.find("Home").is_none() && w.find("Library width").is_none(), "nothing under it can be reached");
    w.click("EQ");
    w.wait().await;
    w.save("mixglass-4-menu");
    w.click("End bass swap");
    w.wait().await;
    let draft = w.desk().mixer.editor.as_ref().and_then(|e| e.draft).expect("a custom draft");
    assert_eq!(draft.eq, EqBlend::BassSwapAtEnd);
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().mixer.editor.as_ref().is_some_and(|e| !e.expanded));
    w.save("mixglass-6-docked-effects");
    // The mark of the song opens the big player, which waits for an answer first.
    w.desk().expand_player();
    w.wait().await;
    assert!(!w.desk().v.expanded && w.desk().mixer.confirm.is_some());
    w.click("Discard");
    w.wait().await;
    assert!(w.desk().v.expanded && w.desk().mixer.editor.is_none());
    w.save("mixglass-7-player");
    w.tap(Key::Escape);
    w.wait().await;
    // A press outside asks nothing when nothing was changed.
    let chip = w.top("Transition: Auto");
    w.press(chip);
    w.wait().await;
    w.click("Queue");
    w.wait().await;
    assert!(w.desk().v.pane == Pane::Queue && w.desk().mixer.editor.is_none());
    w.save("mixglass-8-queue");
    w.desk().extra.mixes.remove("ym:playlist:m_road");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn mix_editor_visuals() {
    let mut w = Walk::new(WIDE).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.desk().extra.mixes.remove("ym:playlist:m_road");
    w.go(list("m_road")).await;
    w.click("Mix");
    w.wait().await;
    w.save("mixui-0-list");
    let chip = w.top("Transition: Auto");
    w.press(chip);
    w.wait().await;
    w.save("mixui-1-panel");
    w.click("Expand to fullscreen");
    w.wait().await;
    w.save("mixui-2-full");
    // A dropdown opens its menu and selecting a style makes the draft custom.
    w.click("EQ");
    w.wait().await;
    w.save("mixui-2-menu");
    w.click("End bass swap");
    w.wait().await;
    let draft = w.desk().mixer.editor.as_ref().and_then(|e| e.draft).expect("a custom draft");
    assert_eq!(draft.eq, EqBlend::BassSwapAtEnd);
    w.click("Undo");
    w.wait().await;
    assert_eq!(w.desk().mixer.editor.as_ref().and_then(|e| e.draft), None);
    w.click("Redo");
    w.wait().await;
    assert_eq!(w.desk().mixer.editor.as_ref().unwrap().draft, Some(draft));
    w.click("Rise");
    w.wait().await;
    let draft = w.desk().mixer.editor.as_ref().and_then(|e| e.draft).expect("a preset draft");
    assert_eq!((draft.volume, draft.eq, draft.filter), (VolumeBlend::Overlap, EqBlend::BassSwap, FilterBlend::None));
    w.click("Save");
    w.wait().await;
    let stored = w.desk().extra.mixes.get("ym:playlist:m_road").and_then(|m| m.pairs.values().next().copied());
    assert_eq!(stored.and_then(|t| t.preset), Some(imusic_core::mix::Preset::Rise));
    // No transition disables the controls and is kept when saved.
    w.click("No transition");
    w.wait().await;
    assert_eq!(w.desk().mixer.editor.as_ref().and_then(|e| e.draft).and_then(|t| t.preset), Some(imusic_core::mix::Preset::NoTransition));
    w.click("Auto");
    w.wait().await;
    assert_eq!(w.desk().mixer.editor.as_ref().and_then(|e| e.draft), None);
    w.click("Effects");
    w.wait().await;
    w.click("Echo ½ cut end");
    w.wait().await;
    w.click("Looping");
    w.wait().await;
    w.click("2 beat loop");
    w.wait().await;
    let custom = w.desk().mixer.editor.as_ref().unwrap().draft.unwrap();
    assert_eq!(custom.effect, imusic_core::mix::FxStyle::EchoHalfCutEnd);
    assert_eq!(custom.looping, imusic_core::mix::LoopStyle::TwoBeat);
    w.click("Wave");
    w.wait().await;
    w.click("Custom");
    w.wait().await;
    assert_eq!(w.desk().mixer.editor.as_ref().unwrap().draft, Some(custom));
    w.save("mixui-3-tryout");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().mixer.editor.as_ref().is_some_and(|e| !e.expanded), "Escape leaves full screen first");
    w.tap(Key::Escape);
    w.wait().await;
    w.save("mixui-4-discard");
    w.click("Keep editing");
    w.wait().await;
    assert_eq!(w.desk().mixer.editor.as_ref().unwrap().draft, Some(custom));
    w.desk().mixer.editor.as_mut().unwrap().preset_offset = 9999.;
    w.wait().await;
    w.click("No transition");
    w.wait().await;
    assert!(w.find("Play transition preview").is_none() && w.find("Stop transition preview").is_none());
    w.tap(Key::Escape);
    w.wait().await;
    w.click("Discard");
    w.wait().await;
    assert!(w.desk().mixer.editor.is_none());
    assert_eq!(w.desk().extra.mixes["ym:playlist:m_road"].pairs.values().next().copied(), stored);
    w.press(w.top("Transition: Rise"));
    w.wait().await;
    w.click("Auto");
    w.wait().await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    w.wait().await;
    assert!(css::classic() && w.desk().mixer.editor.is_some());
    w.click("Discard");
    w.wait().await;
    assert!(!css::classic() && w.desk().mixer.editor.is_none());
    assert_eq!(w.desk().extra.mixes["ym:playlist:m_road"].pairs.values().next().copied(), stored);
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.desk().extra.mixes.remove("ym:playlist:m_road");
}
/// How much is drawn in one second of a fast screen while a song plays. The colors behind the big player
/// move in steps, so the words that light up on them do not draw the whole window in every frame.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_drawn_in_a_second() {
    const FRAMES: usize = 120;
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.play("water", 1, 74_000, false).await;
    let mut whole = HashMap::new();
    for scene in ["home", "artist", "sheet", "stage"] {
        match scene {
            "home" => w.go(Route::home()).await,
            "artist" => w.go(Route::item("ym:artist:juno")).await,
            "sheet" => {
                w.click("Lyrics");
                w.wait().await
            }
            _ => {
                w.desk().v.stage.mode = 1;
                w.desk().expand_player();
                w.wait().await
            }
        }
        w.desk().player.seek_ms(74_000);
        w.wait().await;
        let (mut ui, mut drawn, mut all, mut some) = (Vec::new(), 0, 0, 0);
        for _ in 0..FRAMES {
            let start = Instant::now();
            w.host.step(&mut w.app, 1. / FRAMES as f64, &[]);
            let info = w.host.info;
            ui.push(info.last.ui_ms);
            drawn += info.gpu.redrawn_px;
            some += (info.gpu.redrawn_px > 0) as usize;
            all += !w.host.last_frame_partial() as usize;
            tokio::time::sleep(Duration::from_secs_f64(1. / FRAMES as f64).saturating_sub(start.elapsed())).await
        }
        ui.sort_by(f32::total_cmp);
        println!("{scene}: {some} of {FRAMES} frames draw, {all} the whole window, {} million pixels, {:.2} ms of code in the middle one", drawn / 1_000_000, ui[FRAMES / 2]);
        whole.insert(scene, all);
    }
    assert!(whole["stage"] < FRAMES / 3, "{} frames draw the whole big player", whole["stage"]);
}
/// What a frame costs while the words of a song light up in the big player and on the whole screen, in
/// every theme. Like [`what_a_scroll_costs`] it prints the times.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn what_the_lyrics_cost() {
    let soft = std::env::var_os("RUST_GLASS_SOFTWARE").is_some();
    let mut w = if soft { Walk::scaled((960, 540), 0.53).await } else { Walk::scaled((1920, 1080), 1.).await };
    for (skin, name) in [(Skin::Classic, "Spotify"), (Skin::Glass, "Classic"), (Skin::Studio, "Studio")] {
        w.app.0.set_skin(&mut w.host.ctx, skin);
        w.play("water", 1, 74_000, false).await;
        for (place, wide) in [("panel", false), ("big player", true), ("whole screen", true)] {
            w.desk().v.pane = Pane::None;
            if wide && !w.desk().v.expanded {
                w.desk().expand_player();
                w.desk().show_mode(1);
            } else if !wide {
                w.desk().v.pane = Pane::Lyrics;
            }
            w.desk().v.fullscreen = place == "whole screen";
            w.wait().await;
            w.at(vec2(3., 3.));
            w.wait().await;
            w.save(&format!("cost-{}-{}", name.replace(' ', "").to_lowercase(), place.replace(' ', "-")));
            let mut all: [Vec<f32>; 6] = Default::default();
            let mut kept = 0;
            for n in 0..if soft { 24 } else { 960 } {
                Arc::make_mut(&mut w.desk().audio).position_ms += 8;
                let start = Instant::now();
                w.host.step(&mut Still(&mut w.app), 1. / 120., &[]);
                let whole = start.elapsed().as_secs_f32() * 1000.;
                let (last, gpu) = (w.host.info.last, w.host.info.gpu);
                kept = gpu.kept.max(kept);
                if n >= 8 {
                    let row = [last.ui_ms, last.encode_ms, last.gpu_ms.unwrap_or(0.), gpu.redrawn_px as f32 / 1e6, gpu.passes as f32, whole];
                    all.iter_mut().zip(row).for_each(|(a, v)| a.push(v))
                }
            }
            // In every twentieth frame or so a line gives way to the next one, which moves them all.
            let [ui, encode, gpu, px, passes, whole] = all.map(|mut v| {
                v.sort_by(f32::total_cmp);
                let at = |percent: usize| v[(v.len() - 1) * percent / 100];
                format!("{:.2} ({:.2}, {:.2})", at(50), at(95), at(100))
            });
            println!("LYRICS {name}, {place}, {kept} shapes kept: ui {ui}, encode {encode}, gpu {gpu} ms, {px} million pixels, {passes} passes, {whole} ms in all");
        }
        w.desk().v.fullscreen = false;
        w.desk().v.expanded = false;
        w.wait().await;
    }
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
}
/// What a frame costs while a page is scrolled in a maximized window of a usual laptop, in every theme.
/// It only prints the times, since they belong to the computer. With `RUST_GLASS_SOFTWARE=1` the processor
/// draws, in a window of half the size, which shows how much work a frame is.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn what_a_scroll_costs() {
    let soft = std::env::var_os("RUST_GLASS_SOFTWARE").is_some();
    let mut w = if soft { Walk::scaled((960, 520), 0.53).await } else { Walk::scaled((1920, 1040), 1.06).await };
    w.play("water", 1, 74_000, false).await;
    for (skin, name) in [(Skin::Classic, "Spotify"), (Skin::Glass, "Classic"), (Skin::Studio, "Studio")] {
        w.app.0.set_skin(&mut w.host.ctx, skin);
        for (route, page) in [(list("m_road"), "playlist"), (Route::home(), "home"), (Route::item("ym:artist:juno"), "artist")] {
            w.go(route).await;
            w.wait().await;
            w.at(vec2(1000., 500.));
            w.wait().await;
            let mut all: [Vec<f32>; 7] = Default::default();
            let mut kept = 0;
            for n in 0..if soft { 32 } else { 240 } {
                // A turn of the wheel every few frames, down and up again.
                let turn = if n / (if soft { 16 } else { 60 }) % 2 == 0 { -40. } else { 40. };
                let events = if n % 4 == 0 { vec![E::Scroll(vec2(0., turn))] } else { vec![] };
                let start = Instant::now();
                w.host.step(&mut w.app, 1. / 120., &events);
                let whole = start.elapsed().as_secs_f32() * 1000.;
                let (last, gpu) = (w.host.info.last, w.host.info.gpu);
                kept = gpu.kept.max(kept);
                if n >= 8 {
                    let row = [last.ui_ms, last.encode_ms, last.gpu_ms.unwrap_or(0.), gpu.redrawn_px as f32 / 1e6, gpu.captured_px as f32 / 1e6, gpu.passes as f32, whole];
                    all.iter_mut().zip(row).for_each(|(a, v)| a.push(v))
                }
            }
            let at = |v: &mut Vec<f32>, k: f32| {
                v.sort_by(f32::total_cmp);
                v[((v.len() - 1) as f32 * k) as usize]
            };
            let [ui, encode, gpu, px, captured, passes, whole] = &mut all;
            println!(
                "SCROLL {name}, {page}, {kept} shapes kept: ui {:.2} ({:.2}), encode {:.2} ({:.2}), gpu {:.2} ({:.2}) ms, {:.2} million pixels, {:.2} behind glass, {} passes, {:.2} ms in all",
                at(ui, 0.5), at(ui, 0.95), at(encode, 0.5), at(encode, 0.95), at(gpu, 0.5), at(gpu, 0.95), at(px, 0.5), at(captured, 0.5), at(passes, 0.5), at(whole, 0.5)
            );
            assert!(kept > 0 || skin == Skin::Studio, "{name}, {page}: the picture behind the page is painted again and again");
            // The same moment, once as it is and once with nothing kept from the frames before.
            w.host.step(&mut w.app, 0., &[]);
            let quick = w.host.pixels();
            w.host.set_full_redraw(true);
            w.host.step(&mut w.app, 0., &[]);
            w.host.set_full_redraw(false);
            // Not the player at the bottom: the song goes on and its line with it.
            let above = (w.size.0 * (w.size.1 - 130) * 4) as usize;
            let off = quick[..above].iter().zip(&w.host.pixels()).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(off <= Some(1), "{name}, {page}: {off:?} off");
        }
    }
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
}
/// The names of the columns sort a record and a playlist: one way, the other way, and back.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_columns_sort() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    // Songs from the top down, by their lines.
    let songs = |w: &Walk, all: &[Track]| {
        let nodes = w.host.ctx.access_nodes();
        let line = |t: &Track| nodes.iter().find(|n| n.label == t.title && n.rect.width() > 700.);
        let mut seen: Vec<(i32, usize)> = all.iter().enumerate().filter_map(|(i, t)| line(t).map(|n| (n.rect.top() as i32, i))).collect();
        seen.sort();
        seen.into_iter().map(|s| s.1).collect::<Vec<_>>()
    };
    for (tag, uri, columns) in [("album", "ym:album:water", &[("Song", 4), ("Artist", 2), ("Plays", 2)][..]), ("list", "ym:playlist:m_road", &[("Title", 4), ("Album", 2)])] {
        let r = Route::item(uri);
        w.go(r.clone()).await;
        let all = w.desk().pages[&r].playback().unwrap().2.to_vec();
        let own = songs(&w, &all);
        assert!(own.len() > 4 && own.is_sorted(), "{own:?}");
        // The first song is picked, and stays that wherever it goes.
        let first = w.host.ctx.access_nodes().iter().find(|n| n.label == all[0].title && n.rect.width() > 700.).unwrap().rect;
        w.press(vec2(first.left() + 200., first.center().y));
        for &(name, times) in columns {
            // Sorted by its artists, a playlist calls its first column so.
            let label = |n: usize| if n > 3 && tag == "list" { "Artist" } else { name };
            for n in 1..=times {
                w.click(label(n));
                w.wait().await;
                w.at(vec2(700., 200.));
                w.wait().await;
                let sort = w.desk().playlist_sort_for(uri, false);
                let wanted = playlist_sort_order(&all, sort);
                let seen = songs(&w, &all);
                assert_eq!(seen[..], wanted[..seen.len()], "{tag}, {name}, press {n}: {sort:?}");
                let line = w.desk().v.studio.line.clone().expect("a picked line");
                assert_eq!(all[wanted[line.2]].uri, all[0].uri, "another line is picked");
                w.save(&format!("am-sort-{tag}-{}-{n}", name.replace(' ', "")));
            }
            w.click(label(times + 1));
            w.wait().await;
            assert_eq!(songs(&w, &all), own, "{tag}, {name}: back to its own order");
            assert!(!w.desk().extra.playlist_sort.contains_key(uri));
        }
        assert!(!w.host.ctx.access_nodes().iter().any(|n| n.label == "Time"), "the time is no button");
    }
    // Liked Songs have the last added ones on top by themselves, and turn around.
    w.go(Route::item(LIKED)).await;
    if let Page::List(l) = Arc::make_mut(w.desk().pages.get_mut(&Route::item(LIKED)).unwrap()) {
        for (i, t) in l.tracks.iter_mut().enumerate() {
            t.added_at = format!("2026-{:02}-11T08:00:00Z", 1 + i * 5 % 12)
        }
    }
    w.wait().await;
    let liked = |w: &mut Walk| w.desk().playlist_sort_for(LIKED, true);
    assert_eq!(liked(&mut w), PlaylistSortSetting { key: PlaylistSort::Added, desc: true });
    w.save("am-sort-liked-0");
    for desc in [false, true] {
        w.click("Date added");
        w.wait().await;
        assert_eq!(liked(&mut w), PlaylistSortSetting { key: PlaylistSort::Added, desc });
    }
    // Play starts with what is on top.
    let water = Route::item("ym:album:water");
    w.go(water.clone()).await;
    w.click("Song");
    w.wait().await;
    let all = w.desk().pages[&water].playback().unwrap().2.to_vec();
    let top = songs(&w, &all)[0];
    let play = w.top("Play");
    w.press(play);
    w.wait().await;
    assert_eq!(w.desk().audio.now_playing.as_ref().map(|t| t.title.clone()), Some(all[top].title.clone()));
    w.desk().extra.appearance = Appearance::Light;
    w.wait().await;
    w.save("am-sort-light");
}
/// A right click on the names of the columns, or next to them, tells which ones there are. They come and go
/// while the menu stays open, and the title takes the place of what is gone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_columns_hide() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    let road = list("m_road");
    w.go(road.clone()).await;
    if let Page::List(l) = Arc::make_mut(w.desk().pages.get_mut(&road).unwrap()) {
        for (i, t) in l.tracks.iter_mut().enumerate() {
            t.added_at = format!("2025-{:02}-11T08:00:00Z", 1 + i % 12)
        }
    }
    w.wait().await;
    // The names above the songs, which are buttons, and not the entries of the menu.
    let names = |w: &Walk, all: &[&str]| all.iter().map(|name| w.host.ctx.access_nodes().iter().any(|n| n.label == *name && n.rect.height() < 26. && n.rect.width() < 700. && n.role != Role::MenuItem)).collect::<Vec<_>>();
    for (tag, route, album, [second, third]) in [("list", road, false, ["Album", "Date added"]), ("album", Route::item("ym:album:water"), true, ["Artist", "Plays"])] {
        w.go(route).await;
        w.wait().await;
        let first = if album { "Song" } else { "Title" };
        let head = w.find(first).expect("the names of the columns");
        assert_eq!(names(&w, &[second, third]), [true, true], "{tag}");
        // Next to the names, and on one of them, which does not sort the list.
        for at in [vec2(1300., head.y), head] {
            w.right_press(at);
            w.wait().await;
            assert!(matches!(w.desk().v.menu, Some(menus::Menu::Columns { last: true, .. })), "{tag}: a right click at {at:?}");
            w.save(&format!("am-hide-{tag}-menu"));
            w.tap(Key::Escape);
            w.wait().await;
        }
        assert!(w.desk().extra.playlist_sort.is_empty());
        for (n, name) in [second, third].into_iter().enumerate() {
            w.right_press(vec2(1300., head.y));
            w.wait().await;
            let entry = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().rev().find(|n| n.label == name).expect("an entry").rect.center();
            let at = entry(&w, name);
            w.press(at);
            w.wait().await;
            assert!(w.desk().extra.song_hidden[album as usize][n] && w.desk().v.menu.is_some(), "{tag}: {name} is hidden, and the menu stays");
            w.save(&format!("am-hide-{tag}-{n}-open"));
            w.tap(Key::Escape);
            w.wait().await;
            w.at(Vec2::ZERO);
            w.wait().await;
            assert_eq!(names(&w, &[second, third]), [n == 1, n == 0], "{tag}: without {name}");
            w.save(&format!("am-hide-{tag}-{n}"));
            w.desk().extra.song_hidden = [[false; 2]; 2];
            w.wait().await;
        }
        // Dragged far out of the list, the end of a column stays as far as it can go on that side.
        let edge = |w: &Walk| {
            let name = w.host.ctx.access_nodes().iter().filter(|n| n.label == second).map(|n| n.rect).min_by(|a, b| a.top().total_cmp(&b.top())).expect("the second column");
            vec2(name.left() - 8., name.center().y)
        };
        let from = edge(&w);
        w.at(from);
        w.events(&[E::PointerDown]);
        let mut last = from.x;
        for x in [500., 300., 200., 100., 10., -200.] {
            w.events(&[E::PointerMoved(vec2(x, from.y))]);
            w.wait().await;
            let now = edge(&w).x;
            assert!(now <= last + 0.5, "{tag}: the column jumps from {last} to {now} with the pointer at {x}");
            last = now
        }
        assert!(last < from.x - 100., "{tag}: the column does not move");
        w.save(&format!("am-hide-{tag}-dragged"));
        w.events(&[E::PointerUp]);
        w.desk().extra.song_columns = Default::default();
        w.wait().await;
        w.desk().extra.song_hidden = [[true; 2]; 2];
        w.wait().await;
        assert_eq!(names(&w, &[second, third]), [false, false]);
        w.save(&format!("am-hide-{tag}-both"));
        w.desk().extra.song_hidden = [[false; 2]; 2];
        w.wait().await;
        assert_eq!(names(&w, &[second, third]), [true, true], "{tag}: all of them again");
    }
}
/// A right click opens a menu right below the pointer, and no line of it is lit or opens another one there.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_right_click() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.go(list("m_road")).await;
    w.wait().await;
    for (n, p) in [vec2(600., 400.), vec2(1300., 650.), vec2(600., 810.), vec2(600., 740.), vec2(80., 520.), vec2(80., 776.)].into_iter().enumerate() {
        w.right_press(p);
        // The lines go by below a hand that is not quite still.
        for d in 0..24 {
            w.at(p + vec2(if d % 2 == 0 { 2. } else { -2. }, (d % 3) as f32 - 1.));
            w.frames(1);
            assert!(w.desk().v.submenu.is_none(), "a second menu at {p:?} in frame {d}");
        }
        w.wait().await;
        assert!(w.desk().v.menu.is_some() && w.desk().v.submenu.is_none(), "one menu at {p:?}");
        w.save(&format!("am-right-{n}"));
        w.tap(Key::Escape);
        w.wait().await;
    }
    // In a low window the menu goes up, and its last line has something behind it.
    let mut w = Walk::playing((1000, 620)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.go(Route::item(LIKED)).await;
    w.wait().await;
    for y in [430., 450., 470., 490., 510.] {
        for x in [420., 600., 800.] {
            let p = vec2(x, y);
            w.right_press(p);
            for d in 0..40 {
                w.at(p + vec2(if d % 2 == 0 { 1. } else { -1. }, 0.));
                w.frames(1);
                assert!(w.desk().v.submenu.is_none(), "a second menu at {p:?} in frame {d}");
            }
            w.save("am-right-low");
            w.tap(Key::Escape);
            w.wait().await;
        }
    }
}
/// The menus behind the buttons of Music, which grow out of them, with a symbol for every entry.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_menus_have_symbols() {
    let mut w = Walk::playing((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    for (tag, look) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
        w.desk().extra.appearance = look;
        w.go(list("m_road")).await;
        w.wait().await;
        for label in ["More options", "Sort", "Song options", "More controls"] {
            let at = w.host.ctx.access_nodes().iter().find(|n| n.label == label).unwrap_or_else(|| panic!("no {label}")).rect.center();
            w.at(at);
            w.wait().await;
            let name = label.to_lowercase().replace(' ', "-");
            w.save(&format!("am-menu-{tag}-{name}-over"));
            w.press(at);
            // The glass of the button grows into the menu, and flows back into the button.
            for n in 0..8 {
                w.frames(if n < 4 { 1 } else { 3 });
                w.save(&format!("am-menu-{tag}-{name}-grows-{n}"))
            }
            w.wait().await;
            let from = w.desk().v.menu_anchor;
            assert!(w.desk().v.menu.is_some() && from.is_some_and(|a| a.contains(at)), "{label} opens a menu out of itself: {from:?}");
            w.save(&format!("am-menu-{tag}-{name}"));
            w.tap(Key::Escape);
            for n in 0..8 {
                w.frames(3);
                w.save(&format!("am-menu-{tag}-{name}-leaves-{n}"))
            }
            w.wait().await;
        }
    }
}
/// "Back" on the page of artists leads to the artist that was picked before, then to all of them, and only
/// then to the page before.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_artists_back() {
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    let (home, artists) = (Route::home(), studio::Place::Artists.route());
    w.go(home.clone()).await;
    w.go(artists.clone()).await;
    // The names stand in the column and, larger, above the records.
    let shown = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().any(|n| n.label == name && n.rect.left() > 400. && n.rect.height() > 30.);
    let pick = |w: &mut Walk, name: &str| {
        let line = w.host.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.left() > 180. && n.rect.left() < 260.).expect("a line of the column").rect;
        w.press(line.center())
    };
    for name in ["Juno Vale", "Vera Lund"] {
        pick(&mut w, name);
        w.wait().await;
    }
    assert!(shown(&w, "Vera Lund") && !shown(&w, "Juno Vale"));
    // From a record in between it is the same artist again.
    w.go(Route::item("ym:album:water")).await;
    w.click("Back");
    w.wait().await;
    assert!(w.desk().route == artists && shown(&w, "Vera Lund"));
    w.click("Back");
    w.wait().await;
    w.save("am-artists-back");
    assert!(w.desk().route == artists && shown(&w, "Juno Vale") && !shown(&w, "Vera Lund"), "the one before");
    w.click("Forward");
    w.wait().await;
    assert!(shown(&w, "Vera Lund"), "and forward again");
    w.click("Back");
    w.wait().await;
    w.click("Back");
    w.wait().await;
    assert!(w.desk().route == artists && shown(&w, "Juno Vale") && shown(&w, "Vera Lund"), "all of them");
    w.click("Back");
    w.wait().await;
    assert!(w.desk().route == home, "the page before");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn every_page() {
    let mut w = Walk::new(NORMAL).await;
    w.save("00-idle");
    w.play("water", 1, 74_000, true).await;
    for (name, route) in [
        ("01-home", Route::home()),
        ("02-playlist", list("m_road")),
        ("03-album", Route::item("ym:album:water")),
        ("04-artist", Route::item("ym:artist:juno")),
        ("05-library", Route::library()),
        ("06-search", Route::Search("ода".into())),
        ("07-no-results", Route::Search("zzzz".into())),
        ("08-error", Route::item(BAD_OFFLINE)),
        ("09-loading", Route::item(BAD_ENDLESS)),
        ("10-empty", Route::item(BAD_EMPTY)),
        ("11-broken", Route::item(BAD_FIELDS)),
        ("14-song", Route::item("ym:track:arcade1")),
        ("16-recents", Route::Recents(0)),
        ("19-files", Route::Files),
        ("20-settings", Route::Settings),
    ] {
        w.go(route).await;
        w.save(name);
        let mut ids = HashSet::new();
        let twice = w.host.ctx.access_nodes().iter().find(|n| !ids.insert(n.id)).map(|n| n.label.clone());
        assert!(twice.is_none(), "{name}: two widgets share the state of {twice:?}");
    }
    w.go(Route::home()).await;
    for (name, pane) in [("22-queue", Pane::Queue), ("23-lyrics", Pane::Lyrics), ("24-details", Pane::Details), ("26-output", Pane::AudioOutput)] {
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(name);
    }
    w.desk().v.pane = Pane::None;
    w.play("harbor", 1, 74_000, true).await;
    w.save("27-light-cover");
    // Everything that can be pressed has a name for a screen reader.
    let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
    assert!(nameless.is_empty(), "controls without a name at {nameless:?}");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn classic_version() {
    let mut w = Walk::playing(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    for (name, route) in [
        ("01-home", Route::home()),
        ("02-playlist", list("m_road")),
        ("03-album", Route::item("ym:album:water")),
        ("04-artist", Route::item("ym:artist:juno")),
        ("05-library", Route::library()),
        ("06-search", Route::Search("ода".into())),
        ("07-liked", Route::item(LIKED)),
        ("08-error", Route::item(BAD_OFFLINE)),
        ("10-empty", Route::item(BAD_EMPTY)),
        ("11-broken", Route::item(BAD_FIELDS)),
        ("16-recents", Route::Recents(0)),
        ("20-settings", Route::Settings),
    ] {
        w.go(route).await;
        w.save(&format!("sp-{name}"));
        let mut ids = HashSet::new();
        let twice = w.host.ctx.access_nodes().iter().find(|n| !ids.insert(n.id)).map(|n| n.label.clone());
        assert!(twice.is_none(), "{name}: two widgets share the state of {twice:?}");
    }
    w.go(list("m_road")).await;
    for (name, pane) in [("22-queue", Pane::Queue), ("23-lyrics", Pane::Lyrics), ("24-details", Pane::Details), ("26-output", Pane::AudioOutput)] {
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(&format!("sp-{name}"));
    }
    let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
    assert!(nameless.is_empty(), "controls without a name at {nameless:?}");
    // Opening a page closes the lyrics that lie over it.
    w.desk().v.pane = Pane::Lyrics;
    w.go(Route::home()).await;
    assert!(w.desk().v.pane == Pane::None);
    // And back, with everything that belongs to the glass.
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    w.wait().await;
    assert!(w.host.ctx.theme.flat.is_none() && w.desk().look == Look::default());
    w.save("sp-29-back-to-glass");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn studio_version() {
    use studio::Place;
    // As large as the window of Music that it was measured against.
    let mut w = Walk::new((1496, 939)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Studio);
    w.desk().extra.appearance = Appearance::Dark;
    w.wait().await;
    w.save("am-00-idle");
    w.play("water", 1, 74_000, true).await;
    for (name, route) in [
        ("01-home", Route::home()),
        ("02-playlist", list("m_road")),
        ("03-album", Route::item("ym:album:water")),
        ("04-artist", Route::item("ym:artist:juno")),
        ("05-library", Route::library()),
        ("06-search", Route::Search("ода".into())),
        ("07-liked", Route::item(LIKED)),
        ("08-error", Route::item(BAD_OFFLINE)),
        ("10-empty", Route::item(BAD_EMPTY)),
        ("11-broken", Route::item(BAD_FIELDS)),
        ("16-recents", Route::Recents(0)),
        ("19-files", Route::Files),
        ("20-settings", Route::Settings),
        ("50-radio", Place::Radio.route()),
        ("51-added", Place::Added.route()),
        ("52-artists", Place::Artists.route()),
        ("53-albums", Place::Albums.route()),
        ("54-songs", Place::Songs.route()),
        ("55-playlists", Place::Playlists.route()),
    ] {
        w.go(route).await;
        w.save(&format!("am-{name}"));
        let mut ids = HashSet::new();
        let twice = w.host.ctx.access_nodes().iter().find(|n| !ids.insert(n.id)).map(|n| n.label.clone());
        assert!(twice.is_none(), "{name}: two widgets share the state of {twice:?}");
    }
    w.go(Route::item("ym:album:water")).await;
    for (name, pane) in [("22-queue", Pane::Queue), ("23-lyrics", Pane::Lyrics), ("24-details", Pane::Details), ("26-output", Pane::AudioOutput)] {
        w.desk().v.pane = pane;
        w.wait().await;
        w.save(&format!("am-{name}"));
    }
    w.desk().v.pane = Pane::None;
    w.desk().expand_player();
    w.wait().await;
    w.save("am-30-stage");
    w.tap(Key::Char('l'));
    w.wait().await;
    w.save("am-31-stage-lyrics");
    w.desk().v.pane = Pane::Queue;
    w.wait().await;
    w.save("am-32-stage-queue");
    let nameless: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.role.clickable() && n.label.is_empty()).map(|n| n.rect).collect();
    assert!(nameless.is_empty(), "controls without a name at {nameless:?}");
    // In a light window, where pages in the color of a cover stay as they are.
    (w.desk().v.pane, w.desk().v.expanded) = (Pane::None, false);
    w.desk().extra.appearance = Appearance::Light;
    for (name, route) in [
        ("01-home", Route::home()),
        ("03-album", Route::item("ym:album:water")),
        ("06-search", Route::Search("ода".into())),
        ("16-recents", Route::Recents(0)),
        ("20-settings", Route::Settings),
        ("50-radio", Place::Radio.route()),
        ("52-artists", Place::Artists.route()),
        ("54-songs", Place::Songs.route()),
    ] {
        w.go(route).await;
        w.save(&format!("am-light-{name}"));
    }
    w.desk().v.pane = Pane::Lyrics;
    w.wait().await;
    w.right_press(vec2(700., 300.));
    let queue = w.find("Add to queue").expect("an entry for the queue");
    w.at(queue);
    w.wait().await;
    w.save("am-light-60-menu");
    w.tap(Key::Escape);
    w.wait().await;
    w.desk().extra.appearance = Appearance::System;
    // And back. The pages of this version stay behind.
    (w.desk().v.pane, w.desk().v.expanded) = (Pane::None, false);
    w.go(Place::Radio.route()).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    w.wait().await;
    assert!(w.desk().route == Route::home() && w.desk().look == Look::default());
    w.save("am-40-back-to-glass");
}
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_inspector_resizes() {
    let mut w = Walk::playing(NORMAL).await;
    w.go(list("m_rain")).await;
    assert!(w.find("Panel width").is_none(), "nothing to drag while it is closed");
    w.desk().v.pane = Pane::Queue;
    w.wait().await;
    let usual = w.desk().look.side;
    let drag = |w: &mut Walk, dx: f32| {
        let p = w.find("Panel width").expect("an edge to drag");
        w.at(p);
        w.events(&[E::PointerDown]);
        for n in 1..=12 {
            w.at(p + vec2(dx * n as f32 / 12., 0.))
        }
        w.events(&[E::PointerUp]);
    };
    w.at(w.find("Panel width").unwrap());
    w.wait().await;
    w.save("64-inspector-edge");
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::ResizeHorizontal);
    let page = w.page();
    drag(&mut w, -60.);
    w.wait().await;
    assert!((w.desk().extra.side_width - (usual + 60.)).abs() < 1.5, "it follows the pointer: {}", w.desk().extra.side_width);
    assert!((page.right() - w.page().right() - 60.).abs() < 1.5, "and the page makes room");
    for (dx, width, name) in [(-900., 420., "wide"), (900., 280., "narrow")] {
        drag(&mut w, dx);
        w.wait().await;
        assert_eq!(w.desk().extra.side_width, width, "{name}");
        for (pane, tag) in [(Pane::Queue, "queue"), (Pane::Lyrics, "lyrics"), (Pane::Details, "details")] {
            w.desk().v.pane = pane;
            w.wait().await;
            w.save(&format!("65-inspector-{name}-{tag}"));
        }
        w.desk().v.pane = Pane::Queue;
        w.wait().await;
    }
    let edge = w.node("Panel width").expect("an edge").id;
    w.host.ctx.set_focus(Some(edge));
    for (key, width) in [(Key::Left, 300.), (Key::Right, 280.), (Key::Right, 280.)] {
        w.tap(key);
        w.frames(2);
        assert_eq!(w.desk().extra.side_width, width, "{key:?}");
    }
    // The library next to it can still be as wide as the page allows.
    w.host.ctx.set_focus(None);
    drag(&mut w, -900.);
    w.wait().await;
    w.pull(1200.).await;
    assert!((w.page().width() - 420.).abs() < 1.5, "the page keeps its share: {:?}", w.page());
    w.save("66-inspector-and-library");
}
/// The buttons of the dialogs, at rest and under the finger. Red is for what cannot be undone.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn dialogs_have_buttons_of_their_kind() {
    for (skin, tag) in [(Skin::Glass, "glass"), (Skin::Classic, "classic")] {
        let mut w = Walk::playing(NORMAL).await;
        w.app.0.set_skin(&mut w.host.ctx, skin);
        let edit = Menu::Edit { uri: String::new(), name: "Road trip".into() };
        for (menu, name, sure) in [
            (Menu::Logout, "sign-out", "Sign out"),
            (Menu::Delete("ym:playlist:m_road".into(), "Дорога домой".into()), "delete", "Delete"),
            (Menu::Clear, "clear", "Clear"),
            (edit, "create", "Create"),
        ] {
            w.at(Vec2::ZERO);
            w.app.0.popup(&mut w.host.ctx, menu);
            w.wait().await;
            w.save(&format!("59-{tag}-{name}"));
            let [cancel, sure] = ["Cancel", sure].map(|n| w.node(n).unwrap_or_else(|| panic!("{tag} {name}: no {n:?}")).rect);
            assert!((cancel.center().y - sure.center().y).abs() < 0.6 && !cancel.intersects(&sure), "{tag} {name}: side by side");
            // Held a little off the middle, which stretches it. Let go outside, nothing happens.
            w.at(sure.center());
            w.events(&[E::PointerDown]);
            w.at(sure.center() + vec2(12., 3.));
            w.frames(14);
            w.save(&format!("59-{tag}-{name}-held"));
            w.at(vec2(4., 300.));
            w.events(&[E::PointerUp]);
            w.frames(2);
            assert!(w.desk().v.menu.is_some(), "{tag} {name}: still open");
            w.press(cancel.center());
            w.wait().await;
            assert!(w.desk().v.menu.is_none(), "{tag} {name}: closed");
        }
    }
}
/// A color theme with a picture makes the Classic version see-through, and one whose picture is gone does not.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn a_theme_puts_a_picture_behind_the_window() {
    let folder = themes::folder();
    std::fs::create_dir_all(&folder).unwrap();
    // The sun goes down behind three hills.
    let evening = image::RgbImage::from_fn(1600, 900, |x, y| {
        let (x, y) = (x as f32 / 900., y as f32 / 900.);
        let mut c = Color::hex(0x141a3c).lerp(Color::hex(0xf08a5c), y.powf(1.6));
        let sun = (x - 1.15).hypot(y - 0.42);
        c = c.lerp(Color::hex(0xffe2a8), ((0.17 - sun) * 300.).clamp(0., 1.)).lerp(Color::hex(0xffb070), (0.45 - sun).max(0.));
        for (n, hill) in [0x5a3a66, 0x35264f, 0x171330].into_iter().enumerate() {
            let n = n as f32;
            let top = 0.56 + n * 0.13 + 0.07 * (x * (3.1 + n) + n * 2.).sin() + 0.02 * (x * 11. + n).sin();
            c = c.lerp(Color::hex(hill), ((y - top) * 500.).clamp(0., 1.))
        }
        image::Rgb([c.r, c.g, c.b].map(|v| (v * 255.) as u8))
    });
    evening.save(folder.join("evening.png")).unwrap();
    let css = |name: &str| format!("/** @name {name} */ :root {{ --bg-image: url(\"{name}.png\"); --bg-top: #10101c; --bg-bottom: #10101c; --accent: #ffc49a; --play-bg: #c8643c; --play-color: #ffffff; --tag-bg: #5a3a66 }}");
    for name in ["evening", "gone"] {
        std::fs::write(folder.join(format!("{name}.css")), css(name)).unwrap()
    }
    for (tag, size) in [("wide", WIDE), ("small", SMALL)] {
        let mut w = Walk::playing(size).await;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
        w.go(Route::Themes).await;
        w.app.0.use_theme_named(&mut w.host.ctx, "gone");
        tokio::time::sleep(Duration::from_millis(900)).await;
        w.wait().await;
        assert!(css::active().bg_image == Some("gone.png") && !css::see_through(), "{tag}");
        assert_eq!(css::active().panel, Some(css::PANEL), "solid panels without the picture");
        w.save(&format!("picture-{tag}-gone"));
        w.app.0.use_theme_named(&mut w.host.ctx, "evening");
        tokio::time::sleep(Duration::from_millis(900)).await;
        w.wait().await;
        assert!(css::see_through(), "{tag}");
        for (name, route, pane) in [("liked", Route::item(LIKED), Pane::None), ("home", Route::home(), Pane::Queue), ("artist", Route::item("ym:artist:juno"), Pane::AudioOutput), ("lyrics", Route::home(), Pane::Lyrics)] {
            w.go(route).await;
            w.desk().v.pane = pane;
            w.at(Vec2::ZERO);
            w.wait().await;
            w.save(&format!("picture-{tag}-{name}"))
        }
        w.desk().v.pane = Pane::None;
        w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
        w.desk().extra.set_theme_setting("background", Some("From the theme".into()));
        tokio::time::sleep(Duration::from_millis(900)).await;
        w.wait().await;
        assert!(!css::see_through(), "only the Classic version is");
        w.save(&format!("picture-{tag}-glass"));
        w.app.0.leave_colors(&mut w.host.ctx)
    }
    for file in ["evening.png", "evening.css", "gone.css"] {
        std::fs::remove_file(folder.join(file)).unwrap()
    }
    css::set_theme(Default::default(), false);
}
/// No two entries of a menu look the same, apart from those that take something away.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn every_entry_of_a_menu_has_a_symbol_of_its_own() {
    use menus::Menu;
    let mut w = Walk::playing((1340, 1000)).await;
    w.go(list("m_road")).await;
    let page = w.app.0.pages[&list("m_road")].clone();
    let song = page.playback().expect("songs").2[1].clone();
    let Page::List(songs) = &*page else { panic!("no playlist") };
    let id = songs.uids[1].clone();
    let item = |w: &mut Walk, kind: LibraryKind| w.desk().library().iter().find(|i| i.kind == kind).cloned().expect("one in the library");
    let (record, artist) = (item(&mut w, LibraryKind::Album), item(&mut w, LibraryKind::Artist));
    let menus = [
        ("create", Menu::Create),
        ("song", Menu::Song(Box::new(song.clone()), None)),
        ("song-in-list", Menu::Song(Box::new(song.clone()), Some(("ym:playlist:m_road".into(), id)))),
        ("song-short", Menu::Short(Box::new(song), None)),
        ("artist", Menu::Artist { uri: artist.uri.clone(), name: artist.name.clone() }),
        ("controls", Menu::Controls),
        ("list", Menu::Details("ym:playlist:m_road".into(), "Road".into(), true)),
        ("lib-playlist", Menu::Library(item(&mut w, LibraryKind::Playlist))),
        ("lib-artist", Menu::Library(artist)),
        ("record", Menu::Record(Box::new(record))),
    ];
    for (name, menu) in menus {
        let all = w.app.0.symbols(&menu, &w.host.ctx);
        assert!(!all.is_empty(), "{name} is empty");
        assert_eq!(all.iter().any(|(i, _)| *i == Icon::ToBottom), name == "song-in-list", "{name}");
        for (n, (icon, label)) in all.iter().enumerate() {
            let twin = all[..n].iter().find(|(i, _)| i == icon && *icon != Icon::Trash);
            assert!(twin.is_none(), "{name}: {label:?} looks like {:?}", twin.unwrap().1);
        }
        for (tag, skin) in [("glass", Skin::Glass), ("sp", Skin::Classic), ("am", Skin::Studio)] {
            w.app.0.set_skin(&mut w.host.ctx, skin);
            w.at(vec2(500., 120.));
            w.app.0.popup(&mut w.host.ctx, menu.clone());
            w.wait().await;
            w.save(&format!("symbols-{tag}-{name}"));
            w.desk().v.menu = None;
            w.wait().await;
        }
    }
}

/// Every color theme changes the window, its glass and its buttons, also without a song.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn color_themes_change_all_of_liquid_glass() {
    let mut w = Walk::new(NORMAL).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Glass);
    w.go(Route::Themes).await;
    // The listener had the music there before.
    w.desk().extra.set_theme_setting("background", Some("From the music".into()));
    w.wait().await;
    w.save("colors-none");
    let mut seen: Vec<(&str, [[u8; 3]; 2])> = Vec::new();
    for id in ["everforest", "true-black", "ember", "deep-sea", "sakura", "nord"] {
        w.app.0.use_theme_named(&mut w.host.ctx, id);
        w.wait().await;
        w.save(&format!("colors-{id}"));
        w.go(Route::home()).await;
        w.save(&format!("colors-{id}-home"));
        w.app.0.popup(&mut w.host.ctx, menus::Menu::Create);
        w.wait().await;
        w.save(&format!("colors-{id}-menu"));
        w.desk().v.menu = None;
        w.go(Route::Themes).await;
        let (px, wide) = (w.host.pixels(), NORMAL.0 as usize);
        // Of the window between the panels, and of the glass of the library.
        let at = |x: usize, y: usize| { let p = (y * wide + x) * 4; [px[p], px[p + 1], px[p + 2]] };
        let now = [at(wide - 6, 500), at(24, 700)];
        for (other, was) in &seen {
            for (a, b) in now.iter().zip(was) {
                let off: u32 = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32).sum();
                assert!(off > 5, "{id} looks like {other}: {now:?} {was:?}")
            }
        }
        seen.push((id, now))
    }
}
/// What the column on the left shows is chosen in a menu, which a right click on it opens. Folded it shows
/// the same, and the library and the settings always stay.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_panel_is_customized() {
    use crate::menus::Menu;
    let mut w = Walk::playing((1340, 900)).await;
    let _ = std::mem::take(&mut w.desk().extra.panel_hidden);
    w.go(list("m_rain")).await;
    let inside = |w: &Walk, name: &str| w.host.ctx.access_nodes().iter().any(|n| n.label == name && n.rect.right() <= w.desk_ref().v.library_edge.right());
    // By their kind, because an album can have the name of an artist.
    let count = |w: &mut Walk, kind: LibraryKind| w.desk().found(false).unwrap().iter().filter(|i| i.kind == kind).count();
    let whole = w.shelf();
    let recents = w.top("Recents");
    w.right_press(recents);
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(Menu::SidePanel)));
    w.save("panel-1-menu");
    // It stays open. An entry of the menu lies over the column, or next to it.
    for name in ["Search", "Themes", "Artists", "Liked Songs"] {
        w.click(name);
        w.wait().await;
        assert!(matches!(w.desk().v.menu, Some(Menu::SidePanel)), "{name} closed it");
    }
    w.save("panel-2-chosen");
    w.tap(Key::Escape);
    w.wait().await;
    assert!(!inside(&w, "Search") && !inside(&w, "Themes") && !inside(&w, "Artists"));
    assert!(inside(&w, "Recents") && inside(&w, "Local files") && inside(&w, "Library") && inside(&w, "Settings"));
    assert!(!w.shelf().contains(&"Liked Songs".to_string()) && count(&mut w, LibraryKind::Artist) == 0 && count(&mut w, LibraryKind::Album) > 0);
    w.save("panel-3-less");
    // The page has everything, and so does the search.
    w.click("Search in Library");
    w.wait().await;
    w.text("vera");
    w.wait().await;
    assert!(w.shelf().contains(&"Vera Lund".to_string()));
    w.click("Cancel search");
    w.wait().await;
    // It is kept, and counts for the covers too.
    let saved = serde_json::to_string(&w.desk().extra).expect("settings");
    w.desk().extra = serde_json::from_str(&saved).expect("settings");
    assert_eq!(w.desk().extra.panel_hidden, ["Search", "Themes", "Artists", "Liked Songs"]);
    w.desk().fold_library(true);
    w.wait().await;
    assert!(w.desk().v.rail && !inside(&w, "Search") && !inside(&w, "Vera Lund") && inside(&w, "Recents") && inside(&w, "Library"));
    w.save("panel-4-folded");
    let recents = w.top("Recents");
    w.right_press(recents);
    w.wait().await;
    w.save("panel-5-folded-menu");
    for name in ["Recents", "Local files", "Playlists", "Albums"] {
        w.click(name);
        w.wait().await;
    }
    w.tap(Key::Escape);
    w.wait().await;
    assert!(inside(&w, "Library") && inside(&w, "Settings") && !inside(&w, "Recents"));
    w.save("panel-6-folded-empty");
    w.desk().fold_library(false);
    w.wait().await;
    assert!(w.shelf().is_empty() && inside(&w, "Library") && !inside(&w, "Albums"));
    w.save("panel-7-empty");
    // The empty part of the column has the menu as well, and so does the one that sorts.
    w.right_press(vec2(100., 500.));
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(Menu::SidePanel)));
    w.tap(Key::Escape);
    w.wait().await;
    w.click("Sort and view");
    w.wait().await;
    w.click("Customize panel");
    w.wait().await;
    w.save("panel-8-from-sorting");
    w.click("Show all");
    w.wait().await;
    w.tap(Key::Escape);
    w.wait().await;
    assert!(w.desk().extra.panel_hidden.is_empty() && w.shelf() == whole && inside(&w, "Search"));
    // An entry of the library keeps its own menu.
    let first = w.top("Kitchen radio");
    w.right_press(first);
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(Menu::Library(_))));
    w.tap(Key::Escape);
    w.wait().await;
    // The settings open it too.
    w.adjust().await;
    w.scroll_to("Choose", 300.).await;
    w.save("panel-9-settings");
    w.click("Choose");
    w.wait().await;
    assert!(matches!(w.desk().v.menu, Some(Menu::SidePanel)));
    w.tap(Key::Escape);
    w.wait().await;
    // A low window has the places next to each other.
    let mut w = Walk::playing((1100, 600)).await;
    w.desk().extra.panel_hidden = vec!["Search".into(), "Recents".into()];
    w.wait().await;
    assert!(inside(&w, "Themes") && !inside(&w, "Recents"));
    w.save("panel-10-low");
    // The Classic version only has the library there, and Russian words fit.
    let mut w = Walk::playing((1340, 900)).await;
    w.app.0.set_skin(&mut w.host.ctx, Skin::Classic);
    w.desk().panel_flip(Some("Albums"));
    w.wait().await;
    assert_eq!(count(&mut w, LibraryKind::Album), 0);
    i18n::set(i18n::Language::Russian);
    w.wait().await;
    w.click("Сортировка и вид");
    w.wait().await;
    w.click("Настроить панель");
    w.wait().await;
    w.save("panel-11-classic-russian");
    i18n::set(i18n::Language::English);
}
/// Home goes from above the page into the column and back, and the buttons there are dragged into another
/// order, open and folded.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs IMUSIC_FIXTURE and a GPU"]
async fn the_panel_is_sorted() {
    let mut w = Walk::playing((1340, 900)).await;
    w.go(list("m_rain")).await;
    // Their names from top to bottom, without what is above the page.
    let order = |w: &Walk| {
        let edge = w.desk_ref().v.library_edge.right();
        let mut all: Vec<_> = w.host.ctx.access_nodes().iter().filter(|n| n.rect.right() <= edge && library::PANEL_PLACES.contains(&&*n.label)).map(|n| (n.rect.top() as i32, n.label.clone())).collect();
        all.sort();
        all.dedup();
        all.into_iter().map(|n| n.1).collect::<Vec<_>>()
    };
    let homes = |w: &Walk| w.host.ctx.access_nodes().iter().filter(|n| n.label == "Home").map(|n| n.rect).collect::<Vec<_>>();
    let drag = |w: &mut Walk, name: &str, by: f32, shot: &str| {
        let from = w.top(name);
        w.at(from);
        w.events(&[E::PointerDown]);
        for n in 1..=12 {
            w.at(from + vec2(0., by * n as f32 / 12.))
        }
        w.frames(20);
        w.save(&format!("order-{shot}-carried"));
        w.events(&[E::PointerUp]);
    };
    assert_eq!(order(&w), ["Search", "Recents", "Local files", "Themes"]);
    assert_eq!(homes(&w).len(), 1);
    let p = w.top("Recents");
    w.right_press(p);
    w.wait().await;
    // The one in the menu, which is drawn last.
    w.click("Home");
    w.wait().await;
    w.save("order-1-home");
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(order(&w), ["Home", "Search", "Recents", "Local files", "Themes"]);
    assert!(homes(&w).len() == 1, "it is still above the page");
    w.save("order-2-home");
    let p = w.top("Recents");
    w.at(p);
    w.frames(60);
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::Pointer, "it does not feel the pointer");
    w.save("order-2-hover");
    // Dragging opens nothing, and a click still does.
    let here = w.uri();
    drag(&mut w, "Themes", -80., "3");
    w.wait().await;
    assert_eq!(order(&w), ["Home", "Search", "Themes", "Recents", "Local files"]);
    assert_eq!(w.uri(), here, "it opened a page");
    drag(&mut w, "Home", 10., "4-short");
    w.wait().await;
    assert_eq!(order(&w)[0], "Home", "a short drag moves nothing");
    w.click("Home");
    w.wait().await;
    assert_eq!(w.desk().route, Route::home());
    w.save("order-5-open");
    // What is open is dragged with its mark.
    drag(&mut w, "Home", 44., "6");
    w.wait().await;
    assert_eq!(order(&w), ["Search", "Home", "Themes", "Recents", "Local files"]);
    w.save("order-6-dropped");
    let saved = serde_json::to_string(&w.desk().extra).expect("settings");
    w.desk().extra = serde_json::from_str(&saved).expect("settings");
    // Folded it is the same, and can be changed too.
    w.desk().fold_library(true);
    w.wait().await;
    assert_eq!(order(&w), ["Search", "Home", "Themes", "Recents", "Local files"]);
    w.save("order-7-folded");
    // Under the pointer it still lights up and says its name, although it can be dragged.
    let p = w.top("Themes");
    w.at(p);
    w.frames(60);
    assert!(w.host.ctx.cursor == rust_glass::context::Cursor::Pointer, "it does not feel the pointer");
    w.save("order-7-hover");
    drag(&mut w, "Local files", -150., "8");
    w.wait().await;
    let wanted = ["Local files", "Search", "Home", "Themes", "Recents"];
    assert_eq!(order(&w), wanted);
    w.click("Recents");
    w.wait().await;
    assert!(matches!(w.desk().route, Route::Recents(_)));
    w.save("order-8-folded");
    // One that was hidden comes back to its place.
    w.desk().panel_flip(Some("Search"));
    w.wait().await;
    assert_eq!(order(&w), ["Local files", "Home", "Themes", "Recents"]);
    w.desk().panel_flip(Some("Search"));
    w.desk().fold_library(false);
    w.wait().await;
    assert_eq!(order(&w), wanted);
    let p = w.top("Recents");
    w.right_press(p);
    w.wait().await;
    w.save("order-9-menu");
    w.click("Usual order");
    w.wait().await;
    w.tap(Key::Escape);
    w.wait().await;
    assert_eq!(order(&w), library::PANEL_PLACES);
    // In a low window they are next to each other.
    let mut w = Walk::playing((1100, 600)).await;
    w.desk().extra.panel_home = true;
    w.wait().await;
    w.save("order-10-low");
    assert_eq!(order(&w).len(), 5);
    i18n::set(i18n::Language::Russian);
    w.wait().await;
    w.save("order-11-low-russian");
    i18n::set(i18n::Language::English);
}

/// Quick search, which has a window of its own.
struct Quickly<'a>(&'a mut Desk);
impl App for Quickly<'_> {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.0.tick(ctx);
        self.0.quick_ui(ctx);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "lab walk"]
async fn quick_search() {
    let (w, h) = crate::quick::SIZE;
    let size = (w as u32 * 2, h as u32 * 2);
    for (name, skin, light) in [("glass", Skin::Glass, false), ("classic", Skin::Classic, false), ("studio", Skin::Studio, false), ("studio-light", Skin::Studio, true)] {
        let mut walk = Walk::scaled(size, 2.).await;
        walk.app.0.extra.skin = Some(skin);
        walk.app.0.extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
        walk.app.0.extra.language = Some(i18n::Language::Russian);
        i18n::set(i18n::Language::Russian);
        walk.play("water", 1, 74_000, true).await;
        walk.app.0.quick_toggle();
        let glow = walk.app.1;
        walk.app.0.quick.set_glow(glow);
        let mut step = async |walk: &mut Walk, events: &[E], frames: usize| {
            walk.host.step(&mut Quickly(&mut walk.app.0), 1. / 60., events);
            for _ in 0..frames {
                tokio::time::sleep(Duration::from_millis(12)).await;
                walk.host.step(&mut Quickly(&mut walk.app.0), 1. / 60., &[]);
            }
        };
        step(&mut walk, &[E::Focus(true)], 90).await;
        walk.save(&format!("quick-{name}-1-recent"));
        step(&mut walk, &[E::Text("water".into())], 90).await;
        walk.save(&format!("quick-{name}-2-found"));
        step(&mut walk, &[E::Key(Key::Down)], 30).await;
        walk.save(&format!("quick-{name}-3-second"));
        step(&mut walk, &[E::Key(Key::Enter)], 4).await;
        walk.save(&format!("quick-{name}-4-chosen"));
        let playing = walk.app.0.player.snapshot();
        let track = playing.now_playing.as_ref().expect("a song");
        assert_eq!(track.title, "Water Tower");
        assert!(playing.context_uri.starts_with("ym:wave:track_"), "{}", playing.context_uri);
        step(&mut walk, &[], 40).await;
        assert!(!walk.app.0.quick.open, "it closes by itself");
    }
}

/// Six songs found: the line of help stays clear of the last one, at every scale. And what closes the window.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn quick_search_full() {
    let (w, h) = crate::quick::SIZE;
    for (name, skin, light) in [("glass", Skin::Glass, false), ("classic", Skin::Classic, false), ("studio", Skin::Studio, false), ("studio-light", Skin::Studio, true)] {
        for (scale, language) in [(1., i18n::Language::Russian), (1.5, i18n::Language::English), (2., i18n::Language::Russian)] {
            let size = ((w * scale) as u32, (h * scale) as u32);
            let mut walk = Walk::scaled(size, scale).await;
            walk.app.0.extra.skin = Some(skin);
            walk.app.0.extra.appearance = if light { Appearance::Light } else { Appearance::Dark };
            walk.app.0.extra.language = Some(language);
            i18n::set(language);
            walk.play("water", 1, 74_000, true).await;
            let glow = walk.app.1;
            let mut step = async |walk: &mut Walk, events: &[E], frames: usize| {
                walk.host.step(&mut Quickly(&mut walk.app.0), 1. / 60., events);
                for _ in 0..frames {
                    tokio::time::sleep(Duration::from_millis(12)).await;
                    walk.host.step(&mut Quickly(&mut walk.app.0), 1. / 60., &[]);
                }
            };
            let mut open = |walk: &mut Walk| {
                walk.app.0.quick_toggle();
                walk.app.0.quick.set_glow(glow);
            };
            open(&mut walk);
            step(&mut walk, &[E::Focus(true)], 60).await;
            step(&mut walk, &[E::Text("a".into())], 90).await;
            walk.save(&format!("full-{name}-{scale}"));
            // The rows are the buttons whose name is "title, artists".
            let rows: Vec<_> = walk.host.ctx.access_nodes().iter().filter(|n| n.label.contains(", ") && n.rect.height() == 52.).map(|n| n.rect).collect();
            assert_eq!(rows.len(), 6, "{name}: six songs");
            let last = rows.iter().map(|r| r.bottom()).fold(0., f32::max);
            // The line of help is the 20 points that end 36 above the bottom.
            assert!(last <= h - 36., "{name}: the list ends at {last}, and the help begins at {}", h - 36.);
            // Up from the first line goes to the last one.
            step(&mut walk, &[E::Key(Key::Up)], 30).await;
            walk.save(&format!("full-{name}-{scale}-last"));
            // The shortcut once more closes it.
            walk.app.0.quick_toggle();
            assert!(!walk.app.0.quick.open);
            // So does a click elsewhere, which takes the keyboard away.
            open(&mut walk);
            step(&mut walk, &[E::Focus(true)], 40).await;
            step(&mut walk, &[E::Focus(false)], 4).await;
            assert!(!walk.app.0.quick.open, "{name}: it stayed without the keyboard");
            // Russian letters find a song, and it plays with its wave to follow.
            open(&mut walk);
            step(&mut walk, &[E::Focus(true)], 40).await;
            step(&mut walk, &[E::Text("Комната".into())], 90).await;
            step(&mut walk, &[E::Key(Key::Enter)], 60).await;
            let on = walk.app.0.player.snapshot();
            assert_eq!(on.now_playing.as_ref().expect("a song").title, "Комната");
            assert!(on.context_uri.starts_with("ym:wave:track_"), "{}", on.context_uri);
            assert_eq!(on.repeat, RepeatMode::Off);
        }
    }
}
