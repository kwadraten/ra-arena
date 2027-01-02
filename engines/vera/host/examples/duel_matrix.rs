//! Engine-simulated unit duel matrix (VERA20K / ra-arena-vera).
//!
//! Benchmark/example driver only: uses the public host API to launch a normal
//! full-rules skirmish scene, spawns equal-size teams of two selected unit
//! types on a clean patch of terrain, issues only Attack orders, advances the
//! real simulation, and records HP/loss/exchange outcomes for each ordered
//! pair and veterancy tier.
//!
//! No production module is modified. Results are append-only JSONL shards so a
//! matrix run can be resumed; `tools/duel-matrix.py` launches shards in
//! parallel and merges/reports them.

#![recursion_limit = "256"]

use std::{
    collections::{HashMap, HashSet},
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use ra_arena_vera::{
    actions::{Checks, Kind, Order},
    config::MatchConfig,
    launch::launch,
    view::observe,
};
use serde_json::{Value, json};
use vera20k_core::{
    map::resolved_terrain::{ResolvedTerrainCell, ResolvedTerrainGrid, zone_class},
    rules::{
        locomotor_type::{MovementZone, SpeedType},
        object_type::ObjectType,
        ruleset::RuleSet,
    },
    sim::{
        command::{Command, CommandEnvelope},
        combat::{TargetKind, veterancy::VeterancyRank},
        intern::InternedId,
        world::{FrameEffects, Simulation, TickLane},
    },
};

/// Ordered list of buildable/combat-capable non-building unit types.
///
/// Provenance: cross-checked against `ini/rulesmd.ini` (TechLevel/Owner/
/// Prerequisite/IsSelectableCombatant) and the 74 non-building candidates in
/// `runtime/ares/rules/p0-v2/mechanisms.json` / `coverage.json`.
///
/// Excluded from the 74 Ares candidates (13):
///   ENGINEER, SPY, SENGINEER, YENGINEER (engineer/spy roles),
///   HARV, CMIN, SMIN (miners / support vehicles),
///   AMCV, SMCV, PCV (unarmed MCVs),
///   SAPC, LCRF, YHVR (unarmed transports).
/// Also excluded unbuildable/scripted armed types outside that set:
///   HIND (TechLevel=-1), scripted aircraft/projectile sub-entities,
///   armed civilian/neutral vehicles, and all buildings.
///
/// LUNR (Lunar Infantry, TechLevel=11 + missing NAPILE prerequisite) is kept
/// because the Ares 74-candidate union includes it; documented as normally
/// unavailable in the report.
const DEFAULT_UNITS: &[&str] = &[
    "E1", "E2", "SHK", "JUMPJET", "GHOST", "YURI", "IVAN", "DESO", "DOG", "CLEG", "CCOMAND",
    "PTROOP", "CIVAN", "YURIPR", "SNIPE", "TANY", "FLAKT", "TERROR", "ADOG", "GGI", "INIT",
    "BORIS", "BRUTE", "VIRUS", "LUNR", "YDOG", "YADOG", "APOC", "HTNK", "MTNK", "CARRIER", "V3",
    "ZEP", "DRON", "HTK", "DEST", "SUB", "AEGIS", "DRED", "SHAD", "SQD", "DLPH", "TNKD", "TTNK",
    "LTNK", "SREF", "HYD", "MGTK", "FV", "DTRUCK", "YTNK", "BFRT", "TELE", "CAOS", "BSUB",
    "SCHP", "MIND", "DISK", "ROBO", "ORCA", "BEAG",
];

const MAP_LAND: &str = "XMP32S8.MAP";
const MAP_WATER: &str = "XMP10S4.MAP";
const MAP_WATER_FALLBACK: &str = "PCOFDUNE.MAP";
const GAP_CELLS: i32 = 10;
const FORMATION_SPACING: i32 = 3;
const WARMUP_FRAMES: usize = 8;
const SETTLE_AFTER_ELIM: usize = 60;
const QUIET_AFTER_ELIM: usize = 30;
const DEFAULT_MAX_FRAMES: usize = 1200;
const DEFAULT_STALL_FRAMES: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Domain {
    Land,
    Water,
    Air,
}

impl Domain {
    fn as_str(self) -> &'static str {
        match self {
            Self::Land => "land",
            Self::Water => "water",
            Self::Air => "air",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pattern {
    Land,
    Water,
    Shore,
}

impl Pattern {
    fn as_str(self) -> &'static str {
        match self {
            Self::Land => "land",
            Self::Water => "water",
            Self::Shore => "shore",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Placement {
    map_name: &'static str,
    pattern: Pattern,
    center_x: u16,
    center_y: u16,
    /// For Shore: true if the land formation line is on the -x side.
    land_left: bool,
    clearance: i32,
}

#[derive(Clone, Debug)]
struct UnitInfo {
    id: String,
    domain: Domain,
    cost: i32,
    strength: i32,
}

struct Args {
    mode: String,
    count: usize,
    out: PathBuf,
    ranks: Vec<u8>,
    units: Vec<String>,
    shard_index: usize,
    shard_count: usize,
    max_frames: usize,
    stall_frames: usize,
    force: bool,
    dump_types: bool,
    scan_only: bool,
    quiet: bool,
    b_first: bool,
    swap_sides: bool,
}

impl Args {
    fn parse() -> Result<Self> {
        let mut mode = "5v5".to_string();
        let mut count: Option<usize> = None;
        let mut out = PathBuf::from("runs/duel-matrix");
        let mut ranks = "0,1,3".to_string();
        let mut units: Option<String> = None;
        let mut shard_index = 0usize;
        let mut shard_count = 1usize;
        let mut max_frames = DEFAULT_MAX_FRAMES;
        let mut stall_frames = DEFAULT_STALL_FRAMES;
        let mut force = false;
        let mut dump_types = false;
        let mut scan_only = false;
        let mut quiet = false;
        let mut b_first = false;
        let mut swap_sides = false;

        let mut it = env::args().skip(1);
        while let Some(arg) = it.next() {
            let mut value = |name: &str| -> Result<String> {
                it.next().with_context(|| format!("{name} requires a value"))
            };
            match arg.as_str() {
                "--mode" => mode = value("--mode")?,
                "--count" => count = Some(value("--count")?.parse()?),
                "--out" => out = PathBuf::from(value("--out")?),
                "--ranks" => ranks = value("--ranks")?,
                "--types" => units = Some(value("--types")?),
                "--shard-index" => shard_index = value("--shard-index")?.parse()?,
                "--shard-count" => shard_count = value("--shard-count")?.parse()?,
                "--max-frames" => max_frames = value("--max-frames")?.parse()?,
                "--stall-frames" => stall_frames = value("--stall-frames")?.parse()?,
                "--force" => force = true,
                "--dump-types" => dump_types = true,
                "--scan" => scan_only = true,
                "--quiet" => quiet = true,
                "--b-first" => b_first = true,
                "--swap-sides" => swap_sides = true,
                "-h" | "--help" => {
                    println!(
                        "Usage: duel_matrix [--mode 5v5|1v1] [--count N] [--ranks 0,1,3] [--out DIR]\n\
                         [--types A,B,...] [--shard-index I --shard-count N] [--force]\n\
                         [--max-frames N] [--stall-frames N] [--dump-types] [--scan] [--quiet]\n\
                         Requires RA_ARENA_GAME_DIR/RA2_DIR or arena.local.json."
                    );
                    std::process::exit(0);
                }
                other => bail!("unknown argument: {other}"),
            }
        }
        let count = count.unwrap_or(match mode.as_str() {
            "1v1" => 1,
            "5v5" => 5,
            other => bail!("unsupported --mode {other}; use 1v1 or 5v5"),
        });
        if count == 0 || count > 16 {
            bail!("--count must be 1..=16");
        }
        if shard_count == 0 || shard_index >= shard_count {
            bail!("invalid shard {shard_index}/{shard_count}");
        }
        let ranks = ranks
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().parse::<u8>().map_err(Into::into))
            .collect::<Result<Vec<_>>>()?;
        if ranks.iter().any(|r| !matches!(r, 0 | 1 | 3)) {
            bail!("--ranks entries must be 0, 1 or 3");
        }
        let units = match units {
            Some(list) => list
                .split(',')
                .map(|s| s.trim().to_uppercase())
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>(),
            None => DEFAULT_UNITS.iter().map(|s| s.to_string()).collect(),
        };
        if units.is_empty() {
            bail!("empty --types list");
        }
        Ok(Self {
            mode,
            count,
            out,
            ranks,
            units,
            shard_index,
            shard_count,
            max_frames,
            stall_frames,
            force,
            dump_types,
            scan_only,
            quiet,
            b_first,
            swap_sides,
        })
    }
}

fn unit_domain(ty: &ObjectType) -> Domain {
    if ty.considered_aircraft || ty.speed_type == SpeedType::Winged {
        Domain::Air
    } else if ty.naval
        || ty.underwater
        || ty.water_bound
        || ty.speed_type == SpeedType::Float
        || ty.movement_zone == MovementZone::Water
    {
        Domain::Water
    } else {
        Domain::Land
    }
}

fn rank_tuple(rank: u8) -> Result<(VeterancyRank, &'static str, u16)> {
    match rank {
        0 => Ok((VeterancyRank::Rookie, "Rookie", 0)),
        1 => Ok((VeterancyRank::Veteran, "Veteran", 100)),
        3 => Ok((VeterancyRank::Elite, "Elite", 200)),
        other => bail!("unsupported rank {other}"),
    }
}

fn fixture_value() -> Result<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-match.json");
    let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    Ok(serde_json::from_str(&text)?)
}

fn config_for_map(fixture: &Value, map_name: &str) -> Result<MatchConfig> {
    let mut v = fixture.clone();
    v["map"] = json!(map_name);
    v["seed"] = json!(42u32);
    v["startingCredits"] = json!(0);
    v["unitCount"] = json!(0);
    v["superweapons"] = json!(false);
    v["shroud"] = json!(false);
    v["fogOfWar"] = json!(false);
    Ok(serde_json::from_value(v)?)
}

fn formation_offsets(count: usize) -> Vec<i32> {
    if count <= 1 {
        return vec![0];
    }
    let span = (count as i32 - 1) * FORMATION_SPACING;
    let start = -(span / 2);
    (0..count as i32).map(|i| start + i * FORMATION_SPACING).collect()
}

fn raw_cell_usable(c: &ResolvedTerrainCell) -> bool {
    !c.outside_playfield && !c.terrain_object_blocks && !c.overlay_blocks
}

fn cell_is_land(c: &ResolvedTerrainCell) -> bool {
    matches!(c.zone_type, zone_class::GROUND | zone_class::BEACH)
        && !c.ground_walk_blocked
        && raw_cell_usable(c)
}

fn cell_is_water(c: &ResolvedTerrainCell) -> bool {
    c.zone_type == zone_class::WATER && raw_cell_usable(c)
}

fn terrain_cell_is(terrain: &ResolvedTerrainGrid, x: i32, y: i32, water: Option<bool>) -> bool {
    let Ok(x) = u16::try_from(x) else { return false };
    let Ok(y) = u16::try_from(y) else { return false };
    let Some(c) = terrain.cell(x, y) else { return false };
    match water {
        Some(true) => cell_is_water(c),
        Some(false) => cell_is_land(c),
        None => cell_is_land(c) || cell_is_water(c),
    }
}

fn scan_placements(
    sim: &Simulation,
    map_name: &'static str,
    pattern: Pattern,
    count: usize,
    gap: i32,
) -> Vec<Placement> {
    let Some(terrain) = sim.resolved_terrain() else {
        return Vec::new();
    };
    let offsets = formation_offsets(count);
    let half_y_unit = offsets.iter().map(|o| o.abs()).max().unwrap_or(0);
    let half_x_unit = gap / 2;
    let margin = 2;
    let bbox_x = half_x_unit + margin;
    let bbox_y = half_y_unit + margin;
    let existing: Vec<(i32, i32)> = sim
        .entities()
        .iter_sorted()
        .map(|(_, e)| (e.position.rx() as i32, e.position.ry() as i32))
        .collect();
    let w = terrain.width() as i32;
    let h = terrain.height() as i32;
    let mut found: Vec<Placement> = Vec::new();
    if w <= 2 * bbox_x || h <= 2 * bbox_y {
        return found;
    }
    for cy in bbox_y..(h - bbox_y) {
        for cx in bbox_x..(w - bbox_x) {
            let clearance = existing
                .iter()
                .map(|&(ex, ey)| (ex - cx).abs().max((ey - cy).abs()))
                .min()
                .unwrap_or(1000);
            if clearance < 10 {
                continue;
            }
            let mut ok = true;
            'bbox: for dy in -bbox_y..=bbox_y {
                for dx in -bbox_x..=bbox_x {
                    let cell_ok = match pattern {
                        Pattern::Land => terrain_cell_is(terrain, cx + dx, cy + dy, Some(false)),
                        Pattern::Water => terrain_cell_is(terrain, cx + dx, cy + dy, Some(true)),
                        Pattern::Shore => terrain_cell_is(terrain, cx + dx, cy + dy, None),
                    };
                    if !cell_ok {
                        ok = false;
                        break 'bbox;
                    }
                }
            }
            if !ok {
                continue;
            }
            match pattern {
                Pattern::Land | Pattern::Water => found.push(Placement {
                    map_name,
                    pattern,
                    center_x: cx as u16,
                    center_y: cy as u16,
                    land_left: true,
                    clearance,
                }),
                Pattern::Shore => {
                    let left_land = offsets.iter().all(|o| {
                        terrain_cell_is(terrain, cx - half_x_unit, cy + o, Some(false))
                    });
                    let left_water = offsets.iter().all(|o| {
                        terrain_cell_is(terrain, cx - half_x_unit, cy + o, Some(true))
                    });
                    let right_land = offsets.iter().all(|o| {
                        terrain_cell_is(terrain, cx + half_x_unit, cy + o, Some(false))
                    });
                    let right_water = offsets.iter().all(|o| {
                        terrain_cell_is(terrain, cx + half_x_unit, cy + o, Some(true))
                    });
                    if left_land && right_water {
                        found.push(Placement {
                            map_name,
                            pattern,
                            center_x: cx as u16,
                            center_y: cy as u16,
                            land_left: true,
                            clearance,
                        });
                    }
                    if left_water && right_land {
                        found.push(Placement {
                            map_name,
                            pattern,
                            center_x: cx as u16,
                            center_y: cy as u16,
                            land_left: false,
                            clearance,
                        });
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| {
        b.clearance
            .cmp(&a.clearance)
            .then_with(|| a.center_y.cmp(&b.center_y))
            .then_with(|| a.center_x.cmp(&b.center_x))
    });
    let mut picked: Vec<Placement> = Vec::new();
    for p in found {
        if picked.iter().all(|q| {
            (q.center_x as i32 - p.center_x as i32)
                .abs()
                .max((q.center_y as i32 - p.center_y as i32).abs())
                > 8
                || q.land_left != p.land_left
        }) {
            picked.push(p);
            if picked.len() >= 24 {
                break;
            }
        }
    }
    picked
}

fn pattern_for(dom_a: Domain, dom_b: Domain) -> Pattern {
    match (dom_a, dom_b) {
        (Domain::Water, Domain::Land) | (Domain::Land, Domain::Water) => Pattern::Shore,
        (Domain::Water, _) | (_, Domain::Water) => Pattern::Water,
        _ => Pattern::Land,
    }
}

fn maps_for(pattern: Pattern) -> &'static [&'static str] {
    match pattern {
        Pattern::Land => &[MAP_LAND],
        Pattern::Water | Pattern::Shore => &[MAP_WATER, MAP_WATER_FALLBACK],
    }
}

fn spawn_axes(p: Placement, dom_a: Domain, gap: i32) -> (u16, u16) {
    let left = (p.center_x as i32 - gap / 2) as u16;
    let right = (p.center_x as i32 + gap / 2) as u16;
    match p.pattern {
        Pattern::Shore => {
            let (land_x, water_x) = if p.land_left { (left, right) } else { (right, left) };
            if dom_a == Domain::Land {
                (land_x, water_x)
            } else {
                (water_x, land_x)
            }
        }
        Pattern::Land | Pattern::Water => (left, right),
    }
}

fn scenario_name(p: Placement) -> &'static str {
    match p.pattern {
        Pattern::Land => "land",
        Pattern::Water => "water",
        Pattern::Shore => {
            if p.land_left {
                "shore_land_left"
            } else {
                "shore_water_left"
            }
        }
    }
}

fn spawn_hp(sim: &Simulation, id: u64) -> (bool, i32) {
    if !sim.entities().is_alive(id) {
        return (false, 0);
    }
    let hp = sim
        .entities()
        .health(id)
        .map(|h| h.current())
        .unwrap_or(0);
    let hp = if hp > 0 { hp } else { 0 };
    (hp > 0, hp)
}

fn entity_pos(sim: &Simulation, id: u64) -> Option<(i32, i32, i32)> {
    sim.entities().get(id).map(|e| {
        (
            e.position.rx() as i32,
            e.position.ry() as i32,
            e.position.z() as i32,
        )
    })
}

fn check_attack(
    sim: &Simulation,
    rules: &RuleSet,
    owner: InternedId,
    actor: u64,
    target: u64,
) -> (Option<Command>, bool, bool, String) {
    let checks = Checks { sim, rules, owner };
    let order = Order::actor(Kind::Attack, actor, target, 0);
    let offered = observe(&checks, 0).offers(&order);
    let action = sim.arena_action_for(owner, actor, TargetKind::Entity(target), false, rules);
    let valid = checks.validate(&order);
    let ok = valid.is_some();
    (valid, offered, ok, format!("{action:?}"))
}

#[derive(Clone, Debug)]
enum Attempt {
    Done(Value),
    SpawnFailed(String),
    Error(String),
}

fn launch_game(
    dir_retail: &Path,
    fixture: &Value,
    map_name: &str,
) -> Result<(ra_arena_vera::launch::Match, u32)> {
    let cfg = config_for_map(fixture, map_name)?;
    let tick_ms = cfg.tick_ms;
    let game = launch(dir_retail, &cfg).with_context(|| format!("launch map {map_name}"))?;
    Ok((game, tick_ms))
}

fn run_attempt(
    dir_retail: &Path,
    fixture: &Value,
    placement: Placement,
    rank: u8,
    info_a: &UnitInfo,
    info_b: &UnitInfo,
    count: usize,
    max_frames: usize,
    stall_frames: usize,
    spawn_b_first: bool,
    swap_sides: bool,
) -> Attempt {
    let started = Instant::now();
    let map_name = placement.map_name;
    let (mut game, tick_ms) = match launch_game(dir_retail, fixture, map_name) {
        Ok(g) => g,
        Err(e) => return Attempt::Error(format!("{e:#}")),
    };
    let rt = &mut game.scene.runtime;
    let (oa, ob) = match game.owners.as_slice() {
        [a, b, ..] => (*a, *b),
        _ => return Attempt::Error("match has fewer than two owners".to_string()),
    };
    let preexisting: HashSet<u64> = rt
        .simulation
        .entities()
        .iter_sorted()
        .map(|(id, _)| id)
        .collect();
    let offsets = formation_offsets(count);
    let (mut ax, mut bx) = spawn_axes(placement, info_a.domain, GAP_CELLS);
    if swap_sides {
        std::mem::swap(&mut ax, &mut bx);
    }
    let cy = placement.center_y as i32;
    let (face_a, face_b) = if ax < bx { (64u8, 192u8) } else { (192u8, 64u8) };
    let rank_enum = match rank_tuple(rank) {
        Ok((r, _, _)) => r,
        Err(e) => return Attempt::Error(format!("{e:#}")),
    };

    let mut ids_a: Vec<u64> = Vec::with_capacity(count);
    let mut ids_b: Vec<u64> = Vec::with_capacity(count);
    for &off in &offsets {
        let y = match u16::try_from(cy + off) {
            Ok(y) => y,
            Err(_) => return Attempt::SpawnFailed(format!("y out of range: {}", cy + off)),
        };
        let order = if spawn_b_first { [1u8, 0u8] } else { [0u8, 1u8] };
        for side in order {
            let (info, owner, x, face) = if side == 0 {
                (info_a, oa, ax, face_a)
            } else {
                (info_b, ob, bx, face_b)
            };
            match rt.simulation.spawn_object_with_map_overlays(
                &info.id,
                owner,
                x,
                y,
                face,
                &rt.resources.rules,
            ) {
                Some(id) => {
                    if side == 0 {
                        ids_a.push(id);
                    } else {
                        ids_b.push(id);
                    }
                }
                None => {
                    return Attempt::SpawnFailed(format!(
                        "spawn {} {} failed at ({x},{y})",
                        if side == 0 { "A" } else { "B" },
                        info.id
                    ));
                }
            }
        }
    }
    for &id in ids_a.iter().chain(ids_b.iter()) {
        let Some(veterancy) = rt.simulation.veterancy_mut(id) else {
            return Attempt::Error(format!("set_rank failed for entity {id}"));
        };
        veterancy.set_rank(rank_enum);
    }
    // Let spawn placement / occupancy publish before reading health and orders.
    for _ in 0..WARMUP_FRAMES {
        if let Err(e) = rt.advance_frame(
            &[],
            tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        ) {
            return Attempt::Error(format!("warmup advance failed: {e:#}"));
        }
    }
    let initial_hp_a: i32 = ids_a.iter().map(|&id| spawn_hp(&rt.simulation, id).1).sum();
    let initial_hp_b: i32 = ids_b.iter().map(|&id| spawn_hp(&rt.simulation, id).1).sum();
    let initial_alive_a = ids_a
        .iter()
        .filter(|&&id| spawn_hp(&rt.simulation, id).0)
        .count();
    let initial_alive_b = ids_b
        .iter()
        .filter(|&&id| spawn_hp(&rt.simulation, id).0)
        .count();
    let initial_positions: HashMap<u64, (i32, i32, i32)> = ids_a
        .iter()
        .chain(ids_b.iter())
        .filter_map(|&id| entity_pos(&rt.simulation, id).map(|p| (id, p)))
        .collect();

    let tick = rt.simulation.session().tick();
    let mut initial_cmds: Vec<CommandEnvelope> = Vec::new();
    let mut a_offered = 0usize;
    let mut b_offered = 0usize;
    let mut a_valid = 0usize;
    let mut b_valid = 0usize;
    let mut a_action = String::new();
    let mut b_action = String::new();
    for i in 0..count.min(ids_a.len()).min(ids_b.len()) {
        let (cmd_a, offered_a, ok_a, action_a) = check_attack(
            &rt.simulation,
            &rt.resources.rules,
            oa,
            ids_a[i],
            ids_b[i],
        );
        if i == 0 {
            a_action = action_a;
        }
        if offered_a {
            a_offered += 1;
        }
        if ok_a {
            a_valid += 1;
        }
        if let Some(payload) = cmd_a {
            initial_cmds.push(CommandEnvelope::new(oa, tick + 1, payload));
        }
        let (cmd_b, offered_b, ok_b, action_b) = check_attack(
            &rt.simulation,
            &rt.resources.rules,
            ob,
            ids_b[i],
            ids_a[i],
        );
        if i == 0 {
            b_action = action_b;
        }
        if offered_b {
            b_offered += 1;
        }
        if ok_b {
            b_valid += 1;
        }
        if let Some(payload) = cmd_b {
            initial_cmds.push(CommandEnvelope::new(ob, tick + 1, payload));
        }
    }

    let make_record = |status: &str,
                       end_reason: &str,
                       timeout: bool,
                       non_engageable: bool,
                       reason: String,
                       frames: usize,
                       rem_a: i32,
                       rem_b: i32,
                       alive_a: usize,
                       alive_b: usize,
                       a_ctrl: usize,
                       b_ctrl: usize,
                       reissued: usize,
                       moved_a: bool,
                       moved_b: bool|
     -> Value {
        let lost_hp_a = (initial_hp_a - rem_a).max(0);
        let lost_hp_b = (initial_hp_b - rem_b).max(0);
        let full_a = info_a.strength.max(1) as f64;
        let full_b = info_b.strength.max(1) as f64;
        let a_lost = lost_hp_a as f64 * info_a.cost as f64 / full_a;
        let b_lost = lost_hp_b as f64 * info_b.cost as f64 / full_b;
        let destroyed_a = initial_alive_a.saturating_sub(alive_a);
        let destroyed_b = initial_alive_b.saturating_sub(alive_b);
        let a_destroyed_credits = destroyed_a as f64 * info_a.cost as f64;
        let b_destroyed_credits = destroyed_b as f64 * info_b.cost as f64;
        let ratio = if a_lost > 1e-9 {
            Some(b_lost / a_lost)
        } else {
            None
        };
        let ratio_kind = if a_lost > 1e-9 {
            "finite"
        } else if b_lost > 1e-9 {
            "inf"
        } else {
            "0/0"
        };
        let ratio_destroyed = if a_destroyed_credits > 1e-9 {
            Some(b_destroyed_credits / a_destroyed_credits)
        } else {
            None
        };
        let ratio_destroyed_kind = if a_destroyed_credits > 1e-9 {
            "finite"
        } else if b_destroyed_credits > 1e-9 {
            "inf"
        } else {
            "0/0"
        };
        let winner = if status == "no_valid_attack_order" {
            "none"
        } else if (a_lost - b_lost).abs() <= 1e-6 {
            "draw"
        } else if a_lost < b_lost {
            "A"
        } else {
            "B"
        };
        let sim_ms = started.elapsed().as_millis() as u64;
        json!({
            "schema": 1,
            "key": format!("{}|{}|{}|{}", mode_str(count), rank, info_a.id, info_b.id),
            "mode": mode_str(count),
            "count": count,
            "rank": rank,
            "rank_raw": rank_tuple(rank).map(|x| x.2).unwrap_or(0),
            "rank_name": rank_tuple(rank).map(|x| x.1).unwrap_or(""),
            "a": info_a.id,
            "b": info_b.id,
            "a_domain": info_a.domain.as_str(),
            "b_domain": info_b.domain.as_str(),
            "map": map_name,
            "scenario": scenario_name(placement),
            "center_x": placement.center_x,
            "center_y": placement.center_y,
            "a_x": ax,
            "b_x": bx,
            "gap_cells": GAP_CELLS,
            "clearance": placement.clearance,
            "a_cost": info_a.cost,
            "b_cost": info_b.cost,
            "a_strength": info_a.strength,
            "b_strength": info_b.strength,
            "a_initial_alive": initial_alive_a,
            "b_initial_alive": initial_alive_b,
            "a_initial_hp": initial_hp_a,
            "b_initial_hp": initial_hp_b,
            "a_remaining_hp": rem_a,
            "b_remaining_hp": rem_b,
            "a_hp_lost": lost_hp_a,
            "b_hp_lost": lost_hp_b,
            "a_alive": alive_a,
            "b_alive": alive_b,
            "a_destroyed": destroyed_a,
            "b_destroyed": destroyed_b,
            "a_lost_credits": a_lost,
            "b_lost_credits": b_lost,
            "a_lost_credits_destroyed": a_destroyed_credits,
            "b_lost_credits_destroyed": b_destroyed_credits,
            "ratio_b_over_a": ratio,
            "ratio_b_over_a_kind": ratio_kind,
            "ratio_destroyed_b_over_a": ratio_destroyed,
            "ratio_destroyed_b_over_a_kind": ratio_destroyed_kind,
            "winner": winner,
            "a_orders_offered": a_offered,
            "b_orders_offered": b_offered,
            "a_orders_valid": a_valid,
            "b_orders_valid": b_valid,
            "a_order_action": a_action,
            "b_order_action": b_action,
            "a_controlled": a_ctrl,
            "b_controlled": b_ctrl,
            "a_moved": moved_a,
            "b_moved": moved_b,
            "reissued_orders": reissued,
            "frames": frames,
            "status": status,
            "end_reason": end_reason,
            "timeout": timeout,
            "non_engageable": non_engageable,
            "reason": reason,
            "sim_ms": sim_ms,
        })
    };

    if a_valid == 0 && b_valid == 0 {
        return Attempt::Done(make_record(
            "no_valid_attack_order",
            "both_sides_no_valid_attack",
            false,
            true,
            "both_sides_have_no_valid_attack_order".to_string(),
            0,
            initial_hp_a,
            initial_hp_b,
            initial_alive_a,
            initial_alive_b,
            0,
            0,
            0,
            false,
            false,
        ));
    }

    let mut target_a: Vec<Option<u64>> = (0..count).map(|i| Some(ids_b[i])).collect();
    let mut target_b: Vec<Option<u64>> = (0..count).map(|i| Some(ids_a[i])).collect();
    let mut orig_ids: Vec<u64> = Vec::with_capacity(count * 2);
    orig_ids.extend(ids_a.iter().copied());
    orig_ids.extend(ids_b.iter().copied());
    let orig_set: HashSet<u64> = orig_ids.iter().copied().collect();
    let mut ever_ctrl_a = vec![false; count];
    let mut ever_ctrl_b = vec![false; count];
    let mut last_hp_dec = 0usize;
    let mut last_progress = 0usize;
    let mut elim_frame: Option<usize> = None;
    let mut prev_total_hp = initial_hp_a + initial_hp_b;
    let mut prev_alive_a = initial_alive_a;
    let mut prev_alive_b = initial_alive_b;
    let mut prev_positions: HashMap<u64, (i32, i32, i32)> = initial_positions.clone();
    let mut prev_extra_count = 0usize;
    let mut reissued = 0usize;
    let mut moved_a = false;
    let mut moved_b = false;
    let mut any_damage = false;
    let mut frames_executed = 0usize;
    let mut status = String::from("finished");
    let mut end_reason = String::from("max_frames");
    let mut timeout = false;

    for frame in 0..max_frames {
        let mut cmds: Vec<CommandEnvelope> = Vec::new();
        if frame == 0 {
            cmds = initial_cmds.clone();
        } else if frame % 4 == 0 {
            // Keep only Attack commands: if a unit's current target is dead
            // or no longer an enemy (e.g. mind control), re-target the nearest
            // hostile original unit with a fresh Attack order.
            let tick_now = rt.simulation.session().tick();
            let alive_units: Vec<(u64, InternedId)> = orig_ids
                .iter()
                .copied()
                .filter_map(|id| {
                    let (alive, _) = spawn_hp(&rt.simulation, id);
                    if !alive {
                        return None;
                    }
                    rt.simulation.entities().get(id).map(|e| (id, e.owner()))
                })
                .collect();
            for (udx, &uid) in orig_ids.iter().enumerate() {
                let Some((_, uowner)) = alive_units.iter().find(|&&(id, _)| id == uid).copied()
                else {
                    continue;
                };
                let is_a = udx < count;
                let local_idx = if is_a { udx } else { udx - count };
                let targets = if is_a { &mut target_a } else { &mut target_b };
                let current = targets[local_idx];
                let target_still_enemy = current.is_some_and(|tid| {
                    let (alive, _) = spawn_hp(&rt.simulation, tid);
                    if !alive {
                        return false;
                    }
                    rt.simulation
                        .entities()
                        .get(tid)
                        .is_some_and(|te| te.owner() != uowner)
                });
                if target_still_enemy {
                    continue;
                }
                let upos = entity_pos(&rt.simulation, uid).unwrap_or((0, 0, 0));
                let mut candidates: Vec<(i64, u64)> = alive_units
                    .iter()
                    .filter(|&&(id, owner)| id != uid && owner != uowner)
                    .map(|&(id, _)| {
                        let p = entity_pos(&rt.simulation, id).unwrap_or((0, 0, 0));
                        let dx = (p.0 - upos.0) as i64;
                        let dy = (p.1 - upos.1) as i64;
                        (dx * dx + dy * dy, id)
                    })
                    .collect();
                candidates.sort_unstable();
                for (_, cand) in candidates {
                    let (cmd, _, ok, _) = check_attack(
                        &rt.simulation,
                        &rt.resources.rules,
                        uowner,
                        uid,
                        cand,
                    );
                    if ok {
                        if let Some(payload) = cmd {
                            cmds.push(CommandEnvelope::new(uowner, tick_now + 1, payload));
                            targets[local_idx] = Some(cand);
                            reissued += 1;
                        }
                        break;
                    }
                }
            }
        }
        if let Err(e) = rt.advance_frame(
            &cmds,
            tick_ms,
            TickLane::Ordinary,
            &mut FrameEffects::empty(),
        ) {
            return Attempt::Error(format!("advance frame {frame} failed: {e:#}"));
        }
        frames_executed = frame + 1;

        let mut rem_a = 0i32;
        let mut rem_b = 0i32;
        let mut alive_a = 0usize;
        let mut alive_b = 0usize;
        let mut moved_this = false;
        let mut ctrl_changed = false;
        let mut next_positions: HashMap<u64, (i32, i32, i32)> = HashMap::new();
        for (i, &id) in ids_a.iter().enumerate() {
            let (alive, hp) = spawn_hp(&rt.simulation, id);
            if alive {
                alive_a += 1;
                rem_a += hp;
                if let Some(e) = rt.simulation.entities().get(id) {
                    if e.owner() != oa && !ever_ctrl_a[i] {
                        ever_ctrl_a[i] = true;
                        ctrl_changed = true;
                    }
                }
                if let Some(p) = entity_pos(&rt.simulation, id) {
                    if prev_positions
                        .get(&id)
                        .is_some_and(|&old| old.0 != p.0 || old.1 != p.1)
                    {
                        moved_a = true;
                        moved_this = true;
                    }
                    next_positions.insert(id, p);
                }
            }
        }
        for (i, &id) in ids_b.iter().enumerate() {
            let (alive, hp) = spawn_hp(&rt.simulation, id);
            if alive {
                alive_b += 1;
                rem_b += hp;
                if let Some(e) = rt.simulation.entities().get(id) {
                    if e.owner() != ob && !ever_ctrl_b[i] {
                        ever_ctrl_b[i] = true;
                        ctrl_changed = true;
                    }
                }
                if let Some(p) = entity_pos(&rt.simulation, id) {
                    if prev_positions
                        .get(&id)
                        .is_some_and(|&old| old.0 != p.0 || old.1 != p.1)
                    {
                        moved_b = true;
                        moved_this = true;
                    }
                    next_positions.insert(id, p);
                }
            }
        }
        let total_hp = rem_a + rem_b;
        let hp_decreased = total_hp < prev_total_hp;
        if hp_decreased {
            any_damage = true;
            last_hp_dec = frame;
        }
        let count_changed = alive_a != prev_alive_a || alive_b != prev_alive_b;
        if hp_decreased || moved_this || count_changed || ctrl_changed {
            last_progress = frame;
        }
        // Effective alive = still owned by original house (mind-controlled units
        // remain physically alive but are not available to their original side).
        let effective_a = ids_a
            .iter()
            .filter(|&&id| {
                spawn_hp(&rt.simulation, id).0
                    && rt
                        .simulation
                        .entities()
                        .get(id)
                        .is_some_and(|e| e.owner() == oa)
            })
            .count();
        let effective_b = ids_b
            .iter()
            .filter(|&&id| {
                spawn_hp(&rt.simulation, id).0
                    && rt
                        .simulation
                        .entities()
                        .get(id)
                        .is_some_and(|e| e.owner() == ob)
            })
            .count();

        if elim_frame.is_none() && (effective_a == 0 || effective_b == 0) {
            elim_frame = Some(frame);
        }
        if let Some(elim) = elim_frame {
            if alive_a == 0 && alive_b == 0 {
                status = "finished".into();
                end_reason = "both_eliminated".into();
                break;
            }
            let bombs_on_alive = rt
                .simulation
                .bomb_carriers()
                .iter()
                .any(|cid| orig_set.contains(cid) && spawn_hp(&rt.simulation, *cid).0);
            let extra_owned = rt.simulation.entities().iter_sorted().any(|(id, e)| {
                !preexisting.contains(&id)
                    && !orig_set.contains(&id)
                    && (e.owner() == oa || e.owner() == ob)
                    && rt.simulation.entities().is_alive(id)
            });
            let extra_count = usize::from(extra_owned);
            if extra_count != prev_extra_count {
                last_progress = frame;
                prev_extra_count = extra_count;
            }
            let quiet = frame.saturating_sub(last_hp_dec) >= QUIET_AFTER_ELIM;
            if frame.saturating_sub(elim) >= SETTLE_AFTER_ELIM
                && !bombs_on_alive
                && !extra_owned
                && quiet
            {
                status = "finished".into();
                end_reason = if effective_a == 0 && effective_b == 0 {
                    "both_effective_eliminated"
                } else if effective_a == 0 {
                    "a_effective_eliminated"
                } else if effective_b == 0 {
                    "b_effective_eliminated"
                } else {
                    "one_side_eliminated"
                }
                .into();
                break;
            }
            if frame + 1 >= max_frames {
                status = "timeout_max".into();
                end_reason = "max_frames_after_elimination".into();
                timeout = true;
                break;
            }
        } else {
            // Both sides still have effective units.
            if frame + 1 >= max_frames {
                status = "timeout_max".into();
                end_reason = "max_frames".into();
                timeout = true;
                break;
            }
            if frame.saturating_sub(last_progress) >= stall_frames {
                status = "timeout_stalled".into();
                timeout = true;
                end_reason = if any_damage {
                    "stalled_after_damage".into()
                } else {
                    "stalled_no_damage".into()
                };
                break;
            }
        }
        prev_total_hp = total_hp;
        prev_alive_a = alive_a;
        prev_alive_b = alive_b;
        prev_positions = next_positions;
    }

    let mut rem_a = 0i32;
    let mut rem_b = 0i32;
    let mut alive_a = 0usize;
    let mut alive_b = 0usize;
    for &id in &ids_a {
        let (alive, hp) = spawn_hp(&rt.simulation, id);
        if alive {
            alive_a += 1;
            rem_a += hp;
        }
    }
    for &id in &ids_b {
        let (alive, hp) = spawn_hp(&rt.simulation, id);
        if alive {
            alive_b += 1;
            rem_b += hp;
        }
    }
    let a_ctrl = ever_ctrl_a.iter().filter(|&&v| v).count();
    let b_ctrl = ever_ctrl_b.iter().filter(|&&v| v).count();
    let non_engageable = (status == "timeout_stalled" || status == "timeout_max")
        && rem_a == initial_hp_a
        && rem_b == initial_hp_b
        && a_ctrl == 0
        && b_ctrl == 0;
    let reason = if status == "no_valid_attack_order" {
        "both_sides_have_no_valid_attack_order".to_string()
    } else if non_engageable {
        if !moved_a && !moved_b {
            "orders_accepted_but_no_attack_occurred_or_moved".to_string()
        } else {
            "orders_accepted_but_no_damage_before_stall".to_string()
        }
    } else if status == "timeout_stalled" {
        "stalled_after_partial_engagement".to_string()
    } else if status == "timeout_max" {
        "max_frames_timeout".to_string()
    } else if a_ctrl > 0 || b_ctrl > 0 {
        "completed_with_mind_control".to_string()
    } else if a_valid == 0 || b_valid == 0 {
        "one_side_had_no_valid_attack_order".to_string()
    } else {
        String::new()
    };
    Attempt::Done(make_record(
        &status,
        &end_reason,
        timeout,
        non_engageable,
        reason,
        frames_executed,
        rem_a,
        rem_b,
        alive_a,
        alive_b,
        a_ctrl,
        b_ctrl,
        reissued,
        moved_a,
        moved_b,
    ))
}

fn mode_str(count: usize) -> String {
    format!("{count}v{count}")
}

fn truncate_incomplete_last_line(path: &Path) -> Result<HashSet<String>> {
    let mut keys = HashSet::new();
    if !path.exists() {
        return Ok(keys);
    }
    let bytes = fs::read(path).with_context(|| format!("read cache {}", path.display()))?;
    if bytes.is_empty() {
        return Ok(keys);
    }
    let complete_end = if *bytes.last().unwrap() == b'\n' {
        bytes.len()
    } else {
        bytes
            .iter()
            .rposition(|&b| b == b'\n')
            .map(|p| p + 1)
            .unwrap_or(0)
    };
    if complete_end != bytes.len() {
        let file = OpenOptions::new().write(true).open(path)?;
        file.set_len(complete_end as u64)?;
        file.sync_all()?;
    }
    let text = String::from_utf8_lossy(&bytes[..complete_end]);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(line) {
            if let Some(k) = v.get("key").and_then(|x| x.as_str()) {
                keys.insert(k.to_string());
            }
        }
    }
    Ok(keys)
}

fn append_record(path: &Path, record: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    serde_json::to_writer(&mut file, record)?;
    file.write_all(b"\n")?;
    file.flush()?;
    Ok(())
}

fn dump_types(dir_retail: &Path, fixture: &Value, units: &[String]) -> Result<()> {
    let (game, _) = launch_game(dir_retail, fixture, MAP_LAND)?;
    let rules = &game.scene.runtime.resources.rules;
    for id in units {
        match rules.object(id) {
            Some(ty) => {
                println!(
                    "{id}\tdomain={}\tcost={}\tstrength={}\tcategory={:?}\taircraft={}\tnaval={}\tunderwater={}\twater_bound={}\tspeed={:?}\tmove={:?}\tweapons={:?}\telite={:?}",
                    unit_domain(ty).as_str(),
                    ty.cost,
                    ty.strength,
                    ty.category,
                    ty.considered_aircraft,
                    ty.naval,
                    ty.underwater,
                    ty.water_bound,
                    ty.speed_type,
                    ty.movement_zone,
                    ty.weapon_list,
                    ty.elite_weapon_list
                );
            }
            None => println!("{id}\tMISSING"),
        }
    }
    Ok(())
}

fn scan_report(dir_retail: &Path, fixture: &Value, count: usize) -> Result<()> {
    for pattern in [Pattern::Land, Pattern::Water, Pattern::Shore] {
        println!("--- pattern {} ---", pattern.as_str());
        for map in maps_for(pattern) {
            let (game, _) = launch_game(dir_retail, fixture, map)?;
            let plist =
                scan_placements(&game.scene.runtime.simulation, map, pattern, count, GAP_CELLS);
            println!(
                "{map}: {} candidates; top: {:?}",
                plist.len(),
                plist.iter().take(5).collect::<Vec<_>>()
            );
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = Args::parse()?;
    let dir_retail = ra_arena_vera::config::game_dir(None)?;
    let fixture = fixture_value()?;
    if args.dump_types {
        return dump_types(&dir_retail, &fixture, &args.units);
    }
    if args.scan_only {
        return scan_report(&dir_retail, &fixture, args.count);
    }

    let shard_dir = args.out.join("shards");
    fs::create_dir_all(&shard_dir)?;
    let shard_path = shard_dir.join(format!(
        "{}-shard-{:03}-of-{:03}.jsonl",
        args.mode, args.shard_index, args.shard_count
    ));
    if args.force && shard_path.exists() {
        fs::remove_file(&shard_path)?;
    }
    let mut cached_keys = truncate_incomplete_last_line(&shard_path)?;

    let mut infos: HashMap<String, UnitInfo> = HashMap::new();
    {
        let (game, _) = launch_game(&dir_retail, &fixture, MAP_LAND)?;
        let rules = &game.scene.runtime.resources.rules;
        for name in &args.units {
            let ty = rules
                .object(name)
                .with_context(|| format!("unit type {name} not found in rules"))?;
            if ty.cost <= 0 || ty.strength <= 0 {
                bail!(
                    "unit type {name} has invalid cost/strength ({} / {})",
                    ty.cost,
                    ty.strength
                );
            }
            infos.insert(
                name.clone(),
                UnitInfo {
                    id: name.clone(),
                    domain: unit_domain(ty),
                    cost: ty.cost,
                    strength: ty.strength,
                },
            );
        }
    }

    let total_tasks = args.ranks.len() * args.units.len() * args.units.len();
    let mut assigned = 0usize;
    let mut done = 0usize;
    let mut errors = 0usize;
    let mut cache: HashMap<String, Vec<Placement>> = HashMap::new();
    for &rank in &args.ranks {
        for a in &args.units {
            for b in &args.units {
                let global_idx = assigned;
                assigned += 1;
                if global_idx % args.shard_count != args.shard_index {
                    continue;
                }
                let info_a = infos.get(a).unwrap();
                let info_b = infos.get(b).unwrap();
                let key = format!("{}|{}|{}|{}", args.mode, rank, a, b);
                if cached_keys.contains(&key) {
                    done += 1;
                    continue;
                }
                let pattern = pattern_for(info_a.domain, info_b.domain);
                let mut candidates: Vec<Placement> = Vec::new();
                for &map in maps_for(pattern) {
                    let cache_key = format!("{}|{}|{}", map, pattern.as_str(), args.count);
                    if !cache.contains_key(&cache_key) {
                        match launch_game(&dir_retail, &fixture, map) {
                            Ok((g, _)) => {
                                let plist = scan_placements(
                                    &g.scene.runtime.simulation,
                                    map,
                                    pattern,
                                    args.count,
                                    GAP_CELLS,
                                );
                                cache.insert(cache_key.clone(), plist);
                            }
                            Err(_) => {
                                cache.insert(cache_key.clone(), Vec::new());
                            }
                        }
                    }
                    if let Some(plist) = cache.get(&cache_key) {
                        if !plist.is_empty() {
                            candidates.extend(plist.iter().take(4).copied());
                            break;
                        }
                    }
                }
                let mut result: Option<Value> = None;
                let mut last_err = String::new();
                for (attempt_idx, placement) in candidates.iter().enumerate() {
                    if attempt_idx >= 3 {
                        break;
                    }
                    match run_attempt(
                        &dir_retail,
                        &fixture,
                        *placement,
                        rank,
                        info_a,
                        info_b,
                        args.count,
                        args.max_frames,
                        args.stall_frames,
                        args.b_first,
                        args.swap_sides,
                    ) {
                        Attempt::Done(v) => {
                            result = Some(v);
                            break;
                        }
                        Attempt::SpawnFailed(msg) => {
                            last_err = format!("spawn failed: {msg}");
                            continue;
                        }
                        Attempt::Error(msg) => {
                            last_err = msg;
                            break;
                        }
                    }
                }
                let record = result.unwrap_or_else(|| {
                    errors += 1;
                    json!({
                        "schema": 1,
                        "key": key,
                        "mode": args.mode,
                        "count": args.count,
                        "rank": rank,
                        "a": a,
                        "b": b,
                        "a_domain": info_a.domain.as_str(),
                        "b_domain": info_b.domain.as_str(),
                        "status": "error",
                        "end_reason": "tool_error",
                        "timeout": false,
                        "non_engageable": false,
                        "reason": last_err.clone(),
                        "error": last_err,
                        "winner": "none",
                    })
                });
                append_record(&shard_path, &record)?;
                cached_keys.insert(key);
                done += 1;
                if !args.quiet && done % 25 == 0 {
                    eprintln!(
                        "[{} shard {}/{}] done={done} assigned={assigned}/{total_tasks}",
                        args.mode, args.shard_index, args.shard_count
                    );
                }
            }
        }
    }
    eprintln!(
        "[{} shard {}/{}] complete: done={} cached={} errors={} file={}",
        args.mode,
        args.shard_index,
        args.shard_count,
        done,
        cached_keys.len(),
        errors,
        shard_path.display()
    );
    Ok(())
}
