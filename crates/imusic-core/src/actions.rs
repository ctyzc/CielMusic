//! Изменения в аккаунте: лайки, дизлайки, плейлисты.

use crate::catalog::ImageSet;
use crate::client::ApiClient;
use crate::error::ApiError;
use crate::yandex::{cover, id, playlist_parts, playlist_value, track_id, with_album};
use serde_json::{json, Value};

#[derive(Clone, Debug, Default)]
pub struct UserProfile {
    pub uri: String,
    pub username: String,
    pub display_name: String,
    pub avatar: ImageSet,
    pub plus: bool,
}

/// Имя из раздела `account`.
pub(crate) fn display_name(account: &Value) -> String {
    ["displayName", "fullName", "login"].iter().filter_map(|k| account[*k].as_str()).find(|n| !n.is_empty()).unwrap_or_default().to_owned()
}

pub async fn load_profile(api: &ApiClient) -> Result<UserProfile, ApiError> {
    let v = api.get("account/status", &[]).await?;
    let a = &v["account"];
    let uid = id(&a["uid"]).ok_or(ApiError::MissingToken)?;
    Ok(UserProfile { uri: format!("ym:user:{uid}"), username: uid, display_name: display_name(a), avatar: cover(&Value::Null), plus: v["plus"]["hasPlus"] == true })
}

/// Лайк или дизлайк: `what` — `likes` или `dislikes`.
async fn mark(api: &ApiClient, what: &str, uri: &str, on: bool) -> Result<(), ApiError> {
    let action = if on { "add-multiple" } else { "remove" };
    let (kind, field, value) = if track_id(uri).is_some() {
        let (track, album) = with_album(api, uri).await?;
        ("tracks", "track-ids", album.map_or(track.clone(), |a| format!("{track}:{a}")))
    } else if let Some(id) = uri.strip_prefix("ym:album:") {
        ("albums", "album-ids", id.to_owned())
    } else if let Some(id) = uri.strip_prefix("ym:artist:") {
        ("artists", "artist-ids", id.to_owned())
    } else if let Some((owner, kind)) = playlist_parts(uri) {
        ("playlists", "playlist-ids", format!("{owner}:{kind}"))
    } else {
        return Err(ApiError::other(0, "cannot be liked"));
    };
    api.post(&format!("users/{}/{what}/{kind}/{action}", api.uid()?), &[(field, &value)]).await?;
    Ok(())
}
pub async fn like(api: &ApiClient, uri: &str, on: bool) -> Result<(), ApiError> {
    mark(api, "likes", uri, on).await
}
pub async fn dislike(api: &ApiClient, uri: &str, on: bool) -> Result<(), ApiError> {
    mark(api, "dislikes", uri, on).await
}

/// Дизлайкнутые треки и артисты, которых не нужно предлагать.
pub async fn load_disliked(api: &ApiClient) -> Result<Vec<String>, ApiError> {
    let u = api.uid()?;
    let paths = ["tracks", "artists"].map(|k| format!("users/{u}/dislikes/{k}"));
    let (tracks, artists) = tokio::join!(api.get(&paths[0], &[]), api.get(&paths[1], &[]));
    let rows = |v: Value| v.as_array().cloned().unwrap_or_default();
    let tracks = rows(tracks?["library"]["tracks"].take()).iter().filter_map(|t| Some(format!("ym:track:{}", id(&t["id"])?))).collect::<Vec<_>>();
    let artists = artists.map(rows).unwrap_or_default();
    Ok(tracks.into_iter().chain(artists.iter().filter_map(|a| Some(format!("ym:artist:{}", id(&a["artist"]["id"]).or_else(|| id(&a["id"]))?)))).collect())
}

fn own(api: &ApiClient, uri: &str) -> Result<String, ApiError> {
    let (owner, kind) = playlist_parts(uri).ok_or_else(|| ApiError::other(0, "not a playlist"))?;
    if owner != api.uid()? {
        return Err(ApiError::other(403, "not your playlist"));
    }
    Ok(kind.to_owned())
}

pub async fn create_playlist(api: &ApiClient, name: &str) -> Result<String, ApiError> {
    let u = api.uid()?;
    let v = api.post(&format!("users/{u}/playlists/create"), &[("title", name), ("visibility", "private")]).await?;
    let kind = id(&v["kind"]).ok_or_else(|| ApiError::other(200, "no playlist in the answer"))?;
    Ok(format!("ym:playlist:{u}_{kind}"))
}
pub async fn rename_playlist(api: &ApiClient, uri: &str, name: &str) -> Result<(), ApiError> {
    let kind = own(api, uri)?;
    api.post(&format!("users/{}/playlists/{kind}/name", api.uid()?), &[("value", name)]).await.map(drop)
}
pub async fn delete_playlist(api: &ApiClient, uri: &str) -> Result<(), ApiError> {
    let kind = own(api, uri)?;
    api.post(&format!("users/{}/playlists/{kind}/delete", api.uid()?), &[]).await.map(drop)
}
/// `jpeg` — квадратная картинка. На живом аккаунте не проверено.
pub async fn upload_cover(api: &ApiClient, uri: &str, jpeg: Vec<u8>) -> Result<(), ApiError> {
    use reqwest::multipart::{Form, Part};
    let kind = own(api, uri)?;
    let image = Part::bytes(jpeg).file_name("cover.jpg").mime_str("image/jpeg")?;
    api.upload(&format!("users/{}/playlists/{kind}/cover/upload", api.uid()?), Form::new().part("image", image)).await.map(drop)
}

async fn change(api: &ApiClient, uri: &str, v: &Value, diff: Value) -> Result<(), ApiError> {
    let kind = own(api, uri)?;
    let revision = v["revision"].as_u64().ok_or_else(|| ApiError::other(200, "no revision"))?.to_string();
    let diff = diff.to_string();
    api.post(&format!("users/{}/playlists/{kind}/change", api.uid()?), &[("kind", &kind), ("revision", &revision), ("diff", &diff)]).await.map(drop)
}
fn rows(v: &Value) -> Vec<String> {
    v["tracks"].as_array().into_iter().flatten().map(|t| id(&t["id"]).unwrap_or_default()).collect()
}
/// Место строки: `<номер>:ym:track:<id>`. Если список успели изменить, трек ищется заново.
fn place(v: &Value, uid: &str) -> Option<usize> {
    let (n, uri) = uid.split_once(':')?;
    let (n, track, rows) = (n.parse::<usize>().ok()?, track_id(uri)?, rows(v));
    if rows.get(n).is_some_and(|r| r == track) { Some(n) } else { rows.iter().position(|r| r == track) }
}

/// Добавляет в начало. Яндекс разрешает повторы, поэтому то, что уже есть, пропускается.
/// Возвращает, сколько добавилось.
pub async fn add_to_playlist(api: &ApiClient, uri: &str, tracks: &[String]) -> Result<usize, ApiError> {
    own(api, uri)?;
    let v = playlist_value(api, uri).await?;
    let mut there: std::collections::HashSet<String> = rows(&v).into_iter().collect();
    let mut new = Vec::new();
    for t in tracks {
        let (track, album) = with_album(api, t).await?;
        if there.insert(track.clone()) {
            new.push(album.map_or_else(|| json!({"id": track}), |a| json!({"id": track, "albumId": a})));
        }
    }
    if !new.is_empty() {
        let count = new.len();
        change(api, uri, &v, json!([{"op": "insert", "at": 0, "tracks": new}])).await?;
        return Ok(count);
    }
    Ok(0)
}
pub async fn remove_from_playlist(api: &ApiClient, uri: &str, uid: &str) -> Result<(), ApiError> {
    let v = playlist_value(api, uri).await?;
    let Some(n) = place(&v, uid) else { return Ok(()) };
    change(api, uri, &v, json!([{"op": "delete", "from": n, "to": n + 1}])).await
}
/// Переставляет строку `uid` перед строкой `before`, а без неё — в конец.
pub async fn move_in_playlist(api: &ApiClient, uri: &str, uid: &str, before: Option<&str>) -> Result<(), ApiError> {
    let v = playlist_value(api, uri).await?;
    let from = place(&v, uid).ok_or_else(|| ApiError::other(404, "the track is gone"))?;
    let to = before.and_then(|b| place(&v, b)).unwrap_or_else(|| rows(&v).len());
    // После удаления всё, что ниже, сдвигается на одну строку.
    let to = if to > from { to - 1 } else { to };
    if to == from {
        return Ok(());
    }
    let row = &v["tracks"][from];
    let track = id(&row["id"]).unwrap_or_default();
    let album = id(&row["albumId"]).or_else(|| id(&row["track"]["albums"][0]["id"]));
    let moved = album.map_or_else(|| json!({"id": track}), |a| json!({"id": track, "albumId": a}));
    change(api, uri, &v, json!([{"op": "delete", "from": from, "to": from + 1}, {"op": "insert", "at": to, "tracks": [moved]}])).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::server;
    use crate::AuthSession;

    fn api(base: &str) -> ApiClient {
        ApiClient::from_session(&AuthSession::of("t", "9")).at(base)
    }
    fn list() -> String {
        let t = |n: u64| json!({"id": n, "albumId": n * 10});
        json!({"result": {"revision": 77, "tracks": [t(1), t(2), t(3)]}}).to_string()
    }
    fn form(request: &str, key: &str) -> String {
        let body = request.split_once("\r\n\r\n").unwrap().1;
        reqwest::Url::parse(&format!("http://x/?{body}")).unwrap().query_pairs().find(|p| p.0 == key).unwrap().1.into_owned()
    }

    #[tokio::test]
    async fn a_like_names_the_album_too() {
        crate::yandex::parse_track(&json!({"id": 501, "albums": [{"id": 44}]}));
        let (base, seen) = server(vec![(200, "{}".into()), (200, "{}".into())]);
        like(&api(&base), "ym:track:501", true).await.unwrap();
        dislike(&api(&base), "ym:artist:3", false).await.unwrap();
        let seen = seen.join().unwrap();
        assert!(seen[0].starts_with("POST /users/9/likes/tracks/add-multiple ") && form(&seen[0], "track-ids") == "501:44");
        assert!(seen[1].starts_with("POST /users/9/dislikes/artists/remove ") && form(&seen[1], "artist-ids") == "3");
    }

    #[tokio::test]
    async fn songs_that_are_there_are_not_added_again() {
        for n in [2, 502] {
            crate::yandex::parse_track(&json!({"id": n, "albums": [{"id": 6}]}));
        }
        let (base, seen) = server(vec![(200, list()), (200, "{}".into()), (200, list())]);
        let add = |uris: &[&str]| uris.iter().map(|u| u.to_string()).collect::<Vec<_>>();
        assert_eq!(add_to_playlist(&api(&base), "ym:playlist:9_3", &add(&["ym:track:2", "ym:track:502"])).await.unwrap(), 1);
        assert_eq!(add_to_playlist(&api(&base), "ym:playlist:9_3", &add(&["ym:track:2"])).await.unwrap(), 0);
        let seen = seen.join().unwrap();
        assert_eq!((form(&seen[1], "revision").as_str(), form(&seen[1], "kind").as_str()), ("77", "3"));
        assert_eq!(serde_json::from_str::<Value>(&form(&seen[1], "diff")).unwrap(), json!([{"op": "insert", "at": 0, "tracks": [{"id": "502", "albumId": "6"}]}]));
    }

    #[tokio::test]
    async fn rows_are_removed_and_moved_by_where_they_are_now() {
        let (base, seen) = server(vec![(200, list()), (200, "{}".into()), (200, list()), (200, "{}".into()), (200, list()), (200, "{}".into())]);
        let api = api(&base);
        // Номер строки устарел, но трек тот же.
        remove_from_playlist(&api, "ym:playlist:9_3", "0:ym:track:2").await.unwrap();
        move_in_playlist(&api, "ym:playlist:9_3", "0:ym:track:1", Some("2:ym:track:3")).await.unwrap();
        move_in_playlist(&api, "ym:playlist:9_3", "0:ym:track:1", None).await.unwrap();
        let seen = seen.join().unwrap();
        let diff = |n: usize| serde_json::from_str::<Value>(&form(&seen[n], "diff")).unwrap();
        assert_eq!(diff(1), json!([{"op": "delete", "from": 1, "to": 2}]));
        assert_eq!(diff(3)[1], json!({"op": "insert", "at": 1, "tracks": [{"id": "1", "albumId": "10"}]}));
        assert_eq!(diff(5)[1]["at"], 2);
    }

    #[tokio::test]
    async fn playlists_of_others_are_left_alone() {
        let api = api("http://127.0.0.1:9");
        assert!(delete_playlist(&api, "ym:playlist:8_3").await.unwrap_err().to_string().contains("not your playlist"));
    }
}
