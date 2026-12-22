//! The lists the screens show that never change at run time: server types, templates, relay regions.
//! They come from catalog.json, which `node tools/gen-catalog.js` writes from the Electron app's own modules.

use std::sync::OnceLock;

use serde_json::Value;

fn catalog() -> &'static Value {
    static C: OnceLock<Value> = OnceLock::new();
    C.get_or_init(|| serde_json::from_str(include_str!("catalog.json")).expect("catalog.json is valid JSON"))
}

pub fn types() -> Value {
    #[allow(unused_mut)]
    let mut types: Vec<Value> = voxelport_core::mc_versions::TYPES.iter()
        .map(|(id, label)| serde_json::json!({ "id": id, "label": label })).collect();
    #[cfg(windows)]
    types.push(serde_json::json!({ "id": voxelport_core::bds::TYPE_ID, "label": voxelport_core::bds::LABEL }));
    Value::Array(types)
}

pub fn templates() -> Value {
    catalog()["templates"].clone()
}

/// The new-server cards. The Store copy does not offer the cracked (no account needed) one.
pub fn offered_templates(store: bool) -> Value {
    let mut all = templates();
    if store {
        if let Some(list) = all.as_array_mut() {
            list.retain(|t| t["cracked"] != true);
        }
    }
    all
}

/// The `server.properties` settings a template starts a server with, as (key, value) pairs; None for an unknown template.
pub fn template_properties(id: &str) -> Option<Vec<(String, String)>> {
    let props = catalog()["templateProperties"].get(id)?.as_object()?;
    Some(props.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_string())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_copy_offers_every_template_but_the_cracked_one() {
        let ids = |store: bool| -> Vec<String> { offered_templates(store).as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect() };
        let (all, store) = (ids(false), ids(true));
        assert!(all.contains(&"cracked".to_string()));
        assert_eq!(store, all.iter().filter(|id| *id != "cracked").cloned().collect::<Vec<_>>());
    }

    #[test]
    fn the_snapshot_has_what_the_screens_need() {
        let types = types();
        let ids: Vec<&str> = types.as_array().unwrap().iter().filter_map(|t| t["id"].as_str()).collect();
        if cfg!(windows) {
            assert_eq!(ids, ["vanilla", "paper", "fabric", "forge", "neoforge", "bedrock-server"]);
        } else {
            assert_eq!(ids, ["vanilla", "paper", "fabric", "forge", "neoforge"]);
        }
        let templates = templates();
        assert!(templates.as_array().unwrap().len() >= 5);
        assert!(templates.as_array().unwrap().iter().all(|t| t["id"].is_string() && t["label"].is_string() && t["type"].is_string() && t["cracked"].is_boolean()));
        // Every template has its settings, and they come out as plain strings (the backslash in the flat world type survives).
        for t in templates.as_array().unwrap() {
            assert!(template_properties(t["id"].as_str().unwrap()).is_some_and(|p| !p.is_empty()), "{t}");
        }
        assert!(template_properties("creative").unwrap().contains(&("level-type".to_string(), r"minecraft\:flat".to_string())));
        assert!(template_properties("nope").is_none());
    }
}
