//! Network and blocking work live outside the render loop. Each signed-in
//! session owns a separate channel, so a late reply cannot reach a new account.
use super::*;
use imusic_core::audio::Streams;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

/// No request is waited for longer than this. A stalled network never answers by itself.
const PATIENCE: Duration = Duration::from_secs(40);

/// The answer, or `None` when it failed or did not come in time.
async fn in_time<T, E>(work: impl Future<Output = Result<T, E>>) -> Option<T> {
    tokio::time::timeout(PATIENCE, work).await.ok()?.ok()
}

pub enum DownloadOutcome {
    Done(Box<OfflinePlaylist>),
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct ExportSummary {
    pub saved: usize,
    pub failed: usize,
    pub last: String,
}

pub enum ExportOutcome {
    Done(ExportSummary),
    Cancelled,
    Failed(String),
}

pub enum Event {
    Outputs(Vec<(String, String)>),
    Page(Route, u64, Result<Arc<Page>, &'static str>),
    /// `Err(true)` if the server does not have the picture. The bool is true
    /// when the bytes came from a local/disk cache and should show without a fade.
    Art(String, Result<(u32, u32, Vec<u8>, u32, Vec<u8>), bool>, bool),
    SearchMore(Route, SearchGroup, u64, Result<SearchData, &'static str>),
    Suggestions(imusic_core::catalog::Suggestions),
    /// The songs that the listener does not want to hear.
    Disliked(Vec<String>),
    Changed(Result<Option<String>, &'static str>),
    Picked(Option<String>),
    Scanned(bool),
    /// The songs of these folders and files are off the list.
    Forgotten(Vec<String>),
    Cache(Option<u64>),
    /// Songs in the history, with their artists.
    Played(Vec<Track>),
    Readings(String, Vec<imusic_core::readings::LineReading>),
    DownloadProgress(String, String, usize, usize),
    DownloadDone(String, DownloadOutcome),
    ExportProgress(u64, String, usize, usize),
    ExportDone(u64, ExportOutcome),
    PickedDownloadFolder(Option<String>),
    PickedCover(String, Option<String>),
}
#[derive(Clone)]
pub struct Jobs {
    pub api: ApiClient,
    pub user: String,
    pub tx: mpsc::Sender<Event>,
    pub limit: Arc<tokio::sync::Semaphore>,
}
impl Jobs {
    /// Where the data of this account is.
    pub fn folder(&self) -> &std::path::Path {
        self.api.session().folder()
    }
    pub fn audio_cache(&self) -> AudioCache {
        self.api.session().audio_cache()
    }
    pub fn service(&self) -> Service {
        self.api.session().service()
    }
    pub fn send(&self, event: Event) {
        let _ = self.tx.send(event);
    }
    pub fn load(&self, r: Route, id: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let data = tokio::time::timeout(Duration::from_secs(40), j.fetch(&r))
                .await
                .map_err(|_| tr("Request timed out. Try again."))
                .and_then(|x| x.map(Arc::new).map_err(|e| friendly(&e.to_string())));
            j.send(Event::Page(r, id, data));
        });
    }
    pub fn search_more(&self, r: Route, query: String, group: SearchGroup, offset: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let data = tokio::time::timeout(
                Duration::from_secs(40),
                load_search_page(&j.api, &query, group, offset),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| x.map_err(|e| friendly(&e.to_string())));
            j.send(Event::SearchMore(r, group, offset, data));
        });
    }
    pub(crate) async fn fetch(&self, r: &Route) -> Result<Page, ApiError> {
        #[cfg(feature = "lab")]
        if let Some(page) = lab::fixture::page(r).await {
            return page;
        }
        match self.fetch_online(r).await {
            Ok(page) => Ok(page),
            Err(e) => {
                let offline = OfflineManifest::load(&OfflineManifest::path_in(self.folder()));
                match r {
                    Route::Item(u, _) => offline
                        .get(u)
                        .map(|p| match p.kind {
                            OfflineKind::Album => Page::Album(p.to_album()),
                            OfflineKind::Playlist => Page::List(p.to_page()),
                        })
                        .ok_or(e),
                    Route::Library(f) if f.is_empty() && !offline.is_empty() => {
                        Ok(Page::Library(offline.library()))
                    }
                    _ => Err(e),
                }
            }
        }
    }

    async fn fetch_online(&self, r: &Route) -> Result<Page, ApiError> {
        let api = &self.api;
        let local = |e: tokio::task::JoinError| ApiError::Io(std::io::Error::other(e));
        Ok(match r {
            Route::Home(_) => {
                Page::Home(load_home(api).await?)
            }
            Route::Search(q) if q.is_empty() => Page::Search(SearchData::default()),
            Route::Search(q) => Page::Search(load_search(api, q).await?),
            Route::Library(_) => Page::Library(load_library(api).await?),
            Route::Item(u, _) => match u.split(':').nth(1) {
                Some("album") => Page::Album(load_album(api, u).await?),
                Some("artist") => Page::Artist(load_artist(api, u).await?),
                Some("track") => Page::Track(load_track(api, u).await?),
                _ => Page::List(load_playlist(api, u).await?),
            },
            Route::Recents(from) => {
                let from = *from;
                let folder = self.folder().to_owned();
                Page::Recent(tokio::task::spawn_blocking(move || recents(&imusic_core::history::load(&folder), from as usize)).await.map_err(local)?)
            }
            Route::Profile | Route::Settings => Page::Profile(actions::load_profile(api).await?),
            Route::Files => Page::Files(tokio::task::spawn_blocking(local_files::all_tracks).await.unwrap_or_default()),
            Route::Lyrics(u) => Page::Lyrics(lyrics::load_lyrics(api, u).await?),
            Route::Records(u) => Page::Records(load_artist(api, u).await?),
            Route::Shelf(u, shelf) => {
                let a = load_artist(api, u).await?;
                let title = pages::shelf_title(*shelf, &a.name);
                let cards = match shelf {
                    ArtistShelf::AppearsOn => a.appears_on,
                    ArtistShelf::Related => a.related,
                    ArtistShelf::Featuring => a.featuring,
                };
                Page::Cards(CardPage { title, cards, ..Default::default() })
            }
            Route::Cards(_) | Route::Themes | Route::Theme(_) => {
                return Err(ApiError::Status {
                    status: 200,
                    body: "card pages are local".into(),
                });
            }
        })
    }
    pub fn disliked(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return;
            }
            if let Some(uris) = in_time(actions::load_disliked(&j.api)).await {
                j.send(Event::Disliked(uris))
            }
        });
    }
    /// `full` keeps up to 1280 pixels instead of [`COVER_PX`].
    pub fn image(&self, url: String, avatar: bool, full: bool) {
        fn local_cover_bytes(url: &str) -> Option<Vec<u8>> {
            use std::path::Component;
            let raw = url.strip_prefix("imusic-cover:")?;
            let path = PathBuf::from(raw);
            let covers = imusic_core::user_data::data_dir().join("covers");
            if !path.is_absolute()
                || !path.starts_with(&covers)
                || path.components().any(|c| c == Component::ParentDir)
            {
                return None;
            }
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if !meta.file_type().is_file() || meta.len() > 8 * 1024 * 1024 {
                return None;
            }
            std::fs::read(&path).ok()
        }
        let j = self.clone();
        tokio::spawn(async move {
            // The profile photo has its own slot, even while Home is fetching covers.
            let _slot = if avatar {
                None
            } else {
                let Ok(slot) = j.limit.acquire().await else {
                    return;
                };
                Some(slot)
            };
            let (data, gone, cached) = if let Some(bytes) = themes::bundled(&url).or_else(|| local_cover_bytes(&url)) {
                (Some(bytes), false, true)
            } else if let Some(bytes) = cover_cache::load(&url) {
                (Some(bytes), false, true)
            } else {
                let data = tokio::time::timeout(
                    Duration::from_secs(14),
                    j.api
                        .get_public_bytes(&url, &[]),
                )
                .await;
                let gone = matches!(&data, Ok(Err(ApiError::Status { status: 404, .. })));
                let data = data.ok().and_then(Result::ok);
                if let Some(bytes) = &data {
                    cover_cache::store(&url, bytes);
                }
                #[cfg(feature = "lab")]
                let data = data.or_else(|| lab::fixture::image(&url));
                (data, gone, false)
            };
            let img = tokio::task::spawn_blocking(move || {
                let data = data?;
                let img = image::load_from_memory(&data).ok()?;
                drop(data);
                let avg = img.thumbnail_exact(1, 1).to_rgb8().get_pixel(0, 0).0;
                let mut backdrop = img.thumbnail_exact(80, 80).blur(3.2).to_rgba8().into_raw();
                // Lift dark covers and preserve the original hue under the contrast scrim.
                for px in backdrop.chunks_exact_mut(4) {
                    let l = (px[0] as f32 + px[1] as f32 + px[2] as f32) / 3.;
                    for c in &mut px[..3] {
                        *c = (l * 1.12 + (*c as f32 - l) * 1.62).clamp(0., 255.) as u8
                    }
                }
                // The big player at a scale of 2. Larger originals only cost memory.
                let most = if full { 1280 } else { COVER_PX };
                let img = if img.width().max(img.height()) > most {
                    img.resize(most, most, image::imageops::FilterType::Lanczos3)
                } else {
                    img
                };
                Some((
                    img.width(),
                    img.height(),
                    img.into_rgba8().into_raw(),
                    u32::from_be_bytes([0, avg[0], avg[1], avg[2]]),
                    backdrop,
                ))
            })
            .await
            .ok()
            .flatten();
            if img.is_none() && cached {
                cover_cache::forget(&url)
            }
            j.send(Event::Art(url, img.ok_or(gone), cached));
        });
    }
    pub fn outputs(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Outputs(Player::outputs())));
    }
    pub fn scan(&self, dirs: Vec<String>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let paths: Vec<_> = dirs.into_iter().map(PathBuf::from).collect();
            let done = local_files::scan_and_register(&paths);
            j.send(Event::Scanned(done.is_ok_and(|(_, missed)| missed.is_none())));
        });
    }
    pub fn pick_folder(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Picked(native::pick_folder())));
    }
    pub fn pick_download_folder(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedDownloadFolder(native::pick_folder())));
    }
    pub fn pick_cover(&self, playlist: String) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedCover(playlist, native::pick_image())));
    }
    pub fn export_tracks(
        &self,
        id: u64,
        tracks: Vec<Track>,
        folder: String,
        cancel: Arc<AtomicBool>,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = export_tracks_job(&j, id, tracks, &folder, &cancel).await;
            j.send(Event::ExportDone(id, result));
        });
    }
    pub fn cache(&self, clear: bool) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let cache = AudioCache::default_dir();
            let res = (|| -> std::io::Result<u64> {
                let mut bytes = 0;
                if cache.dir().is_dir() {
                    for entry in std::fs::read_dir(cache.dir())? {
                        let entry = entry?;
                        let p = entry.path();
                        if !entry.file_type()?.is_file()
                            || p.extension().and_then(|x| x.to_str()) == Some("fmt")
                            || !p.with_extension("fmt").is_file()
                        {
                            continue;
                        }
                        if clear {
                            std::fs::remove_file(&p)?;
                            std::fs::remove_file(p.with_extension("fmt"))?
                        } else {
                            bytes += entry.metadata()?.len()
                        }
                    }
                }
                if clear {
                    cover_cache::clear()?;
                } else if let Ok(cover_bytes) = cover_cache::bytes() {
                    bytes = bytes.saturating_add(cover_bytes);
                }
                Ok(bytes)
            })();
            j.send(Event::Cache(res.ok()))
        });
    }
    /// What Yandex offers for a search that is being typed.
    pub fn suggest(&self, query: String) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if let Some(found) = lab::fixture::suggestions(&query) {
                return j.send(Event::Suggestions(found));
            }
            let found = tokio::time::timeout(Duration::from_secs(15), imusic_core::catalog::load_suggestions(&j.api, &query)).await;
            j.send(Event::Suggestions(found.ok().and_then(Result::ok).unwrap_or_else(|| imusic_core::catalog::Suggestions { query, ..Default::default() })))
        });
    }
    pub fn readings(&self, uri: String, lines: Vec<String>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Readings(uri, imusic_core::readings::read(&lines))));
    }
    pub fn played(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            // Without an answer they are asked for on the next start.
            if let Ok(Ok(songs)) = tokio::time::timeout(PATIENCE, load_tracks(&j.api, &uris)).await {
                j.send(Event::Played(songs))
            }
        });
    }
    pub fn download_playlist(
        &self,
        uri: String,
        snapshot: Option<OfflinePlaylist>,
        cancel: Arc<AtomicBool>,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let cache = j.audio_cache();
            let result = download_playlist_job(&j, &uri, snapshot, &cache, &cancel).await;
            if matches!(result, DownloadOutcome::Cancelled | DownloadOutcome::Failed(_)) {
                OfflineManifest::cleanup_unsaved(&OfflineManifest::path_in(j.folder()), &cache);
            }
            j.send(Event::DownloadDone(uri, result));
        });
    }
}

async fn wait_or_cancel<F: std::future::Future>(
    fut: F,
    cancel: &AtomicBool,
) -> Option<F::Output> {
    tokio::pin!(fut);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        tokio::select! {
            out = &mut fut => return Some(out),
            _ = tokio::time::sleep(Duration::from_millis(120)) => {}
        }
    }
}

async fn download_playlist_job(
    j: &Jobs,
    uri: &str,
    snapshot: Option<OfflinePlaylist>,
    cache: &AudioCache,
    cancel: &AtomicBool,
) -> DownloadOutcome {
    let playlist = match snapshot {
        Some(p) => p,
        None => {
            let loaded = wait_or_cancel(
                async {
                    if uri.starts_with("ym:album:") {
                        load_album(&j.api, uri).await.map(|a| OfflinePlaylist::from_album(&a))
                    } else {
                        load_playlist(&j.api, uri).await.map(|p| OfflinePlaylist::from(&p))
                    }
                },
                cancel,
            )
            .await;
            match loaded {
                None => return DownloadOutcome::Cancelled,
                Some(Ok(page)) => page,
                Some(Err(e)) => return DownloadOutcome::Failed(download_error(&e)),
            }
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return DownloadOutcome::Cancelled;
    }
    let uris = playlist.download_uris();
    if uris.is_empty() {
        return DownloadOutcome::Failed(tr("No playable tracks to download.").into());
    }
    let total = uris.len();
    j.send(Event::DownloadProgress(
        playlist.uri.clone(),
        playlist.title.clone(),
        0,
        total,
    ));
    let streams = Streams::new(j.api.clone());
    for (idx, track_uri) in uris.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return DownloadOutcome::Cancelled;
        }
        if !cache.is_pinned(track_uri) {
            let result = wait_or_cancel(download_track(&streams, cache, track_uri), cancel).await;
            match result {
                None => return DownloadOutcome::Cancelled,
                Some(Err(e)) => {
                    if cancel.load(Ordering::Relaxed) {
                        return DownloadOutcome::Cancelled;
                    }
                    return DownloadOutcome::Failed(download_error(&e));
                }
                Some(Ok(())) => {}
            }
        }
        j.send(Event::DownloadProgress(
            playlist.uri.clone(),
            playlist.title.clone(),
            idx + 1,
            total,
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return DownloadOutcome::Cancelled;
    }
    DownloadOutcome::Done(Box::new(playlist))
}

async fn export_tracks_job(
    j: &Jobs,
    id: u64,
    tracks: Vec<Track>,
    folder: &str,
    cancel: &AtomicBool,
) -> ExportOutcome {
    let dir = PathBuf::from(folder);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return ExportOutcome::Failed(tf(
            "Couldn't create the download folder: {error}",
            &[("error", &e.to_string())],
        ));
    }
    let streams = Streams::new(j.api.clone());
    let cache = j.audio_cache();
    let total = tracks.len();
    let mut saved = 0usize;
    let mut failed = 0usize;
    let mut last_error = None;
    let mut last_saved = String::new();
    let first = tracks.first().map_or_else(String::new, |t| t.title.clone());
    j.send(Event::ExportProgress(id, first, 0, total));
    for (idx, track) in tracks.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return ExportOutcome::Cancelled;
        }
        let title = track.title.clone();
        if idx > 0 {
            j.send(Event::ExportProgress(id, title.clone(), idx, total));
        }
        match wait_or_cancel(export_track(&streams, &cache, &track, &dir), cancel).await {
            None => return ExportOutcome::Cancelled,
            Some(Ok(_)) => {
                saved += 1;
                last_saved = title.clone();
            }
            Some(Err(e)) => {
                failed += 1;
                if last_error.is_none() {
                    last_error = Some(export_error(&e));
                }
            }
        }
        j.send(Event::ExportProgress(id, title, idx + 1, total));
    }
    if saved == 0 && failed > 0 {
        ExportOutcome::Failed(last_error.unwrap_or_else(|| {
            tr("Couldn't download this track. Check your connection and try again.").into()
        }))
    } else {
        ExportOutcome::Done(ExportSummary {
            saved,
            failed,
            last: last_saved,
        })
    }
}

async fn export_track(
    streams: &Streams,
    cache: &AudioCache,
    track: &Track,
    dir: &std::path::Path,
) -> Result<PathBuf, ApiError> {
    if !track.playable
        || track.uri.is_empty()
        || !track.uri.starts_with("ym:")
        || imusic_core::local_files::is_local_uri(&track.uri)
    {
        return Err(ApiError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "track is not downloadable",
        )));
    }
    let (format, data) = streams.whole(&track.uri, cache).await?;
    let path = imusic_core::downloads::export_file_path(dir, track, format);
    let ext = imusic_core::downloads::audio_extension(format);
    let tmp = path.with_extension(format!("{ext}.part"));
    std::fs::write(&tmp, data)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(path)
}

fn export_error(e: &ApiError) -> String {
    let s = e.to_string();
    if s.contains("http status 429") || s.contains("rate-limited") {
        tr("Too many requests. Wait a minute and try again.").into()
    } else if s.contains("http status 403") {
        tr("Some tracks can't be downloaded on your account.").into()
    } else {
        tr("Couldn't download this track. Check your connection and try again.").into()
    }
}

async fn download_track(
    streams: &Streams,
    cache: &AudioCache,
    track_uri: &str,
) -> Result<(), ApiError> {
    let (format, data) = streams.whole(track_uri, cache).await?;
    cache.put_pinned(track_uri, format, &data)
}

fn download_error(e: &ApiError) -> String {
    let s = e.to_string();
    if s.contains("http status 429") || s.contains("rate-limited") {
        tr("Too many requests. Wait a minute and try again.").into()
    } else if s.contains("http status 403") {
        tr("Some tracks can’t be downloaded on your account.").into()
    } else {
        tr("Couldn't download this playlist. Check your connection and try again.").into()
    }
}

/// Fifty songs from the list of what was played, `from` that place on.
fn recents(all: &[imusic_core::history::Played], from: usize) -> RecentsPage {
    const PAGE: usize = 50;
    let items = all.iter().skip(from).take(PAGE).map(|p| RecentItem { added_at: session::iso(p.at), ..recent_item_from_track(&p.track) });
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let summaries = imusic_core::history::PERIODS.iter().map(|days| imusic_core::history::summary(all, *days, now)).collect();
    RecentsPage { summaries, items: items.collect(), total_count: all.len() as u64, next_offset: (from + PAGE < all.len()).then_some((from + PAGE) as u64) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_played_comes_in_pages() {
        let all: Vec<_> = (0..70)
            .map(|n| imusic_core::history::Played { track: Track { uri: format!("ym:track:{n}"), ..Default::default() }, context: String::new(), label: String::new(), at: 0, played_ms: 1 })
            .collect();
        let first = recents(&all, 0);
        assert_eq!((first.items.len(), first.total_count, first.next_offset), (50, 70, Some(50)));
        assert_eq!(first.items[0].added_at, "1970-01-01T00:00:00Z");
        let last = recents(&all, 50);
        assert_eq!((last.items.len(), last.next_offset, last.items[0].uri.as_str()), (20, None, "ym:track:50"));
    }
    /// Covers come as JPEG mostly, and pictures of the listener in any of these.
    #[test]
    fn covers_come_in_three_formats() {
        let webp = [
            82, 73, 70, 70, 34, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 32, 22, 0, 0, 0, 48, 1, 0, 157, 1, 42, 1, 0, 1, 0, 14, 192, 254, 37, 164, 0, 3, 112,
            0, 0, 0, 0,
        ];
        assert!(image::load_from_memory(&webp).is_ok());
        for format in [image::ImageFormat::Jpeg, image::ImageFormat::Png] {
            assert!(format.reading_enabled(), "{format:?}");
        }
    }
}
