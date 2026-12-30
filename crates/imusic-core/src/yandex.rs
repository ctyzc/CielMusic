//! Каталог Яндекс Музыки: разбор ответов и загрузка страниц.
//!
//! Адреса внутри приложения выглядят как `ym:track:1`, `ym:album:2`, `ym:playlist:<владелец>_<номер>`
//! и `ym:wave:track_1`. Поле неожиданного вида пропадает, но не роняет весь ответ.

use crate::catalog::*;
use crate::client::ApiClient;
use crate::error::ApiError;
use crate::loudness::Loudness;
use futures_util::{stream, StreamExt};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

pub const COLLECTION_TRACKS_URI: &str = "ym:collection:tracks";
pub const LIKED_SONGS_URI: &str = COLLECTION_TRACKS_URI;
pub const MY_WAVE_URI: &str = "ym:wave:user_onyourwave";
pub const MY_WAVE: &str = "Моя волна";
/// Столько треков сервер отдаёт за один запрос.
const TRACKS_AT_ONCE: usize = 200;

/// Номер приходит то числом, то строкой.
pub(crate) fn id(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned).or_else(|| v.as_u64().map(|n| n.to_string()))
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().trim().to_owned()
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// То, что нужно при загрузке и лайке, но в самом треке не хранится.
#[derive(Clone, Default)]
struct Known {
    album: Option<String>,
    loudness: Option<Loudness>,
}
fn known() -> &'static Mutex<HashMap<String, Known>> {
    static KNOWN: OnceLock<Mutex<HashMap<String, Known>>> = OnceLock::new();
    KNOWN.get_or_init(Default::default)
}
fn known_of(track: &str) -> Option<Known> {
    known().lock().unwrap_or_else(|e| e.into_inner()).get(track).cloned()
}

pub(crate) fn track_id(uri: &str) -> Option<&str> {
    uri.strip_prefix("ym:track:").filter(|id| !id.is_empty())
}

/// Номер трека вместе с альбомом: так его ждут лайки и правки плейлистов.
pub(crate) async fn with_album(api: &ApiClient, uri: &str) -> Result<(String, Option<String>), ApiError> {
    let id = track_id(uri).ok_or_else(|| ApiError::other(0, "not a track"))?;
    if known_of(id).is_none() {
        load_tracks(api, &[uri.to_owned()]).await?;
    }
    Ok((id.to_owned(), known_of(id).and_then(|k| k.album)))
}

pub(crate) async fn loudness_of(api: &ApiClient, uri: &str) -> Option<Loudness> {
    let id = track_id(uri)?;
    if known_of(id).is_none() {
        load_tracks(api, &[uri.to_owned()]).await.ok()?;
    }
    known_of(id)?.loudness
}

/// Адрес картинки приходит с `%%` на месте размера.
pub fn cover(v: &Value) -> ImageSet {
    let Some(uri) = v.as_str().filter(|u| !u.is_empty()) else { return ImageSet::default() };
    let uri = uri.trim_start_matches("https://").trim_start_matches("//");
    let sized = |n: u32| ImageSource { url: format!("https://{}", uri.replace("%%", &format!("{n}x{n}"))), width: Some(n), height: Some(n) };
    ImageSet { sources: if uri.contains("%%") { [200, 400, 800].map(sized).to_vec() } else { vec![sized(400)] } }
}
fn first_cover(all: &[&Value]) -> ImageSet {
    all.iter().map(|v| cover(v)).find(|c| !c.sources.is_empty()).unwrap_or_default()
}
fn playlist_cover(p: &Value) -> ImageSet {
    let c = &p["cover"];
    first_cover(&[&c["uri"], &c["itemsUri"][0], &p["ogImage"]])
}
fn artist_cover(a: &Value) -> ImageSet {
    first_cover(&[&a["cover"]["uri"], &a["ogImage"]])
}

pub fn parse_artists(v: &Value) -> Vec<ArtistRef> {
    let one = |a: &Value| {
        let name = text(&a["name"]);
        (!name.is_empty()).then(|| ArtistRef { uri: id(&a["id"]).map(|i| format!("ym:artist:{i}")).unwrap_or_default(), name })
    };
    list(v).iter().filter_map(one).collect()
}
fn names(artists: &[ArtistRef]) -> String {
    artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
}
/// Название с версией: «Песня (Remix)».
fn full_title(v: &Value) -> String {
    let (title, version) = (text(&v["title"]), text(&v["version"]));
    if version.is_empty() { title } else { format!("{title} ({version})") }
}

pub fn parse_track(v: &Value) -> Option<Track> {
    let track = id(&v["id"]).or_else(|| id(&v["realId"]))?;
    let album = &v["albums"][0];
    let album_id = id(&album["id"]);
    let number = |v: &Value| v.as_f64().map(|n| n as f32);
    let loudness = number(&v["r128"]["i"]).and_then(|i| Loudness::new(i, number(&v["r128"]["tp"]).unwrap_or(0.)));
    {
        let mut known = known().lock().unwrap_or_else(|e| e.into_inner());
        let old = known.entry(track.clone()).or_default();
        *old = Known { album: album_id.clone().or(old.album.take()), loudness: loudness.or(old.loudness) };
    }
    let artists = parse_artists(&v["artists"]);
    let place = &album["trackPosition"];
    Some(Track {
        uri: format!("ym:track:{track}"),
        title: full_title(v),
        artist_names: names(&artists),
        artists,
        album: album_id.map(|i| AlbumRef { uri: format!("ym:album:{i}"), name: text(&album["title"]) }),
        duration_ms: v["durationMs"].as_u64().unwrap_or(0),
        art: first_cover(&[&v["coverUri"], &album["coverUri"], &v["ogImage"]]),
        playable: v["available"].as_bool().unwrap_or(true),
        explicit: v["contentWarning"] == "explicit" || v["explicit"] == true,
        track_number: place["index"].as_u64().unwrap_or(0) as u32,
        disc_number: place["volume"].as_u64().unwrap_or(1) as u32,
        ..Default::default()
    })
}
fn tracks_in(v: &Value) -> Vec<Track> {
    list(v).iter().filter_map(|t| parse_track(if t["track"].is_object() { &t["track"] } else { t })).collect()
}

fn album_kind(v: &Value) -> &'static str {
    match v["type"].as_str() {
        Some("single") => "Single",
        Some("compilation") => "Compilation",
        Some("ep") => "EP",
        _ => "Album",
    }
}
fn card(uri: String, kind: EntityKind, title: String, subtitle: String, art: ImageSet) -> Card {
    Card { uri, kind, title, subtitle, art, color: None, round: kind == EntityKind::Artist, track: None }
}
pub fn album_card(v: &Value) -> Option<Card> {
    Some(card(format!("ym:album:{}", id(&v["id"])?), EntityKind::Album, full_title(v), names(&parse_artists(&v["artists"])), cover(&v["coverUri"])))
}
pub fn artist_card(v: &Value) -> Option<Card> {
    Some(card(format!("ym:artist:{}", id(&v["id"])?), EntityKind::Artist, text(&v["name"]), "Artist".into(), artist_cover(v)))
}
fn playlist_uri(v: &Value) -> Option<String> {
    let owner = id(&v["owner"]["uid"]).or_else(|| id(&v["uid"]))?;
    Some(format!("ym:playlist:{owner}_{}", id(&v["kind"])?))
}
/// Владелец и номер плейлиста.
pub(crate) fn playlist_parts(uri: &str) -> Option<(&str, &str)> {
    uri.strip_prefix("ym:playlist:")?.rsplit_once('_').filter(|(o, k)| !o.is_empty() && !k.is_empty())
}
fn owner_name(v: &Value) -> String {
    let name = text(&v["owner"]["name"]);
    if name.is_empty() { text(&v["owner"]["login"]) } else { name }
}
fn playlist_card(v: &Value) -> Option<Card> {
    Some(card(playlist_uri(v)?, EntityKind::Playlist, text(&v["title"]), owner_name(v), playlist_cover(v)))
}

/// Порядок в ответе сервера не обещан, поэтому он берётся из запроса.
pub async fn load_tracks(api: &ApiClient, uris: &[String]) -> Result<Vec<Track>, ApiError> {
    let ids: Vec<String> = uris.iter().filter_map(|u| track_id(u)).map(str::to_owned).collect();
    let parts: Vec<Vec<String>> = ids.chunks(TRACKS_AT_ONCE).map(<[String]>::to_vec).collect();
    let answers: Vec<Result<Value, ApiError>> = stream::iter(parts)
        .map(|part| async move { api.post("tracks", &[("track-ids", &part.join(",")), ("with-positions", "false")]).await })
        .buffered(4)
        .collect()
        .await;
    let mut found = HashMap::new();
    for answer in answers {
        found.extend(tracks_in(&answer?).into_iter().map(|t| (t.uri.clone(), t)));
    }
    Ok(ids.iter().filter_map(|i| found.get(&format!("ym:track:{i}")).cloned()).collect())
}

pub async fn load_track(api: &ApiClient, uri: &str) -> Result<Track, ApiError> {
    load_tracks(api, &[uri.to_owned()]).await?.pop().ok_or_else(|| ApiError::other(404, "no such track"))
}

pub async fn load_album(api: &ApiClient, uri: &str) -> Result<AlbumPage, ApiError> {
    let v = api.get(&format!("albums/{}/with-tracks", part(uri, "ym:album:")?), &[]).await?;
    Ok(parse_album(&v, uri))
}
fn part<'a>(uri: &'a str, prefix: &str) -> Result<&'a str, ApiError> {
    let id = uri.strip_prefix(prefix).filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)));
    id.ok_or_else(|| ApiError::other(404, "bad address"))
}
pub fn parse_album(v: &Value, uri: &str) -> AlbumPage {
    let artists = parse_artists(&v["artists"]);
    let mut tracks = Vec::new();
    for (disc, volume) in list(&v["volumes"]).iter().enumerate() {
        for (n, mut t) in tracks_in(volume).into_iter().enumerate() {
            (t.track_number, t.disc_number) = (n as u32 + 1, disc as u32 + 1);
            tracks.push(t)
        }
    }
    let year = v["year"].as_u64().map(|y| y.to_string()).unwrap_or_default();
    let label = list(&v["labels"]).iter().map(|l| text(if l.is_string() { l } else { &l["name"] })).collect::<Vec<_>>().join(", ");
    AlbumPage {
        uri: uri.into(),
        title: full_title(v),
        artist_names: names(&artists),
        artists,
        art: cover(&v["coverUri"]),
        total_ms: tracks.iter().map(|t| t.duration_ms).sum(),
        tracks,
        year,
        album_type: album_kind(v).into(),
        label,
        ..Default::default()
    }
}

/// Записи артиста по видам и что о них известно.
fn records(page: &mut ArtistPage, all: &[Value]) {
    let mut seen = HashSet::new();
    for v in all {
        let Some(card) = album_card(v).filter(|c| seen.insert(c.uri.clone())) else { continue };
        let year = v["year"].as_u64().map(|y| y as u32);
        let kind = album_kind(v);
        let date = text(&v["releaseDate"]).chars().take(10).collect::<String>();
        page.releases.insert(card.uri.clone(), ReleaseFacts { kind: kind.into(), year, date, songs: v["trackCount"].as_u64() });
        let card = Card { subtitle: year.map_or_else(|| kind.to_owned(), |y| format!("{y} · {kind}")), ..card };
        match kind {
            "Single" | "EP" => &mut page.singles,
            "Compilation" => &mut page.compilations,
            _ => &mut page.albums,
        }
        .push(card);
    }
    page.release_count = seen.len() as u64;
}
pub fn parse_artist(brief: &Value, direct: Option<&Value>, uri: &str) -> ArtistPage {
    let a = &brief["artist"];
    let mut page = ArtistPage {
        uri: uri.into(),
        name: text(&a["name"]),
        bio: text(&a["description"]["text"]),
        monthly_listeners: brief["stats"]["lastMonthListeners"].as_u64().unwrap_or(0),
        followers: a["likesCount"].as_u64().unwrap_or(0),
        art: artist_cover(a),
        top_tracks: tracks_in(&brief["popularTracks"]),
        popular: list(&brief["albums"]).iter().filter_map(album_card).collect(),
        related: list(&brief["similarArtists"]).iter().filter_map(artist_card).collect(),
        appears_on: list(&brief["alsoAlbums"]).iter().filter_map(album_card).collect(),
        cut: direct.is_none(),
        ..Default::default()
    };
    let all = direct.map_or(&brief["albums"], |d| &d["albums"]);
    records(&mut page, list(all));
    page.latest = list(all).iter().max_by_key(|v| text(&v["releaseDate"])).and_then(album_card);
    page
}
pub async fn load_artist(api: &ApiClient, uri: &str) -> Result<ArtistPage, ApiError> {
    let a = part(uri, "ym:artist:")?;
    let (brief, direct) = (format!("artists/{a}/brief-info"), format!("artists/{a}/direct-albums"));
    let (brief, direct) = tokio::join!(api.get(&brief, &[]), api.get(&direct, &[("page", "0"), ("page-size", "100"), ("sort-by", "year")]));
    // Без списка записей страница неполная, но показать её можно.
    Ok(parse_artist(&brief?, direct.ok().as_ref(), uri))
}

pub async fn load_playlist(api: &ApiClient, uri: &str) -> Result<PlaylistPage, ApiError> {
    if uri == COLLECTION_TRACKS_URI {
        return load_liked(api).await;
    }
    if crate::wave::is_wave(uri) {
        return crate::wave::page(api, uri).await;
    }
    let v = playlist_value(api, uri).await?;
    let mut page = parse_playlist(&v, uri);
    // У части записей нет самого трека, только номер.
    let bare = list(&v["tracks"]).iter().filter(|t| !t["track"].is_object()).filter_map(|t| id(&t["id"])).map(|i| format!("ym:track:{i}"));
    let found: HashMap<String, Track> = load_tracks(api, &bare.collect::<Vec<_>>()).await?.into_iter().map(|t| (t.uri.clone(), t)).collect();
    fill(&mut page, &v, &found);
    if page.owner_id == api.uid().unwrap_or_default() {
        page.owner = "You".into()
    }
    Ok(page)
}
pub(crate) async fn playlist_value(api: &ApiClient, uri: &str) -> Result<Value, ApiError> {
    let (owner, kind) = playlist_parts(uri).ok_or_else(|| ApiError::other(404, "bad address"))?;
    api.get(&format!("users/{owner}/playlists/{kind}"), &[]).await
}
fn parse_playlist(v: &Value, uri: &str) -> PlaylistPage {
    PlaylistPage {
        uri: uri.into(),
        title: text(&v["title"]),
        description: text(&v["description"]),
        owner: owner_name(v),
        owner_id: playlist_parts(uri).map_or(String::new(), |p| p.0.into()),
        art: playlist_cover(v),
        public: v["visibility"].as_str().map(|v| v == "public"),
        ..Default::default()
    }
}
fn fill(page: &mut PlaylistPage, v: &Value, found: &HashMap<String, Track>) {
    for (n, row) in list(&v["tracks"]).iter().enumerate() {
        let track = if row["track"].is_object() { parse_track(&row["track"]) } else { id(&row["id"]).and_then(|i| found.get(&format!("ym:track:{i}")).cloned()) };
        let Some(track) = track else { continue };
        // Место в списке на сервере: по нему трек убирают и переставляют.
        page.uids.push(format!("{n}:{}", track.uri));
        page.tracks.push(Track { added_at: text(&row["timestamp"]), ..track })
    }
    page.total_tracks = page.tracks.len() as u64;
    page.total_ms = page.tracks.iter().map(|t| t.duration_ms).sum();
}

/// Лайкнутые треки, новые первыми, со временем лайка.
async fn liked_ids(api: &ApiClient) -> Result<Vec<(String, String)>, ApiError> {
    let v = api.get(&format!("users/{}/likes/tracks", api.uid()?), &[]).await?;
    Ok(list(&v["library"]["tracks"]).iter().filter_map(|t| Some((format!("ym:track:{}", id(&t["id"])?), text(&t["timestamp"])))).collect())
}
async fn load_liked(api: &ApiClient) -> Result<PlaylistPage, ApiError> {
    let ids = liked_ids(api).await?;
    let uris: Vec<String> = ids.iter().map(|i| i.0.clone()).collect();
    let when: HashMap<String, String> = ids.into_iter().collect();
    let tracks: Vec<Track> = load_tracks(api, &uris).await?.into_iter().map(|t| Track { added_at: when.get(&t.uri).cloned().unwrap_or_default(), ..t }).collect();
    Ok(PlaylistPage {
        uri: COLLECTION_TRACKS_URI.into(),
        title: "Liked Songs".into(),
        owner: "You".into(),
        uids: tracks.iter().map(|t| t.uri.clone()).collect(),
        total_tracks: tracks.len() as u64,
        total_ms: tracks.iter().map(|t| t.duration_ms).sum(),
        tracks,
        ..Default::default()
    })
}

struct Shelves {
    liked: Result<Vec<(String, String)>, ApiError>,
    own: Result<Value, ApiError>,
    saved: Result<Value, ApiError>,
    albums: Result<Value, ApiError>,
    artists: Result<Value, ApiError>,
}
async fn shelves(api: &ApiClient) -> Result<Shelves, ApiError> {
    let u = api.uid()?;
    let [own, saved, albums, artists] = ["playlists/list", "likes/playlists", "likes/albums", "likes/artists"].map(|p| format!("users/{u}/{p}"));
    let (liked, own, saved, albums, artists) = tokio::join!(
        liked_ids(api), api.get(&own, &[]), api.get(&saved, &[]),
        api.get(&albums, &[("rich", "true")]), api.get(&artists, &[("with-timestamps", "false")])
    );
    Ok(Shelves { liked, own, saved, albums, artists })
}

/// Вся библиотека. Сбой одного раздела не мешает остальным.
pub async fn load_library(api: &ApiClient) -> Result<LibraryV3, ApiError> {
    let s = shelves(api).await?;
    let none = s.own.is_err() && s.saved.is_err() && s.albums.is_err() && s.artists.is_err();
    let count = match s.liked {
        Err(e) if none => return Err(e),
        liked => liked.ok().map(|l| l.len() as u64),
    };
    let mut items = vec![LibraryItem { uri: COLLECTION_TRACKS_URI.into(), kind: LibraryKind::LikedSongs, name: "Liked Songs".into(), count, pinned: true, ..Default::default() }];
    let of = |v: Result<Value, ApiError>| v.map(|v| list(&v).to_vec()).unwrap_or_default();
    let item = |c: Card, kind, subtitle: String, v: &Value, at: &Value| LibraryItem {
        uri: c.uri, kind, name: c.title, subtitle, art: c.art, added_at: text(at), year: v["year"].as_u64().map(|y| y as u32), count: v["trackCount"].as_u64(), ..Default::default()
    };
    for v in &of(s.own) {
        items.extend(playlist_card(v).map(|c| item(c, LibraryKind::Playlist, "You".into(), v, &v["modified"])))
    }
    for row in &of(s.saved) {
        let v = &row["playlist"];
        items.extend(playlist_card(v).map(|c| { let by = c.subtitle.clone(); item(c, LibraryKind::Playlist, by, v, &row["timestamp"]) }))
    }
    for row in &of(s.albums) {
        let v = &row["album"];
        items.extend(album_card(v).map(|c| { let by = c.subtitle.clone(); item(c, LibraryKind::Album, by, v, &row["timestamp"]) }))
    }
    for row in &of(s.artists) {
        // Без времени сервер иногда отдаёт самих артистов, без обёртки.
        let v = if row["artist"].is_object() { &row["artist"] } else { row };
        items.extend(artist_card(v).map(|c| item(c, LibraryKind::Artist, String::new(), v, &row["timestamp"])))
    }
    let mut seen = HashSet::new();
    items.retain(|i| seen.insert(i.uri.clone()));
    Ok(LibraryV3 { total_count: items.len() as u64, items })
}

/// Главная из того, что есть у слушателя: волна, любимое, плейлисты, альбомы и артисты.
pub async fn load_home(api: &ApiClient) -> Result<HomeData, ApiError> {
    Ok(home_of(&load_library(api).await?))
}
pub fn home_of(library: &LibraryV3) -> HomeData {
    let cards = |kind: LibraryKind| -> Vec<Card> {
        library.items.iter().filter(|i| i.kind == kind).map(|i| {
            let (kind, sub) = match i.kind {
                LibraryKind::Album => (EntityKind::Album, i.subtitle.clone()),
                LibraryKind::Artist => (EntityKind::Artist, "Artist".into()),
                _ => (EntityKind::Playlist, if i.subtitle == "You" { "Playlist".into() } else { i.subtitle.clone() }),
            };
            card(i.uri.clone(), kind, i.name.clone(), sub, i.art.clone())
        }).collect()
    };
    let (lists, albums, artists) = (cards(LibraryKind::Playlist), cards(LibraryKind::Album), cards(LibraryKind::Artist));
    let mut top = vec![
        card(MY_WAVE_URI.into(), EntityKind::Playlist, MY_WAVE.into(), "Music picked for you".into(), ImageSet::default()),
        card(COLLECTION_TRACKS_URI.into(), EntityKind::Playlist, "Liked Songs".into(), "Playlist".into(), ImageSet::default()),
    ];
    let mut turns = [lists.iter(), albums.iter(), artists.iter()];
    while top.len() < 8 {
        let before = top.len();
        for t in &mut turns {
            if top.len() < 8 { top.extend(t.next().cloned()) }
        }
        if top.len() == before { break }
    }
    let section = |title: &str, cards: Vec<Card>| HomeSection { title: title.into(), total: cards.len(), cards, ..Default::default() };
    let mut sections = vec![section("", top), section("Your playlists", lists), section("Albums you like", albums), section("Your favorite artists", artists)];
    sections.retain(|s| !s.cards.is_empty());
    HomeData { sections, ..Default::default() }
}

fn search_kind(group: SearchGroup) -> &'static str {
    match group {
        SearchGroup::Tracks => "track",
        SearchGroup::Albums => "album",
        SearchGroup::Artists => "artist",
        SearchGroup::Playlists => "playlist",
    }
}
/// `page` — номер страницы, которую вернул сервер.
pub fn parse_search(v: &Value, query: &str, page: u64) -> SearchData {
    let of = |key: &str| list(&v[key]["results"]);
    let mut out = SearchData {
        query: query.into(),
        tracks: tracks_in(&v["tracks"]["results"]),
        albums: of("albums").iter().filter_map(album_card).collect(),
        artists: of("artists").iter().filter_map(artist_card).collect(),
        playlists: of("playlists").iter().filter_map(playlist_card).collect(),
        ..Default::default()
    };
    let best = &v["best"]["result"];
    out.top = match v["best"]["type"].as_str() {
        Some("track") => parse_track(best).map(TopResult::Track),
        Some("album") => album_card(best).map(TopResult::Card),
        Some("artist") => artist_card(best).map(TopResult::Card),
        Some("playlist") => playlist_card(best).map(TopResult::Card),
        _ => None,
    };
    for group in SearchGroup::ALL {
        let part = &v[format!("{}s", search_kind(group))];
        let (total, size) = (part["total"].as_u64().unwrap_or(0), part["perPage"].as_u64().unwrap_or(0));
        if size > 0 && (page + 1) * size < total && !list(&part["results"]).is_empty() {
            out.next.insert(group, page + 1);
        }
    }
    out
}
pub async fn load_search(api: &ApiClient, query: &str) -> Result<SearchData, ApiError> {
    let v = api.get("search", &[("text", query), ("type", "all"), ("page", "0"), ("nocorrect", "false")]).await?;
    let mut found = parse_search(&v, query, 0);
    // Общий поиск даёт короткие списки, поэтому следующий запрос вида начинается с его начала.
    found.next.values_mut().for_each(|page| *page = 0);
    Ok(found)
}
pub async fn load_search_page(api: &ApiClient, query: &str, group: SearchGroup, page: u64) -> Result<SearchData, ApiError> {
    let v = api.get("search", &[("text", query), ("type", search_kind(group)), ("page", &page.to_string()), ("nocorrect", "false")]).await?;
    Ok(parse_search(&v, query, page))
}

/// Подсказки к начатому запросу.
pub fn parse_suggestions(v: &Value, query: &str) -> Suggestions {
    let words = list(&v["suggestions"]).iter().filter_map(Value::as_str).map(str::to_owned).collect();
    let best = &v["best"]["result"];
    let item = match v["best"]["type"].as_str() {
        Some("track") => parse_track(best).map(|t| {
            (RecentItem { kind: EntityKind::Track, title: t.title.clone(), subtitle: t.artist_names.clone(), art: t.art.clone(), artists: t.artists.clone(), uri: t.uri.clone(), ..Default::default() }, t.explicit)
        }),
        kind => match kind {
            Some("album") => album_card(best),
            Some("artist") => artist_card(best),
            Some("playlist") => playlist_card(best),
            _ => None,
        }
        .map(|c| (RecentItem { uri: c.uri, kind: c.kind, title: c.title, subtitle: c.subtitle, art: c.art, color: c.color, ..Default::default() }, false)),
    };
    Suggestions { query: query.into(), words, items: item.into_iter().collect() }
}
pub async fn load_suggestions(api: &ApiClient, query: &str) -> Result<Suggestions, ApiError> {
    Ok(parse_suggestions(&api.get("search/suggest", &[("part", query)]).await?, query))
}

pub async fn load_similar(api: &ApiClient, uri: &str) -> Result<Vec<Track>, ApiError> {
    let v = api.get(&format!("tracks/{}/similar", part(uri, "ym:track:")?), &[]).await?;
    Ok(tracks_in(&v["similarTracks"]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::server;
    use serde_json::json;

    fn track(id: Value) -> Value {
        json!({"id": id, "title": "Песня", "version": "Remix", "durationMs": 1000, "available": true, "coverUri": "avatars.yandex.net/get-music-content/1/a/%%",
            "contentWarning": "explicit", "artists": [{"id": 7, "name": "Кто-то"}, {"id": "8", "name": "Ещё"}],
            "albums": [{"id": 5, "title": "Альбом", "trackPosition": {"volume": 2, "index": 3}}], "r128": {"i": -8.5, "tp": 0.2}})
    }

    #[test]
    fn a_track_keeps_what_the_player_needs() {
        let t = parse_track(&track(json!(11))).unwrap();
        assert_eq!((t.uri.as_str(), t.title.as_str(), t.artist_names.as_str()), ("ym:track:11", "Песня (Remix)", "Кто-то, Ещё"));
        assert_eq!(t.artists[1].uri, "ym:artist:8");
        assert!(t.explicit && t.playable && (t.disc_number, t.track_number) == (2, 3));
        assert_eq!(t.art.pick(300).unwrap(), "https://avatars.yandex.net/get-music-content/1/a/400x400");
        let k = known_of("11").unwrap();
        assert_eq!((k.album.as_deref(), k.loudness.unwrap().level), (Some("5"), -8.5));
    }

    #[test]
    fn suggestions_have_words_and_the_best_match() {
        let v = json!({"best": {"type": "track", "result": track(json!(3))}, "suggestions": ["песня", 4, "песни"]});
        let s = parse_suggestions(&v, "пес");
        assert_eq!((s.words, s.items[0].0.uri.as_str(), s.items[0].1), (vec!["песня".to_string(), "песни".to_string()], "ym:track:3", true));
        assert!(parse_suggestions(&json!(null), "x").items.is_empty());
    }

    #[test]
    fn odd_fields_do_not_break_an_answer() {
        let v = json!([{"id": "1", "title": 5, "artists": "x", "albums": {}, "durationMs": "?", "r128": []}, {"title": "no id"}, null, track(json!("2"))]);
        let all = tracks_in(&v);
        assert_eq!(all.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["ym:track:1", "ym:track:2"]);
        assert!(all[0].title.is_empty() && all[0].art.sources.is_empty());
    }

    #[tokio::test]
    async fn tracks_come_back_in_the_order_they_were_asked_for() {
        let (base, seen) = server(vec![(200, json!({"result": [track(json!(3)), track(json!("1")), track(json!(2))]}).to_string())]);
        let got = load_tracks(&ApiClient::new("t").at(&base), &["ym:track:1", "ym:track:2", "ym:track:404", "ym:track:3"].map(String::from)).await.unwrap();
        assert_eq!(got.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["ym:track:1", "ym:track:2", "ym:track:3"]);
        assert!(seen.join().unwrap()[0].ends_with("track-ids=1%2C2%2C404%2C3&with-positions=false"));
    }

    #[tokio::test]
    async fn a_playlist_fetches_the_songs_it_only_names() {
        let list = json!({"result": {"title": "Мой", "kind": 3, "visibility": "private", "owner": {"uid": 9, "name": "N"}, "revision": 4,
            "tracks": [{"id": 1, "track": track(json!(1))}, {"id": 2, "albumId": 5}]}});
        let (base, _) = server(vec![(200, list.to_string()), (200, json!({"result": [track(json!(2))]}).to_string())]);
        let p = load_playlist(&ApiClient::new("t").at(&base), "ym:playlist:9_3").await.unwrap();
        assert_eq!((p.title.as_str(), p.total_tracks, p.public, p.owner.as_str()), ("Мой", 2, Some(false), "N"));
        assert_eq!(p.uids, ["0:ym:track:1", "1:ym:track:2"]);
    }

    #[test]
    fn an_album_joins_its_discs() {
        let v = json!({"title": "A", "year": 2024, "type": "single", "artists": [], "labels": [{"name": "L"}, "M"], "volumes": [[track(json!(1))], [track(json!(2)), track(json!(3))]]});
        let a = parse_album(&v, "ym:album:5");
        assert_eq!(a.tracks.iter().map(|t| (t.disc_number, t.track_number)).collect::<Vec<_>>(), [(1, 1), (2, 1), (2, 2)]);
        assert_eq!((a.year.as_str(), a.album_type.as_str(), a.label.as_str(), a.total_ms), ("2024", "Single", "L, M", 3000));
    }

    #[test]
    fn a_search_knows_its_best_match_and_the_next_page() {
        let v = json!({"best": {"type": "artist", "result": {"id": 1, "name": "Кино"}},
            "tracks": {"total": 50, "perPage": 20, "results": [track(json!(1))]}, "albums": {"total": 1, "perPage": 20, "results": [{"id": 2, "title": "Г", "artists": []}]}});
        let s = parse_search(&v, "кино", 0);
        assert!(matches!(&s.top, Some(TopResult::Card(c)) if c.title == "Кино" && c.round));
        assert_eq!((s.next.get(&SearchGroup::Tracks), s.next.get(&SearchGroup::Albums)), (Some(&1), None));
        assert_eq!(parse_search(&v, "", 2).next.len(), 0);
    }

    #[test]
    fn an_artist_page_sorts_the_records() {
        let brief = json!({"artist": {"id": 1, "name": "Кино"}, "popularTracks": [track(json!(1))], "albums": [{"id": 1, "title": "a"}], "similarArtists": [{"id": 2, "name": "Б"}]});
        let direct = json!({"albums": [{"id": 1, "title": "a", "year": 1990, "releaseDate": "1990-01-01T00:00:00+03:00"}, {"id": 2, "title": "b", "type": "single", "year": 1999, "releaseDate": "1999-02-01"}, {"id": 1, "title": "a"}]});
        let a = parse_artist(&brief, Some(&direct), "ym:artist:1");
        assert_eq!((a.albums.len(), a.singles.len(), a.release_count, a.related.len(), a.cut), (1, 1, 2, 1, false));
        assert_eq!((a.latest.unwrap().title.as_str(), a.albums[0].subtitle.as_str()), ("b", "1990 · Album"));
        assert!(parse_artist(&brief, None, "ym:artist:1").cut);
    }

    #[test]
    fn covers_and_addresses() {
        assert_eq!(cover(&json!("x.net/a/%%")).sources.len(), 3);
        assert_eq!(cover(&json!(null)).sources.len(), 0);
        assert_eq!(playlist_parts("ym:playlist:yamusic-daily_12"), Some(("yamusic-daily", "12")));
        assert!(part("ym:album:../x", "ym:album:").is_err() && part("ym:album:12", "ym:album:").is_ok());
    }
}
