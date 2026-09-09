use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=migrations");
    let root = Path::new("resources/i18n");
    println!("cargo:rerun-if-changed=resources/i18n");
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("config.json")).unwrap()).unwrap();
    let mut catalogs = serde_json::Map::new();
    for tag in config["languages"].as_object().unwrap().keys() {
        assert!(
            tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "Invalid locale tag"
        );
        let value: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(root.join("locales").join(format!("{tag}.json"))).unwrap(),
        )
        .unwrap();
        assert!(
            value
                .as_object()
                .unwrap()
                .values()
                .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())),
            "Invalid translation"
        );
        catalogs.insert(tag.clone(), value);
    }
    assert!(catalogs.contains_key(config["fallbackLocale"].as_str().unwrap()));
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("catalogs.json"),
        serde_json::to_vec(&catalogs).unwrap(),
    )
    .unwrap();
}
