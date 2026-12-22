//! The "What's new" banner: one small JSON file on voxelport.in (`/news.json`) with the newest release news. The app reads it, keeps
//! at most three items, and trims every field to a safe length. The text is shown as plain text and the link must stay on voxelport.in,
//! so a damaged or tampered file can show nothing worse than a short message.

use std::time::Duration;

use serde_json::{json, Value};

use crate::net::{Fetcher, HostPolicy};

pub const NEWS_URL: &str = "https://voxelport.in/news.json";
const MAX_BYTES: u64 = 16 * 1024;
const MAX_ITEMS: usize = 3;

/// Plain text only: control characters become spaces, whitespace is collapsed, and the result is cut to `max` characters.
fn clean(text: &str, max: usize) -> String {
    let spaced: String = text.chars().map(|c| if c.is_control() || matches!(c, '<' | '>') { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The items worth showing, or an empty list for anything unexpected.
pub fn sanitize(raw: &Value) -> Vec<Value> {
    if raw.get("version").and_then(Value::as_u64) != Some(1) {
        return Vec::new();
    }
    let Some(items) = raw.get("items").and_then(Value::as_array) else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?;
            let title = clean(item.get("title")?.as_str()?, 80);
            let body = clean(item.get("body").and_then(Value::as_str).unwrap_or(""), 240);
            let url = item.get("url").and_then(Value::as_str).unwrap_or("");
            if !valid_id(id) || title.is_empty() {
                return None;
            }
            let url = if url.starts_with("https://voxelport.in/") && !url.contains(char::is_whitespace) && url.len() <= 200 { url } else { "" };
            Some(json!({ "id": id, "title": title, "body": body, "url": url }))
        })
        .take(MAX_ITEMS)
        .collect()
}

/// Drops news of new versions (their id is the version tag, like `v2.0.11`). The Microsoft Store copy gets its updates from the
/// Store, and such a message would send its users to the direct download instead.
pub fn without_releases(items: Vec<Value>) -> Vec<Value> {
    let is_release = |id: &str| id.strip_prefix('v').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    items.into_iter().filter(|item| !item["id"].as_str().is_some_and(is_release)).collect()
}

/// Reads the news file. Blocking: call it from a worker thread.
pub fn fetch() -> Result<Vec<Value>, String> {
    let f = Fetcher::new(HostPolicy::exact(&["voxelport.in"]), "News", "VoxelPort-App").with_timeout(Duration::from_secs(8));
    Ok(sanitize(&f.fetch_json(NEWS_URL, MAX_BYTES)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_good_item_and_trims_it() {
        let raw = json!({"version":1,"items":[{"id":"v2.0.5","title":"VoxelPort 2.0.5 is out","body":"A  new\nPlayers screen.","url":"https://voxelport.in/changelog"}]});
        let out = sanitize(&raw);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["body"], "A new Players screen.");
        assert_eq!(out[0]["url"], "https://voxelport.in/changelog");
    }

    #[test]
    fn drops_links_that_leave_the_site_and_markup() {
        let raw = json!({"version":1,"items":[{"id":"a","title":"<b>Hi</b>","body":"x","url":"https://evil.example/a"},{"id":"b","title":"T","url":"javascript:alert(1)"}]});
        let out = sanitize(&raw);
        assert_eq!(out[0]["title"], "b Hi /b");
        assert_eq!(out[0]["url"], "");
        assert_eq!(out[1]["url"], "");
    }

    #[test]
    fn rejects_unknown_versions_bad_ids_and_limits_the_count() {
        assert!(sanitize(&json!({"version":2,"items":[]})).is_empty());
        assert!(sanitize(&json!({"version":1,"items":[{"id":"bad id!","title":"T"},{"id":"ok","title":""}]})).is_empty());
        let many: Vec<Value> = (0..9).map(|i| json!({"id": format!("n{i}"), "title": "T"})).collect();
        assert_eq!(sanitize(&json!({"version":1,"items":many})).len(), MAX_ITEMS);
        assert!(sanitize(&json!("nope")).is_empty());
    }

    #[test]
    fn a_store_copy_gets_no_news_of_new_versions() {
        let items = vec![json!({"id":"v2.0.11","title":"T"}), json!({"id":"voice-chat","title":"T"}), json!({"id":"n1","title":"T"})];
        let ids: Vec<Value> = without_releases(items).into_iter().map(|i| i["id"].clone()).collect();
        assert_eq!(ids, vec![json!("voice-chat"), json!("n1")]);
    }

    #[test]
    fn cuts_long_text() {
        let long = "x".repeat(500);
        let out = sanitize(&json!({"version":1,"items":[{"id":"a","title":long.clone(),"body":long}]}));
        assert_eq!(out[0]["title"].as_str().unwrap().chars().count(), 80);
        assert_eq!(out[0]["body"].as_str().unwrap().chars().count(), 240);
    }
}
