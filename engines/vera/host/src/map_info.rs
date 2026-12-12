//! Organizer-only preflight. Map declarations never override engine capacity.
use anyhow::{Result, ensure};
use ra_arena_vera::config::MAX_SEATS;
use serde_json::{Value, json};
use vera20k_core::{map::waypoints, rules::ini_parser::IniFile};

// Only an actual MIX entry may inherit an official PKT recommendation.
// A loose file with the same basename carries independent declarations.
pub fn catalog(
    assets: &vera20k_core::assets::asset_manager::AssetManager,
    filter: Option<&str>,
) -> Result<Vec<Value>> {
    use vera20k_core::assets::csf_file::CsfFile;
    let Some(bytes) = assets.get_ref(assets.ini_roots().map_catalog()) else {
        return Ok(vec![]);
    };
    let pkt = IniFile::from_bytes(bytes)?;
    let csf = if filter.is_none() {
        CsfFile::load_active(assets.ships_ares(), |name| assets.get_ref(name))
            .ok()
            .map(|(table, _)| table)
    } else {
        None
    };
    Ok(pkt_entries(&pkt, filter, csf.as_ref()))
}

fn pkt_entries(
    pkt: &IniFile,
    filter: Option<&str>,
    csf: Option<&vera20k_core::assets::csf_file::CsfFile>,
) -> Vec<Value> {
    use vera20k_core::map::skirmish_scenarios::{PKT_GAME_MODE_CAPACITY, read_game_modes};
    let catalog = pkt.section_or_empty("MultiMaps");
    catalog.keys().filter_map(|index|{
        let stem = catalog.read_name(index,0x40)?;
        let name = format!("{stem}.MAP");
        if filter.is_some_and(|wanted| !wanted.eq_ignore_ascii_case(&name)) {return None;}
        let section = pkt.section_or_empty(stem);
        let label = section.read_name("Description",0x400);
        let title = label.and_then(|key| csf.map(|table|table.text(key).into_owned()));
        Some(json!({"source":"pkt","file":name,"index":index,"label":label,"title":title,
            "minPlayers":section.raw_value("MinPlayers"),"maxPlayers":section.raw_value("MaxPlayers"),
            "gameMode":section.raw_value("GameMode"),"modeTags":read_game_modes(section,PKT_GAME_MODE_CAPACITY)}))
    }).collect()
}

#[test]
fn pkt_candidates_are_independent_of_mode_selection() {
    let pkt = IniFile::from_str(
        "[MultiMaps]\n11=ISLAND\n2=OTHER\n[ISLAND]\nGameMode=standard,navalwar,custom\nMaxPlayers=4\n",
    );
    let rows = pkt_entries(&pkt, Some("island.map"), None);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["index"], "11");
    assert_eq!(
        rows[0]["modeTags"],
        json!(["standard", "navalwar", "custom"])
    );
    assert!(pkt_entries(&pkt, Some("Maps/island.map"), None).is_empty());
}

pub fn describe(ini: &IniFile) -> Result<Value> {
    let capacity = waypoints::skirmish_player_capacity(ini).max(0) as usize;
    let points = waypoints::multiplayer_start_waypoints(&waypoints::parse_waypoints(ini));
    let starts: Vec<_> = points.iter().map(|wp| wp.index).collect();
    let start_cells: Vec<_> = points
        .iter()
        .map(|wp| json!({"waypoint": wp.index, "x": wp.rx, "y": wp.ry}))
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
        "capacity":capacity, "starts":starts, "startCells":start_cells, "maxSeats":max_seats,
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
    assert_eq!(first["startCells"][0], json!({"waypoint":0,"x":40,"y":30}));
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
    // The catalog numbers slots from one. Engine waypoints start at zero.
    let fixed: Vec<_> = map["fixedAi"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slot| slot.as_u64().unwrap().checked_sub(1).unwrap())
        .collect();
    assert_eq!(loaded["fixedStarts"], json!(fixed));
    let available: Vec<_> = info["starts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .filter(|s| !fixed.contains(s))
        .collect();
    assert_eq!(loaded["competitorStarts"], json!(available));
    assert_eq!(loaded["competitorSeats"], available.len());
    assert!(info.get("extension").is_none());
}
