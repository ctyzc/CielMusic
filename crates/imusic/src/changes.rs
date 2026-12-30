//! Serialize dependent writes. Keep just the affected page Arcs for rollback.
use super::*;

/// Where a song of a playlist goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Position {
    Top,
    Bottom,
    BeforeUid(String),
    AfterUid(String),
}
impl Position {
    /// The line that comes behind it among `uids`, or `None` for the end of the list.
    fn next(&self, uids: &[String], moved: &str) -> Option<String> {
        let mut rest = uids.iter().filter(|u| *u != moved);
        match self {
            Self::Top => rest.next().cloned(),
            Self::Bottom => None,
            Self::BeforeUid(k) => rest.find(|u| *u == k).cloned(),
            Self::AfterUid(k) => {
                rest.find(|u| *u == k)?;
                rest.next().cloned()
            }
        }
    }
}

#[derive(Clone)]
pub enum Change {
    Like(Track, bool),
    /// The waves no longer play it.
    Dislike(Track, bool),
    Save(LibraryItem, bool),
    Create(String),
    Edit(String, String),
    Delete(String),
    Add(String, Arc<[Track]>),
    Remove(String, String),
    Move(String, String, Position),
}
use Change::*;
pub struct Undo {
    pages: Pages,
    keys: Vec<Route>,
    delete: Option<String>,
    message: &'static str,
    membership: Option<(String, bool)>,
    liked: Option<(String, bool)>,
    disliked: Option<(String, bool)>,
}
impl Change {
    fn message(&self) -> &'static str {
        match self {
            Like(_, true) => tr("Added to Liked Songs"),
            Like(_, false) => tr("Removed from Liked Songs"),
            Dislike(_, true) => tr("Won’t be recommended again"),
            Dislike(_, false) => tr("Can be recommended again"),
            Save(i, true) if i.kind == LibraryKind::Artist => tr("Following|done"),
            Save(i, false) if i.kind == LibraryKind::Artist => tr("Unfollowed"),
            Save(_, true) => tr("Saved to Your Library"),
            Save(_, false) => tr("Removed from Your Library"),
            Create(_) => tr("Playlist created"),
            Edit(..) => tr("Changes saved"),
            Delete(_) => tr("Removed from library"),
            Add(..) => tr("Added to playlist"),
            Remove(..) => tr("Removed from playlist"),
            Move(..) => tr("Track moved"),
        }
    }
    /// `before` is the line that a moved song goes in front of.
    async fn apply(self, a: &ApiClient, before: Option<String>) -> Result<Option<String>, ApiError> {
        match self {
            Like(t, on) => actions::like(a, &t.uri, on).await?,
            Dislike(t, on) => actions::dislike(a, &t.uri, on).await?,
            Save(i, on) => actions::like(a, &i.uri, on).await?,
            Create(name) => return actions::create_playlist(a, &name).await.map(Some),
            Edit(u, n) => actions::rename_playlist(a, &u, &n).await?,
            Delete(u) => actions::delete_playlist(a, &u).await?,
            Add(u, ts) => {
                let uris: Vec<String> = ts.iter().map(|t| t.uri.clone()).collect();
                actions::add_to_playlist(a, &u, &uris).await?;
            }
            Remove(u, id) => actions::remove_from_playlist(a, &u, &id).await?,
            Move(u, id, _) => actions::move_in_playlist(a, &u, &id, before.as_deref()).await?,
        }
        Ok(None)
    }
    fn keys(&self) -> Vec<Route> {
        match self {
            Like(..) | Dislike(_, true) => vec![Route::item(LIKED), Route::library()],
            Dislike(_, false) => vec![],
            Add(u, _) | Remove(u, _) | Move(u, ..) | Edit(u, _) => vec![Route::item(u), Route::library()],
            _ => vec![Route::library()],
        }
    }
    fn preview(&self, p: &mut Page) {
        match p {
            Page::Library(lib) => {
                let items = &mut lib.items;
                match self {
                    Save(i, true) => items.insert(0, LibraryItem { added_at: session::iso(session::now_ms()), ..i.clone() }),
                    Save(i, false) => items.retain(|x| x.uri != i.uri),
                    Delete(u) => items.retain(|x| x.uri != *u),
                    Create(n) => items.insert(
                        0,
                        LibraryItem {
                            name: n.clone(),
                            kind: LibraryKind::Playlist,
                            subtitle: tr("Saving…").into(),
                            added_at: session::iso(session::now_ms()),
                            ..Default::default()
                        },
                    ),
                    Edit(u, n) => {
                        if let Some(i) = items.iter_mut().find(|x| x.uri == *u) {
                            i.name = n.clone()
                        }
                    }
                    _ => (),
                }
            }
            Page::List(l) => {
                match self {
                    Like(t, true) => {
                        l.tracks.insert(0, t.clone());
                        l.uids.insert(0, String::new())
                    }
                    Like(t, false) | Dislike(t, true) => {
                        if let Some(i) = l.tracks.iter().position(|x| x.uri == t.uri) {
                            l.tracks.remove(i);
                            if i < l.uids.len() {
                                l.uids.remove(i);
                            }
                        }
                    }
                    Edit(_, n) => l.title = n.clone(),
                    Add(_, ts) => {
                        for t in ts.iter() {
                            l.tracks.push(t.clone());
                            l.uids.push(String::new())
                        }
                    }
                    Remove(_, id) | Move(_, id, _) if !id.is_empty() && l.uids.len() == l.tracks.len() => {
                        if let Some(i) = l.uids.iter().position(|x| x == id) {
                            let t = l.tracks.remove(i);
                            let uid = l.uids.remove(i);
                            if let Move(_, _, pos) = self {
                                let next = pos.next(&l.uids, id);
                                let dest = next.and_then(|n| l.uids.iter().position(|x| *x == n)).unwrap_or(l.uids.len());
                                l.tracks.insert(dest, t);
                                l.uids.insert(dest, uid)
                            }
                        }
                    }
                    _ => (),
                }
                l.total_tracks = l.tracks.len() as u64;
                l.total_ms = l.tracks.iter().map(|t| t.duration_ms).sum()
            }
            _ => (),
        }
    }
}
/// Puts `uri` into the set or takes it out, and tells whether it was there.
fn mark(set: &mut HashSet<String>, uri: &str, on: bool) -> bool {
    if on { !set.insert(uri.to_owned()) } else { set.remove(uri) }
}
impl Desk {
    pub fn change(&mut self, ctx: &mut Context, c: Change) {
        if self.pending.is_some() {
            ctx.toast(Some(Icon::Clock), tr("Wait for the current edit to finish"));
            return;
        }
        let keys = c.keys();
        let before = match &c {
            Move(u, id, pos) => match self.pages.get(&Route::item(u)).map(AsRef::as_ref) {
                Some(Page::List(l)) => pos.next(&l.uids, id),
                _ => return,
            },
            _ => None,
        };
        let mut old = Pages::new();
        for r in &keys {
            self.loading.remove(r);
            if let Some(p) = self.pages.get_mut(r) {
                old.insert(r.clone(), p.clone());
                c.preview(Arc::make_mut(p))
            }
        }
        // Yandex keeps a song either among the liked ones or among the others, never in both.
        let (mut liked, mut disliked) = (None, None);
        if let Like(t, on) | Dislike(t, on) = &c {
            let (yes, no) = (matches!(c, Like(..)) && *on, matches!(c, Dislike(..)) && *on);
            if matches!(c, Like(..)) || no {
                liked = Some((t.uri.clone(), mark(&mut self.likes, &t.uri, yes)))
            }
            if matches!(c, Dislike(..)) || yes {
                disliked = Some((t.uri.clone(), mark(&mut self.dislikes, &t.uri, no)))
            }
        }
        let membership = if let Save(i, value) = &c {
            Some((i.uri.clone(), self.v.membership.insert(i.uri.clone(), *value).unwrap_or(!value)))
        } else {
            None
        };
        self.v.found = Default::default();
        self.pending = Some(Undo {
            pages: old,
            keys,
            delete: if let Delete(u) = &c { Some(u.clone()) } else { None },
            message: c.message(),
            membership,
            liked,
            disliked,
        });
        let j = self.jobs.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Changed(Ok(None)));
            }
            let result = match tokio::time::timeout(Duration::from_secs(40), c.apply(&j.api, before)).await {
                Ok(Ok(new)) => Ok(new),
                _ => Err(tr("Couldn’t save changes. Try again.")),
            };
            j.send(Event::Changed(result));
        });
    }
    pub fn finish_change(&mut self, ctx: &mut Context, res: Result<Option<String>, &'static str>) {
        let Some(undo) = self.pending.take() else {
            return;
        };
        let mut add_after: Option<(String, Arc<[Track]>)> = None;
        match res {
            Err(msg) => {
                self.v.create_add_track = None;
                if let Some((u, value)) = undo.membership {
                    self.v.membership.insert(u, value);
                }
                if let Some((u, was)) = undo.liked {
                    mark(&mut self.likes, &u, was);
                }
                if let Some((u, was)) = undo.disliked {
                    mark(&mut self.dislikes, &u, was);
                }
                self.pages.extend(undo.pages);
                self.v.found = Default::default();
                ctx.toast(Some(Icon::Warning), msg)
            }
            Ok(new) => {
                ctx.toast(Some(Icon::Check), undo.message);
                if let Some(u) = undo.delete {
                    self.pages.remove(&Route::item(&u));
                    if self.route.uri() == u {
                        self.go(Route::library())
                    }
                }
                if let Some(u) = new {
                    if let Some(tracks) = self.v.create_add_track.take() {
                        add_after = Some((u, tracks));
                    } else {
                        self.go(Route::item(&u))
                    }
                }
            }
        }
        for k in undo.keys {
            if k == Route::library() || self.pages.contains_key(&k) {
                self.reload(k)
            }
        }
        if let Some((u, tracks)) = add_after {
            self.change(ctx, Change::Add(u, tracks));
        }
    }
    pub fn like(&mut self, ctx: &mut Context, t: &Track) {
        if t.uri.starts_with("ym:track:") {
            if !self.pages.contains_key(&Route::item(LIKED)) {
                self.reload(Route::item(LIKED));
                ctx.toast(Some(Icon::Clock), tr("Refreshing Liked Songs"));
                return;
            }
            self.change(ctx, Like(t.clone(), !self.saved(&t.uri)))
        }
    }
    /// Keeps the song out of the waves from now on, or lets it in again. If it plays, the next one follows.
    pub fn dislike(&mut self, ctx: &mut Context, t: &Track) {
        if !t.uri.starts_with("ym:track:") {
            return;
        }
        let on = !self.dislikes.contains(&t.uri);
        let waits = self.pending.is_some();
        self.change(ctx, Dislike(t.clone(), on));
        if on && !waits && self.audio.now_playing.as_ref().is_some_and(|n| n.uri == t.uri) {
            self.skip(1)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_duplicates_uses_row_ids() {
        let t = Track {
            uri: "same".into(),
            ..Default::default()
        };
        let page = |uids: [&str; 3]| Page::List(PlaylistPage { tracks: vec![t.clone(); 3], uids: uids.map(String::from).to_vec(), ..Default::default() });
        for (pos, after) in [
            (Position::AfterUid("b".into()), ["b", "a", "c"]),
            (Position::AfterUid("c".into()), ["b", "c", "a"]),
            (Position::BeforeUid("c".into()), ["b", "a", "c"]),
            (Position::Bottom, ["b", "c", "a"]),
            (Position::Top, ["a", "b", "c"]),
        ] {
            let mut p = page(["a", "b", "c"]);
            Move("p".into(), "a".into(), pos.clone()).preview(&mut p);
            let Page::List(l) = &p else { panic!() };
            assert_eq!(l.uids, after, "{pos:?}");
        }
        let mut p = page(["a", "b", "c"]);
        Remove("p".into(), "c".into()).preview(&mut p);
        let Page::List(l) = p else { panic!() };
        assert_eq!((l.uids, l.total_tracks), (vec!["a".to_string(), "b".to_string()], 2));
    }
    #[test]
    fn a_song_is_liked_or_not_wanted() {
        let mut set = HashSet::new();
        assert!(!mark(&mut set, "a", true));
        assert!(mark(&mut set, "a", true));
        assert!(mark(&mut set, "a", false) && set.is_empty());
    }
}
