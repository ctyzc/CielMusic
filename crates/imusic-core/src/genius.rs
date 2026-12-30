//! Genius: запасной источник текста, когда его нет у Яндекса.

use crate::catalog::{decode_entities, Track};
use crate::client::ApiClient;
use crate::lyrics::{parse_lrc, Lyrics};
use serde_json::Value;
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(15);
/// Без имени обычного браузера сайт отвечает ошибкой.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Только буквы и цифры, без регистра, «ё» и того, что в скобках.
fn plain(s: &str) -> String {
    let mut depth = 0;
    s.chars()
        .filter(|c| {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                _ => return depth <= 0,
            }
            false
        })
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ё' { 'е' } else { c })
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (plain(a), plain(b));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}
fn is_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c)))
}

fn find_page(v: &Value, title: &str, artist: &str) -> Option<String> {
    let sections = v["response"]["sections"].as_array()?;
    let hits: Vec<&Value> = sections.iter().filter(|s| s["type"] == "top_hit" || s["type"] == "song").flat_map(|s| s["hits"].as_array().into_iter().flatten()).map(|h| &h["result"]).filter(|r| r["title"].is_string()).collect();
    let field = |r: &Value, key: &str| r[key].as_str().unwrap_or_default().to_owned();
    let by = |r: &Value| r["primary_artist"]["name"].as_str().unwrap_or_default().to_owned();
    let found = hits.iter().find(|r| same(&field(r, "title"), title) && same(&by(r), artist));
    // Русское имя на Genius часто записано латиницей.
    let found = found.or_else(|| hits.first().filter(|r| plain(&field(r, "title")) == plain(title) && is_cyrillic(artist) && !is_cyrillic(&by(r))));
    found.map(|r| field(r, "url")).filter(|u| u.starts_with("https://genius.com/"))
}

/// Текст из всех блоков `data-lyrics-container`, вложенные блоки учитываются.
fn page_text(html: &str) -> String {
    let mut out = String::new();
    for part in html.split("data-lyrics-container=\"true\"").skip(1) {
        let Some((_, mut rest)) = part.split_once('>') else { continue };
        let mut depth = 1;
        while depth > 0 {
            let Some(open) = rest.find('<') else { break };
            out.push_str(&rest[..open]);
            let Some(end) = rest[open..].find('>') else { break };
            let tag = &rest[open + 1..open + end];
            if tag.starts_with("br") { out.push('\n') }
            if tag.starts_with("div") { depth += 1 }
            if tag.starts_with("/div") { depth -= 1 }
            rest = &rest[open + end + 1..];
        }
        out.push('\n');
    }
    decode_entities(&out).trim().to_owned()
}

pub(crate) async fn load(api: &ApiClient, t: &Track) -> Option<Lyrics> {
    let artist = t.artists.first().map_or(t.artist_names.as_str(), |a| &a.name);
    let ask = |url: String| async move { tokio::time::timeout(PATIENCE, api.get_public_bytes(&url, &[("User-Agent", BROWSER)])).await.ok()?.ok() };
    let query = format!("{artist} {}", t.title);
    let url = reqwest::Url::parse_with_params("https://genius.com/api/search/multi", [("per_page", "5"), ("q", &query)]).ok()?;
    let found: Value = serde_json::from_slice(&ask(url.into()).await?).ok()?;
    let html = ask(find_page(&found, &t.title, artist)?).await?;
    let mut lyrics = parse_lrc(false, page_text(&String::from_utf8_lossy(&html)).as_bytes()).filter(|l| !l.lines.is_empty())?;
    lyrics.provider_display_name = Some("Genius".into());
    Some(lyrics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn songs_are_recognized() {
        let hit = |title: &str, by: &str| json!({"result": {"title": title, "url": format!("https://genius.com/{title}"), "primary_artist": {"name": by}}});
        let v = |hits: Vec<Value>| json!({"response": {"sections": [{"type": "song", "hits": hits}]}});
        assert_eq!(find_page(&v(vec![hit("Other", "X"), hit("Лёд (Live)", "Группа")]), "лед", "группа").unwrap(), "https://genius.com/Лёд (Live)");
        assert!(find_page(&v(vec![hit("Лед", "Gruppa")]), "Лёд", "Группа").is_some(), "a name in Latin letters");
        assert!(find_page(&v(vec![hit("Song", "Else")]), "Song", "Someone").is_none());
    }

    #[test]
    fn text_is_taken_out_of_the_page() {
        let html = r#"<p>no</p><div data-lyrics-container="true" class="x"><a href="/1"><span>One &amp; two</span></a><br/>three<div>four</div></div><div>no</div><div data-lyrics-container="true">it&#x27;s</div>"#;
        assert_eq!(page_text(html), "One & two\nthreefour\nit's");
    }
}
