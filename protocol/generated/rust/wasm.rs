// Generated from VERA20K wasm-ext and protocol/profiles/wasm.toml. Do not edit.
pub const MAX_PUBLIC_TYPES: usize = 1024;
pub const MATCH_CAPABILITY: &str = "match-info-v1";
pub const PROTOCOL_VERSION: u32 = 2;
pub const BOOT: &[u8] = b"BOOT";
pub const OBS_PREFIX: &str = "OBS1 ";
pub const PART_PREFIX: &str = "PART1 ";
pub const CHUNK_CAPABILITY: &str = "match-info-chunks-v1";
pub const OBSERVATION_BYTES: usize = 1048576;
pub const PART_BYTES: usize = 2048;
pub const MAX_DECISION_ORDERS: i32 = 128;
pub const STOCK_TYPES: &[&str] = &["ADOG", "CARRIER", "DEST", "DOG", "E1", "E2", "GGI", "HTNK", "INIT", "LTNK", "MTNK", "ORCA"];
pub const OBJECTIVE_DEADLINE_STRING: i32 = 4096;
pub const FILE_BYTES: u64 = 8388608;
pub const MEMORY_BYTES: u64 = 33554432;
pub const FRAME_OPS: u64 = 500000;
pub const MAX_UNITS: u64 = 1024;
pub const MAX_CLAUSES: u64 = 16;
pub const MAX_SCAN: u64 = 16384;
pub const IMPORTS: &[&str] = &["frame", "get", "get_many", "find", "order", "random", "lookup", "name_of"];
pub const CALLBACKS: &[&str] = &["vera_init", "on_scenario_start", "on_frame"];
pub const PROPERTIES: &[&str] = &["SeatHouse", "Frame", "Owner", "Category", "HealthPercent", "OnMap", "Cell", "LandType", "Revealed", "Cost", "Power", "Money", "PowerOutput", "PowerDrain", "IsDefeated", "Type", "GameMode", "Placeable", "Factory.Building.Type", "Factory.Building.Progress", "Factory.Building.Ready", "Factory.Building.Queued", "Factory.Defense.Type", "Factory.Defense.Progress", "Factory.Defense.Ready", "Factory.Defense.Queued", "Factory.Infantry.Type", "Factory.Infantry.Progress", "Factory.Infantry.Ready", "Factory.Infantry.Queued", "Factory.Vehicle.Type", "Factory.Vehicle.Progress", "Factory.Vehicle.Ready", "Factory.Vehicle.Queued", "Factory.Naval.Type", "Factory.Naval.Progress", "Factory.Naval.Ready", "Factory.Naval.Queued", "Factory.Aircraft.Type", "Factory.Aircraft.Progress", "Factory.Aircraft.Ready", "Factory.Aircraft.Queued"];
pub const FACTORY_BUILDING: i32 = 0;
pub const FACTORY_DEFENSE: i32 = 1;
pub const FACTORY_INFANTRY: i32 = 2;
pub const FACTORY_VEHICLE: i32 = 3;
pub const FACTORY_NAVAL: i32 = 4;
pub const FACTORY_AIRCRAFT: i32 = 5;
pub const NAME_STRING: i32 = 18;
pub const NAME_TECHNO_TYPE: i32 = 0;
pub const NAME_PROPERTY: i32 = 19;
pub const REF_GLOBAL: i64 = 1125899906842624;
pub const REF_CELL: i64 = 562949953421312;
pub const REF_TYPE: i64 = 281474976710656;
pub const REF_HOUSE: i64 = 140737488355328;
pub const CMD_MOVE: i32 = 0;
pub const CMD_STOP: i32 = 2;
pub const CMD_ATTACK: i32 = 3;
pub const CMD_ATTACK_MOVE: i32 = 4;
pub const CMD_DEPLOY_MCV: i32 = 6;
pub const CMD_QUEUE_PRODUCTION: i32 = 9;
pub const CMD_PLACE_READY_BUILDING: i32 = 12;
pub const CMD_TAKE_PRODUCT: i32 = 27;
pub const PROP_TYPE: i32 = 0;
pub const PROP_OWNER: i32 = 1;
pub const PROP_CATEGORY: i32 = 2;
pub const PROP_HEALTH_PERCENT: i32 = 5;
pub const PROP_CELL: i32 = 9;
pub const PROP_LAND_TYPE: i32 = 11;
pub const PROP_MONEY: i32 = 82;
pub const PROP_POWER_OUTPUT: i32 = 83;
pub const PROP_POWER_DRAIN: i32 = 84;
pub const PROP_IS_DEFEATED: i32 = 87;
pub const PROP_REVEALED: i32 = 96;
pub const PROP_PLACEABLE: i32 = 97;
pub const PROP_COST: i32 = 116;
pub const PROP_POWER: i32 = 124;
pub const PROP_FRAME: i32 = 132;
pub const PROP_GAME_MODE: i32 = 134;
pub const PROP_FACTORY_BUILDING_TYPE: i32 = 189;
pub const PROP_FACTORY_BUILDING_PROGRESS: i32 = 190;
pub const PROP_FACTORY_BUILDING_READY: i32 = 191;
pub const PROP_FACTORY_BUILDING_QUEUED: i32 = 192;
pub const PROP_FACTORY_DEFENSE_TYPE: i32 = 193;
pub const PROP_FACTORY_DEFENSE_PROGRESS: i32 = 194;
pub const PROP_FACTORY_DEFENSE_READY: i32 = 195;
pub const PROP_FACTORY_DEFENSE_QUEUED: i32 = 196;
pub const PROP_FACTORY_INFANTRY_TYPE: i32 = 197;
pub const PROP_FACTORY_INFANTRY_PROGRESS: i32 = 198;
pub const PROP_FACTORY_INFANTRY_READY: i32 = 199;
pub const PROP_FACTORY_INFANTRY_QUEUED: i32 = 200;
pub const PROP_FACTORY_VEHICLE_TYPE: i32 = 201;
pub const PROP_FACTORY_VEHICLE_PROGRESS: i32 = 202;
pub const PROP_FACTORY_VEHICLE_READY: i32 = 203;
pub const PROP_FACTORY_VEHICLE_QUEUED: i32 = 204;
pub const PROP_FACTORY_NAVAL_TYPE: i32 = 205;
pub const PROP_FACTORY_NAVAL_PROGRESS: i32 = 206;
pub const PROP_FACTORY_NAVAL_READY: i32 = 207;
pub const PROP_FACTORY_NAVAL_QUEUED: i32 = 208;
pub const PROP_FACTORY_AIRCRAFT_TYPE: i32 = 209;
pub const PROP_FACTORY_AIRCRAFT_PROGRESS: i32 = 210;
pub const PROP_FACTORY_AIRCRAFT_READY: i32 = 211;
pub const PROP_FACTORY_AIRCRAFT_QUEUED: i32 = 212;
pub const PROP_ON_MAP: i32 = 239;
pub const PROP_SEAT_HOUSE: i32 = 240;
pub const CATEGORY_INFANTRY: i64 = 0;
pub const CATEGORY_UNIT: i64 = 1;
pub const CATEGORY_AIRCRAFT: i64 = 2;
pub const CATEGORY_STRUCTURE: i64 = 3;
pub const STATUS_OK: i32 = 0;
pub const STATUS_GONE: i32 = 1;
pub const STATUS_NOT_FOUND: i32 = 2;
pub const STATUS_REFUSED: i32 = 3;
pub const STATUS_UNSUPPORTED: i32 = 4;
pub const SCOPE_OBJECTS: i32 = 0;
pub const SCOPE_HOUSES: i32 = 1;
pub const SCOPE_CELLS: i32 = 2;
pub enum FactoryField { Type, Progress, Ready, Queued }
pub fn factory_field(id: i32) -> Option<(&'static str, FactoryField)> {
    match id {
        PROP_FACTORY_BUILDING_TYPE => Some(("building", FactoryField::Type)),
        PROP_FACTORY_BUILDING_PROGRESS => Some(("building", FactoryField::Progress)),
        PROP_FACTORY_BUILDING_READY => Some(("building", FactoryField::Ready)),
        PROP_FACTORY_BUILDING_QUEUED => Some(("building", FactoryField::Queued)),
        PROP_FACTORY_DEFENSE_TYPE => Some(("defense", FactoryField::Type)),
        PROP_FACTORY_DEFENSE_PROGRESS => Some(("defense", FactoryField::Progress)),
        PROP_FACTORY_DEFENSE_READY => Some(("defense", FactoryField::Ready)),
        PROP_FACTORY_DEFENSE_QUEUED => Some(("defense", FactoryField::Queued)),
        PROP_FACTORY_INFANTRY_TYPE => Some(("infantry", FactoryField::Type)),
        PROP_FACTORY_INFANTRY_PROGRESS => Some(("infantry", FactoryField::Progress)),
        PROP_FACTORY_INFANTRY_READY => Some(("infantry", FactoryField::Ready)),
        PROP_FACTORY_INFANTRY_QUEUED => Some(("infantry", FactoryField::Queued)),
        PROP_FACTORY_VEHICLE_TYPE => Some(("vehicle", FactoryField::Type)),
        PROP_FACTORY_VEHICLE_PROGRESS => Some(("vehicle", FactoryField::Progress)),
        PROP_FACTORY_VEHICLE_READY => Some(("vehicle", FactoryField::Ready)),
        PROP_FACTORY_VEHICLE_QUEUED => Some(("vehicle", FactoryField::Queued)),
        PROP_FACTORY_NAVAL_TYPE => Some(("naval", FactoryField::Type)),
        PROP_FACTORY_NAVAL_PROGRESS => Some(("naval", FactoryField::Progress)),
        PROP_FACTORY_NAVAL_READY => Some(("naval", FactoryField::Ready)),
        PROP_FACTORY_NAVAL_QUEUED => Some(("naval", FactoryField::Queued)),
        PROP_FACTORY_AIRCRAFT_TYPE => Some(("aircraft", FactoryField::Type)),
        PROP_FACTORY_AIRCRAFT_PROGRESS => Some(("aircraft", FactoryField::Progress)),
        PROP_FACTORY_AIRCRAFT_READY => Some(("aircraft", FactoryField::Ready)),
        PROP_FACTORY_AIRCRAFT_QUEUED => Some(("aircraft", FactoryField::Queued)),
        _ => None,
    }
}
pub const STANDALONE_OPS: u64 = 4000000000;
pub const ARENA_OPS: u64 = 4398046511104;
pub const GRID_BASE: i32 = 100000;
pub const GRID_SIDE: i32 = 512;
pub const GRID_STRIDE: i32 = 3;
pub const GRID_EXPLORED: i32 = 16;
pub const GRID_VISIBLE: i32 = 32;
pub const GRID_GEMS: i32 = 64;
pub const RULE_BASE: i32 = 1000000;
pub const RULE_STRIDE: i32 = 128;
pub const RULE_BUILD_FRAMES: i32 = 0;
pub const RULE_BUILD_LIMIT: i32 = 1;
pub const RULE_TECH_LEVEL: i32 = 2;
pub const RULE_PREREQUISITES: i32 = 3;
pub const RULE_FACTORIES: i32 = 68;
pub const RULE_CAPABILITIES: i32 = 77;
pub fn room_strings(info: &crate::model::MatchInfo, out: &mut std::collections::BTreeMap<i32, String>) {
    out.insert(4200, format!("ra-arena/match-info-v1/competitorSeats/{}", info.competitor_seats));
    out.insert(4201, format!("ra-arena/match-info-v1/revision/{}", info.revision));
    out.insert(4202, format!("ra-arena/match-info-v1/effectiveFrame/{}", info.effective_frame));
    out.insert(4203, format!("ra-arena/match-info-v1/map.width/{}", info.map.width));
    out.insert(4204, format!("ra-arena/match-info-v1/map.height/{}", info.map.height));
    out.insert(4205, format!("ra-arena/match-info-v1/map.theater/{}", info.map.theater));
    out.insert(4206, format!("ra-arena/match-info-v1/map.coordinates/{}", info.map.coordinates));
    if let Some(v) = info.mode.original_row {
        out.insert(4207, format!("ra-arena/match-info-v1/mode.originalRow/{}", v));
    }
    out.insert(4208, format!("ra-arena/match-info-v1/rulesState/{}", info.rules_state));
    out.insert(4250, format!("ra-arena/match-info-v1/mode.domain/{}", info.mode.domain));
    out.insert(4251, format!("ra-arena/match-info-v1/mode.id/{}", info.mode.id));
    out.insert(4252, format!("ra-arena/match-info-v1/mode.modeClass/{}", info.mode.mode_class));
    out.insert(4253, format!("ra-arena/match-info-v1/objectiveState/{}", info.objective_state));
    out.insert(4210, format!("ra-arena/match-info-v1/initialOptions.startingCredits/{}", info.initial_options.starting_credits));
    out.insert(4211, format!("ra-arena/match-info-v1/initialOptions.unitCount/{}", info.initial_options.unit_count));
    out.insert(4212, format!("ra-arena/match-info-v1/initialOptions.bases/{}", info.initial_options.bases));
    out.insert(4213, format!("ra-arena/match-info-v1/initialOptions.techLevel/{}", info.initial_options.tech_level));
    out.insert(4214, format!("ra-arena/match-info-v1/initialOptions.shortGame/{}", info.initial_options.short_game));
    out.insert(4215, format!("ra-arena/match-info-v1/initialOptions.superWeapons/{}", info.initial_options.super_weapons));
    out.insert(4216, format!("ra-arena/match-info-v1/initialOptions.mcvRedeploy/{}", info.initial_options.mcv_redeploy));
    out.insert(4217, format!("ra-arena/match-info-v1/initialOptions.allyChangeAllowed/{}", info.initial_options.ally_change_allowed));
    out.insert(4218, format!("ra-arena/match-info-v1/initialOptions.buildOffAlly/{}", info.initial_options.build_off_ally));
    out.insert(4219, format!("ra-arena/match-info-v1/initialOptions.shroud/{}", info.initial_options.shroud));
    out.insert(4220, format!("ra-arena/match-info-v1/initialOptions.fogOfWar/{}", info.initial_options.fog_of_war));
    out.insert(4230, format!("ra-arena/match-info-v1/currentOptions.startingCredits/{}", info.current_options.starting_credits));
    out.insert(4231, format!("ra-arena/match-info-v1/currentOptions.unitCount/{}", info.current_options.unit_count));
    out.insert(4232, format!("ra-arena/match-info-v1/currentOptions.bases/{}", info.current_options.bases));
    out.insert(4233, format!("ra-arena/match-info-v1/currentOptions.techLevel/{}", info.current_options.tech_level));
    out.insert(4234, format!("ra-arena/match-info-v1/currentOptions.shortGame/{}", info.current_options.short_game));
    out.insert(4235, format!("ra-arena/match-info-v1/currentOptions.superWeapons/{}", info.current_options.super_weapons));
    out.insert(4236, format!("ra-arena/match-info-v1/currentOptions.mcvRedeploy/{}", info.current_options.mcv_redeploy));
    out.insert(4237, format!("ra-arena/match-info-v1/currentOptions.allyChangeAllowed/{}", info.current_options.ally_change_allowed));
    out.insert(4238, format!("ra-arena/match-info-v1/currentOptions.buildOffAlly/{}", info.current_options.build_off_ally));
    out.insert(4239, format!("ra-arena/match-info-v1/currentOptions.shroud/{}", info.current_options.shroud));
    out.insert(4240, format!("ra-arena/match-info-v1/currentOptions.fogOfWar/{}", info.current_options.fog_of_war));
}
pub fn objective_strings(info: &crate::model::MatchInfo, out: &mut std::collections::BTreeMap<i32, String>) {
    for (i, row) in info.objectives.iter().enumerate() {
        let slot = 4400 + i as i32 * 8;
        out.insert(slot + 0, format!("ra-arena/objective-v1/{i}/id/{}", row.id));
        out.insert(slot + 1, format!("ra-arena/objective-v1/{i}/kind/{}", row.kind));
        out.insert(slot + 2, format!("ra-arena/objective-v1/{i}/stage/{}", row.stage));
        out.insert(slot + 3, format!("ra-arena/objective-v1/{i}/status/{}", row.status));
        out.insert(slot + 4, format!("ra-arena/objective-v1/{i}/source/{}", row.source));
        if let Some(v) = &row.public_target {
            out.insert(slot + 5, format!("ra-arena/objective-v1/{i}/publicTarget/{}", v));
        }
        if let Some(v) = &row.deadline_frame {
            out.insert(slot + 6, format!("ra-arena/objective-v1/{i}/deadlineFrame/{}", v));
        }
    }
}
// Generated from protocol/messages.toml and protocol/types.toml. Do not edit.
// Validate the entire update before changing any seat-local identity or rule.
pub fn check_match_update(
    info: &crate::model::MatchInfo, frame: i32, current: i32,
    known: usize, contains: impl Fn(&str) -> bool,
) -> anyhow::Result<()> {
    use anyhow::ensure;
    ensure!(info.revision >= 1 && frame >= 0 && info.effective_frame == frame, "wrong public rule frame");
    let retained = if let Some(base) = info.base_revision {
        ensure!(current >= 1 && current == base && info.revision - 1 == base, "public rule revision gap");
        known
    } else {
        0
    };
    ensure!(retained + info.type_rules.len() <= MAX_PUBLIC_TYPES, "too many rules");
    ensure!(info.objectives.len() <= 9, "too many stage goals");
    let mut codes = std::collections::BTreeSet::new();
    for row in &info.type_rules {
        ensure!(!row.code.is_empty() && codes.insert(row.code.as_str())
            && (info.base_revision.is_none() || !contains(&row.code)), "duplicate or empty public rule");
        ensure!(row.prerequisites.as_ref().is_none_or(|v| v.len() <= 64)
            && row.factories.as_ref().is_none_or(|v| v.len() <= 8)
            && row.capabilities.as_ref().is_none_or(|v| v.len() <= 50), "type rule list overflow");
    }
    Ok(())
}
// Generated from protocol/wasm/arena.toml. Do not edit.
pub fn object_filter(id: i32) -> bool {
    matches!(id, PROP_OWNER | PROP_HEALTH_PERCENT | PROP_ON_MAP | PROP_CELL | PROP_CATEGORY | PROP_TYPE)
}
pub fn candidate_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_MOVE => Some("move"),
        CMD_ATTACK_MOVE => Some("attack_move"),
        CMD_ATTACK => Some("attack"),
        CMD_DEPLOY_MCV => Some("deploy"),
        CMD_QUEUE_PRODUCTION => Some("produce"),
        CMD_PLACE_READY_BUILDING => Some("place"),
        _ => None,
    }
}
pub fn request_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_MOVE => Some("move"),
        CMD_ATTACK_MOVE => Some("attack_move"),
        CMD_STOP => Some("stop"),
        _ => None,
    }
}
pub fn strategic_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_MOVE => Some("march"),
        CMD_ATTACK_MOVE => Some("attack_march"),
        _ => None,
    }
}
