//! What the interface shows, whoever it comes from: tracks, records, artists and lists.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ImageSource {
    pub url: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ImageSet {
    pub sources: Vec<ImageSource>,
}

impl ImageSet {
    /// Picks the smallest source that is at least `target` wide, otherwise the largest.
    pub fn pick(&self, target: u32) -> Option<String> {
        if self.sources.is_empty() {
            return None;
        }
        let w = |s: &ImageSource| s.width.or(s.height).unwrap_or(0);
        let mut best: Option<&ImageSource> = None;
        for s in &self.sources {
            if w(s) >= target && best.map_or(true, |b| w(s) < w(b)) {
                best = Some(s);
            }
        }
        best.or_else(|| self.sources.iter().max_by_key(|s| w(s)))
            .map(|s| s.url.clone())
    }

    /// The largest picture there is, where it is larger than the listed ones.
    pub fn best_url(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ArtistRef {
    pub uri: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlbumRef {
    pub uri: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Track {
    pub uri: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub artist_names: String,
    pub album: Option<AlbumRef>,
    pub duration_ms: u64,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub playable: bool,
    pub explicit: bool,
    pub track_number: u32,
    pub disc_number: u32,
    pub playcount: Option<u64>,
    /// ISO timestamp when the track was added to the containing playlist or
    /// collection (empty when the loader has no such metadata).
    #[serde(default)]
    pub added_at: String,
}

impl Track {
    pub fn is_playable(&self) -> bool {
        self.playable
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntityKind {
    Album,
    Playlist,
    Artist,
    Track,
    Other,
}

impl Default for EntityKind {
    fn default() -> Self {
        Self::Other
    }
}

#[derive(Clone, Debug)]
pub struct Card {
    pub uri: String,
    pub kind: EntityKind,
    pub title: String,
    pub subtitle: String,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub round: bool,
    pub track: Option<Track>,
}

#[derive(Clone, Debug)]
pub struct HomeChip {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct HomeSection {
    pub title: String,
    pub subtitle: String,
    pub cards: Vec<Card>,
    /// What was played last, whatever that is called in the language of the account.
    pub recent: bool,
    /// Where all of it is: a section, or the page of a genre. Empty where Spotify has no such place.
    pub uri: String,
    /// How many cards it has there, or 0 where nobody says.
    pub total: usize,
    /// Some of it was asked for and did not come.
    pub cut: bool,
}

/// The page of a genre, a mood or a topic of podcasts, and also one whole section of such a page, or the
/// books of an author.
#[derive(Clone, Debug, Default)]
pub struct GenrePage {
    pub title: String,
    pub subtitle: String,
    /// What an author says about themselves.
    pub about: String,
    pub color: Option<u32>,
    pub sections: Vec<GenreSection>,
    /// Some of it was asked for and did not come.
    pub cut: bool,
}
impl GenrePage {
    /// The page tells its shelves apart by their names. One without a name gets that of the page, and
    /// those with the same become one.
    fn name_shelves(&mut self) {
        let mut out: Vec<GenreSection> = Vec::with_capacity(self.sections.len());
        for mut s in std::mem::take(&mut self.sections) {
            let mut seen = std::collections::HashSet::new();
            s.tiles.retain(|t| seen.insert(t.uri.clone()));
            if s.whole || s.related || !s.tiles.is_empty() {
                out.push(s);
                continue;
            }
            if s.shelf.title.is_empty() {
                s.shelf.title = self.title.clone()
            }
            match out.iter_mut().find(|o| !o.whole && !o.related && o.tiles.is_empty() && o.shelf.title == s.shelf.title) {
                Some(same) => {
                    same.shelf.cards.extend(s.shelf.cards);
                    // Neither of the two addresses has all of them.
                    same.shelf.uri.clear();
                    same.shelf.total = same.shelf.cards.len()
                }
                None => out.push(s),
            }
        }
        self.sections = out
    }
}

#[derive(Clone, Debug, Default)]
pub struct GenreSection {
    pub shelf: HomeSection,
    /// The genres among what is in it, which have tiles of their own.
    pub tiles: Vec<BrowseCard>,
    /// It is shown as a grid. Then `shelf.uri` is where the rest of it is, if it is not all there.
    pub whole: bool,
    /// Its genres are related ones, which are only named.
    pub related: bool,
}

/// The shelves of an artist that have a page of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtistShelf {
    AppearsOn,
    Related,
    Featuring,
}

#[derive(Clone, Debug, Default)]
pub struct HomeData {
    pub greeting: String,
    pub chips: Vec<HomeChip>,
    pub sections: Vec<HomeSection>,
}

#[derive(Clone, Debug)]
pub struct BrowseCard {
    pub uri: String,
    pub title: String,
    pub color: u32,
    pub art: ImageSet,
}

#[derive(Clone, Debug)]
pub enum TopResult {
    Card(Card),
    Track(Track),
}

/// A kind of search result that loads page by page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchGroup {
    Tracks,
    Albums,
    Artists,
    Playlists,
}

impl SearchGroup {
    pub const ALL: [Self; 4] = [Self::Tracks, Self::Albums, Self::Artists, Self::Playlists];
}

#[derive(Clone, Debug, Default)]
pub struct SearchData {
    pub query: String,
    pub top: Option<TopResult>,
    pub tracks: Vec<Track>,
    pub albums: Vec<Card>,
    pub artists: Vec<Card>,
    pub playlists: Vec<Card>,
    /// Offset of the next page of each group that has more results.
    pub next: HashMap<SearchGroup, u64>,
}

impl SearchData {
    fn cards_mut(&mut self, group: SearchGroup) -> Option<&mut Vec<Card>> {
        Some(match group {
            SearchGroup::Tracks => return None,
            SearchGroup::Albums => &mut self.albums,
            SearchGroup::Artists => &mut self.artists,
            SearchGroup::Playlists => &mut self.playlists,
        })
    }

    /// Appends a page of `group`, without the results that are already here:
    /// the ranking can shift between two requests.
    pub fn extend(&mut self, group: SearchGroup, mut page: SearchData) {
        match page.next.get(&group) {
            Some(&offset) => self.next.insert(group, offset),
            None => self.next.remove(&group),
        };
        if group == SearchGroup::Tracks {
            let mut seen: HashSet<String> = self.tracks.iter().map(|t| t.uri.clone()).collect();
            page.tracks.retain(|t| seen.insert(t.uri.clone()));
            self.tracks.append(&mut page.tracks);
        } else if let (Some(cards), Some(more)) = (self.cards_mut(group), page.cards_mut(group)) {
            let mut seen: HashSet<String> = cards.iter().map(|c| c.uri.clone()).collect();
            more.retain(|c| seen.insert(c.uri.clone()));
            cards.append(more);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlaylistSummary {
    pub uri: String,
    pub title: String,
    pub description: String,
    pub owner: String,
    pub art: ImageSet,
    pub length: u64,
}

/// A member of a collaborative playlist, or the person who added a song.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistMember {
    pub name: String,
    pub username: String,
}

#[derive(Clone, Debug, Default)]
pub struct PlaylistPage {
    pub uri: String,
    pub title: String,
    pub description: String,
    /// Name to show. Links to the profile use `owner_id`.
    pub owner: String,
    pub owner_id: String,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub tracks: Vec<Track>,
    /// Playlist item row ids (GraphQL `uid`), aligned with `tracks`. Used by
    /// remove/move playlist item mutations. May be empty for fallback loads.
    pub uids: Vec<String>,
    /// People who can add songs to the playlist, the owner first.
    pub members: Vec<PlaylistMember>,
    /// Who added each row, aligned with `tracks`; empty names where unknown.
    pub added_by: Vec<PlaylistMember>,
    pub total_tracks: u64,
    pub total_ms: u64,
    /// Whether everybody can see it, when that is known.
    pub public: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct AlbumPage {
    pub uri: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub artist_names: String,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub tracks: Vec<Track>,
    pub total_ms: u64,
    pub year: String,
    pub album_type: String,
    pub label: String,
    pub copyright: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtistLink {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtistCity {
    pub city: String,
    pub country: String,
    pub listeners: u64,
}

/// What is known of a record besides its card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseFacts {
    /// `Album`, `Single`, `EP` or `Compilation`.
    pub kind: String,
    pub year: Option<u32>,
    /// The day it came out, in ISO 8601. Empty when only the year is known.
    pub date: String,
    pub songs: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct ArtistPage {
    pub uri: String,
    pub name: String,
    pub bio: String,
    /// Original biography markup with clickable `<a href="ym:...">` links.
    pub bio_html: String,
    pub bio_type: String,
    pub monthly_listeners: u64,
    pub followers: u64,
    pub art: ImageSet,
    pub header_art: ImageSet,
    pub color: Option<u32>,
    pub top_tracks: Vec<Track>,
    pub albums: Vec<Card>,
    pub singles: Vec<Card>,
    pub compilations: Vec<Card>,
    /// Those of all kinds that are played the most, in the order Spotify has.
    pub popular: Vec<Card>,
    pub verified: bool,
    pub is_registered: bool,
    pub external_links: Vec<ArtistLink>,
    pub top_cities: Vec<ArtistCity>,
    pub gallery: Vec<ImageSet>,
    pub release_count: u64,
    pub early_year: Option<u32>,
    pub editorial_playlists: Vec<String>,
    /// Some of the records were asked for and did not come.
    pub cut: bool,
    /// Playlists of Spotify with the artist: "This Is", the radio and others, with what they say of themselves.
    pub featuring: Vec<Card>,
    /// Artists that the listeners of this one play as well.
    pub related: Vec<Card>,
    /// Records of others with this artist on them. Their subtitle is who made them.
    pub appears_on: Vec<Card>,
    /// The record that came out last.
    pub latest: Option<Card>,
    /// Facts of all records on this page, by URI.
    pub releases: HashMap<String, ReleaseFacts>,
}

#[derive(Clone, Debug, Default)]
pub struct CreditPerson {
    pub name: String,
    pub role: String,
    pub uri: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CreditGroup {
    pub name: String,
    pub people: Vec<CreditPerson>,
}

#[derive(Clone, Debug, Default)]
pub struct TrackCredits {
    pub groups: Vec<CreditGroup>,
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct UserProfileView {
    pub uri: String,
    pub username: String,
    pub display_name: String,
    pub image: ImageSet,
    pub color: Option<u32>,
    pub followers: u64,
    pub following: u64,
    pub is_following: bool,
    pub is_verified: bool,
    pub is_current_user: bool,
    pub allow_follows: bool,
    pub show_follows: bool,
    pub pronouns: String,
    pub location: String,
    pub bio: String,
    pub public_playlists: Vec<Card>,
    pub total_public_playlists: u64,
    pub followers_list: Vec<Card>,
    pub following_list: Vec<Card>,
    pub recent_artists: Vec<Card>,
    /// Top artists of the last month; fetched for the listener's own profile.
    pub top_artists: Vec<Card>,
    pub edit_profile_disabled: bool,
    pub edit_name_disabled: bool,
    pub edit_image_disabled: bool,
}

#[derive(Clone, Debug)]
pub enum Load<T> {
    Idle,
    Loading,
    Ready(T),
    Error(String),
}

impl<T> Load<T> {
    pub fn is_loading(&self) -> bool {
        matches!(self, Load::Loading)
    }
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
    pub fn error(&self) -> Option<&str> {
        match self {
            Load::Error(e) => Some(e),
            _ => None,
        }
    }
}

impl<T> Default for Load<T> {
    fn default() -> Self {
        Load::Idle
    }
}


pub fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" | "#x27" | "#X27" | "#39" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(c) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

pub fn strip_html(input: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    decode_entities(&out.replace("&nbsp;", " "))
        .trim()
        .to_string()
}

pub fn parse_uri_kind(uri: &str) -> (EntityKind, String) {
    if let Some(id) = uri.strip_prefix("ym:track:") {
        (EntityKind::Track, id.to_string())
    } else if let Some(id) = uri.strip_prefix("ym:album:") {
        (EntityKind::Album, id.to_string())
    } else if let Some(id) = uri.strip_prefix("ym:artist:") {
        (EntityKind::Artist, id.to_string())
    } else if let Some(id) = uri.strip_prefix("ym:playlist:") {
        (EntityKind::Playlist, id.to_string())
    } else {
        (EntityKind::Other, uri.to_string())
    }
}

pub fn format_ms(ms: u64) -> String {
    let total = ms / 1000;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn format_duration_long(ms: u64) -> String {
    let total_min = ms / 60000;
    let h = total_min / 60;
    let m = total_min % 60;
    if h > 0 {
        format!("{h} hr {m} min")
    } else {
        format!("{m} min")
    }
}

pub fn format_count(n: u64) -> String {
    fn comma(n: u64) -> String {
        let s = n.to_string();
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    }
    comma(n)
}

pub fn ellipsize(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut s: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryKind {
    #[default]
    Other,
    LikedSongs,
    YourEpisodes,
    Playlist,
    Artist,
    Album,
    Show,
    Audiobook,
    Episode,
    Folder,
}

#[derive(Clone, Debug, Default)]
pub struct LibraryItem {
    pub uri: String,
    pub kind: LibraryKind,
    pub name: String,
    pub subtitle: String,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub pinned: bool,
    pub count: Option<u64>,
    /// When it was saved and last played, in ISO 8601. Empty when Spotify does not tell.
    pub added_at: String,
    pub played_at: String,
    /// When an album came out, if Spotify tells.
    pub year: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct LibraryV3 {
    pub items: Vec<LibraryItem>,
    pub total_count: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecentItem {
    pub uri: String,
    pub kind: EntityKind,
    pub title: String,
    pub subtitle: String,
    pub art: ImageSet,
    pub color: Option<u32>,
    pub added_at: String,
    /// Of a song, with their pages.
    #[serde(default)]
    pub artists: Vec<ArtistRef>,
}

#[derive(Clone, Debug, Default)]
pub struct RecentsPage {
    pub items: Vec<RecentItem>,
    pub total_count: u64,
    pub next_offset: Option<u64>,
}

/// What Spotify offers while a search is typed.
#[derive(Clone, Debug, Default)]
pub struct Suggestions {
    pub query: String,
    /// Searches that begin like this one.
    pub words: Vec<String>,
    /// What can be opened at once, and whether it is explicit.
    pub items: Vec<(RecentItem, bool)>,
}

pub use crate::yandex::*;
