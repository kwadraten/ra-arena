//! Organizer-only preflight. Map declarations never override engine capacity.
use anyhow::{Result, ensure};
use ra_arena_vera::config::MAX_SEATS;
use serde_json::{Value, json};
use vera20k_core::{map::waypoints, rules::ini_parser::IniFile};

pub fn describe(ini: &IniFile) -> Result<Value> {
    let capacity = waypoints::skirmish_player_capacity(ini).max(0) as usize;
    let starts: Vec<u32> = waypoints::multiplayer_start_waypoints(&waypoints::parse_waypoints(ini))
        .into_iter()
        .map(|wp| wp.index)
        .collect();
    let max_seats = capacity.min(starts.len()).min(MAX_SEATS);
    let read = |section: &str, key: &str| -> Result<Option<&str>> {
        let raw = ini.section_or_empty(section).raw_value(key);
        ensure!(
            raw.is_none_or(|s| s.len() <= 4096),
            "oversize [{section}] {key}"
        );
        Ok(raw)
    };
    let modes = read("Basic", "GameMode")?;
    let mut tags = Vec::<&str>::new();
    for tag in modes
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !tags.iter().any(|old| old.eq_ignore_ascii_case(tag)) {
            tags.push(tag);
        }
    }
    Ok(json!({
        "capacity":capacity, "starts":starts, "maxSeats":max_seats,
        "declarations":{
            "Basic":{"MinPlayer":read("Basic","MinPlayer")?, "MinPlayers":read("Basic","MinPlayers")?,
                "MaxPlayer":read("Basic","MaxPlayer")?, "MaxPlayers":read("Basic","MaxPlayers")?, "GameMode":modes},
            "Map":{"Size":read("Map","Size")?, "LocalSize":read("Map","LocalSize")?, "Theater":read("Map","Theater")?}
        },
        "modeTags":tags
    }))
}

#[test]
fn map_headers_are_not_launch_settings() {
    let first = describe(&IniFile::from_str(include_str!(
        "../../../../tests/protocol/maps/singular.yrm"
    )))
    .unwrap();
    let other = describe(&IniFile::from_str(include_str!(
        "../../../../tests/protocol/maps/plural.yrm"
    )))
    .unwrap();
    assert_eq!(first["modeTags"], json!(["Battle", "NavalWar", "Duel"]));
    assert_eq!(first["declarations"]["Basic"]["MinPlayer"], "2");
    assert_eq!(first["declarations"]["Map"]["Theater"], "SNOW");
    assert_eq!(first["maxSeats"], 4);
    assert_eq!(other["modeTags"], json!([]));
    assert_eq!(other["declarations"]["Basic"]["MaxPlayer"], "3");
    assert_eq!(other["declarations"]["Basic"]["MaxPlayers"], "8");
    assert_eq!(other["maxSeats"], 2);
    assert_eq!(other["starts"], json!([0, 1]));
}

#[test]
fn external_catalog_numbers_do_not_select_stock_rows() {
    use vera20k_core::skirmish_launch::SkirmishLaunchMode;
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../tests/protocol/maps/catalog.json")).unwrap();
    let room = &fixture["room"];
    let loaded = &fixture["loaded"];
    let row = SkirmishLaunchMode::stock(room["originalRow"].as_i64().unwrap() as i32).unwrap();
    let wrong = SkirmishLaunchMode::stock(room["listIndex"].as_i64().unwrap() as i32).unwrap();
    assert_eq!(row.class, wrong.class);
    assert_ne!(row.override_file, wrong.override_file);
    assert_eq!(row.map_filter, room["id"].as_str().unwrap());
    assert_eq!(loaded["originalRow"], row.id);
    assert_eq!(loaded["class"], format!("{:?}", row.class));
    assert_eq!(loaded["superWeapons"], room["superWeapons"]);
    let info = describe(&IniFile::from_str(include_str!(
        "../../../../tests/protocol/maps/singular.yrm"
    )))
    .unwrap();
    let map = &fixture["maps"][0];
    let fixed = map["fixedAi"].as_array().unwrap();
    let available = info["starts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| !fixed.contains(s))
        .count();
    assert_eq!(loaded["competitorSeats"], available);
    assert!(info.get("extension").is_none());
}
