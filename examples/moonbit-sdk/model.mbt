// Generated from protocol/types.toml by tools/protocol-codegen/generate.py. Do not edit.
///|
pub(all) struct BotUnit {
  id : String
  x : Int
  y : Int
  category : String?
  type_ : String?
  health : Int?
  mode : String?
  capabilities : Array[String]?
  cargo : Int?
  occupants : Int?
  capacity : Int?
  owner : String?
  veterancy : Int?
  passenger_size_used : Int?
  mission : String?
  moving : Bool?
  destination_x : Int?
  destination_y : Int?
  ammo : Int?
  max_ammo : Int?
  reloading : Bool?
  passengers : Array[String]?
  weapon_ready : Bool?
  target : String?
  target_x : Int?
  target_y : Int?
  target_in_range : Bool?
  can_fire_at_target : Bool?
  online : Bool?
  under_construction : Bool?
  deployed : Bool?
  cloaked : Bool?
  parasite : Bool?
  facing : Int?
  turret_facing : Int?
  experience : Int?
  experience_bits : Int?
}

///|
pub(all) struct Economy {
  credits : Int
  power_output : Int
  power_drain : Int
}

///|
pub(all) struct TerrainCell {
  x : Int
  y : Int
  kind : Int
  gems : Bool?
  object_ : String?
  overlay : String?
  height : Int?
  bridge_deck : Int?
  obstructed : Bool?
  passable : Int?
  zones : Array[Int]?
  ore : Int?
  site_flags : Int?
  deck_zone : Int?
}

///|
pub(all) struct BotAction {
  id : String
  kind : String
  unit : String?
  x : Int?
  y : Int?
  type_ : String?
  category : String?
  target : String?
}

///|
pub(all) struct Production {
  category : String
  type_ : String
  progress : Int
  state : String
  queued : Int
}

///|
pub(all) struct BotSuperWeapon {
  type_ : String
  target : String
}

///|
pub(all) struct BotPlayer {
  name : String
  country : String?
  human : Bool
  defeated : Bool
  own : Bool
}

///|
pub(all) struct ExploredRow {
  y : Int
  x : Int
  cells : String
}

///|
pub(all) struct BotSuperWeaponTimer {
  type_ : String
  state : String
  frames_remaining : Int
}

///|
pub(all) struct MapInfo {
  name : String
  width : Int
  height : Int
  coordinates : String
  theater : String
}

///|
pub(all) struct GameModeInfo {
  domain : String
  id : String
  mode_class : String
  original_row : Int?
}

///|
pub(all) struct GameOptions {
  starting_credits : Int
  unit_count : Int
  bases : Bool
  tech_level : Int
  short_game : Bool
  super_weapons : Bool
  mcv_redeploy : Bool
  ally_change_allowed : Bool
  build_off_ally : Bool
  shroud : Bool
  fog_of_war : Bool
}

///|
pub(all) struct PublicTypeRule {
  code : String
  access : String
  price : Int?
  build_frames : Int?
  prerequisites : Array[String]?
  factories : Array[String]?
  power : Int?
  tech_level : Int?
  starting_unit : Bool?
  build_limit : Int?
  capabilities : Array[String]?
  speed : Int?
  sight : Int?
  primary_damage : Int?
  primary_range : Int?
  primary_rof : Int?
  secondary_damage : Int?
  secondary_range : Int?
  secondary_rof : Int?
  speed_type : Int?
  movement_zone : Int?
  adjacent : Int?
  base_provider : Bool?
  foundation : Array[Int]?
  land_costs : Array[Int]?
}

///|
pub(all) struct Objective {
  id : String
  kind : String
  stage : Int
  status : String
  source : String
  public_target : String?
  deadline_frame : Int?
}

///|
pub(all) struct MatchInfo {
  revision : Int
  effective_frame : Int
  map : MapInfo
  mode : GameModeInfo
  competitor_seats : Int
  role : String
  initial_options : GameOptions
  current_options : GameOptions
  rules_state : String
  type_rules : Array[PublicTypeRule]
  objective_state : String
  objectives : Array[Objective]
  stock_prerequisites_met : Array[String]?
  base_revision : Int?
}

///|
pub(all) struct PublicTimer {
  player : String
  type_ : String
  display_seconds_remaining : Int
}

///|
pub(all) struct VisibleProjectile {
  x : Int
  y : Int
  z : Int
}

///|
pub(all) struct OrderResult {
  tick : Int
  index : Int
  status : String
  reason : String?
  event : String?
  event_reason : String?
}

///|
pub(all) struct PlacementIndex {
  type_ : String
  category : String
  keys : Array[Int]
}

///|
pub(all) struct IdentityEvent {
  kind : String
  frame : Int
  from_id : String?
  to_id : String?
  cause : String?
}

///|
pub(all) struct ProductionJob {
  job_id : String
  category : String
  type_ : String
  start_frame : Int
  state : String
  products : Array[String]
  tick : Int?
  index : Int?
}

///|
pub(all) struct BotView {
  tick : Int
  frame : Int
  rally : Array[Int]
  units : Array[BotUnit]
  economy : Economy?
  buildings : Array[BotUnit]
  terrain : Array[TerrainCell]
  enemies : Array[BotUnit]
  actions : Array[BotAction]
  production : Array[Production]
  neutral_buildings : Array[BotUnit]
  max_orders_per_step : Int
  superweapons : Array[BotSuperWeapon]?
  players : Array[BotPlayer]?
  allies : Array[BotUnit]?
  explored_terrain : Array[ExploredRow]?
  superweapon_timers : Array[BotSuperWeaponTimer]?
  match_info : MatchInfo?
  enemy_superweapon_timers : Array[PublicTimer]?
  enemy_projectiles : Array[VisibleProjectile]?
  order_results : Array[OrderResult]?
  placeable : Array[PlacementIndex]?
  terrain_status : Int?
  obstacles : Array[Int]?
  identity_events : Array[IdentityEvent]?
  production_jobs : Array[ProductionJob]?
}

///|
pub const DEFAULT_BOT_VIEW_MAX_ORDERS_PER_STEP : Int = 1