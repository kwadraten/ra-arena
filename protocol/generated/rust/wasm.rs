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
pub const IMPORTS: &[&str] = &["frame", "get", "get_many", "find", "order", "random", "lookup", "name_of", "has_kind", "log"];
pub const CALLBACKS: &[&str] = &["vera_init", "on_scenario_start", "on_frame"];
pub const PROPERTIES: &[&str] = &["SeatHouse", "Frame", "IsHuman", "PlayerCount", "Name", "Country", "Index", "Relation", "Visible", "ProductionQueued", "Owner", "Category", "HealthPercent", "OnMap", "Cell", "LandType", "Revealed", "Cost", "Power", "Money", "PowerOutput", "PowerDrain", "IsDefeated", "Type", "GameMode", "Placeable", "Ready", "ChargePercent", "Rank", "Mission", "Moving", "Destination", "Ammo", "Storage", "PassengerCount", "TransportSpaceLeft", "TechLevel", "WeaponReady", "TargetInRange", "CanFireAtTarget", "Online", "UnderConstruction", "Deployed", "Cloaked", "Parasite", "Facing", "TurretFacing", "Experience", "Target", "Height", "Ore", "Obstructed", "Passable.Foot", "Passable.Track", "Passable.Wheel", "Passable.Hover", "Passable.Winged", "Passable.Float", "Passable.Amphibious", "Passable.FloatBeach", "Zone.Normal", "Zone.Crusher", "Zone.Destroyer", "Zone.AmphibiousDestroyer", "Zone.AmphibiousCrusher", "Zone.Amphibious", "Zone.Subterrannean", "Zone.Infantry", "Zone.InfantryDestroyer", "Zone.Fly", "Zone.Water", "Zone.WaterBeach", "Zone.CrusherAll", "Speed", "Sight", "PrimaryWeapon", "SecondaryWeapon", "Damage", "Range", "ROF", "Factory.Building.Type", "Factory.Building.Progress", "Factory.Building.Ready", "Factory.Building.Queued", "Factory.Defense.Type", "Factory.Defense.Progress", "Factory.Defense.Ready", "Factory.Defense.Queued", "Factory.Infantry.Type", "Factory.Infantry.Progress", "Factory.Infantry.Ready", "Factory.Infantry.Queued", "Factory.Vehicle.Type", "Factory.Vehicle.Progress", "Factory.Vehicle.Ready", "Factory.Vehicle.Queued", "Factory.Naval.Type", "Factory.Naval.Progress", "Factory.Naval.Ready", "Factory.Naval.Queued", "Factory.Aircraft.Type", "Factory.Aircraft.Progress", "Factory.Aircraft.Ready", "Factory.Aircraft.Queued"];
pub const RELATION_SELF: i64 = 0;
pub const RELATION_ALLY: i64 = 1;
pub const RELATION_ENEMY: i64 = 2;
pub const RELATION_NEUTRAL: i64 = 3;
pub const TABLE_ACTION: i32 = 1;
pub const TABLE_PROPERTY: i32 = 2;
pub const TABLE_NAME_KIND: i32 = 3;
pub const TABLE_SCOPE: i32 = 4;
pub const FACTORY_BUILDING: i32 = 0;
pub const FACTORY_DEFENSE: i32 = 1;
pub const FACTORY_INFANTRY: i32 = 2;
pub const FACTORY_VEHICLE: i32 = 3;
pub const FACTORY_NAVAL: i32 = 4;
pub const FACTORY_AIRCRAFT: i32 = 5;
pub const NAME_STRING: i32 = 18;
pub const NAME_TECHNO_TYPE: i32 = 0;
pub const NAME_PROPERTY: i32 = 19;
pub const NAME_SUPER_WEAPON: i32 = 7;
pub const NAME_COUNTRY: i32 = 11;
pub const NAME_ACTION_KIND: i32 = 21;
pub const NAME_NOTIFY: i32 = 16;
pub const NAME_MODULE_ACTION: i32 = 17;
pub const REF_GLOBAL: i64 = 1125899906842624;
pub const REF_CELL: i64 = 562949953421312;
pub const REF_TYPE: i64 = 281474976710656;
pub const REF_SUPER: i64 = 70368744177664;
pub const REF_COUNTRY_TYPE: i64 = 281522221350912;
pub const REF_SUPER_TYPE: i64 = 281505041481728;
pub const REF_HOUSE: i64 = 140737488355328;
pub const CMD_MOVE: i32 = 0;
pub const CMD_MOVE_TO_OBJECT: i32 = 1;
pub const CMD_STOP: i32 = 2;
pub const CMD_ATTACK: i32 = 3;
pub const CMD_ATTACK_MOVE: i32 = 4;
pub const CMD_GUARD: i32 = 5;
pub const CMD_DEPLOY_MCV: i32 = 6;
pub const CMD_UNDEPLOY_BUILDING: i32 = 7;
pub const CMD_SET_RALLY: i32 = 8;
pub const CMD_QUEUE_PRODUCTION: i32 = 9;
pub const CMD_SUSPEND_PRODUCTION: i32 = 10;
pub const CMD_CANCEL_PRODUCTION_BY_TYPE: i32 = 11;
pub const CMD_PLACE_READY_BUILDING: i32 = 12;
pub const CMD_SELL_BUILDING: i32 = 13;
pub const CMD_TOGGLE_REPAIR: i32 = 14;
pub const CMD_UNLOAD_PASSENGERS: i32 = 16;
pub const CMD_CAPTURE_BUILDING: i32 = 17;
pub const CMD_PLANT_C4: i32 = 18;
pub const CMD_LAUNCH_SUPER_WEAPON: i32 = 19;
pub const CMD_TOGGLE_INFANTRY_DEPLOY: i32 = 20;
pub const CMD_FORCE_ATTACK_CELL: i32 = 21;
pub const CMD_SELL_WALL_AT_CELL: i32 = 22;
pub const CMD_SCATTER: i32 = 23;
pub const CMD_TOGGLE_PRIMARY_FACTORY: i32 = 24;
pub const CMD_ENTER: i32 = 25;
pub const CMD_HARVEST: i32 = 26;
pub const CMD_TAKE_PRODUCT: i32 = 27;
pub const PROP_TYPE: i32 = 0;
pub const PROP_OWNER: i32 = 1;
pub const PROP_CATEGORY: i32 = 2;
pub const PROP_HEALTH_PERCENT: i32 = 5;
pub const PROP_CELL: i32 = 9;
pub const PROP_LAND_TYPE: i32 = 11;
pub const PROP_MISSION: i32 = 12;
pub const PROP_TARGET: i32 = 13;
pub const PROP_RANK: i32 = 14;
pub const PROP_EXPERIENCE: i32 = 15;
pub const PROP_AMMO: i32 = 16;
pub const PROP_STORAGE: i32 = 17;
pub const PROP_PASSENGER_COUNT: i32 = 19;
pub const PROP_TRANSPORT_SPACE_LEFT: i32 = 20;
pub const PROP_CLOAKED: i32 = 25;
pub const PROP_MOVING: i32 = 26;
pub const PROP_FACING: i32 = 27;
pub const PROP_TURRET_FACING: i32 = 28;
pub const PROP_ONLINE: i32 = 30;
pub const PROP_RELATION: i32 = 32;
pub const PROP_TARGET_IN_RANGE: i32 = 34;
pub const PROP_CAN_FIRE_AT_TARGET: i32 = 35;
pub const PROP_PRIMARY_WEAPON: i32 = 50;
pub const PROP_SECONDARY_WEAPON: i32 = 51;
pub const PROP_NAME: i32 = 78;
pub const PROP_COUNTRY: i32 = 79;
pub const PROP_INDEX: i32 = 81;
pub const PROP_MONEY: i32 = 82;
pub const PROP_POWER_OUTPUT: i32 = 83;
pub const PROP_POWER_DRAIN: i32 = 84;
pub const PROP_TECH_LEVEL: i32 = 86;
pub const PROP_IS_DEFEATED: i32 = 87;
pub const PROP_IS_HUMAN: i32 = 88;
pub const PROP_HEIGHT: i32 = 93;
pub const PROP_ORE: i32 = 95;
pub const PROP_REVEALED: i32 = 96;
pub const PROP_PLACEABLE: i32 = 97;
pub const PROP_DAMAGE: i32 = 102;
pub const PROP_ROF: i32 = 103;
pub const PROP_RANGE: i32 = 106;
pub const PROP_COST: i32 = 116;
pub const PROP_SPEED: i32 = 117;
pub const PROP_POWER: i32 = 124;
pub const PROP_SIGHT: i32 = 128;
pub const PROP_FRAME: i32 = 132;
pub const PROP_GAME_MODE: i32 = 134;
pub const PROP_PLAYER_COUNT: i32 = 135;
pub const PROP_READY: i32 = 148;
pub const PROP_CHARGE_PERCENT: i32 = 149;
pub const PROP_VISIBLE: i32 = 156;
pub const PROP_PASSABLE_FOOT: i32 = 173;
pub const PROP_PASSABLE_TRACK: i32 = 174;
pub const PROP_PASSABLE_WHEEL: i32 = 175;
pub const PROP_PASSABLE_HOVER: i32 = 176;
pub const PROP_PASSABLE_WINGED: i32 = 177;
pub const PROP_PASSABLE_FLOAT: i32 = 178;
pub const PROP_PASSABLE_AMPHIBIOUS: i32 = 179;
pub const PROP_PASSABLE_FLOAT_BEACH: i32 = 180;
pub const PROP_DESTINATION: i32 = 181;
pub const PROP_WEAPON_READY: i32 = 182;
pub const PROP_DEPLOYED: i32 = 183;
pub const PROP_UNDER_CONSTRUCTION: i32 = 184;
pub const PROP_PARASITE: i32 = 185;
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
pub const PROP_ZONE_NORMAL: i32 = 213;
pub const PROP_ZONE_CRUSHER: i32 = 214;
pub const PROP_ZONE_DESTROYER: i32 = 215;
pub const PROP_ZONE_AMPHIBIOUS_DESTROYER: i32 = 216;
pub const PROP_ZONE_AMPHIBIOUS_CRUSHER: i32 = 217;
pub const PROP_ZONE_AMPHIBIOUS: i32 = 218;
pub const PROP_ZONE_SUBTERRANNEAN: i32 = 219;
pub const PROP_ZONE_INFANTRY: i32 = 220;
pub const PROP_ZONE_INFANTRY_DESTROYER: i32 = 221;
pub const PROP_ZONE_FLY: i32 = 222;
pub const PROP_ZONE_WATER: i32 = 223;
pub const PROP_ZONE_WATER_BEACH: i32 = 224;
pub const PROP_ZONE_CRUSHER_ALL: i32 = 225;
pub const PROP_OBSTRUCTED: i32 = 226;
pub const PROP_PRODUCTION_QUEUED: i32 = 234;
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
pub const SCOPE_TYPES: i32 = 3;
pub const SCOPE_SUPER_WEAPONS: i32 = 8;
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
pub const RULE_SPEED_TYPE: i32 = 94;
pub const RULE_MOVEMENT_ZONE: i32 = 95;
pub const RULE_ADJACENT: i32 = 96;
pub const RULE_BASE_PROVIDER: i32 = 97;
pub const RULE_LAND_COSTS: i32 = 98;
pub const RULE_FOUNDATION: i32 = 111;
pub const VISUAL_PROJECTILE: i32 = 1000200000;
pub const VISUAL_TIMER: i32 = 1000210000;
pub const VISUAL_RECEIPT: i32 = 1000220000;
pub const VISUAL_DECK: i32 = 1000300000;
pub const VISUAL_SITE: i32 = 1000600000;
pub const VISUAL_DECKZONE: i32 = 1000900000;
pub const VISUAL_SURVEY: i32 = 1001200000;
pub const VISUAL_OBSTACLE: i32 = 1001200001;
pub const VISUAL_FOUNDATION: i32 = 1100000000;
pub const SUPER_BASE: i32 = 1000000000;
pub const SUPER_STRIDE: i32 = 2;
pub fn room_strings(info: &crate::model::MatchInfo, out: &mut std::collections::BTreeMap<i32, String>) {
    out.insert(4200, format!("ra-arena/match-info-v1/competitorSeats/{}", info.competitor_seats));
    out.insert(4201, format!("ra-arena/match-info-v1/revision/{}", info.revision));
    out.insert(4202, format!("ra-arena/match-info-v1/effectiveFrame/{}", info.effective_frame));
    out.insert(4203, format!("ra-arena/match-info-v1/map.width/{}", info.map.width));
    out.insert(4204, format!("ra-arena/match-info-v1/map.height/{}", info.map.height));
    out.insert(4205, format!("ra-arena/match-info-v1/map.theater/{}", info.map.theater));
    out.insert(4206, format!("ra-arena/match-info-v1/map.coordinates/{}", info.map.coordinates));
    out.insert(4209, format!("ra-arena/match-info-v1/map.name/{}", info.map.name));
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
pub fn supports_kind(table: i32, id: i32) -> bool {
    match table {
        TABLE_PROPERTY => matches!(id, PROP_SEAT_HOUSE | PROP_FRAME | PROP_IS_HUMAN | PROP_PLAYER_COUNT | PROP_NAME | PROP_COUNTRY | PROP_INDEX | PROP_RELATION | PROP_VISIBLE | PROP_PRODUCTION_QUEUED | PROP_OWNER | PROP_CATEGORY | PROP_HEALTH_PERCENT | PROP_ON_MAP | PROP_CELL | PROP_LAND_TYPE | PROP_REVEALED | PROP_COST | PROP_POWER | PROP_MONEY | PROP_POWER_OUTPUT | PROP_POWER_DRAIN | PROP_IS_DEFEATED | PROP_TYPE | PROP_GAME_MODE | PROP_PLACEABLE | PROP_READY | PROP_CHARGE_PERCENT | PROP_RANK | PROP_MISSION | PROP_MOVING | PROP_DESTINATION | PROP_AMMO | PROP_STORAGE | PROP_PASSENGER_COUNT | PROP_TRANSPORT_SPACE_LEFT | PROP_TECH_LEVEL | PROP_WEAPON_READY | PROP_TARGET_IN_RANGE | PROP_CAN_FIRE_AT_TARGET | PROP_ONLINE | PROP_UNDER_CONSTRUCTION | PROP_DEPLOYED | PROP_CLOAKED | PROP_PARASITE | PROP_FACING | PROP_TURRET_FACING | PROP_EXPERIENCE | PROP_TARGET | PROP_HEIGHT | PROP_ORE | PROP_OBSTRUCTED | PROP_PASSABLE_FOOT | PROP_PASSABLE_TRACK | PROP_PASSABLE_WHEEL | PROP_PASSABLE_HOVER | PROP_PASSABLE_WINGED | PROP_PASSABLE_FLOAT | PROP_PASSABLE_AMPHIBIOUS | PROP_PASSABLE_FLOAT_BEACH | PROP_ZONE_NORMAL | PROP_ZONE_CRUSHER | PROP_ZONE_DESTROYER | PROP_ZONE_AMPHIBIOUS_DESTROYER | PROP_ZONE_AMPHIBIOUS_CRUSHER | PROP_ZONE_AMPHIBIOUS | PROP_ZONE_SUBTERRANNEAN | PROP_ZONE_INFANTRY | PROP_ZONE_INFANTRY_DESTROYER | PROP_ZONE_FLY | PROP_ZONE_WATER | PROP_ZONE_WATER_BEACH | PROP_ZONE_CRUSHER_ALL | PROP_SPEED | PROP_SIGHT | PROP_PRIMARY_WEAPON | PROP_SECONDARY_WEAPON | PROP_DAMAGE | PROP_RANGE | PROP_ROF | PROP_FACTORY_BUILDING_TYPE | PROP_FACTORY_BUILDING_PROGRESS | PROP_FACTORY_BUILDING_READY | PROP_FACTORY_BUILDING_QUEUED | PROP_FACTORY_DEFENSE_TYPE | PROP_FACTORY_DEFENSE_PROGRESS | PROP_FACTORY_DEFENSE_READY | PROP_FACTORY_DEFENSE_QUEUED | PROP_FACTORY_INFANTRY_TYPE | PROP_FACTORY_INFANTRY_PROGRESS | PROP_FACTORY_INFANTRY_READY | PROP_FACTORY_INFANTRY_QUEUED | PROP_FACTORY_VEHICLE_TYPE | PROP_FACTORY_VEHICLE_PROGRESS | PROP_FACTORY_VEHICLE_READY | PROP_FACTORY_VEHICLE_QUEUED | PROP_FACTORY_NAVAL_TYPE | PROP_FACTORY_NAVAL_PROGRESS | PROP_FACTORY_NAVAL_READY | PROP_FACTORY_NAVAL_QUEUED | PROP_FACTORY_AIRCRAFT_TYPE | PROP_FACTORY_AIRCRAFT_PROGRESS | PROP_FACTORY_AIRCRAFT_READY | PROP_FACTORY_AIRCRAFT_QUEUED),
        TABLE_SCOPE => matches!(id, SCOPE_OBJECTS | SCOPE_HOUSES | SCOPE_CELLS | SCOPE_SUPER_WEAPONS | SCOPE_TYPES),
        TABLE_NAME_KIND => matches!(id, NAME_STRING | NAME_TECHNO_TYPE | NAME_PROPERTY | NAME_SUPER_WEAPON | NAME_COUNTRY | NAME_ACTION_KIND | NAME_NOTIFY | NAME_MODULE_ACTION),
        _ => false,
    }
}
pub fn object_filter(id: i32) -> bool {
    matches!(id, PROP_MISSION | PROP_MOVING | PROP_DESTINATION | PROP_AMMO | PROP_RANK | PROP_STORAGE | PROP_PASSENGER_COUNT | PROP_TRANSPORT_SPACE_LEFT | PROP_OWNER | PROP_RELATION | PROP_VISIBLE | PROP_HEALTH_PERCENT | PROP_ON_MAP | PROP_CELL | PROP_CATEGORY | PROP_TYPE | PROP_WEAPON_READY | PROP_TARGET_IN_RANGE | PROP_CAN_FIRE_AT_TARGET | PROP_ONLINE | PROP_UNDER_CONSTRUCTION | PROP_DEPLOYED | PROP_CLOAKED | PROP_PARASITE | PROP_FACING | PROP_TURRET_FACING | PROP_EXPERIENCE | PROP_TARGET)
}
pub fn alternate_candidate(id: i32, kind: &str) -> bool {
    match id {
        CMD_ATTACK => matches!(kind, "disguise" | "repair_vehicle" | "force_attack"),
        CMD_TOGGLE_REPAIR => matches!(kind, "stop_repair"),
        CMD_CAPTURE_BUILDING => matches!(kind, "infiltrate" | "engineer_repair"),
        _ => false,
    }
}
pub fn candidate_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_MOVE => Some("move"),
        CMD_ATTACK_MOVE => Some("attack_move"),
        CMD_ATTACK => Some("attack"),
        CMD_DEPLOY_MCV => Some("deploy"),
        CMD_QUEUE_PRODUCTION => Some("produce"),
        CMD_PLACE_READY_BUILDING => Some("place"),
        CMD_UNDEPLOY_BUILDING => Some("undeploy"),
        CMD_SUSPEND_PRODUCTION => Some("hold"),
        CMD_CANCEL_PRODUCTION_BY_TYPE => Some("cancel"),
        CMD_SELL_BUILDING => Some("sell"),
        CMD_TOGGLE_REPAIR => Some("repair"),
        CMD_UNLOAD_PASSENGERS => Some("unload"),
        CMD_CAPTURE_BUILDING => Some("capture"),
        CMD_TOGGLE_INFANTRY_DEPLOY => Some("deploy"),
        CMD_FORCE_ATTACK_CELL => Some("force_attack"),
        CMD_SELL_WALL_AT_CELL => Some("sell_wall"),
        CMD_ENTER => Some("board"),
        CMD_HARVEST => Some("harvest"),
        _ => None,
    }
}
pub fn request_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_MOVE => Some("move"),
        CMD_ATTACK_MOVE => Some("attack_move"),
        CMD_STOP => Some("stop"),
        CMD_MOVE_TO_OBJECT => Some("move_target"),
        CMD_GUARD => Some("guard"),
        CMD_SET_RALLY => Some("set_rally"),
        CMD_CAPTURE_BUILDING => Some("garrison"),
        CMD_PLANT_C4 => Some("plant_c4"),
        CMD_LAUNCH_SUPER_WEAPON => Some("superweapon"),
        CMD_FORCE_ATTACK_CELL => Some("fire_ground"),
        CMD_SCATTER => Some("scatter"),
        CMD_TOGGLE_PRIMARY_FACTORY => Some("primary_factory"),
        CMD_ENTER => Some("enter"),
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
pub fn cell_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_GUARD => Some("guard_cell"),
        CMD_FORCE_ATTACK_CELL => Some("turret_fire"),
        _ => None,
    }
}
pub fn object_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_GUARD => Some("guard_target"),
        CMD_ENTER => Some("board"),
        _ => None,
    }
}
pub fn resume_kind(id: i32) -> Option<&'static str> {
    match id {
        CMD_QUEUE_PRODUCTION => Some("resume"),
        _ => None,
    }
}
