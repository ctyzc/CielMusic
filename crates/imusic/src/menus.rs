use super::*;
use changes::{Change, Position};
use rust_glass::{geometry::smoothstep, widgets::popup::{place, Bubble}};

pub struct MenuExit {
    at: f64,
    confirmed: bool,
    /// What it showed. A choice can change the lines while they are still in sight.
    entries: Vec<Entry>,
}

#[derive(Clone)]
pub enum Menu {
    Create,
    Edit {
        uri: String,
        name: String,
    },
    Delete(String, String),
    Logout,
    Clear,
    Song(Box<Track>, Option<(String, String)>),
    /// The shorter one of the sheet with the song that plays and of the liked songs, in the order that
    /// Spotify has. On the page of an artist it has a bit more, and does not lead there.
    Short(Box<Track>, Option<String>),
    /// The one of a record on the page of an artist and in the lists of songs, as in Spotify.
    Record(Box<LibraryItem>),
    Artist {
        uri: String,
        name: String,
    },
    Library(LibraryItem),
    Details(String, String, bool),
    /// What can be done with the whole page, from the button at its top. `tracks` are its songs in the
    /// order they are shown.
    Whole {
        item: LibraryItem,
        own: bool,
        tracks: Arc<[Track]>,
    },
    /// What the page shows, and in which order.
    Sorting(Sorted),
    /// Which columns a list of songs has, or an album. `last` tells whether there is anything for the last one.
    Columns { album: bool, last: bool },
    /// The rare controls of the player.
    Controls,
    /// An entry of the sidebar of the Studio version, with the menu it has elsewhere.
    Side(SideHidden, Option<Box<Menu>>),
    /// What is hidden in this part of the sidebar, to be shown again.
    Hidden(&'static str),
    /// What the column on the left shows in the other versions, see [`Extras::panel_hidden`].
    SidePanel,
}
/// Whether the plus of the part `shown` of the sidebar lists what is hidden in `group`. The entries at the
/// very top have no plus of their own.
pub fn hidden_with(shown: &str, group: &str) -> bool {
    shown == group || shown == "library" && group == "top"
}
impl Menu {
    pub fn track(t: Track, src: Option<(String, String)>) -> Self {
        Self::Song(Box::new(t), src)
    }
    pub fn artist(artist: ArtistRef) -> Self {
        Self::Artist {
            uri: artist.uri,
            name: artist.name,
        }
    }
    pub fn library_item(item: &LibraryItem) -> Self {
        if item.kind == LibraryKind::Artist {
            Self::artist(ArtistRef {
                uri: item.uri.clone(),
                name: item.name.clone(),
            })
        } else {
            Self::Library(item.clone())
        }
    }
    fn key(&self) -> String {
        match self {
            Song(t, src) => format!(
                "song:{}|{}",
                t.uri,
                src.as_ref()
                    .map(|(u, id)| format!("{u}:{id}"))
                    .unwrap_or_default()
            ),
            Short(t, by) => format!("short:{}:{}", t.uri, by.is_some()),
            Record(i) => format!("record:{}", i.uri),
            Artist { uri, .. } => format!("artist:{uri}"),
            Library(i) => format!("library:{}", i.uri),
            Details(u, ..) => format!("details:{u}"),
            Create => "create".into(),
            Edit { uri, .. } => format!("edit:{uri}"),
            Delete(u, _) => format!("delete:{u}"),
            Logout => "logout".into(),
            Clear => "clear".into(),
            Whole { item, .. } => format!("whole:{}", item.uri),
            Sorting(_) => "sorting".into(),
            Columns { album, .. } => format!("columns:{album}"),
            Controls => "controls".into(),
            Side(e, _) => format!("side:{}:{}", e.group, e.key),
            Hidden(group) => format!("hidden:{group}"),
            SidePanel => "panel".into(),
        }
    }
    pub fn same_target(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
    fn dialog(&self) -> bool {
        matches!(self, Edit { .. } | Delete(..) | Clear | Logout)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum SleepChoice {
    Minutes(u64),
    EndOfTrack,
    Cancel,
}

pub struct PickState {
    pub tracks: Arc<[Track]>,
    pub query: String,
    pub focus: bool,
}
impl PickState {
    fn new(tracks: Arc<[Track]>) -> Self {
        Self {
            tracks,
            query: String::new(),
            focus: true,
        }
    }
}

pub enum Submenu {
    Sleep,
    Artists(Vec<ArtistRef>),
    Pick(PickState),
    Order(Sorted),
}
/// A line in the menu of orders, and what it changes.
struct OrderRow {
    label: String,
    on: bool,
    pick: OrderPick,
    divider: bool,
}
#[derive(Clone, Copy)]
enum OrderPick {
    Songs(PlaylistSort),
    Cards(LibrarySort),
    ByYear(bool),
    Desc(bool),
    Grid(bool),
}

#[derive(Clone)]
enum SubKind {
    Sleep,
    Artists(Vec<ArtistRef>),
    Pick(Arc<[Track]>),
    Order(Sorted),
}

struct Entry {
    icon: Option<Icon>,
    /// It can be on, with a mark in the place of a symbol.
    marked: bool,
    /// It is on, with the mark at its end, because it has a symbol.
    on: bool,
    /// Not to be pressed, it only names those below.
    heading: bool,
    label: String,
    action: Option<Do>,
    submenu: Option<SubKind>,
    hint: Option<String>,
    divider: bool,
    danger: bool,
}
impl Entry {
    fn new(icon: Icon, label: impl Into<String>, action: Do) -> Self {
        Self {
            icon: Some(icon),
            marked: false,
            on: false,
            heading: false,
            label: label.into(),
            action: Some(action),
            submenu: None,
            hint: None,
            divider: false,
            danger: false,
        }
    }
    fn switch(icon: Icon, label: impl Into<String>, on: bool, action: Do) -> Self {
        Self { on, ..Self::new(icon, label, action) }
    }
    fn mark(label: impl Into<String>, on: bool, action: Do) -> Self {
        Self { icon: on.then_some(Icon::Check), marked: true, ..Self::new(Icon::Check, label, action) }
    }
    fn submenu(icon: Icon, label: impl Into<String>, kind: SubKind) -> Self {
        Self {
            icon: Some(icon),
            marked: false,
            on: false,
            heading: false,
            label: label.into(),
            action: None,
            submenu: Some(kind),
            hint: None,
            divider: false,
            danger: false,
        }
    }
    fn heading(label: impl Into<String>) -> Self {
        Self { icon: None, action: None, marked: true, heading: true, ..Self::new(Icon::Check, label, Do::Shuffle) }
    }
    fn picture(&self) -> Self {
        Self {
            icon: self.icon,
            marked: self.marked,
            on: self.on,
            heading: self.heading,
            label: self.label.clone(),
            action: None,
            submenu: self.submenu.clone(),
            hint: self.hint.clone(),
            divider: self.divider,
            danger: self.danger,
        }
    }
    fn divider(mut self) -> Self {
        self.divider = true;
        self
    }
    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// What the short menu of a song takes from the whole one. It is found by what it does, so a label can
/// change without an entry going missing.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    List,
    Like,
    Queue,
    Radio,
    Artist,
    Album,
    Dislike,
    Copy,
}
impl Part {
    fn is(self, e: &Entry) -> bool {
        let artist = |r: &Route| r.uri().starts_with("ym:artist:");
        match self {
            Self::List => matches!(e.submenu, Some(SubKind::Pick(_))),
            Self::Like => matches!(e.action, Some(Do::Change(Change::Like(..)))),
            Self::Queue => matches!(e.action, Some(Do::Queue(false))),
            Self::Radio => matches!(e.action, Some(Do::Radio(_))),
            Self::Artist => matches!(e.submenu, Some(SubKind::Artists(_))) || matches!(&e.action, Some(Do::Open(r)) if artist(r)),
            Self::Album => matches!(&e.action, Some(Do::Open(r)) if !artist(r)),
            Self::Dislike => matches!(e.action, Some(Do::Change(Change::Dislike(..)))),
            Self::Copy => matches!(e.action, Some(Do::Copy(_))),
        }
    }
}

enum Do {
    /// Hides this entry of the sidebar, or shows it again.
    Hide(SideHidden, bool),
    Open(Route),
    Play(Route),
    Change(Change),
    Copy(String),
    Next(Menu),
    PlayTrack,
    Queue(bool),
    QueueAll(Arc<[Track]>),
    Edit(String),
    Sleep(SleepChoice),
    /// Of this artist or song.
    Radio(String),
    BlockArtist {
        uri: String,
        name: String,
        blocked: bool,
    },
    Cover(String),
    CoverReset(String),
    Download(String),
    DownloadTrack(Box<Track>),
    DownloadCancel(String),
    DownloadRemove(String),
    Export {
        tracks: Vec<Track>,
        pick: bool,
    },
    SelectTracks(String),
    Order(Sorted, OrderPick),
    /// Shows or hides a column of songs, see [`Extras::song_hidden`].
    Column(bool, usize),
    /// Takes this out of the column on the left or puts it back, and `None` puts everything back.
    Panel(Option<&'static str>),
    /// Puts its places in their usual order.
    PanelUnsort,
    /// Show only the songs that are liked, or all of them again.
    Loved(bool),
    SongOptions,
    Key,
    Tempo,
    Mix,
    Shuffle,
    Repeat,
    Flip(Pane),
    Mini,
    FullScreen,
}
use Menu::*;

/// The page of `uri` on the site of Yandex Music.
pub fn web_link(uri: &str) -> String {
    const SITE: &str = "https://music.yandex.ru";
    let mut parts = uri.splitn(3, ':').skip(1);
    match (parts.next(), parts.next()) {
        (Some(kind @ ("track" | "album" | "artist")), Some(id)) => format!("{SITE}/{kind}/{id}"),
        (Some("playlist"), Some(id)) => match id.rsplit_once('_') {
            Some((owner, kind)) => format!("{SITE}/users/{owner}/playlists/{kind}"),
            None => SITE.into(),
        },
        _ => SITE.into(),
    }
}
pub fn copy(ctx: &mut Context, uri: &str) {
    ctx.copy_text(web_link(uri));
    ctx.toast(Some(Icon::Link), tr("Link copied"))
}

/// Where a menu in Music goes that was asked for at `p`: a hair below the pointer, or above it where there is
/// no room, and next to it where there is none either. So none of its lines is under the pointer at once.
fn under(p: Vec2, size: Vec2, screen: Rect) -> Rect {
    const GAP: f32 = 4.;
    let (below, above) = (p.y + GAP, p.y - GAP - size.y);
    let at = if below + size.y <= screen.bottom() {
        vec2(p.x, below)
    } else if above >= screen.top() {
        vec2(p.x, above)
    } else {
        let right = p.x + GAP;
        vec2(if right + size.x <= screen.right() { right } else { p.x - GAP - size.x }, below)
    };
    Rect::from_min_size(at, size).clamp_inside(screen)
}
#[test]
fn a_menu_of_music_leaves_the_pointer_free() {
    let screen = rect(8., 8., 1000., 700.);
    for p in [vec2(40., 20.), vec2(990., 20.), vec2(40., 350.), vec2(990., 350.), vec2(500., 690.)] {
        for tall in [80., 340., 500., 690.] {
            let a = under(p, vec2(240., tall), screen);
            assert!(!a.contains(p) && a.left() >= 8. && a.top() >= 8. && a.right() <= 1008.1 && a.bottom() <= 708.1, "{p:?} {a:?}");
        }
    }
    assert_eq!(under(vec2(40., 20.), vec2(240., 80.), screen).min, vec2(40., 24.));
}

/// The button whose menu is open, for [`opened_from`]. Empty while there is none.
fn open_button() -> Id {
    Id::new("menu-button")
}
/// How much there is to see of the button `id` at `a`. It becomes the menu that opens from it, and is back as
/// that lands.
pub fn button_stays(ctx: &mut Context, id: Id, a: Rect) -> f32 {
    let open = opened_from(ctx, a);
    1. - ctx.animate_bool(id.with("became-menu"), open, Tuning::SNAP).clamp(0., 1.)
}
/// Whether the menu that is open belongs to the button at `a`.
pub fn opened_from(ctx: &mut Context, a: Rect) -> bool {
    let b: Rect = ctx.get(open_button());
    b.width() > 0. && (b.center() - a.center()).length() < 4.
}

const ROW_H: f32 = 38.;
const MENU_PAD: f32 = 10.;
const DIVIDER_H: f32 = 9.;
const MENU_TEXT: f32 = 14.5;
/// From the edge of a row to its label, past the icon or the mark.
const MENU_INDENT: f32 = 42.;
/// The same where there are only words.
const PLAIN_INDENT: f32 = 14.;
/// The row under the pointer.
fn row_back(ui: &mut Ui, a: Rect, h: f32) {
    let mut p = ui.painter();
    p.fill(a, 12., Color::white(0.105 * h));
    p.stroke(a, 12., 1., Color::white(0.075 * h));
}
const PICK_W: f32 = 300.;

enum PickAction {
    Add(LibraryItem, Arc<[Track]>),
    Create(Arc<[Track]>),
}

impl Desk {
    pub fn popup(&mut self, ctx: &mut Context, menu: Menu) {
        self.popup_from(ctx, menu, None)
    }
    /// Opens `menu` out of the button at `from`, or out of what was pressed, or at the pointer.
    pub fn popup_from(&mut self, ctx: &mut Context, menu: Menu, from: Option<Rect>) {
        let from = if ctx.input.secondary_clicked { None } else { from.or(pressed_button(ctx)) };
        self.v.menu_anchor = from;
        ctx.set(open_button(), from.unwrap_or_default());
        self.v.menu_focus = matches!(menu, Edit { .. });
        self.v.menu = Some(menu);
        self.v.menu_exit = None;
        self.v.menu_time = ctx.time;
        self.v.menu_pos = ctx.pointer_or(ctx.screen.center());
        self.v.submenu = None;
        self.v.submenu_time = ctx.time;
        self.v.menu_from = ctx.key_focus().or(self.v.menu_from);
        ctx.set_focus(None);
        ctx.request_repaint()
    }

    /// Where a menu of this size is: over the button it opened from, or at the pointer.
    fn menu_area(&self, ctx: &Context, size: Vec2) -> Rect {
        match self.v.menu_anchor {
            Some(button) => place(button, size, ctx.screen),
            None if css::studio() => under(self.v.menu_pos, size, ctx.screen.shrink(8.)),
            None => Rect::from_min_size(self.v.menu_pos, size).clamp_inside(ctx.screen.shrink(12.)),
        }
    }
    /// A menu that is on its way out no longer keeps anything from the rest.
    pub fn menu_leaves(&self) -> bool {
        self.v.menu_exit.is_some() && self.v.menu.as_ref().is_some_and(|m| !m.dialog())
    }

    /// Gives the focus back to what the keyboard opened the menu from.
    fn leave_menu(&mut self, ctx: &mut Context) {
        ctx.set_focus(self.v.menu_from.take());
        if ctx.key_focus().is_none() {
            ctx.set_focus(None);
        }
    }
    /// Opens the sharing menu of macOS for what was asked for. Elsewhere the link is copied.
    pub fn share(&mut self, ctx: &mut Context, w: Option<&Window>) {
        let Some(s) = self.v.share.take() else {
            return;
        };
        if !w.is_some_and(|w| chrome::share(w, &s)) {
            copy(ctx, &s.uri)
        }
    }
    fn order_rows(&self, what: &Sorted) -> Vec<OrderRow> {
        let mut rows = Vec::new();
        let mut add = |label: &str, on: bool, pick: OrderPick, divider: bool| rows.push(OrderRow { label: label.to_owned(), on, pick, divider });
        let desc = match what {
            Sorted::Songs { uri, liked, plays } => {
                use PlaylistSort::*;
                let now = self.playlist_sort_for(uri, *liked).key;
                for key in [Custom, Added, Album, PlaylistSort::Artist, Plays, Duration, Title] {
                    if key == Custom && *liked || key == Plays && !*plays {
                        continue;
                    }
                    let label = if key == Duration { tr("Time") } else { playlist_sort_label(key, *liked) };
                    add(label, now == key, OrderPick::Songs(key), false)
                }
                // The order the list has by itself knows no direction.
                (now != Custom).then(|| self.playlist_sort_for(uri, *liked).desc)
            }
            Sorted::Records => {
                let now = self.record_order();
                for (key, label) in [(LibrarySort::Year, tr("Release date")), (LibrarySort::Name, tr("Name"))] {
                    add(label, now.key == key, OrderPick::Cards(key), false)
                }
                Some(now.desc)
            }
            Sorted::Cards(place) => {
                let now = self.card_order(*place);
                let albums = *place == studio::Place::Albums;
                let years = albums && self.library().iter().any(|i| i.year.is_some());
                let by = if albums { tr("Artist") } else { tr("Creator") };
                for (key, label) in [
                    (LibrarySort::Name, tr("Title")),
                    (LibrarySort::Creator, by),
                    (LibrarySort::Year, tr("Year")),
                    (LibrarySort::Added, tr("Date added")),
                    (LibrarySort::Recents, tr("Recents")),
                ] {
                    if key != LibrarySort::Year || years {
                        add(label, now.key == key, OrderPick::Cards(key), false)
                    }
                }
                // What comes next among equals.
                if years && now.key != LibrarySort::Year {
                    add(if now.key == LibrarySort::Creator { tr("Title") } else { by }, !now.by_year, OrderPick::ByYear(false), true);
                    add(tr("Year"), now.by_year, OrderPick::ByYear(true), false)
                }
                Some(now.desc)
            }
        };
        if let Some(desc) = desc {
            add(tr("Ascending"), !desc, OrderPick::Desc(false), true);
            add(tr("Descending"), desc, OrderPick::Desc(true), false)
        }
        if *what == Sorted::Records {
            let grid = self.extra.record_grid;
            add(tr("List"), !grid, OrderPick::Grid(false), true);
            add(tr("Grid"), grid, OrderPick::Grid(true), false)
        }
        rows
    }
    fn set_order(&mut self, what: &Sorted, pick: OrderPick) {
        match what {
            Sorted::Songs { uri, liked, .. } => {
                let mut now = self.playlist_sort_for(uri, *liked);
                match pick {
                    OrderPick::Songs(key) if key != now.key => now = PlaylistSortSetting::new(key),
                    OrderPick::Desc(desc) => now.desc = desc,
                    _ => (),
                }
                self.extra.playlist_sort.insert(uri.clone(), now);
            }
            Sorted::Records => {
                let mut now = self.record_order();
                match pick {
                    OrderPick::Cards(key) if key != now.key => now = CardOrder::new(key),
                    OrderPick::Desc(desc) => now.desc = desc,
                    OrderPick::Grid(on) => self.extra.record_grid = on,
                    _ => (),
                }
                self.extra.record_order = Some(now)
            }
            Sorted::Cards(place) => {
                let mut now = self.card_order(*place);
                match pick {
                    OrderPick::Cards(key) if key != now.key => now = CardOrder { by_year: now.by_year, ..CardOrder::new(key) },
                    OrderPick::ByYear(on) => now.by_year = on,
                    OrderPick::Desc(desc) => now.desc = desc,
                    _ => (),
                }
                if *place == studio::Place::Albums {
                    self.extra.album_order = Some(now)
                } else {
                    // The playlists in the sidebar follow their page.
                    self.extra.playlist_order = Some(now);
                    self.extra.library_sort = now.key
                }
            }
        }
        self.save()
    }
    /// The symbols of a menu and what stands next to them.
    #[cfg(test)]
    pub fn symbols(&self, m: &Menu, ctx: &Context) -> Vec<(Icon, String)> {
        self.options(m, ctx).into_iter().filter(|e| !e.marked).filter_map(|e| Some((e.icon?, e.label))).collect()
    }
    fn options(&self, m: &Menu, ctx: &Context) -> Vec<Entry> {
        let mut list = Vec::new();
        match m {
            Create => list.push(Entry::new(Icon::ListPlus, tr("New playlist"), Do::Next(Edit { uri: String::new(), name: String::new() }))),
            Short(t, by) => {
                let mut all = self.options(&Song(t.clone(), None), ctx);
                // What is missing for this song is left out.
                for (part, divider) in [
                    (Part::List, false),
                    (Part::Like, false),
                    (Part::Queue, false),
                    (Part::Radio, true),
                    (Part::Artist, false),
                    (Part::Album, false),
                    (Part::Dislike, true),
                    (Part::Copy, false),
                ] {
                    if let Some(by) = by.as_ref().filter(|_| part == Part::Artist) {
                        let others: Vec<ArtistRef> = t.artists.iter().filter(|a| a.uri.starts_with("ym:artist:") && a.uri != *by).cloned().collect();
                        if !others.is_empty() {
                            list.push(Entry::submenu(Icon::Person, tr("Go to artist"), SubKind::Artists(others)))
                        }
                        continue;
                    }
                    if let Some(i) = all.iter().position(|e| part.is(e)) {
                        list.push(Entry { divider, ..all.swap_remove(i) })
                    }
                }
            }
            Record(item) => {
                let u = &item.uri;
                let saved = self.saved(u);
                let (icon, label) = if saved { (Icon::MinusCircle, tr("Remove from library")) } else { (Icon::PlusCircle, tr("Add to library")) };
                list.push(Entry::new(icon, label, Do::Change(Change::Save((**item).clone(), !saved))));
                // Its songs may still be on their way, see [`Desk::menu`]. The entries wait for them.
                let page = match self.pages.get(&Route::item(u)).map(AsRef::as_ref) {
                    Some(Page::Album(a)) => Some(a),
                    _ => None,
                };
                let songs: Option<Arc<[Track]>> = page.map(|a| a.tracks.iter().filter(|t| t.uri.starts_with("ym:track:")).cloned().collect());
                let songs = songs.filter(|s| !s.is_empty());
                let artist = page.and_then(|a| a.artists.iter().find(|a| a.uri.starts_with("ym:artist:"))).map(|a| a.uri.clone());
                let queue = Entry::new(Icon::Queue, tr("Add to queue"), Do::Queue(false));
                list.push(Entry { action: songs.clone().map(Do::QueueAll), ..queue });
                list.push(Entry { action: artist.map(Do::Radio), ..Entry::new(Icon::Broadcast, tr("Go to artist radio"), Do::Shuffle) });
                list.push(Entry { submenu: songs.map(SubKind::Pick), ..Entry::submenu(Icon::ListPlus, tr("Add to playlist"), SubKind::Sleep) }.divider());
                list.push(if self.download.as_ref().is_some_and(|d| canonical_uri(&d.uri) == canonical_uri(u)) {
                    Entry::new(Icon::Close, tr("Cancel download"), Do::DownloadCancel(u.clone()))
                } else if self.is_downloaded(u) {
                    Entry::new(Icon::Trash, tr("Remove download"), Do::DownloadRemove(u.clone()))
                } else {
                    Entry::new(Icon::DownloadCircle, tr("Download"), Do::Download(u.clone()))
                });
                list.push(Entry::new(Icon::Link, tr("Copy link"), Do::Copy(u.clone())).divider())
            }
            Song(t, src) => {
                let track = (**t).clone();
                let local = local_files::is_local_uri(&track.uri);
                list.push(Entry::new(Icon::Play, tr("Play"), Do::PlayTrack));
                list.push(Entry::new(Icon::PlayNext, tr("Play next"), Do::Queue(true)));
                if !local {
                    list.push(
                        Entry::submenu(
                            Icon::ListPlus,
                            tr("Add to playlist"),
                            SubKind::Pick(Arc::from(vec![track.clone()])),
                        )
                        .divider(),
                    );
                    if track.uri.starts_with("ym:track:") {
                        let saved = self.saved(&track.uri);
                        list.push(Entry::new(
                            if saved { Icon::Heart } else { Icon::HeartOutline },
                            if saved {
                                tr("Remove from Liked Songs")
                            } else {
                                tr("Add to Liked Songs")
                            },
                            Do::Change(Change::Like(track.clone(), !saved)),
                        ));
                        let unwanted = self.dislikes.contains(&track.uri);
                        let (icon, label) = if unwanted { (Icon::PlusCircle, tr("Recommend again")) } else { (Icon::MinusCircle, tr("Don’t recommend")) };
                        list.push(Entry::new(icon, label, Do::Change(Change::Dislike(track.clone(), !unwanted))));
                    }
                    list.push(Entry::new(
                        Icon::Queue,
                        tr("Add to queue"),
                        Do::Queue(false),
                    ));
                } else {
                    list.push(Entry::new(
                        Icon::Queue,
                        tr("Add to queue"),
                        Do::Queue(false),
                    ));
                }
                if !local && offline::can_download(&track) {
                    if self
                        .download
                        .as_ref()
                        .is_some_and(|d| d.uri == track.uri)
                    {
                        list.push(Entry::new(
                            Icon::Close,
                            tr("Cancel download"),
                            Do::DownloadCancel(track.uri.clone()),
                        ));
                    } else if self.downloads.has_track(&track.uri) {
                        list.push(
                            Entry::new(
                                Icon::Trash,
                                tr("Remove download"),
                                Do::DownloadRemove(track.uri.clone()),
                            )
                            .danger(),
                        );
                    } else {
                        list.push(Entry::new(
                            Icon::DownloadCircle,
                            tr("Download"),
                            Do::DownloadTrack(Box::new(track.clone())),
                        ));
                    }
                    list.push(Entry::new(
                        Icon::FolderDown,
                        tr("Download to…"),
                        Do::Export {
                            tracks: vec![track.clone()],
                            pick: true,
                        },
                    ));
                }
                let sleep =
                    Entry::submenu(Icon::Sleep, tr("Sleep timer"), SubKind::Sleep).divider();
                list.push(if let Some(hint) = self.sleep_status() {
                    sleep.hint(hint)
                } else {
                    sleep
                });
                if !local {
                    list.push(
                        Entry::new(
                            Icon::Broadcast,
                            tr("Go to track radio"),
                            Do::Radio(track.uri.clone()),
                        )
                        .divider(),
                    );
                    let artists: Vec<ArtistRef> = track
                        .artists
                        .iter()
                        .filter(|a| !a.uri.is_empty() && a.uri.starts_with("ym:artist:"))
                        .cloned()
                        .collect();
                    if artists.len() == 1 {
                        list.push(Entry::new(
                            Icon::Person,
                            tr("Go to artist"),
                            Do::Open(Route::item(&artists[0].uri)),
                        ));
                    } else if artists.len() > 1 {
                        list.push(Entry::submenu(
                            Icon::Person,
                            tr("Go to artist"),
                            SubKind::Artists(artists),
                        ));
                    }
                    if let Some(al) = track.album.as_ref().filter(|a| !a.uri.is_empty()) {
                        list.push(Entry::new(
                            Icon::Disc,
                            tr("Go to album"),
                            Do::Open(Route::item(&al.uri)),
                        ));
                    }
                    if let Some((u, id)) = src {
                        if let Some(Page::List(p)) =
                            self.pages.get(&Route::item(u)).map(AsRef::as_ref)
                        {
                            if let Some(i) = p.uids.iter().position(|v| v == id) {
                                let mv = |pos| Do::Change(Change::Move(u.clone(), id.clone(), pos));
                                let mut added = false;
                                let mut add = |entry: Entry| {
                                    if !added {
                                        list.push(Entry {
                                            divider: true,
                                            ..entry
                                        });
                                        added = true;
                                    } else {
                                        list.push(entry);
                                    }
                                };
                                if self.playlist_sort_for(u, false).key == PlaylistSort::Custom {
                                    if i > 0 {
                                        add(Entry::new(
                                            Icon::ArrowUp,
                                            tr("Move up"),
                                            mv(Position::BeforeUid(p.uids[i - 1].clone())),
                                        ));
                                        add(Entry::new(
                                            Icon::ToTop,
                                            tr("Move to top"),
                                            mv(Position::Top),
                                        ))
                                    }
                                    if i + 1 < p.uids.len() {
                                        add(Entry::new(
                                            Icon::ArrowDown,
                                            tr("Move down"),
                                            mv(Position::AfterUid(p.uids[i + 1].clone())),
                                        ));
                                        add(Entry::new(
                                            Icon::ToBottom,
                                            tr("Move to bottom"),
                                            mv(Position::Bottom),
                                        ))
                                    }
                                }
                                add(Entry::new(
                                    Icon::Trash,
                                    tr("Remove from playlist"),
                                    Do::Change(Change::Remove(u.clone(), id.clone())),
                                )
                                .danger())
                            }
                        }
                    }
                    list.push(Entry::new(Icon::Link, tr("Copy link"), Do::Copy(track.uri.clone())).divider());
                }
            }
            Artist { uri, name } => {
                let following = self.saved(uri);
                list.push(Entry::new(
                    if following { Icon::PersonMinus } else { Icon::PersonPlus },
                    if following {
                        tr("Unfollow")
                    } else {
                        tr("Follow")
                    },
                    Do::Change(Change::Save(
                        LibraryItem {
                            uri: uri.clone(),
                            kind: LibraryKind::Artist,
                            name: name.clone(),
                            ..Default::default()
                        },
                        !following,
                    )),
                ));
                let blocked = self.artist_blocked(uri);
                list.push(Entry::new(
                    if blocked { Icon::Check } else { Icon::Ban },
                    if blocked {
                        tr("Allow this artist")
                    } else {
                        tr("Don't play this artist")
                    },
                    Do::BlockArtist {
                        uri: uri.clone(),
                        name: name.clone(),
                        blocked: !blocked,
                    },
                ));
                list.push(Entry::new(
                    Icon::Broadcast,
                    tr("Go to artist radio"),
                    Do::Radio(uri.clone()),
                ));
                list.push(Entry::new(Icon::Link, tr("Copy link"), Do::Copy(uri.clone())));
            }
            Library(_) | Details(..) => {
                let (u, name, own, item) = match m {
                    Library(i) => (
                        &i.uri,
                        &i.name,
                        i.kind == LibraryKind::Playlist && i.subtitle == "You",
                        Some(i),
                    ),
                    Details(u, n, b) => (u, n, *b, self.library().iter().find(|i| i.uri == *u)),
                    _ => unreachable!(),
                };
                let u = if item.is_some_and(|i| i.kind == LibraryKind::LikedSongs) { LIKED.into() } else { u.clone() };
                let route = Route::item(&u);
                list.push(Entry::new(Icon::Play, tr("Play"), Do::Play(route.clone())));
                list.push(Entry::new(Icon::Open, tr("Open"), Do::Open(route)));
                if imusic_core::wave::wave_for(&u).is_some() {
                    list.push(Entry::new(Icon::Broadcast, tr("Go to wave"), Do::Radio(u.clone())))
                }
                if let Some(i) = item {
                    if !own && i.kind != LibraryKind::LikedSongs
                    {
                        list.push(Entry::new(
                            Icon::MinusCircle,
                            tr("Remove from library"),
                            Do::Change(Change::Save(i.clone(), false)),
                        ))
                    }
                }
                if own {
                    list.push(Entry::new(
                        Icon::Pencil,
                        tr("Rename"),
                        Do::Edit(u.clone()),
                    ));
                    list.push(
                        Entry::new(
                            Icon::Trash,
                            tr("Delete playlist"),
                            Do::Next(Delete(u.clone(), name.clone())),
                        )
                        .danger(),
                    );
                }
                if u.starts_with("ym:playlist:")
                    || u == LIKED
                    || matches!(item.map(|i| i.kind), Some(LibraryKind::LikedSongs))
                {
                    list.push(Entry::new(
                        Icon::Photo,
                        tr("Set custom cover"),
                        Do::Cover(u.clone()),
                    ));
                    if self.extra.playlist_covers.contains_key(&u) {
                        list.push(Entry::new(
                            Icon::Trash,
                            tr("Remove custom cover"),
                            Do::CoverReset(u.clone()),
                        ));
                    }
                    if self
                        .download
                        .as_ref()
                        .is_some_and(|d| canonical_uri(&d.uri) == canonical_uri(&u))
                    {
                        list.push(Entry::new(
                            Icon::Close,
                            tr("Cancel download"),
                            Do::DownloadCancel(u.clone()),
                        ));
                    } else if self.is_downloaded(&u) {
                        list.push(Entry::new(
                            Icon::Trash,
                            tr("Remove download"),
                            Do::DownloadRemove(u.clone()),
                        ));
                    } else {
                        list.push(Entry::new(
                            Icon::DownloadCircle,
                            tr("Download for offline listening"),
                            Do::Download(u.clone()),
                        ));
                    }
                }
                if matches!(m, Details(..)) {
                    if let Some(tracks) = self.export_tracks_for(&u) {
                        list.push(Entry::new(
                            Icon::Download,
                            tr("Download all tracks"),
                            Do::Export {
                                tracks: tracks.clone(),
                                pick: false,
                            },
                        ));
                        list.push(Entry::new(
                            Icon::FolderDown,
                            tr("Download all to…"),
                            Do::Export {
                                tracks: tracks.clone(),
                                pick: true,
                            },
                        ));
                        if tracks.len() > 1 {
                            list.push(Entry::new(
                                Icon::ListCheck,
                                tr("Select tracks"),
                                Do::SelectTracks(u.clone()),
                            ));
                        }
                    }
                }
                list.push(Entry::new(Icon::Link, tr("Copy link"), Do::Copy(u)));
            }
            Whole { item, own, tracks } => {
                if !tracks.is_empty() {
                    list.push(Entry::submenu(Icon::ListPlus, tr("Add to playlist"), SubKind::Pick(tracks.clone())))
                }
                if !*own {
                    let saved = self.saved(&item.uri);
                    let (icon, label) = if saved { (Icon::Heart, tr("Undo favourite")) } else { (Icon::HeartOutline, tr("Favourite")) };
                    list.push(Entry::new(icon, label, Do::Change(Change::Save(item.clone(), !saved))).divider())
                }
                // The page has no other button for the rest. What it shows itself is left out.
                let shares = !self.v.studio.share_folded;
                let there = |e: &Entry| match &e.action {
                    Some(Do::Play(_) | Do::Open(_) | Do::Change(Change::Save(..)) | Do::Download(_) | Do::DownloadRemove(_) | Do::DownloadCancel(_)) => true,
                    Some(Do::Copy(_)) => shares,
                    _ => false,
                };
                let rest = self.options(&Details(item.uri.clone(), item.name.clone(), *own), ctx);
                for (n, e) in rest.into_iter().filter(|e| !there(e)).enumerate() {
                    list.push(if n == 0 && !list.is_empty() { e.divider() } else { e })
                }
            }
            // This one needs no menu of its own.
            Sorting(what @ Sorted::Records) => {
                for row in self.order_rows(what) {
                    let e = Entry::mark(row.label, row.on, Do::Order(what.clone(), row.pick));
                    list.push(if row.divider { e.divider() } else { e })
                }
            }
            Sorting(what) => {
                let loved = self.v.studio.loved;
                let (all, some) = match what {
                    Sorted::Songs { liked, .. } => (tr("All songs"), !*liked),
                    Sorted::Cards(studio::Place::Albums) => (tr("All albums"), false),
                    Sorted::Cards(_) | Sorted::Records => (tr("All playlists"), false),
                };
                list.push(Entry::mark(all, !loved, Do::Loved(false)));
                if some {
                    list.push(Entry::mark(tr("Only favourites"), loved, Do::Loved(true)))
                }
                list.push(Entry::submenu(Icon::Decrease, tr("Sort options"), SubKind::Order(what.clone())).divider())
            }
            Side(entry, menu) => {
                if let Some(menu) = menu {
                    list = self.options(menu, ctx)
                }
                let hide = Entry::new(Icon::EyeOff, tr("Hide"), Do::Hide(entry.clone(), true));
                list.push(if list.is_empty() { hide } else { hide.divider() })
            }
            Hidden(group) => {
                if *group == "playlists" {
                    list = self.options(&Create, ctx)
                }
                // The last one that was hidden comes first.
                let hidden = self.extra.side_hidden.iter().rev().filter(|h| hidden_with(group, &h.group));
                for (n, h) in hidden.enumerate() {
                    // What Yandex calls it now, or our own word in the language of today.
                    let label = match self.library().iter().find(|i| i.uri == h.key) {
                        Some(i) => item_title(&i.uri, &i.name).to_owned(),
                        None if h.key.starts_with("ym:") => h.label.clone(),
                        None => tr(&h.key).to_owned(),
                    };
                    let show = Entry::new(Icon::Eye, label, Do::Hide(h.clone(), false));
                    list.push(if n == 0 && !list.is_empty() { show.divider() } else { show })
                }
            }
            SidePanel => {
                // The Classic version has only the library there.
                let places: &[&str] = if css::classic() { &[] } else { &library::PANEL_PLACES };
                for (title, names) in [("Menu", places), ("Library", &library::PANEL_KINDS[..])] {
                    for (n, name) in names.iter().copied().enumerate() {
                        if n == 0 {
                            let title = Entry::heading(tr(title));
                            list.push(if list.is_empty() { title } else { title.divider() })
                        }
                        list.push(Entry::mark(tr(name), !self.panel_hides(name), Do::Panel(Some(name))))
                    }
                }
                if !self.extra.panel_hidden.is_empty() {
                    list.push(Entry::new(Icon::Eye, tr("Show all"), Do::Panel(None)).divider())
                }
                if !places.is_empty() && !self.extra.panel_order.is_empty() {
                    let entry = Entry::new(Icon::Undo, tr("Usual order"), Do::PanelUnsort);
                    list.push(if self.extra.panel_hidden.is_empty() { entry.divider() } else { entry })
                }
            }
            Columns { album, last } => {
                let names = if *album { ["Artist", "Plays"] } else { ["Album", "Date added"] };
                list.push(Entry::heading(tr("Columns")));
                for (n, name) in names.into_iter().enumerate().take(1 + *last as usize) {
                    list.push(Entry::mark(tr(name), !self.extra.song_hidden[*album as usize][n], Do::Column(*album, n)))
                }
            }
            Controls => {
                if self.audio.now_playing.as_ref().is_some() {
                    list.push(Entry::new(Icon::Music, tr("Song options"), Do::SongOptions))
                }
                if let Some(t) = self.movable() {
                    let shift = self.extra.transpose.of(&t.uri);
                    let entry = Entry::new(Icon::Piano, tr("Key"), Do::Key);
                    list.push(if shift == 0 { entry } else { entry.hint(transpose::signed(shift)) });
                    let pace = self.extra.paces.of(&t.uri);
                    let entry = Entry::new(Icon::Metronome, tr("Tempo"), Do::Tempo);
                    list.push(if pace == 1. { entry } else { entry.hint(song_tempo::percent(pace)) })
                }
                // What a narrow player has no room for.
                if self.v.studio.transport_folded && !self.v.expanded {
                    let (icon, label) = self.shuffle_look(true);
                    list.push(Entry::switch(icon, label, self.audio.shuffle, Do::Shuffle).divider());
                    let (icon, label) = if self.audio.repeat == RepeatMode::Track { (Icon::RepeatOne, tr("Repeat this song")) } else { (Icon::Repeat, tr("Repeat")) };
                    list.push(Entry::switch(icon, label, self.audio.repeat != RepeatMode::Off, Do::Repeat));
                    list.push(Entry::switch(Icon::Crossfade, tr("Mix all songs"), self.extra.global_mix.on, Do::Mix))
                }
                for (n, (icon, label, pane)) in [(Icon::TrackDetails, tr("Song details"), Pane::Details), (Icon::Speaker, tr("Audio output"), Pane::AudioOutput)].into_iter().enumerate() {
                    let entry = Entry::switch(icon, label, self.v.pane == pane, Do::Flip(pane));
                    list.push(if n == 0 { entry.divider() } else { entry })
                }
                let label = if self.v.fullscreen { tr("Leave full screen") } else { tr("Full screen") };
                list.push(Entry::new(Icon::ArrowsOut, label, Do::FullScreen).divider());
                if self.can_mini_player() {
                    list.push(Entry::new(Icon::MiniPlayer, tr("Mini player"), Do::Mini))
                }
            }
            _ => (),
        }
        list
    }

    fn dismiss_menu(&mut self, ctx: &mut Context, menu: Menu, entries: Vec<Entry>, confirmed: bool) {
        if matches!(menu, Edit { .. }) {
            self.v.create_add_track = None;
        }
        ctx.set_focus(None);
        ctx.request_repaint();
        if ctx.theme.reduce_motion {
            self.v.logout = confirmed && matches!(menu, Logout);
            self.leave_menu(ctx);
        } else {
            if !menu.dialog() {
                self.leave_menu(ctx)
            }
            self.v.menu_exit = Some(MenuExit {
                at: ctx.time,
                confirmed,
                entries,
            });
            self.v.menu = Some(menu);
        }
    }

    fn menu_dims(&self, ctx: &mut Context, m: &Menu, entries: &[Entry]) -> (f32, f32, f32) {
        let dialog = matches!(m, Edit { .. } | Delete(..) | Clear);
        let w = if dialog {
            428.
        } else {
            // As wide as the longest entry with what stands around it, so that none is cut off.
            let words = entries.iter().map(|e| {
                let hint = e.hint.as_ref().map_or(0., |h| ctx.measure(h, 12.5, Weight::Medium).x + 14.);
                ctx.measure(&e.label, MENU_TEXT, Weight::Medium).x + hint + if e.submenu.is_some() { 22. } else { 0. } + if e.on { 26. } else { 0. }
            });
            let need = words.fold(0., f32::max) + MENU_INDENT + 18. + 2. * MENU_PAD;
            let least = match m {
                _ if css::studio() => 200.,
                Song(..) | Short(..) | Record(_) | Artist { .. } => 286.,
                _ => 278.,
            };
            need.clamp(least, 420.)
        };
        let pad = if dialog { 22. } else { MENU_PAD };
        let content: f32 = entries
            .iter()
            .enumerate()
            .map(|(i, e)| ROW_H + if i > 0 && e.divider { DIVIDER_H } else { 0. })
            .sum();
        let h = match m {
            Edit { .. } => 200.,
            Delete(..) | Clear => 206.,
            // One that is empty says so.
            _ => (content + pad * 2. + 2.).clamp(if css::studio() && !entries.is_empty() { 0. } else { 62. }, (ctx.screen.height() - 24.).max(62.)),
        };
        (w, h, pad)
    }

    fn pick_items(&self, pick: &PickState) -> Vec<LibraryItem> {
        // Songs are liked one at a time.
        let fits = |i: &&LibraryItem| i.kind == LibraryKind::Playlist && i.subtitle == "You" || i.kind == LibraryKind::LikedSongs && pick.tracks.len() == 1;
        let q = pick.query.trim().to_lowercase();
        self.library()
            .iter()
            .filter(fits)
            .filter(|i| q.is_empty() || i.name.to_lowercase().contains(&q))
            .cloned()
            .collect()
    }

    fn submenu_size(&self, ctx: &mut Context, sub: &Submenu) -> Vec2 {
        match sub {
            Submenu::Sleep => {
                let rows = 7 + if self.v.sleep.is_some() { 1 } else { 0 };
                let extra = if self.v.sleep.is_some() {
                    DIVIDER_H
                } else {
                    0.
                };
                let labels = ["5 minutes", "10 minutes", "15 minutes", "30 minutes", "45 minutes", "1 hour", "End of track", "Turn off timer"];
                let words = labels.map(|l| ctx.measure(tr(l), MENU_TEXT, Weight::Medium).x).into_iter().fold(0., f32::max);
                vec2((words + MENU_INDENT + 10. + 2. * MENU_PAD).max(226.), ROW_H * rows as f32 + extra + MENU_PAD * 2. + 2.)
            }
            Submenu::Artists(artists) => {
                let h = ROW_H * artists.len().max(1) as f32 + MENU_PAD * 2. + 2.;
                let none = ctx.measure(tr("No artists listed"), MENU_TEXT, Weight::Medium).x;
                let words = artists.iter().map(|a| ctx.measure(&a.name, MENU_TEXT, Weight::Medium).x).fold(none, f32::max);
                vec2((words + MENU_INDENT + 10. + 2. * MENU_PAD).clamp(236., 380.), h.min((ctx.screen.height() - 24.).max(120.)))
            }
            Submenu::Order(what) => {
                let rows = self.order_rows(what);
                let words = rows.iter().map(|r| ctx.measure(&r.label, MENU_TEXT, Weight::Medium).x).fold(0., f32::max);
                let tall: f32 = rows.iter().map(|r| ROW_H + if r.divider { DIVIDER_H } else { 0. }).sum();
                vec2(words + MENU_INDENT + 12. + 2. * MENU_PAD, tall + MENU_PAD * 2. + 2.)
            }
            Submenu::Pick(pick) => {
                let items = self.pick_items(pick);
                let rows = if items.is_empty() {
                    1
                } else {
                    items.len()
                };
                let list_h = (rows as f32 * ROW_H).min(ROW_H * 9.);
                let h = MENU_PAD * 2. + 42. + ROW_H + 10. + list_h + 4.;
                vec2(PICK_W, h.clamp(220., (ctx.screen.height() - 24.).max(220.)))
            }
        }
    }

    fn submenu_pos(ctx: &Context, anchor: Rect, size: Vec2) -> Vec2 {
        let screen = ctx.screen.shrink(10.);
        let x = if anchor.right() + 8. + size.x <= screen.right() {
            anchor.right() + 8.
        } else {
            (anchor.left() - 8. - size.x).max(screen.left())
        };
        let y = anchor.top().min(screen.bottom() - size.y).max(screen.top());
        vec2(x, y)
    }

    fn same_submenu(sub: &Submenu, kind: &SubKind) -> bool {
        match (sub, kind) {
            (Submenu::Sleep, SubKind::Sleep) => true,
            (Submenu::Artists(a), SubKind::Artists(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.uri == y.uri)
            }
            (Submenu::Pick(p), SubKind::Pick(t)) => p.tracks.len() == t.len() && p.tracks.iter().zip(t.iter()).all(|(a, b)| a.uri == b.uri),
            (Submenu::Order(a), SubKind::Order(b)) => a == b,
            _ => false,
        }
    }

    pub fn menu(&mut self, ctx: &mut Context) {
        if self.v.menu.is_none() || self.v.menu_exit.is_some() {
            ctx.set(open_button(), Rect::default())
        }
        let Some(mut m) = self.v.menu.take() else {
            return;
        };
        if let Record(i) = &m {
            self.want(&Route::item(&i.uri))
        }
        let mut entries = match &self.v.menu_exit {
            Some(exit) => exit.entries.iter().map(Entry::picture).collect(),
            None => self.options(&m, ctx),
        };
        let picture = |entries: &[Entry]| entries.iter().map(Entry::picture).collect::<Vec<_>>();
        if ctx.input.secondary_clicked && ctx.time > self.v.menu_time && self.v.menu_exit.is_none()
        {
            let pointer = ctx.input.pointer.unwrap_or(self.v.menu_pos);
            let covered = self.v.floating.iter().any(|f| f.contains(pointer));
            let target = self.v.right_targets[if covered { self.v.page_targets } else { 0 }..]
                .iter()
                .rev()
                .find(|(rect, _)| rect.contains(pointer))
                .map(|(_, menu)| menu.clone());
            let (w, h, _) = self.menu_dims(ctx, &m, &entries);
            let area = if m.dialog() {
                Rect::from_center_size(ctx.screen.center(), vec2(w, h))
            } else {
                self.menu_area(ctx, vec2(w, h))
            };
            let sub_rect = self.v.submenu.as_ref().map(|sub| {
                let size = self.submenu_size(ctx, sub);
                Rect::from_min_size(self.v.submenu_pos, size).clamp_inside(ctx.screen.shrink(8.))
            });
            let inside = area.contains(pointer) || sub_rect.is_some_and(|r| r.contains(pointer));
            if inside {
                // Right-clicks inside the open dialog/menu belong to its fields.
            } else if let Some(target_menu) = target {
                if target_menu.same_target(&m) {
                    self.dismiss_menu(ctx, m.clone(), picture(&entries), false);
                    if self.v.menu_exit.is_none() {
                        return;
                    }
                } else {
                    self.v.menu = Some(target_menu.clone());
                    self.v.menu_exit = None;
                    self.v.menu_time = ctx.time;
                    self.v.menu_pos = pointer;
                    self.v.menu_anchor = None;
                    ctx.set(open_button(), Rect::default());
                    self.v.submenu = None;
                    self.v.submenu_time = ctx.time;
                    self.v.menu_from = None;
                    ctx.set_focus(None);
                    ctx.request_repaint();
                    m = target_menu;
                    entries = self.options(&m, ctx);
                }
            } else {
                self.dismiss_menu(ctx, m.clone(), picture(&entries), false);
                if self.v.menu_exit.is_none() {
                    return;
                }
            }
        }
        let closing = self.v.menu_exit.is_some();
        let dialog = m.dialog();
        let entered = |now: f64| ((now - self.v.menu_time) / motion::secs(motion::Move::Menus, 0.18)).clamp(0., 1.) as f32;
        let appear = |t: f32| 1. - (1. - t).powi(3);
        let (t, presence) = if !dialog {
            (1., 1.)
        } else if let Some(exit) = &self.v.menu_exit {
            let progress = ((ctx.time - exit.at) / motion::secs(motion::Move::Menus, 0.15)) as f32;
            if progress >= 1. || ctx.theme.reduce_motion {
                self.v.logout = exit.confirmed && matches!(m, Logout);
                self.v.menu_exit = None;
                self.v.submenu = None;
                self.leave_menu(ctx);
                ctx.request_repaint();
                return;
            }
            let from = entered(exit.at);
            let fade = 1. - smoothstep(0., 1., progress);
            (from * (1. - progress), appear(from) * fade)
        } else if ctx.theme.reduce_motion {
            (1., 1.)
        } else {
            let t = entered(ctx.time);
            (t, appear(t))
        };
        if t < 1. || closing {
            ctx.request_repaint();
        }
        let gone = closing && !dialog;
        if !gone {
            // Tab stays in the menu: a press of Enter must not reach what is under it.
            ctx.clear_focus_list();
        }
        let mut escape = !gone && ctx.input.take_key(Key::Escape);
        if matches!(m, Logout) {
            match sign_out_dialog(ctx, self.v.menu_time, t, presence, closing, escape) {
                Some(confirmed) if !closing => self.dismiss_menu(ctx, m, Vec::new(), confirmed),
                _ => self.v.menu = Some(m),
            }
            return;
        }
        if !closing && escape && self.v.submenu.is_some() && !self.v.submenu_leaves {
            self.v.submenu_leaves = true;
            escape = false;
            let back = self.v.submenu_from.filter(|_| ctx.key_focus().is_some());
            ctx.set_focus(back);
            ctx.request_repaint();
        }
        let (w, h, pad) = self.menu_dims(ctx, &m, &entries);
        let area = if dialog {
            Rect::from_center_size(ctx.screen.center(), vec2(w, h))
        } else {
            self.menu_area(ctx, vec2(w, h))
        };
        if !gone {
            let s = ctx.screen;
            let block = ctx.layer(Id::new("scrim"), Order::Modal);
            ctx.interact(Id::new("block"), s, s, block, Sense::Click);
            if dialog {
                let light = ctx.set_negative(false);
                ctx.painter(block, s).fill(s, 0., Color::black(if light { 0.2 } else { 0.52 } * t));
                ctx.set_negative(light);
            }
        }
        let mut submenu = self.v.submenu.take();
        let sub_rect_now = submenu.as_ref().filter(|_| !self.v.submenu_leaves).map(|sub| {
            let size = self.submenu_size(ctx, sub);
            Rect::from_min_size(self.v.submenu_pos, size).clamp_inside(ctx.screen.shrink(8.))
        });
        let mut close = escape;
        if ctx.input.pressed && !gone {
            if let Some(p) = ctx.input.pointer {
                if !area.contains(p) && !sub_rect_now.is_some_and(|r| r.contains(p)) {
                    close = true;
                }
            }
        }
        let mut selected: Option<Do> = None;
        let mut pick_action: Option<PickAction> = None;
        let mut open_sub: Option<(SubKind, Rect, Id)> = None;
        let mut plain_hover = false;
        // The lines of a menu that grows pass under the pointer, which may be outside of where it ends up. In
        // Music they wait until it is there, and only then something can open next to one of them.
        const GROWS: f64 = 0.35;
        let age = ctx.time - self.v.menu_time;
        let inside = !css::studio() || ctx.input.pointer.is_some_and(|p| area.contains(p));
        let settled = !css::studio() || age >= GROWS || ctx.theme.reduce_motion;
        // Whoever went to a line meanwhile and stays there means it.
        let went = ctx.input.pointer.is_some_and(|p| (p - self.v.menu_pos).length() > 6.);
        let arrives = css::studio() && settled && went && age - (ctx.dt as f64) < GROWS;
        if !settled {
            ctx.request_repaint()
        }
        let shown = picture(&entries);
        let id = Id::new(("options", self.v.menu_time.to_bits()));
        let from = self.v.menu_anchor.map_or(PopupFrom::Point(self.v.menu_pos), PopupFrom::from);
        let content = |ui: &mut Ui| {
                if dialog && closing || close {
                    freeze_menu(ui);
                }
                let a = ui.available();
                match &mut m {
                    Edit { uri, name } => {
                        let create = uri.is_empty();
                        heading(
                            ui,
                            if create { tr("Create playlist") } else { tr("Edit playlist") },
                        );
                        let r = ui.add(TextEdit::new(name).width(a.width()).hint(tr("Name")));
                        if self.v.menu_focus {
                            ui.ctx.set_focus(Some(r.id));
                            self.v.menu_focus = false;
                        }
                        let valid = !name.trim().is_empty();
                        if buttons(ui, a, if create { tr("Create") } else { tr("Save") }, Tone::Main, &mut close)
                            && valid
                        {
                            selected = Some(Do::Change(if create {
                                Change::Create(name.trim().into())
                            } else {
                                Change::Edit(uri.clone(), name.trim().into())
                            }))
                        }
                    }
                    Delete(..) | Clear => {
                        let (label, body, ok) = match &m {
                            Delete(_, n) => (
                                tr("Remove from library?"),
                                    tf("Remove “{name}” from your library?", &[("name", &n)]),
                                tr("Delete"),
                            ),
                            _ => (
                                tr("Clear audio cache?"),
                                tr("Downloaded audio will be fetched again as needed. Local files are kept.")
                                    .into(),
                                tr("Clear"),
                            ),
                        };
                        heading(ui, label);
                        para(ui, &ellipsize(&body, 120));
                        if buttons(ui, a, ok, Tone::Danger, &mut close) {
                            match &m {
                                Delete(u, _) => {
                                    selected = Some(Do::Change(Change::Delete(u.clone())))
                                }
                                _ => self.jobs.cache(true),
                            }
                            close = true
                        }
                    }
                    _ => {
                        if entries.is_empty() {
                            para(ui, tr("No editable playlists. Create one in Your Library."));
                        }
                        let indent = if entries.iter().any(|e| e.marked || e.icon.is_some()) { MENU_INDENT } else { PLAIN_INDENT };
                        ScrollArea::new().show(ui, |ui| {
                            ui.spacing = 0.;
                            for (n, entry) in entries.into_iter().enumerate() {
                                if n > 0 && entry.divider {
                                    let sp = row(ui, DIVIDER_H);
                                    ui.painter().fill(
                                        rect(sp.left() + 10., sp.center().y, sp.width() - 20., 1.),
                                        0.,
                                        Color::white(0.09),
                                    );
                                }
                                let b = row(ui, ROW_H);
                                if entry.heading {
                                    text(ui, sub(b, PLAIN_INDENT, 0., b.width() - 2. * PLAIN_INDENT, b.height()), &entry.label, 13., Weight::Semibold, MUTED);
                                    continue;
                                }
                                let (r, hv) = hit_line(ui, ("menu-item", n), b, &entry.label);
                                // On a Mac the entry stays lit while its own menu is open.
                                let held = css::studio()
                                    && submenu.as_ref().zip(entry.submenu.as_ref()).is_some_and(|(sub, kind)| Self::same_submenu(sub, kind));
                                let hv = if held { 1. } else if inside || ui.ctx.shows_focus(r.id) { hv } else { 0. };
                                let down = press(ui, &r);
                                let item = b.shrink(down * 1.5);
                                let danger = entry.danger;
                                let icon_color = if danger || entry.icon == Some(Icon::Heart) {
                                    pink()
                                } else {
                                    MUTED.lerp(WHITE, hv)
                                };
                                let text_color = if danger {
                                    pink()
                                } else {
                                    WHITE.lerp(MUTED, 0.08 * (1. - hv))
                                };
                                row_back(ui, item, hv);
                                if let Some(icon) = entry.icon {
                                    ui.painter().icon(
                                        vec2(item.left() + indent * 0.5 - 1., item.center().y),
                                        MENU_TEXT + 3.5,
                                        icon,
                                        icon_color,
                                    );
                                }
                                let mut label_right = item.right() - 14.;
                                if entry.submenu.is_some() {
                                    ui.painter().icon(
                                        vec2(item.right() - 17., item.center().y),
                                        15.,
                                        Icon::ChevronRight,
                                        MUTED.lerp(WHITE, hv),
                                    );
                                    label_right -= 22.;
                                }
                                if entry.on {
                                    ui.painter().icon(vec2(label_right - 4., item.center().y), 16., Icon::Check, WHITE);
                                    label_right -= 26.
                                }
                                if let Some(hint) = &entry.hint {
                                    let tw = ui.ctx.measure(hint, 12.5, Weight::Medium).x;
                                    text(
                                        ui,
                                        rect(
                                            label_right - tw - 4.,
                                            item.top(),
                                            tw + 4.,
                                            ROW_H,
                                        ),
                                        hint,
                                        12.5,
                                        Weight::Medium,
                                        FAINT.lerp(MUTED, hv),
                                    );
                                    label_right -= tw + 10.;
                                }
                                text(
                                    ui,
                                    rect(
                                        item.left() + indent,
                                        item.top(),
                                        (label_right - item.left() - indent).max(20.),
                                        ROW_H,
                                    ),
                                    &entry.label,
                                    MENU_TEXT,
                                    Weight::Medium,
                                    text_color,
                                );
                                // A pointer that only lies there does not argue with the keyboard, and lines
                                // that pass under it while the menu grows open nothing.
                                let still = ui.ctx.input.delta == Vec2::ZERO && !arrives;
                                if r.hovered && !still && inside && settled {
                                    if let Some(kind) = entry.submenu.clone() {
                                        open_sub = Some((kind, b, r.id));
                                    } else if entry.action.is_some() {
                                        plain_hover = true;
                                    }
                                }
                                if r.clicked() {
                                    if let Some(action) = entry.action {
                                        selected = Some(action);
                                    } else if let Some(kind) = entry.submenu.clone() {
                                        open_sub = Some((kind, b, r.id));
                                    }
                                }
                            }
                        });
                    }
                }
            };
        if dialog {
            let offset = 1. - presence;
            Panel::new(id, area.scale_from_center(1. - 0.08 * offset, 1. - 0.12 * offset))
                .presence(presence)
                .order(Order::Popup)
                .padding(pad)
                .corner(24.)
                .show(ctx, content)
        } else if (Bubble { id, from, full: area, open: !closing, pad }).show(ctx, content).is_none() {
            self.v.menu_exit = None;
            ctx.request_repaint();
            return;
        }
        if let Some((kind, anchor, from)) = open_sub {
            if submenu
                .as_ref()
                .is_some_and(|sub| Self::same_submenu(sub, &kind))
            {
                self.v.submenu_leaves = false
            } else {
                let (sub, size) = match kind {
                    SubKind::Sleep => (Submenu::Sleep, Vec2::ZERO),
                    SubKind::Artists(a) => (Submenu::Artists(a), Vec2::ZERO),
                    SubKind::Pick(t) => (Submenu::Pick(PickState::new(t)), Vec2::ZERO),
                    SubKind::Order(what) => (Submenu::Order(what), Vec2::ZERO),
                };
                let size = if size.x > 0. {
                    size
                } else {
                    self.submenu_size(ctx, &sub)
                };
                self.v.submenu_pos = Self::submenu_pos(ctx, anchor, size);
                // It comes out of the end of the line that it opens at.
                let end = if self.v.submenu_pos.x > anchor.left() { anchor.right() - 34. } else { anchor.left() };
                self.v.submenu_anchor = Rect::from_min_size(vec2(end, anchor.top()), vec2(34., anchor.height()));
                self.v.submenu_leaves = false;
                self.v.submenu_time = ctx.time;
                self.v.submenu_from = Some(from);
                submenu = Some(sub);
                ctx.request_repaint();
            }
        } else if plain_hover {
            self.v.submenu_leaves = true
        }
        if let Some(mut sub) = submenu {
            let size = self.submenu_size(ctx, &sub);
            let screen = ctx.screen.shrink(8.);
            let pos = vec2(
                self.v
                    .submenu_pos
                    .x
                    .min(screen.right() - size.x)
                    .max(screen.left()),
                self.v
                    .submenu_pos
                    .y
                    .min(screen.bottom() - size.y)
                    .max(screen.top()),
            );
            self.v.submenu_pos = pos;
            let mark = ctx.focus_mark();
            let bubble = Bubble {
                id: Id::new(("submenu", self.v.submenu_time.to_bits())),
                from: self.v.submenu_anchor.into(),
                full: Rect::from_min_size(pos, size),
                open: !closing && !self.v.submenu_leaves,
                pad: MENU_PAD,
            };
            let there = bubble.show(ctx, |ui| {
                if close {
                    freeze_menu(ui);
                }
                match self.draw_submenu(ui, &mut sub) {
                    Some(SubAction::Do(d)) => selected = Some(d),
                    Some(SubAction::Pick(p)) => pick_action = Some(p),
                    None => {}
                }
            });
            if let Some(from) = self.v.submenu_from {
                ctx.focus_after(mark, from);
            }
            if there.is_some() {
                self.v.submenu = Some(sub);
            }
        }
        if !closing && !dialog {
            let step = ctx.input.take_key(Key::Down) as i32 - ctx.input.take_key(Key::Up) as i32;
            if step != 0 {
                ctx.step_focus(step);
            }
        }
        if closing {
            self.v.menu = Some(m);
        } else if let Some(action) = pick_action {
            match action {
                PickAction::Add(item, tracks) => {
                    self.dismiss_menu(ctx, m, shown, false);
                    if item.kind != LibraryKind::LikedSongs {
                        self.change(ctx, Change::Add(item.uri, tracks));
                    } else if let Some(track) = tracks.first() {
                        if !self.saved(&track.uri) {
                            self.like(ctx, track);
                        } else {
                            ctx.toast(Some(Icon::Info), tr("Already in Liked Songs"));
                        }
                    }
                }
                PickAction::Create(tracks) => {
                    self.v.create_add_track = Some(tracks);
                    self.v.submenu = None;
                    ctx.set_focus(None);
                    self.popup(
                        ctx,
                        Edit {
                            uri: String::new(),
                            name: String::new(),
                        },
                    );
                }
            }
        } else if let Some(Do::Column(album, n)) = selected {
            // It stays open, so that one can see what the list looks like and go on.
            self.extra.song_hidden[album as usize][n] ^= true;
            self.save();
            self.v.menu = Some(m);
            ctx.request_repaint()
        } else if let Some(Do::Panel(name)) = selected {
            self.panel_flip(name);
            self.v.menu = Some(m);
            ctx.request_repaint()
        } else if let Some(Do::PanelUnsort) = selected {
            self.panel_unsort();
            self.v.menu = Some(m);
            ctx.request_repaint()
        } else if let Some(d) = selected {
            let seen = m.clone();
            ctx.set_focus(None);
            match d {
                Do::Change(Change::Like(t, _)) => self.like(ctx, &t),
                Do::Change(Change::Dislike(t, _)) => self.dislike(ctx, &t),
                Do::Change(c) => self.change(ctx, c),
                Do::Open(r) => self.go(r),
                Do::Copy(u) => copy(ctx, &u),
                Do::Play(r) => self.play_route(ctx, r),
                Do::Next(menu) => self.popup_from(ctx, menu, self.v.menu_anchor),
                Do::Order(what, pick) => self.set_order(&what, pick),
                Do::Column(..) | Do::Panel(_) | Do::PanelUnsort => (),
                Do::Loved(on) => {
                    self.v.studio.loved = on;
                    if on {
                        // They tell which songs are liked.
                        self.ensure(&Route::item(LIKED))
                    }
                    ctx.request_repaint()
                }
                Do::Hide(entry, hide) => {
                    self.extra.side_hidden.retain(|h| (&h.group, &h.key) != (&entry.group, &entry.key));
                    if hide {
                        self.extra.side_hidden.push(entry)
                    }
                    self.save()
                }
                Do::SongOptions => {
                    if let Some(t) = self.audio.now_playing.clone() {
                        self.popup_from(ctx, Menu::track(t, None), self.v.menu_anchor)
                    }
                }
                Do::Key => {
                    self.v.key_menu = transpose::SongMenu::from_more(self.v.more);
                    ctx.set_popup(Self::key_menu_id(), true)
                }
                Do::Tempo => {
                    self.v.tempo_menu = transpose::SongMenu::from_more(self.v.more);
                    ctx.set_popup(Self::tempo_menu_id(), true)
                }
                Do::Mix => {
                    self.v.mix_button = self.v.more;
                    ctx.set_popup(Self::mix_menu_id(), true)
                }
                Do::Flip(pane) => self.flip(pane),
                Do::Shuffle => self.toggle_shuffle_active(),
                Do::Repeat => self.cycle_repeat_active(),
                Do::Mini => self.v.mini_requested = true,
                Do::FullScreen => self.full_screen(),
                Do::Edit(u) => {
                    if let Some(Page::List(p)) = self.pages.get(&Route::item(&u)).map(AsRef::as_ref)
                    {
                        self.popup(
                            ctx,
                            Edit {
                                uri: u,
                                name: p.title.clone(),
                            },
                        )
                    } else {
                        self.go(Route::item(&u));
                        self.v.edit_when_ready = Some(u)
                    }
                }
                Do::PlayTrack => {
                    if let Song(t, _) | Short(t, _) = m {
                        if self.track_blocked(&t) {
                            ctx.toast(Some(Icon::Warning), tr("This artist is blocked."));
                        } else {
                            self.single(&t)
                        }
                    }
                }
                Do::QueueAll(tracks) => {
                    for t in tracks.iter() {
                        if !self.track_blocked(t) {
                            self.queue_track_active(t, false)
                        }
                    }
                    ctx.toast(Some(Icon::Queue), tr("Added to queue"))
                }
                Do::Queue(next) => {
                    if let Song(t, _) | Short(t, _) = m {
                        if self.track_blocked(&t) {
                            ctx.toast(Some(Icon::Warning), tr("This artist is blocked."));
                        } else if next {
                            self.queue_track_active(&t, true);
                            ctx.toast(Some(Icon::PlayNext), tr("Playing next"));
                        } else {
                            self.queue_track_active(&t, false);
                            ctx.toast(Some(Icon::Queue), tr("Added to queue"));
                        }
                    }
                }
                Do::Sleep(choice) => match choice {
                    SleepChoice::Minutes(minutes) => self.set_sleep_minutes(ctx, minutes),
                    SleepChoice::EndOfTrack => self.set_sleep_end_of_track(ctx),
                    SleepChoice::Cancel => self.clear_sleep(Some(ctx)),
                },
                Do::Radio(seed) => self.open_radio(&seed),
                Do::BlockArtist { uri, name, blocked } => {
                    if blocked {
                        if !self.extra.blocked_artists.contains(&uri) {
                            self.extra.blocked_artists.push(uri);
                        }
                        ctx.toast(
                            Some(Icon::Info),
                            &tf("{name} won't be played", &[("name", &name)]),
                        );
                    } else {
                        self.extra.blocked_artists.retain(|u| u != &uri);
                        ctx.toast(
                            Some(Icon::Info),
                            &tf("{name} can be played again", &[("name", &name)]),
                        );
                    }
                    self.player
                        .set_blocked_artists(self.extra.blocked_artists.clone());
                    if blocked
                        && self
                            .audio
                            .now_playing
                            .as_ref()
                            .is_some_and(|t| self.track_blocked(t))
                    {
                        let has_next = self
                            .audio
                            .upcoming
                            .iter()
                            .any(|u| !self.track_blocked(&u.track));
                        if has_next {
                            self.skip(1);
                        } else if self.audio.is_playing() {
                            self.player.send(PlayerCommand::SetPaused(true));
                        }
                    }
                    self.save();
                }
                Do::Cover(u) => self.choose_playlist_cover(ctx, &u),
                Do::CoverReset(u) => self.set_playlist_cover(ctx, &u, None),
                Do::Download(u) => self.start_download(ctx, &u),
                Do::DownloadTrack(track) => self.start_track_download(ctx, &track),
                Do::DownloadCancel(u) => self.cancel_download(ctx, &u),
                Do::DownloadRemove(u) => self.remove_download(ctx, &u),
                Do::Export {
                    tracks,
                    pick,
                } => {
                    if pick {
                        self.pick_download_folder(
                            ctx,
                            Some(offline::ExportPick { tracks }),
                        );
                    } else {
                        self.start_export(ctx, tracks, None);
                    }
                }
                Do::SelectTracks(uri) => {
                    self.v.selecting = true;
                    self.v.selection_uri = canonical_uri(&uri);
                    self.v.selected_tracks.clear();
                    self.v.selection_anchor = None;
                    ctx.request_repaint();
                }
            }
            // Unless the choice led to another menu, this one flows back.
            if self.v.menu.is_none() && !dialog {
                self.v.menu_from = None;
                self.dismiss_menu(ctx, seen, shown, false)
            }
        } else if close {
            self.dismiss_menu(ctx, m, shown, false);
        } else {
            self.v.menu = Some(m);
        }
    }

    fn draw_submenu(&self, ui: &mut Ui, menu_sub: &mut Submenu) -> Option<SubAction> {
        ui.spacing = 0.;
        match menu_sub {
            Submenu::Sleep => {
                for (label, choice) in [
                    (tr("5 minutes"), SleepChoice::Minutes(5)),
                    (tr("10 minutes"), SleepChoice::Minutes(10)),
                    (tr("15 minutes"), SleepChoice::Minutes(15)),
                    (tr("30 minutes"), SleepChoice::Minutes(30)),
                    (tr("45 minutes"), SleepChoice::Minutes(45)),
                    (tr("1 hour"), SleepChoice::Minutes(60)),
                    (tr("End of track"), SleepChoice::EndOfTrack),
                ] {
                    let item = submenu_row(ui, label, label, None, false);
                    if item.clicked {
                        return Some(SubAction::Do(Do::Sleep(choice)));
                    }
                }
                if self.v.sleep.is_some() && submenu_divider(ui, tr("Turn off timer"), false) {
                    return Some(SubAction::Do(Do::Sleep(SleepChoice::Cancel)));
                }
                None
            }
            Submenu::Artists(artists) => {
                if artists.is_empty() {
                    submenu_label_row(ui, tr("No artists listed"));
                    return None;
                }
                ScrollArea::new().id("artists").show(ui, |ui| {
                    ui.spacing = 0.;
                    let mut open = None;
                    for (n, ar) in artists.iter().enumerate() {
                        // Two of them can have the same name.
                        if submenu_row(ui, (n, &ar.uri), &ar.name, Some(Icon::Person), false).clicked {
                            open = Some(SubAction::Do(Do::Open(Route::item(&ar.uri))));
                        }
                    }
                    open
                })
            }
            Submenu::Order(what) => {
                for (n, e) in self.order_rows(what).into_iter().enumerate() {
                    if e.divider {
                        let sp = row(ui, DIVIDER_H);
                        ui.painter().fill(rect(sp.left() + MENU_INDENT, sp.center().y, sp.width() - MENU_INDENT - 11., 1.), 0., Color::white(0.09));
                    }
                    if mark_row(ui, n, &e.label, e.on) {
                        return Some(SubAction::Do(Do::Order(what.clone(), e.pick)));
                    }
                }
                None
            }
            Submenu::Pick(pick) => {
                let sr = row(ui, 42.);
                let hint = tr("Search playlists");
                let r = ui.in_rect("pick-search", sr, |ui| {
                    let field = TextEdit::new(&mut pick.query).search().hint(hint).width(sr.width());
                    // It follows the corner of the menu around it.
                    ui.add(field.corner(22. - MENU_PAD))
                });
                if pick.focus {
                    ui.ctx.set_focus(Some(r.id));
                    pick.focus = false;
                }
                let tracks = pick.tracks.clone();
                let create = submenu_row(ui, "create", tr("Create playlist"), Some(Icon::Plus), false);
                if create.clicked {
                    return Some(SubAction::Pick(PickAction::Create(tracks)));
                }
                let line = row(ui, 10.);
                ui.painter().fill(
                    rect(line.left() + 8., line.center().y, line.width() - 16., 1.),
                    0.,
                    Color::white(0.10),
                );
                let list_h = ui.available_height().max(60.);
                let items = self.pick_items(pick);
                if items.is_empty() {
                    ScrollArea::new()
                        .id("pick-list")
                        .height(list_h)
                        .show(ui, |ui| {
                            let a = row(ui, 54.);
                            center(
                                ui,
                                a,
                                if pick.query.trim().is_empty() {
                                    tr("No playlists yet")
                                } else {
                                    tr("No matching playlists")
                                },
                                13.5,
                                Weight::Regular,
                                MUTED,
                            );
                        });
                    return None;
                }
                let mut action = None;
                ScrollArea::new()
                    .id("pick-list")
                    .height(list_h)
                    .fade(6., 14.)
                    .show(ui, |ui| {
                        ui.spacing = 0.;
                        for (n, item) in items.iter().enumerate() {
                            if action.is_some() {
                                break;
                            }
                            let b = row(ui, ROW_H);
                            // One more on each side, so that Tab finds the row it scrolls to.
                            if !ui.clip.expand(ROW_H).intersects(&b) {
                                continue;
                            }
                            let (r, h) = hit_line(
                                ui,
                                ("pick-item", n, &item.uri),
                                b,
                                item_title(&item.uri, &item.name),
                            );
                            row_back(ui, b, h);
                            let is_liked = item.kind == LibraryKind::LikedSongs;
                            let icon = if is_liked {
                                Icon::Heart
                            } else {
                                Icon::Music
                            };
                            let ic = if is_liked { pink() } else { MUTED.lerp(WHITE, h) };
                            ui.painter()
                                .icon(vec2(b.left() + MENU_INDENT * 0.5 - 1., b.center().y), MENU_TEXT + 2.5, icon, ic);
                            let c = MUTED.lerp(WHITE, h);
                            text(
                                ui,
                                sub(b, MENU_INDENT, 0., b.width() - MENU_INDENT - 32., ROW_H),
                                item_title(&item.uri, &item.name),
                                MENU_TEXT,
                                Weight::Medium,
                                c,
                            );
                            if r.clicked() {
                                action = Some(PickAction::Add(item.clone(), tracks.clone()));
                            }
                        }
                    });
                action.map(SubAction::Pick)
            }
        }
    }
}

enum SubAction {
    Do(Do),
    Pick(PickAction),
}

struct SubRow {
    clicked: bool,
}
fn submenu_row(ui: &mut Ui, key: impl std::hash::Hash, label: &str, icon: Option<Icon>, danger: bool) -> SubRow {
    let b = row(ui, ROW_H);
    let (r, h) = hit_line(ui, ("submenu-row", key), b, label);
    let down = press(ui, &r);
    let item = b.shrink(down * 1.5);
    let color = if danger { pink() } else { MUTED.lerp(WHITE, h) };
    row_back(ui, item, h);
    if let Some(icon) = icon {
        ui.painter().icon(vec2(item.left() + MENU_INDENT * 0.5 - 1., item.center().y), MENU_TEXT + 3.5, icon, color);
    }
    text(
        ui,
        sub(
            item,
            if icon.is_some() { MENU_INDENT } else { 14. },
            0.,
            item.width() - if icon.is_some() { MENU_INDENT + 6. } else { 20. },
            ROW_H,
        ),
        label,
        MENU_TEXT,
        Weight::Medium,
        if danger { pink() } else { WHITE },
    );
    SubRow {
        clicked: r.clicked(),
    }
}
/// An entry with a mark in front of it while it is on. `n` tells apart two with the same words.
fn mark_row(ui: &mut Ui, n: usize, label: &str, on: bool) -> bool {
    let b = row(ui, ROW_H);
    if !ui.clip.intersects(&b) {
        return false;
    }
    let (r, h) = hit(ui, ("mark-row", n), b, label);
    row_back(ui, b, h);
    if on {
        ui.painter().icon(vec2(b.left() + MENU_INDENT * 0.5 - 1., b.center().y), MENU_TEXT + 3.5, Icon::Check, WHITE)
    }
    text(ui, sub(b, MENU_INDENT, 0., b.width() - MENU_INDENT - 6., ROW_H), label, MENU_TEXT, Weight::Medium, WHITE);
    r.clicked()
}
fn submenu_label_row(ui: &mut Ui, label: &str) {
    let a = row(ui, 54.);
    center(ui, a, label, 13.5, Weight::Regular, MUTED);
}
fn submenu_divider(ui: &mut Ui, label: &str, danger: bool) -> bool {
    let sp = row(ui, DIVIDER_H);
    ui.painter().fill(
        rect(sp.left() + 10., sp.center().y, sp.width() - 20., 1.),
        0.,
        Color::white(0.09),
    );
    submenu_row(ui, label, label, None, danger).clicked
}

fn freeze_menu(ui: &mut Ui) {
    ui.enabled = false;
    // Cancel rust-glass's disabled tint; the panel already fades its contents.
    ui.opacity /= OFF;
}

fn sign_out_dialog(
    ctx: &mut Context,
    opened: f64,
    t: f32,
    presence: f32,
    closing: bool,
    escape: bool,
) -> Option<bool> {
    let screen = ctx.screen;
    let note = tr("Playback will stop and you’ll be signed out on this device.");
    let note = ctx.text.layout(note, &TextStyle::new(14.).weight(Weight::Medium).wrap(450.).align(TextAlign::Center));
    let area = Rect::from_center_size(screen.center(), vec2(506., 182. + note.size.y));
    let layer = ctx.layer(Id::new("sign-out-scrim"), Order::Modal);
    ctx.interact(
        Id::new("sign-out-block"),
        screen,
        screen,
        layer,
        Sense::Click,
    );
    let dismiss = escape || ctx.pressed_outside(area);
    if !ctx.theme.reduce_motion && ctx.quality != Quality::Low && t > 0.01 {
        ctx.painter(layer, screen).blur(screen, 0., 8. * t);
    }
    ctx.painter(layer, screen)
        .fill(screen, 0., Color::black(0.42 * t));
    let offset = 1. - presence;
    let panel = area.scale_from_center(1. - 0.08 * offset, 1. - 0.12 * offset);
    Panel::new("sign-out", panel)
        .order(Order::Popup)
        .presence(presence)
        .corner(36.)
        .padding(28.)
        .show(ctx, |ui| {
            if closing || dismiss {
                freeze_menu(ui);
            }
            let a = ui.available();
            center_snug(
                ui,
                sub(a, 0., 0., a.width(), 38.),
                tr("Sign out of CielMusic?"),
                30.,
                Weight::Bold,
                WHITE,
            );
            ui.painter().text(vec2((a.center().x - note.size.x * 0.5).round(), a.top() + 42.), &note, muted_color());
            let w = (a.width() - 12.) * 0.5;
            let cancel = rect(a.left(), a.bottom() - 54., w, 54.);
            let confirm = cancel.translate(vec2(w + 12., 0.));
            if ui.enabled && ui.ctx.time > opened && !ui.ctx.shows_focus(ui.make_id("sign-out")) {
                ui.ctx.set_focus(Some(ui.make_id("update-secondary")));
            }
            let cancelled = updater::update_secondary(ui, cancel, tr("Cancel"));
            let sure = button(ui, "sign-out", confirm, tr("Sign out"), None, 17., Tone::Danger, true);
            if dismiss || cancelled {
                Some(false)
            } else if sure {
                Some(true)
            } else {
                None
            }
        })
}

fn buttons(ui: &mut Ui, a: Rect, ok: &str, tone: Tone, close: &mut bool) -> bool {
    let w = button_width(ui, ok, 14., 32., 114.);
    let b = rect(a.right() - w, a.bottom() - 39., w, 39.);
    if pill(
        ui,
        "cancel",
        b.translate(vec2(-w - 12., 0.)),
        tr("Cancel"),
        None,
        false,
    ) {
        *close = true
    }
    button(ui, "confirm", b, ok, None, 14., tone, true)
}

#[test]
fn links_lead_back_to_what_they_were_made_from() {
    for uri in ["ym:track:1", "ym:album:2", "ym:artist:3", "ym:playlist:some_one_4"] {
        assert_eq!(Route::link(&web_link(uri)), Some(Route::item(uri)), "{uri}");
    }
}
