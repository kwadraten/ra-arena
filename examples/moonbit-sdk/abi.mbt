// Generated from VERA20K wasm-ext and protocol/profiles/wasm.toml. Do not edit.
pub const OBJECTIVE_DEADLINE_STRING : Int = 4096
pub const RELATION_SELF : Int64 = 0L
pub const RELATION_ALLY : Int64 = 1L
pub const RELATION_ENEMY : Int64 = 2L
pub const RELATION_NEUTRAL : Int64 = 3L
pub const TABLE_ACTION : Int = 1
pub const TABLE_PROPERTY : Int = 2
pub const TABLE_NAME_KIND : Int = 3
pub const TABLE_SCOPE : Int = 4
pub const FACTORY_BUILDING : Int = 0
pub const FACTORY_DEFENSE : Int = 1
pub const FACTORY_INFANTRY : Int = 2
pub const FACTORY_VEHICLE : Int = 3
pub const FACTORY_NAVAL : Int = 4
pub const FACTORY_AIRCRAFT : Int = 5
pub const NAME_STRING : Int = 18
pub const NAME_TECHNO_TYPE : Int = 0
pub const NAME_PROPERTY : Int = 19
pub const NAME_SUPER_WEAPON : Int = 7
pub const NAME_COUNTRY : Int = 11
pub const NAME_ACTION_KIND : Int = 21
pub const NAME_NOTIFY : Int = 16
pub const NAME_MODULE_ACTION : Int = 17
pub const REF_GLOBAL : Int64 = 1125899906842624L
pub const REF_CELL : Int64 = 562949953421312L
pub const REF_TYPE : Int64 = 281474976710656L
pub const REF_SUPER : Int64 = 70368744177664L
pub const REF_COUNTRY_TYPE : Int64 = 281522221350912L
pub const REF_SUPER_TYPE : Int64 = 281505041481728L
pub const REF_HOUSE : Int64 = 140737488355328L
pub const CMD_MOVE : Int = 0
pub const CMD_MOVE_TO_OBJECT : Int = 1
pub const CMD_STOP : Int = 2
pub const CMD_ATTACK : Int = 3
pub const CMD_ATTACK_MOVE : Int = 4
pub const CMD_GUARD : Int = 5
pub const CMD_DEPLOY_MCV : Int = 6
pub const CMD_UNDEPLOY_BUILDING : Int = 7
pub const CMD_SET_RALLY : Int = 8
pub const CMD_QUEUE_PRODUCTION : Int = 9
pub const CMD_SUSPEND_PRODUCTION : Int = 10
pub const CMD_CANCEL_PRODUCTION_BY_TYPE : Int = 11
pub const CMD_PLACE_READY_BUILDING : Int = 12
pub const CMD_SELL_BUILDING : Int = 13
pub const CMD_TOGGLE_REPAIR : Int = 14
pub const CMD_UNLOAD_PASSENGERS : Int = 16
pub const CMD_CAPTURE_BUILDING : Int = 17
pub const CMD_PLANT_C4 : Int = 18
pub const CMD_LAUNCH_SUPER_WEAPON : Int = 19
pub const CMD_TOGGLE_INFANTRY_DEPLOY : Int = 20
pub const CMD_FORCE_ATTACK_CELL : Int = 21
pub const CMD_SELL_WALL_AT_CELL : Int = 22
pub const CMD_SCATTER : Int = 23
pub const CMD_TOGGLE_PRIMARY_FACTORY : Int = 24
pub const CMD_ENTER : Int = 25
pub const CMD_HARVEST : Int = 26
pub const CMD_TAKE_PRODUCT : Int = 27
pub const PROP_TYPE : Int = 0
pub const PROP_OWNER : Int = 1
pub const PROP_CATEGORY : Int = 2
pub const PROP_HEALTH_PERCENT : Int = 5
pub const PROP_CELL : Int = 9
pub const PROP_LAND_TYPE : Int = 11
pub const PROP_MISSION : Int = 12
pub const PROP_TARGET : Int = 13
pub const PROP_RANK : Int = 14
pub const PROP_EXPERIENCE : Int = 15
pub const PROP_AMMO : Int = 16
pub const PROP_STORAGE : Int = 17
pub const PROP_PASSENGER_COUNT : Int = 19
pub const PROP_TRANSPORT_SPACE_LEFT : Int = 20
pub const PROP_CLOAKED : Int = 25
pub const PROP_MOVING : Int = 26
pub const PROP_FACING : Int = 27
pub const PROP_TURRET_FACING : Int = 28
pub const PROP_ONLINE : Int = 30
pub const PROP_RELATION : Int = 32
pub const PROP_TARGET_IN_RANGE : Int = 34
pub const PROP_CAN_FIRE_AT_TARGET : Int = 35
pub const PROP_PRIMARY_WEAPON : Int = 50
pub const PROP_SECONDARY_WEAPON : Int = 51
pub const PROP_NAME : Int = 78
pub const PROP_COUNTRY : Int = 79
pub const PROP_INDEX : Int = 81
pub const PROP_MONEY : Int = 82
pub const PROP_POWER_OUTPUT : Int = 83
pub const PROP_POWER_DRAIN : Int = 84
pub const PROP_TECH_LEVEL : Int = 86
pub const PROP_IS_DEFEATED : Int = 87
pub const PROP_IS_HUMAN : Int = 88
pub const PROP_HEIGHT : Int = 93
pub const PROP_ORE : Int = 95
pub const PROP_REVEALED : Int = 96
pub const PROP_PLACEABLE : Int = 97
pub const PROP_DAMAGE : Int = 102
pub const PROP_ROF : Int = 103
pub const PROP_RANGE : Int = 106
pub const PROP_COST : Int = 116
pub const PROP_SPEED : Int = 117
pub const PROP_POWER : Int = 124
pub const PROP_SIGHT : Int = 128
pub const PROP_FRAME : Int = 132
pub const PROP_GAME_MODE : Int = 134
pub const PROP_PLAYER_COUNT : Int = 135
pub const PROP_READY : Int = 148
pub const PROP_CHARGE_PERCENT : Int = 149
pub const PROP_VISIBLE : Int = 156
pub const PROP_PASSABLE_FOOT : Int = 173
pub const PROP_PASSABLE_TRACK : Int = 174
pub const PROP_PASSABLE_WHEEL : Int = 175
pub const PROP_PASSABLE_HOVER : Int = 176
pub const PROP_PASSABLE_WINGED : Int = 177
pub const PROP_PASSABLE_FLOAT : Int = 178
pub const PROP_PASSABLE_AMPHIBIOUS : Int = 179
pub const PROP_PASSABLE_FLOAT_BEACH : Int = 180
pub const PROP_DESTINATION : Int = 181
pub const PROP_WEAPON_READY : Int = 182
pub const PROP_DEPLOYED : Int = 183
pub const PROP_UNDER_CONSTRUCTION : Int = 184
pub const PROP_PARASITE : Int = 185
pub const PROP_FACTORY_BUILDING_TYPE : Int = 189
pub const PROP_FACTORY_BUILDING_PROGRESS : Int = 190
pub const PROP_FACTORY_BUILDING_READY : Int = 191
pub const PROP_FACTORY_BUILDING_QUEUED : Int = 192
pub const PROP_FACTORY_DEFENSE_TYPE : Int = 193
pub const PROP_FACTORY_DEFENSE_PROGRESS : Int = 194
pub const PROP_FACTORY_DEFENSE_READY : Int = 195
pub const PROP_FACTORY_DEFENSE_QUEUED : Int = 196
pub const PROP_FACTORY_INFANTRY_TYPE : Int = 197
pub const PROP_FACTORY_INFANTRY_PROGRESS : Int = 198
pub const PROP_FACTORY_INFANTRY_READY : Int = 199
pub const PROP_FACTORY_INFANTRY_QUEUED : Int = 200
pub const PROP_FACTORY_VEHICLE_TYPE : Int = 201
pub const PROP_FACTORY_VEHICLE_PROGRESS : Int = 202
pub const PROP_FACTORY_VEHICLE_READY : Int = 203
pub const PROP_FACTORY_VEHICLE_QUEUED : Int = 204
pub const PROP_FACTORY_NAVAL_TYPE : Int = 205
pub const PROP_FACTORY_NAVAL_PROGRESS : Int = 206
pub const PROP_FACTORY_NAVAL_READY : Int = 207
pub const PROP_FACTORY_NAVAL_QUEUED : Int = 208
pub const PROP_FACTORY_AIRCRAFT_TYPE : Int = 209
pub const PROP_FACTORY_AIRCRAFT_PROGRESS : Int = 210
pub const PROP_FACTORY_AIRCRAFT_READY : Int = 211
pub const PROP_FACTORY_AIRCRAFT_QUEUED : Int = 212
pub const PROP_ZONE_NORMAL : Int = 213
pub const PROP_ZONE_CRUSHER : Int = 214
pub const PROP_ZONE_DESTROYER : Int = 215
pub const PROP_ZONE_AMPHIBIOUS_DESTROYER : Int = 216
pub const PROP_ZONE_AMPHIBIOUS_CRUSHER : Int = 217
pub const PROP_ZONE_AMPHIBIOUS : Int = 218
pub const PROP_ZONE_SUBTERRANNEAN : Int = 219
pub const PROP_ZONE_INFANTRY : Int = 220
pub const PROP_ZONE_INFANTRY_DESTROYER : Int = 221
pub const PROP_ZONE_FLY : Int = 222
pub const PROP_ZONE_WATER : Int = 223
pub const PROP_ZONE_WATER_BEACH : Int = 224
pub const PROP_ZONE_CRUSHER_ALL : Int = 225
pub const PROP_OBSTRUCTED : Int = 226
pub const PROP_PRODUCTION_QUEUED : Int = 234
pub const PROP_ON_MAP : Int = 239
pub const PROP_SEAT_HOUSE : Int = 240
pub const CATEGORY_INFANTRY : Int64 = 0L
pub const CATEGORY_UNIT : Int64 = 1L
pub const CATEGORY_AIRCRAFT : Int64 = 2L
pub const CATEGORY_STRUCTURE : Int64 = 3L
pub const STATUS_OK : Int = 0
pub const STATUS_GONE : Int = 1
pub const STATUS_NOT_FOUND : Int = 2
pub const STATUS_REFUSED : Int = 3
pub const STATUS_UNSUPPORTED : Int = 4
pub const SCOPE_OBJECTS : Int = 0
pub const SCOPE_HOUSES : Int = 1
pub const SCOPE_CELLS : Int = 2
pub const SCOPE_TYPES : Int = 3
pub const SCOPE_SUPER_WEAPONS : Int = 8
#unsafe_skip_stub_check
#borrow(a0)
extern "wasm" fn raw_log(a0 : Bytes, a1 : Int) -> Unit = "vera:sim@1.0" "log"
extern "wasm" fn raw_has_kind(a0 : Int, a1 : Int) -> Int = "vera:sim@1.0" "has_kind"
extern "wasm" fn raw_frame() -> Int = "vera:sim@1.0" "frame"
#unsafe_skip_stub_check
#borrow(a2)
extern "wasm" fn raw_get(a0 : Int64, a1 : Int, a2 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "get"
#unsafe_skip_stub_check
#borrow(a0, a2, a4, a5)
extern "wasm" fn raw_get_many(a0 : FixedArray[Int64], a1 : Int, a2 : FixedArray[Int], a3 : Int, a4 : FixedArray[Int64], a5 : FixedArray[Int]) -> Int = "vera:sim@1.0" "get_many"
#unsafe_skip_stub_check
#borrow(a0, a2, a4)
extern "wasm" fn raw_find(a0 : FixedArray[Int64], a1 : Int, a2 : FixedArray[Int64], a3 : Int, a4 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "find"
#unsafe_skip_stub_check
#borrow(a1)
extern "wasm" fn raw_order(a0 : Int64, a1 : FixedArray[Int64], a2 : Int) -> Int = "vera:sim@1.0" "order"
#unsafe_skip_stub_check
#borrow(a1, a3)
extern "wasm" fn raw_lookup(a0 : Int, a1 : Bytes, a2 : Int, a3 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "lookup"
#unsafe_skip_stub_check
#borrow(a2, a4)
extern "wasm" fn raw_name_of(a0 : Int, a1 : Int, a2 : Bytes, a3 : Int, a4 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "name_of"
#unsafe_skip_stub_check
#borrow(a2)
extern "wasm" fn raw_random(a0 : Int, a1 : Int, a2 : FixedArray[Int]) -> Int = "vera:sim@1.0" "random"
pub const GRID_BASE : Int = 100000
pub const GRID_SIDE : Int = 512
pub const GRID_STRIDE : Int = 3
pub const GRID_EXPLORED : Int = 16
pub const GRID_VISIBLE : Int = 32
pub const GRID_GEMS : Int = 64
pub const RULE_BASE : Int = 1000000
pub const RULE_STRIDE : Int = 128
pub const RULE_BUILD_FRAMES : Int = 0
pub fn rule_build_frames(code : Bytes) -> Int? { rule_number(code, RULE_BUILD_FRAMES) }
pub const RULE_BUILD_LIMIT : Int = 1
pub fn rule_build_limit(code : Bytes) -> Int? { rule_number(code, RULE_BUILD_LIMIT) }
pub const RULE_TECH_LEVEL : Int = 2
pub fn rule_tech_level(code : Bytes) -> Int? { rule_number(code, RULE_TECH_LEVEL) }
pub const RULE_PREREQUISITES : Int = 3
pub fn rule_prerequisites_count(code : Bytes) -> Int? { rule_number(code, RULE_PREREQUISITES) }
pub fn rule_prerequisites_at(code : Bytes, index : Int) -> Bytes? { rule_element(code, RULE_PREREQUISITES, index) }
pub const RULE_FACTORIES : Int = 68
pub fn rule_factories_count(code : Bytes) -> Int? { rule_number(code, RULE_FACTORIES) }
pub fn rule_factories_at(code : Bytes, index : Int) -> Bytes? { rule_element(code, RULE_FACTORIES, index) }
pub const RULE_CAPABILITIES : Int = 77
pub fn rule_capabilities_count(code : Bytes) -> Int? { rule_number(code, RULE_CAPABILITIES) }
pub fn rule_capabilities_at(code : Bytes, index : Int) -> Bytes? { rule_element(code, RULE_CAPABILITIES, index) }
pub const RULE_SPEED_TYPE : Int = 94
pub fn rule_speed_type(code : Bytes) -> Int? { rule_number(code, RULE_SPEED_TYPE) }
pub const RULE_MOVEMENT_ZONE : Int = 95
pub fn rule_movement_zone(code : Bytes) -> Int? { rule_number(code, RULE_MOVEMENT_ZONE) }
pub const RULE_ADJACENT : Int = 96
pub fn rule_adjacent(code : Bytes) -> Int? { rule_number(code, RULE_ADJACENT) }
pub const RULE_BASE_PROVIDER : Int = 97
pub fn rule_base_provider(code : Bytes) -> Int? { rule_number(code, RULE_BASE_PROVIDER) }
pub const RULE_LAND_COSTS : Int = 98
pub fn rule_land_costs_count(code : Bytes) -> Int? { rule_number(code, RULE_LAND_COSTS) }
pub fn rule_land_costs_at(code : Bytes, index : Int) -> Int? { rule_integer_at(code, RULE_LAND_COSTS, index) }
pub const RULE_FOUNDATION : Int = 111
pub fn rule_foundation_count(code : Bytes) -> Int? { rule_number(code, RULE_FOUNDATION) }
pub fn rule_foundation_at(code : Bytes, index : Int) -> Int? { rule_integer_at(code, RULE_FOUNDATION, index) }
pub const VISUAL_PROJECTILE : Int = 1000200000
pub const VISUAL_TIMER : Int = 1000210000
pub const VISUAL_RECEIPT : Int = 1000220000
pub const VISUAL_DECK : Int = 1000300000
pub const VISUAL_SITE : Int = 1000600000
pub const VISUAL_DECKZONE : Int = 1000900000
pub const VISUAL_SURVEY : Int = 1001200000
pub const VISUAL_OBSTACLE : Int = 1001200001
pub const VISUAL_FOUNDATION : Int = 1100000000
pub const SUPER_BASE : Int = 1000000000
pub const SUPER_STRIDE : Int = 2
pub fn competitor_seats() -> Int? { room_number(4200, b"ra-arena/match-info-v1/competitorSeats/") }
pub fn revision() -> Int? { room_number(4201, b"ra-arena/match-info-v1/revision/") }
pub fn effective_frame() -> Int? { room_number(4202, b"ra-arena/match-info-v1/effectiveFrame/") }
pub fn map_width() -> Int? { room_number(4203, b"ra-arena/match-info-v1/map.width/") }
pub fn map_height() -> Int? { room_number(4204, b"ra-arena/match-info-v1/map.height/") }
pub fn map_theater() -> Bytes? { named_bytes(4205, b"ra-arena/match-info-v1/map.theater/") }
pub fn map_theater_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/map.theater/" + value) }
pub fn map_coordinates() -> Bytes? { named_bytes(4206, b"ra-arena/match-info-v1/map.coordinates/") }
pub fn map_coordinates_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/map.coordinates/" + value) }
pub fn map_name() -> Bytes? { named_bytes(4209, b"ra-arena/match-info-v1/map.name/") }
pub fn map_name_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/map.name/" + value) }
pub fn mode_original_row() -> Int? { room_number(4207, b"ra-arena/match-info-v1/mode.originalRow/") }
pub fn rules_state() -> Bytes? { named_bytes(4208, b"ra-arena/match-info-v1/rulesState/") }
pub fn rules_state_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/rulesState/" + value) }
pub fn mode_domain() -> Bytes? { named_bytes(4250, b"ra-arena/match-info-v1/mode.domain/") }
pub fn mode_domain_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/mode.domain/" + value) }
pub fn mode_id() -> Bytes? { named_bytes(4251, b"ra-arena/match-info-v1/mode.id/") }
pub fn mode_id_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/mode.id/" + value) }
pub fn mode_mode_class() -> Bytes? { named_bytes(4252, b"ra-arena/match-info-v1/mode.modeClass/") }
pub fn mode_mode_class_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/mode.modeClass/" + value) }
pub fn objective_state() -> Bytes? { named_bytes(4253, b"ra-arena/match-info-v1/objectiveState/") }
pub fn objective_state_is(value : Bytes) -> Bool { has_public_string(b"ra-arena/match-info-v1/objectiveState/" + value) }
pub fn initial_starting_credits() -> Int? { room_number(4210, b"ra-arena/match-info-v1/initialOptions.startingCredits/") }
pub fn initial_unit_count() -> Int? { room_number(4211, b"ra-arena/match-info-v1/initialOptions.unitCount/") }
pub fn initial_bases() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.bases/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.bases/false") { return Some(false) }
  None
}
pub fn initial_tech_level() -> Int? { room_number(4213, b"ra-arena/match-info-v1/initialOptions.techLevel/") }
pub fn initial_short_game() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.shortGame/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.shortGame/false") { return Some(false) }
  None
}
pub fn initial_super_weapons() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.superWeapons/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.superWeapons/false") { return Some(false) }
  None
}
pub fn initial_mcv_redeploy() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.mcvRedeploy/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.mcvRedeploy/false") { return Some(false) }
  None
}
pub fn initial_ally_change_allowed() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.allyChangeAllowed/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.allyChangeAllowed/false") { return Some(false) }
  None
}
pub fn initial_build_off_ally() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.buildOffAlly/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.buildOffAlly/false") { return Some(false) }
  None
}
pub fn initial_shroud() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.shroud/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.shroud/false") { return Some(false) }
  None
}
pub fn initial_fog_of_war() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.fogOfWar/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/initialOptions.fogOfWar/false") { return Some(false) }
  None
}
pub fn current_starting_credits() -> Int? { room_number(4230, b"ra-arena/match-info-v1/currentOptions.startingCredits/") }
pub fn current_unit_count() -> Int? { room_number(4231, b"ra-arena/match-info-v1/currentOptions.unitCount/") }
pub fn current_bases() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.bases/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.bases/false") { return Some(false) }
  None
}
pub fn current_tech_level() -> Int? { room_number(4233, b"ra-arena/match-info-v1/currentOptions.techLevel/") }
pub fn current_short_game() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.shortGame/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.shortGame/false") { return Some(false) }
  None
}
pub fn current_super_weapons() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.superWeapons/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.superWeapons/false") { return Some(false) }
  None
}
pub fn current_mcv_redeploy() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.mcvRedeploy/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.mcvRedeploy/false") { return Some(false) }
  None
}
pub fn current_ally_change_allowed() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.allyChangeAllowed/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.allyChangeAllowed/false") { return Some(false) }
  None
}
pub fn current_build_off_ally() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.buildOffAlly/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.buildOffAlly/false") { return Some(false) }
  None
}
pub fn current_shroud() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.shroud/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.shroud/false") { return Some(false) }
  None
}
pub fn current_fog_of_war() -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.fogOfWar/true") { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/currentOptions.fogOfWar/false") { return Some(false) }
  None
}
pub fn objective_id(index : Int) -> Bytes? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  named_bytes(4400 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/id/")
}
pub fn objective_kind(index : Int) -> Bytes? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  named_bytes(4401 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/kind/")
}
pub fn objective_stage(index : Int) -> Int? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  room_number(4402 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/stage/")
}
pub fn objective_status(index : Int) -> Bytes? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  named_bytes(4403 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/status/")
}
pub fn objective_source(index : Int) -> Bytes? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  named_bytes(4404 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/source/")
}
pub fn objective_public_target(index : Int) -> Bytes? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  named_bytes(4405 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/publicTarget/")
}
pub fn objective_deadline_frame(index : Int) -> Int? {
  guard index >= 0 && index < 9 && has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  room_number(4406 + index * 8, b"ra-arena/objective-v1/" + Bytes::make(1, (48 + index).to_byte()) + b"/deadlineFrame/")
}
