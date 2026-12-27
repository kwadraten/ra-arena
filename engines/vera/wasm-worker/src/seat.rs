use crate::{
    abi::*,
    model::{BotUnit, BotView},
};
use Status::*;

// VERA20K MissionType wire IDs 0..31. The public spelling follows the
// engine INI sections with spaces replaced by underscores.
const MISSIONS: [&str; 32] = [
    "Sleep", "Attack", "Move", "QMove", "Retreat", "Guard", "Sticky", "Enter",
    "Capture", "Eaten", "Harvest", "Area_Guard", "Return", "Stop", "Ambush", "Hunt",
    "Unload", "Sabotage", "Construction", "Selling", "Repair", "Rescue", "Missile", "Harmless",
    "Open", "Patrol", "Paradrop_Approach", "Paradrop_Overfly", "Wait", "Attack_Move",
    "Spyplane_Approach", "Spyplane_Overfly",
];

const ORDER_QUERY_SLOT: i32 = 4997;
const TYPE_NAME_BASE: i32 = 1_100_000_000;
mod orders;
mod queries;
mod roster;
mod supers;
use std::collections::{BTreeMap, BTreeSet};
use vera20k_wasm_ext::{
    ActionParams, Area, ClauseSubject, FindPage, Invalid, Order, Query, SimHost, Status,
};

#[derive(Default)]
pub struct Seat {
    sites: BTreeMap<i64, (String, BTreeSet<i64>)>,
    roster: roster::Roster,
    relations: BTreeMap<i64, i64>,
    snapshot: Option<BotView>,
    // Packed (row, column) keys in the same order as the C++ explored grid.
    explored: Vec<(i64, u8, bool)>,
    objects: BTreeMap<i64, (bool, BotUnit)>,
    types: BTreeMap<String, i64>,
    mode: Option<crate::model::GameModeInfo>,
    revision: i32,
    public_strings: BTreeMap<String, i32>,
    metadata_strings: BTreeMap<i32, String>,
    rules: BTreeMap<i64, crate::model::PublicTypeRule>,
    // Super type indices are stable seat-local IDs, never engine-global indices.
    super_ids: BTreeMap<String, i32>,
    grants: BTreeMap<i64, supers::Grant>,
    super_serial: i32,
    launched: bool,
    serial: i64,
    type_serial: i64,
    type_names: BTreeMap<i64, String>,
    logged: usize,
    rng: u64,
    // Same channels as BotProtocol.BatchKey for the admitted WASM orders.
    actors: BTreeSet<i64>,
    products: BTreeSet<String>,
    pub pending: Vec<String>,
}

// NAME_WEAPON namespace. Slot handles refer only to disclosed type rules.
const WEAPON_REF: i64 = REF_TYPE | (1 << 32);

fn cell(x: i32, y: i32) -> i64 {
    REF_CELL | ((x as i64) << 16) | y as i64
}

impl Seat {
    pub fn observe(&mut self, mut view: BotView) -> anyhow::Result<()> {
        if let Some(info) = &view.match_info {
            check_match_update(info, view.frame, self.revision, self.rules.len(), |code| {
                self.types
                    .get(code)
                    .is_some_and(|id| self.rules.contains_key(id))
            })?;
            if info.base_revision.is_none() {
                // A full snapshot replaces all seat knowledge. Keep serials
                // monotonic so stale references cannot alias new objects.
                self.rules.clear();
                self.public_strings.clear();
                self.types.clear();
                self.type_names.clear();
                self.super_ids.clear();
                self.objects.clear();
            }
            self.revision = info.revision;
            self.mode = Some(info.mode.clone());
            self.metadata_strings.clear();
            let names = &mut self.metadata_strings;
            room_strings(info, names);
            let key = OBJECTIVE_DEADLINE_STRING;
            let prefix = "ra-arena/match-info-v1";
            names.insert(key + 1, format!("{prefix}/role/{}", info.role));
            names.insert(
                key + 2,
                format!("{prefix}/objectives/{}", info.objective_state),
            );
            if let [objective, goals @ ..] = info.objectives.as_slice() {
                objective_strings(info, names);
                for (i, goal) in goals.iter().enumerate() {
                    let base = key + 40 + i as i32 * 3;
                    let path = format!("{prefix}/goal/{i}");
                    names.insert(base, format!("{path}/kind/{}", goal.kind));
                    names.insert(base + 1, format!("{path}/id/{}", goal.id));
                    if let Some(target) = &goal.public_target {
                        names.insert(base + 2, format!("{path}/target/{target}"));
                    }
                }
                names.insert(key + 3, format!("{prefix}/objective/{}", objective.kind));
                names.insert(key + 4, format!("{prefix}/stage/{}", objective.stage));
                names.insert(key + 5, format!("{prefix}/status/{}", objective.status));
                if let Some(frame) = objective.deadline_frame {
                    names.insert(key, frame.to_string());
                }
            }
        }
        // Order only this decision's public samples. Do not retain dynamic
        // data when an explored cell goes out of sight.
        view.terrain.sort_unstable_by_key(|tile| (tile.y, tile.x));
        self.explored.clear();
        for row in view.explored_terrain.iter().flatten() {
            anyhow::ensure!(
                (0..512).contains(&row.y)
                    && (0..512).contains(&row.x)
                    && row.cells.len() <= 512 - row.x as usize,
                "invalid explored row"
            );
            for (dx, symbol) in row.cells.bytes().enumerate() {
                let kind = match symbol {
                    b'0'..=b'9' => symbol - b'0',
                    b'a'..=b'b' => symbol - b'a' + 10,
                    b'g'..=b'r' => symbol - b'g',
                    b'f' => continue,
                    _ => anyhow::bail!("invalid explored terrain"),
                };
                let key = ((row.y as i64) << 16) | (row.x as i64 + dx as i64);
                anyhow::ensure!(
                    self.explored.last().is_none_or(|&(k, _, _)| k < key),
                    "unordered explored terrain"
                );
                self.explored.push((key, kind, symbol >= b'g'));
            }
        }
        // A stale tile must not be accessible through a direct property or
        // a map string when the visibility mask explicitly marks it dark.
        view.terrain.retain(|t| {
            let key = (i64::from(t.y) << 16) | i64::from(t.x);
            self.explored.binary_search_by_key(&key, |&(k, _, _)| k)
                .map_or(true, |i| self.explored[i].2)
        });
        if let Some(extra) = &mut view.obstacles {
            anyhow::ensure!(extra.len() <= 8192 && extra.len() % 2 == 0, "invalid obstacle pairs");
            let mut kept = 0;
            for i in (0..extra.len()).step_by(2) {
                let cell = extra[i];
                anyhow::ensure!((0..GRID_SIDE * GRID_SIDE).contains(&cell), "invalid obstacle key");
                let key = (i64::from(cell / GRID_SIDE) << 16) | i64::from(cell % GRID_SIDE);
                if view.explored_terrain.is_some() && !self.explored
                    .binary_search_by_key(&key, |&(k, _, _)| k).is_ok_and(|j| self.explored[j].2) {
                    continue;
                }
                extra.copy_within(i..i+2, kept);
                kept += 2;
            }
            extra.truncate(kept);
        }
        self.clear_batch();
        let previous = std::mem::take(&mut self.objects)
            .into_iter()
            .map(|(handle, (own, u))| ((own, u.id, u.owner), handle))
            .collect::<BTreeMap<_, _>>();
        self.relations.clear();
        for (relation, units) in [
            (RELATION_SELF, view.units.as_slice()),
            (RELATION_SELF, &view.buildings),
            (RELATION_ENEMY, &view.enemies),
            (RELATION_NEUTRAL, &view.neutral_buildings),
            (RELATION_ALLY, view.allies.as_deref().unwrap_or_default()),
        ] {
            let own = relation == RELATION_SELF;
            for unit in units {
                let id = previous
                    .get(&(own, unit.id.clone(), unit.owner.clone()))
                    .copied()
                    .unwrap_or_else(|| {
                        self.serial += 1;
                        self.serial
                    });
                self.relations.insert(id, relation);
                self.objects.insert(id, (own, unit.clone()));
            }
        }
        // This is a decision-local action offer, independent of static rules.
        self.metadata_strings.retain(|id, _| *id < 5000);
        self.metadata_strings
            .insert(ORDER_QUERY_SLOT, "ra-arena/order-v1".into());
        self.metadata_strings
            .insert(4999, "ra-arena/offers-v1".into());
        let offered: std::collections::BTreeSet<_> = view
            .actions
            .iter()
            .filter(|a| a.kind == "deploy")
            .filter_map(|a| a.unit.as_ref())
            .collect();
        self.metadata_strings
            .insert(4998, "ra-arena/cell-v1".into());
        let mut deploy = 5000;
        for (actor, (own, unit)) in &self.objects {
            if *own && offered.contains(&unit.id) {
                self.metadata_strings
                    .insert(deploy, format!("ra-arena/offers-v1/deploy/{actor}"));
                deploy += 1;
            }
        }
        for name in self
            .objects
            .values()
            .filter_map(|(_, u)| u.type_.as_ref())
            .chain(view.actions.iter().filter_map(|a| a.type_.as_ref()))
            .chain(view.production.iter().map(|p| &p.type_))
        {
            self.types.entry(name.clone()).or_insert_with(|| {
                self.type_serial += 1;
                self.type_names
                    .insert(REF_TYPE + self.type_serial, name.clone());
                REF_TYPE + self.type_serial
            });
        }
        self.sites.clear();
        for row in view.placeable.iter().flatten() {
            let Some(&reference) = self.types.get(&row.type_) else { anyhow::bail!("unknown placement type") };
            let mut cells = BTreeSet::new();
            for &key in &row.keys {
                let n = i64::from(key);
                anyhow::ensure!((0..512*512).contains(&n));
                cells.insert(((n / 512) << 16) | (n % 512));
            }
            self.sites.insert(reference, (row.category.clone(), cells));
        }
        for a in view.actions.iter().filter(|a| a.kind == "place") {
            let Some(&reference) = a.type_.as_ref().and_then(|t| self.types.get(t)) else { continue };
            if let (Some(x), Some(y), Some(lane)) = (a.x, a.y, &a.category) {
                self.sites.entry(reference).or_insert_with(|| (lane.clone(), BTreeSet::new()))
                    .1.insert((i64::from(y) << 16) | i64::from(x));
            }
        }
        if let Some(info) = &view.match_info {
            if let Some(met) = &info.stock_prerequisites_met {
                for (index, code) in STOCK_TYPES.iter().enumerate() {
                    if !self.types.contains_key(*code)
                        && !info.type_rules.iter().any(|row| row.code == *code)
                    {
                        continue;
                    }
                    let state = if met.iter().any(|name| name == code) {
                        "met"
                    } else {
                        "missing"
                    };
                    self.metadata_strings.insert(
                        OBJECTIVE_DEADLINE_STRING + 10 + index as i32,
                        format!("ra-arena/match-info-v1/prerequisites/{state}/{code}"),
                    );
                }
            }
            for rule in &info.type_rules {
                // String IDs 1 and 2 describe the mode. Keep new IDs stable
                // when later updates append more types.
                for field in [
                    Some(rule.access.as_str()),
                    rule.starting_unit
                        .map(|v| if v { "starter" } else { "nonstarter" }),
                ]
                .into_iter()
                .flatten()
                {
                    let key = format!("ra-arena/match-info-v1/{field}/{}", rule.code);
                    let next = 3 + self.public_strings.len() as i32;
                    self.public_strings.insert(key, next);
                }
                let id = *self.types.entry(rule.code.clone()).or_insert_with(|| {
                    self.type_serial += 1;
                    self.type_names
                        .insert(REF_TYPE + self.type_serial, rule.code.clone());
                    REF_TYPE + self.type_serial
                });
                self.rules.insert(id, rule.clone());
            }
        }
        self.roster.project(&view);
        self.project_supers(&view)?;
        self.snapshot = Some(view);
        Result::Ok(())
    }

    // Only publicly disclosed rule strings are interned.
    fn mode_string(&self, id: i32) -> Option<String> {
        let mode = self.mode.as_ref()?;
        match id {
            1 => Some(mode.mode_class.clone()),
            2 => Some(format!(
                "ra-arena/match-info-v1/{}/{}",
                mode.domain, mode.id
            )),
            _ => None,
        }
    }

    fn cell_string(&self, id: i32) -> Option<String> {
        let index = (id - GRID_BASE) / GRID_STRIDE;
        let (x, y) = (index % GRID_SIDE, index / GRID_SIDE);
        let view = self.snapshot.as_ref()?;
        let key = ((y as i64) << 16) | i64::from(x);
        let visible = self
            .explored
            .binary_search_by_key(&key, |&(k, _, _)| k)
            .ok()
            .map(|i| self.explored[i].2);
        let tile = view
            .terrain
            .binary_search_by_key(&(y, x), |t| (t.y, t.x))
            .ok()
            .map(|i| &view.terrain[i])
            .filter(|_| visible != Some(false));
        let field = (id - GRID_BASE) % GRID_STRIDE;
        if field != 0 {
            let tile = tile?;
            let token = if field == 1 {
                tile.object_.as_ref()?
            } else {
                tile.overlay.as_ref()?
            };
            return Some(format!("ra-arena/cell-v1/{token}"));
        }
        let mut bits = match visible {
            Some(true) => GRID_EXPLORED | GRID_VISIBLE,
            Some(false) => GRID_EXPLORED,
            None => 0,
        };
        if let Some(tile) = tile {
            bits |= tile.kind + 1;
            if tile.gems == Some(true) {
                bits |= GRID_GEMS;
            }
        }
        (bits != 0).then(|| format!("ra-arena/cell-v1/{bits}"))
    }

    fn rule_string(&self, id: i32) -> Option<String> {
        if id < RULE_BASE {
            return None;
        }
        let offset = (id - RULE_BASE) % RULE_STRIDE;
        let handle = (id - RULE_BASE) / RULE_STRIDE;
        let rule = self.rules.get(&(REF_TYPE + i64::from(handle)))?;
        let item = |base: i32, values: &Option<Vec<String>>| {
            let list = values.as_ref()?;
            if offset == base {
                Some(list.len().to_string())
            } else {
                list.get((offset - base - 1) as usize).cloned()
            }
        };
        let value = match offset {
            RULE_SPEED_TYPE => rule.speed_type?.to_string(),
            RULE_MOVEMENT_ZONE => rule.movement_zone?.to_string(),
            RULE_ADJACENT => rule.adjacent?.to_string(),
            RULE_BASE_PROVIDER => i32::from(rule.base_provider?).to_string(),
            RULE_FOUNDATION => rule.foundation.as_ref()?.len().to_string(),
            RULE_LAND_COSTS => rule.land_costs.as_ref()?.len().to_string(),
            n if n > RULE_LAND_COSTS && n < RULE_FOUNDATION =>
                rule.land_costs.as_ref()?.get((n - RULE_LAND_COSTS - 1) as usize)?.to_string(),
            n if n >= RULE_SPEED_TYPE => return None,
            RULE_BUILD_FRAMES => rule.build_frames?.to_string(),
            RULE_BUILD_LIMIT => rule.build_limit?.to_string(),
            RULE_TECH_LEVEL => rule.tech_level?.to_string(),
            n if n >= RULE_CAPABILITIES => item(RULE_CAPABILITIES, &rule.capabilities)?,
            n if n >= RULE_FACTORIES => item(RULE_FACTORIES, &rule.factories)?,
            n if n >= RULE_PREREQUISITES => item(RULE_PREREQUISITES, &rule.prerequisites)?,
            _ => return None,
        };
        Some(format!("ra-arena/type-v1/{}/{value}", rule.code))
    }

    fn read(&self, r: i64, p: i32) -> (i64, Status) {
        let v = self.snapshot.as_ref().unwrap();
        let unsupported = (0, Unsupported);
        if r >> 32 == REF_CELL >> 32 {
            if matches!(p, PROP_HEIGHT | PROP_OBSTRUCTED | PROP_ORE |
                PROP_PASSABLE_FOOT..=PROP_PASSABLE_FLOAT_BEACH | PROP_ZONE_NORMAL..=PROP_ZONE_CRUSHER_ALL) {
                let (x,y) = (((r >> 16) & 65535) as i32, (r & 65535) as i32);
                let Result::Ok(index) = v.terrain.binary_search_by_key(&(y,x), |t| (t.y,t.x)) else {
                    return (0, NotFound);
                };
                let t = &v.terrain[index];
                return match p {
                    PROP_HEIGHT => t.height,
                    PROP_ORE => t.ore,
                    PROP_OBSTRUCTED => t.obstructed.map(i32::from),
                    PROP_PASSABLE_FOOT..=PROP_PASSABLE_FLOAT_BEACH =>
                        t.passable.map(|mask| (mask >> (p - PROP_PASSABLE_FOOT)) & 1),
                    _ => t.zones.as_ref().and_then(|z| z.get((p-PROP_ZONE_NORMAL) as usize)).copied(),
                }.map_or(unsupported, |n| (i64::from(n), Ok));
            }
            if v.explored_terrain.is_none() {
                return unsupported;
            }
            let key = ((r & 65535) << 16) | ((r >> 16) & 65535);
            let sample = self.explored.binary_search_by_key(&key, |&(k, _, _)| k);
            return match p {
                PROP_CELL => sample.map_or((0, NotFound), |_| (r, Ok)),
                PROP_REVEALED => (i64::from(sample.is_ok()), Ok),
                PROP_LAND_TYPE => sample.map_or((0, NotFound), |i| (self.explored[i].1 as i64, Ok)),
                _ => unsupported,
            };
        }
        if r == REF_GLOBAL {
            return match p {
                PROP_SEAT_HOUSE => (REF_HOUSE, Ok),
                PROP_GAME_MODE if self.mode.is_some() => (1, Ok),
                PROP_PLAYER_COUNT => v.players.as_ref().map_or(unsupported, |players| {
                    (players.iter().filter(|p| p.human).count() as i64, Ok)
                }),
                PROP_FRAME => (v.frame as i64, Ok),
                _ => unsupported,
            };
        }
        if r & REF_HOUSE != 0
            && r >> 48 == 0
            && (r != REF_HOUSE
                || matches!(
                    p,
                    PROP_COUNTRY | PROP_INDEX | PROP_IS_DEFEATED | PROP_IS_HUMAN
                ))
        {
            return self.roster.read(r, p);
        }
        if r == REF_HOUSE {
            if let Some((category, field)) = factory_field(p) {
                let mut rows = v.production.iter().filter(|q| q.category == category);
                if matches!(field, FactoryField::Queued) {
                    // A row's queued count excludes the current product.
                    let count = rows
                        .map(|q| i64::from(q.queued) + i64::from(q.state != "queued"))
                        .sum();
                    return (count, Ok);
                }
                let Some(head) = rows.find(|q| q.state != "queued") else {
                    return (0, Ok);
                };
                return match field {
                    FactoryField::Type => self
                        .types
                        .get(&head.type_)
                        .map_or(unsupported, |t| (*t, Ok)),
                    FactoryField::Progress => (i64::from(head.progress), Ok),
                    FactoryField::Ready => (i64::from(head.state == "ready"), Ok),
                    FactoryField::Queued => unreachable!(),
                };
            }
            let Some(e) = &v.economy else {
                return unsupported;
            };
            return match p {
                PROP_MONEY => (e.credits as i64, Ok),
                PROP_POWER_OUTPUT => (e.power_output as i64, Ok),
                PROP_POWER_DRAIN => (e.power_drain as i64, Ok),
                _ => unsupported,
            };
        }
        if r >> 32 == WEAPON_REF >> 32 {
            let Some(rule) = self.rules.get(&(REF_TYPE | ((r & 0xffff_ffff) >> 1))) else {
                return unsupported;
            };
            return match (r & 1, p) {
                (0, PROP_DAMAGE) => rule.primary_damage,
                (0, PROP_RANGE) => rule.primary_range,
                (0, PROP_ROF) => rule.primary_rof,
                (1, PROP_DAMAGE) => rule.secondary_damage,
                (1, PROP_RANGE) => rule.secondary_range,
                (1, PROP_ROF) => rule.secondary_rof,
                _ => None,
            }.map_or(unsupported, |n| (i64::from(n), Ok));
        }
        if r >> 32 == REF_TYPE >> 32 {
            if p == PROP_NAME && self.type_names.contains_key(&r) {
                return (i64::from(TYPE_NAME_BASE) + (r & 0xffff_ffff), Ok);
            }
            let Some(rule) = self.rules.get(&r) else {
                return unsupported;
            };
            return match p {
                PROP_TECH_LEVEL => rule.tech_level,
                PROP_SPEED => rule.speed,
                PROP_SIGHT => rule.sight,
                PROP_PRIMARY_WEAPON | PROP_SECONDARY_WEAPON => {
                    let second = p == PROP_SECONDARY_WEAPON;
                    let damage = if second { rule.secondary_damage } else { rule.primary_damage };
                    return damage.map_or(unsupported, |_| (WEAPON_REF | ((r & 0xffff_ffff) << 1) | i64::from(second), Ok));
                }
                PROP_COST => rule.price,
                PROP_POWER => rule.power,
                _ => None,
            }
            .map_or(unsupported, |value| (i64::from(value), Ok));
        }
        if let Some(grant) = self.grants.get(&r) {
            return grant.read(r, p);
        }
        let Some((own, obj)) = self.objects.get(&r) else {
            return (0, Gone);
        };
        let value = match p {
            PROP_OWNER if *own => REF_HOUSE,
            PROP_OWNER => {
                return self
                    .roster
                    .owner(obj)
                    .map_or(unsupported, |owner| (owner, Ok));
            }
            // Use the public bar as delivered. Never infer HP from a type or a missing bar.
            PROP_HEALTH_PERCENT => match obj.health {
                Some(h @ 0..=100) if h % 5 == 0 => i64::from(h),
                _ => return unsupported,
            },
            PROP_TARGET if *own && obj.weapon_ready.is_some() => {
                if let Some(id) = obj.target.as_ref() {
                    self.objects.iter().find_map(|(&handle, (_, u))| (&u.id == id).then_some(handle)).unwrap_or(0)
                } else {
                    obj.target_x.zip(obj.target_y).map_or(0, |(x,y)| cell(x,y))
                }
            }
            PROP_WEAPON_READY if *own => return obj.weapon_ready.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_TARGET_IN_RANGE if *own => return obj.target_in_range.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_CAN_FIRE_AT_TARGET if *own => return obj.can_fire_at_target.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_ONLINE if *own => return obj.online.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_UNDER_CONSTRUCTION if *own => return obj.under_construction.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_DEPLOYED if *own => return obj.deployed.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_CLOAKED if *own => return obj.cloaked.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_PARASITE if *own => return obj.parasite.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_FACING if *own => return obj.facing.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_TURRET_FACING if *own => return obj.turret_facing.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_EXPERIENCE if *own => return obj.experience.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_MISSION if *own => match obj.mission.as_deref() {
                Some("None") => 255,
                Some(name) => match MISSIONS.iter().position(|&m| m == name) {
                    Some(id) => id as i64,
                    None => return unsupported,
                },
                None => return unsupported,
            },
            PROP_MOVING if *own => return obj.moving.map_or(unsupported, |v| (i64::from(v), Ok)),
            PROP_AMMO if *own => return obj.ammo.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_DESTINATION if *own => match obj.destination_x.zip(obj.destination_y) {
                Some((x, y)) => cell(x, y),
                None => return unsupported,
            },
            PROP_RANK => match obj.veterancy {
                Some(0) => 0,
                Some(1) => 1,
                Some(3) => 2,
                _ => return unsupported,
            },
            PROP_STORAGE => return obj.cargo.map_or(unsupported, |n| (i64::from(n), Ok)),
            PROP_PASSENGER_COUNT => match obj.occupants {
                Some(count) => i64::from(count),
                None => return unsupported,
            },
            PROP_TRANSPORT_SPACE_LEFT => match obj.capacity.zip(obj.passenger_size_used.or(obj.occupants)) {
                Some((max, n)) if max >= n => i64::from(max - n),
                _ => return unsupported,
            },
            PROP_ON_MAP => 1,
            PROP_CELL => cell(obj.x, obj.y),
            PROP_TYPE => match obj.type_.as_ref().and_then(|s| self.types.get(s)) {
                Some(&ty) => ty,
                None => return unsupported,
            },
            PROP_CATEGORY => match obj.category.as_deref() {
                Some("building") => CATEGORY_STRUCTURE,
                Some("vehicle" | "naval") => CATEGORY_UNIT,
                Some("aircraft") => CATEGORY_AIRCRAFT,
                Some("infantry") => CATEGORY_INFANTRY,
                _ => return unsupported,
            },
            _ => return unsupported,
        };
        (value, Ok)
    }

    // A public building type has a sorted index independent of the legacy action budget.
    // Unlisted cells are unknown, so negative predicates cannot be answered.
    fn placements(&self, q: &Query, cap: usize) -> HostResult<(FindPage, Status)> {
        let mut page = FindPage::default();
        if q.owner != 0
            || q.viewpoint != REF_HOUSE
            || q.clauses.len() != 1
            || !matches!(
                q.clauses[0].subject,
                ClauseSubject::Property(PROP_PLACEABLE)
            )
            || !q.clauses[0].op.holds(1, q.clauses[0].value)
            || q.clauses[0].op.holds(0, q.clauses[0].value)
        {
            return Result::Ok((page, Unsupported));
        }
        if !queries::valid_area(q.area, true) {
            return Result::Ok((page, Unsupported));
        }
        if let Some((_, keys)) = self.sites.get(&q.type_ref) {
            for &key in keys.range(q.after..) {
                if page.found.len() == cap { page.resume = Some(key); break; }
                if !page.examine(key, q) { break; }
                let (x, y) = ((key & 65535) as i32, (key >> 16) as i32);
                if queries::contains(q.area, x, y) { page.found.push((key, cell(x, y))); }
            }
        }
        Result::Ok((page, Ok))
    }

    fn clear_batch(&mut self) {
        self.pending.clear();
        self.actors.clear();
        self.products.clear();
        self.launched = false;
    }
}

type HostResult<T> = Result<T, Invalid>;
impl SimHost for Seat {
    fn frame(&mut self) -> i32 {
        self.snapshot.as_ref().unwrap().frame
    }
    fn random(&mut self, lo: i32, hi: i32) -> i32 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (lo as i64 + (self.rng % (hi as i64 - lo as i64 + 1) as u64) as i64) as i32
    }
    fn log(&mut self, line: &str) {
        // Keep guest text off the control stream. Bound escaped output per process.
        if self.logged < 4096 && line.len() <= 512 {
            use std::io::Write;
            let message = format!("wasm: {line:?}\n");
            if self.logged + message.len() <= 4096 {
                self.logged += message.len();
                let _ = std::io::stderr().write_all(message.as_bytes());
            }
        }
    }
    fn has_kind(&mut self, table: i32, id: i32) -> bool {
        supports_kind(table, id)
    }
    fn lookup(&mut self, kind: i32, name: &str) -> HostResult<(i32, Status)> {
        let id = match kind {
            NAME_COUNTRY => self.roster.countries.get(name).copied(),
            NAME_SUPER_WEAPON => self
                .super_ids
                .get(name)
                .copied()
                .filter(|&id| self.grants.contains_key(&(REF_SUPER | i64::from(id)))),
            NAME_TECHNO_TYPE => self.types.get(name).map(|r| *r as i32),
            NAME_STRING if name.starts_with("ra-arena/order-v1/") => {
                self.order_offer(&name["ra-arena/order-v1/".len()..])
            }
            NAME_STRING => self
                .public_strings
                .get(name)
                .copied()
                .or_else(|| {
                    self.metadata_strings
                        .iter()
                        .find_map(|(&id, value)| (value == name).then_some(id))
                })
                .or_else(|| self.types.get(name).map(|id| TYPE_NAME_BASE + *id as i32))
                .or_else(|| (1..=2).find(|&id| self.mode_string(id).as_deref() == Some(name))),
            _ => return Result::Ok((-1, Unsupported)),
        };
        Result::Ok(id.map_or((-1, NotFound), |id| (id, Ok)))
    }
    fn name_of(&mut self, kind: i32, id: i32) -> HostResult<(String, Status)> {
        let name = match kind {
            NAME_COUNTRY => self
                .roster
                .countries
                .iter()
                .find_map(|(name, &key)| (key == id).then(|| name.clone())),
            NAME_SUPER_WEAPON if (1..=65535).contains(&id) => self
                .grants
                .get(&(REF_SUPER | i64::from(id)))
                .map(|g| g.code.clone()),
            NAME_SUPER_WEAPON => None,
            NAME_TECHNO_TYPE => self
                .types
                .iter()
                .find_map(|(k, r)| (*r as i32 == id).then(|| k.clone())),
            // Snapshot-local indices, never object references or order targets.
            NAME_STRING if id >= VISUAL_FOUNDATION => {
                let offset = id - VISUAL_FOUNDATION;
                self.rules.get(&(REF_TYPE + i64::from(offset / 65536))).and_then(|r| {
                    let value = r.foundation.as_ref()?.get((offset % 65536) as usize)?;
                    Some(format!("ra-arena/type-v1/{}/{value}", r.code))
                })
            }
            NAME_STRING if id == VISUAL_SURVEY => self.snapshot.as_ref()
                .and_then(|v| v.terrain_status).map(|n| format!("ra-arena/survey-v1/{n}")),
            NAME_STRING if (VISUAL_OBSTACLE..VISUAL_OBSTACLE+8192).contains(&id) => self.snapshot.as_ref()
                .and_then(|v| v.obstacles.as_ref()?.get((id - VISUAL_OBSTACLE) as usize))
                .map(|n| format!("ra-arena/obstacle-v1/{n}")),
            NAME_STRING if (VISUAL_SITE..VISUAL_SITE+GRID_SIDE*GRID_SIDE).contains(&id)
                || (VISUAL_DECKZONE..VISUAL_DECKZONE+GRID_SIDE*GRID_SIDE).contains(&id) => {
                let zone = id >= VISUAL_DECKZONE;
                let index = id - if zone { VISUAL_DECKZONE } else { VISUAL_SITE };
                self.snapshot.as_ref().and_then(|v| {
                    let key = (index / GRID_SIDE, index % GRID_SIDE);
                    let i = v.terrain.binary_search_by_key(&key, |t| (t.y, t.x)).ok()?;
                    let value = if zone { v.terrain[i].deck_zone } else { v.terrain[i].site_flags }?;
                    Some(format!("ra-arena/site-v1/{value}"))
                })
            }
            NAME_STRING if (VISUAL_DECK..VISUAL_DECK + GRID_SIDE * GRID_SIDE).contains(&id) => {
                let index = id - VISUAL_DECK;
                let key = (index / GRID_SIDE, index % GRID_SIDE);
                self.snapshot.as_ref().and_then(|v| {
                    let i = v.terrain.binary_search_by_key(&key, |t| (t.y, t.x)).ok()?;
                    v.terrain[i].bridge_deck.map(|n| format!("ra-arena/deck-v1/{n}"))
                })
            }
            NAME_STRING if (VISUAL_RECEIPT..VISUAL_RECEIPT + 129).contains(&id) => self.snapshot
                .as_ref().and_then(|s| s.order_results.as_ref())
                .and_then(|rows| rows.get((id - VISUAL_RECEIPT) as usize))
                .map(|r| format!("{}\t{}\t{}\t{}\t{}\t{}", r.tick, r.index, r.status, r.reason.as_deref().unwrap_or(""),
                    r.event.as_deref().unwrap_or(""), r.event_reason.as_deref().unwrap_or(""))),
            NAME_STRING if (VISUAL_PROJECTILE..VISUAL_PROJECTILE + 8192).contains(&id) => self.snapshot
                .as_ref().and_then(|s| s.enemy_projectiles.as_ref())
                .and_then(|rows| rows.get((id - VISUAL_PROJECTILE) as usize))
                .map(|p| format!("{}\t{}\t{}", p.x, p.y, p.z)),
            NAME_STRING if (VISUAL_TIMER..VISUAL_TIMER + 1024).contains(&id) => self.snapshot
                .as_ref().and_then(|s| s.enemy_superweapon_timers.as_ref())
                .and_then(|rows| rows.get((id - VISUAL_TIMER) as usize))
                .map(|t| format!("{}\t{}\t{}", t.player, t.type_, t.display_seconds_remaining)),
            NAME_STRING if id >= TYPE_NAME_BASE => self
                .type_names
                .get(&(REF_TYPE | i64::from(id - TYPE_NAME_BASE)))
                .cloned(),
            NAME_STRING if (SUPER_BASE..SUPER_BASE + 65536 * SUPER_STRIDE).contains(&id) => {
                self.super_string(id)
            }
            NAME_STRING
                if (GRID_BASE..GRID_BASE + GRID_SIDE * GRID_SIDE * GRID_STRIDE).contains(&id) =>
            {
                self.cell_string(id)
            }
            NAME_STRING => self
                .mode_string(id)
                .or_else(|| self.rule_string(id))
                .or_else(|| self.metadata_strings.get(&id).cloned())
                .or_else(|| {
                    self.public_strings
                        .iter()
                        .find_map(|(name, &n)| (n == id).then(|| name.clone()))
                }),
            _ => return Result::Ok((String::new(), Unsupported)),
        };
        Result::Ok(name.map_or((String::new(), NotFound), |name| (name, Ok)))
    }
    fn get(&mut self, r: i64, p: i32) -> HostResult<(i64, Status)> {
        Result::Ok(self.read(r, p))
    }
    fn set(&mut self, _: i64, _: i32, _: i64) -> HostResult<Status> {
        Result::Ok(Unsupported)
    }
    fn var_get(&mut self, _: i64, _: i32) -> HostResult<(i64, Status)> {
        Result::Ok((0, Unsupported))
    }
    fn var_set(&mut self, _: i64, _: i32, _: i64) -> HostResult<Status> {
        Result::Ok(Unsupported)
    }
    fn action(&mut self, _: i32, _: i64, _: &ActionParams, _: &str) -> HostResult<(i64, Status)> {
        Result::Ok((0, Unsupported))
    }
    fn find(&mut self, q: &Query, cap: usize) -> HostResult<(FindPage, Status)> {
        let mut page = FindPage::default();
        if !matches!(q.viewpoint, 0 | REF_HOUSE)
            || (!matches!(q.owner, 0 | REF_HOUSE)
                && !(q.scope == SCOPE_OBJECTS && self.roster.players.contains_key(&q.owner)))
        {
            return Result::Ok((page, Refused));
        }
        if q.scope == SCOPE_HOUSES {
            return self.roster.find(q, cap);
        }
        if q.scope == SCOPE_TYPES {
            return self.find_types(q, cap);
        }
        if q.scope == SCOPE_SUPER_WEAPONS {
            return self.find_supers(q, cap);
        }
        if q.scope == SCOPE_CELLS {
            if q.type_ref != 0 {
                return self.placements(q, cap);
            }
            if q.viewpoint != REF_HOUSE
                || q.owner != 0
                || !queries::valid_area(q.area, true)
                || self.snapshot.as_ref().unwrap().explored_terrain.is_none()
                || q.clauses.iter().any(|c| {
                    !matches!(
                        c.subject,
                        ClauseSubject::Property(PROP_LAND_TYPE | PROP_REVEALED)
                    )
                })
            {
                return Result::Ok((page, Unsupported));
            }
            let start = self.explored.partition_point(|&(key, _, _)| key < q.after);
            for &(key, kind, _) in &self.explored[start..] {
                if !queries::contains(q.area, (key & 65535) as i32, (key >> 16) as i32) {
                    if !page.skip(key) {
                        break;
                    }
                    continue;
                }
                if page.found.len() == cap || !page.examine(key, q) {
                    break;
                }
                if q.clauses.iter().all(|c| {
                    let value = if matches!(c.subject, ClauseSubject::Property(PROP_LAND_TYPE)) {
                        kind as i64
                    } else {
                        1
                    };
                    c.op.holds(value, c.value)
                }) {
                    page.found
                        .push((key, cell((key & 65535) as i32, (key >> 16) as i32)));
                }
            }
            return Result::Ok((page, Ok));
        }
        if !queries::valid_area(q.area, false)
            || q.clauses
                .iter()
                .any(|c| !matches!(c.subject, ClauseSubject::Property(p) if object_filter(p) && (q.viewpoint==REF_HOUSE || !matches!(p,PROP_VISIBLE|PROP_RELATION))))
        {
            return Result::Ok((page, Unsupported));
        }
        if q.scope == SCOPE_OBJECTS {
            for (&r, (_, obj)) in self.objects.range(q.after..) {
                if !queries::contains(q.area, obj.x, obj.y) {
                    if !page.skip(r) {
                        break;
                    }
                    continue;
                }
                if !page.examine(r, q) {
                    break;
                }
                if q.owner != 0 && self.read(r, PROP_OWNER) != (q.owner, Ok)
                    || q.type_ref != 0 && self.read(r, PROP_TYPE) != (q.type_ref, Ok)
                {
                    continue;
                }
                if !q.clauses.iter().all(|c| {
                    let ClauseSubject::Property(id) = c.subject else {
                        return false;
                    };
                    let (val, status) = match id {
                        PROP_VISIBLE => (1, Ok),
                        PROP_RELATION => (self.relations[&r], Ok),
                        _ => self.read(r, id),
                    };
                    status == Ok && c.op.holds(val, c.value)
                }) {
                    continue;
                }
                page.found.push((r, r));
                if page.found.len() >= cap {
                    break;
                }
            }
        } else {
            return Result::Ok((page, Unsupported));
        }
        Result::Ok((page, Ok))
    }
    fn order(&mut self, house: i64, order: &Order) -> HostResult<Status> {
        // Human Arena seats collect products automatically. Never forge an order or receipt.
        if order.kind == CMD_TAKE_PRODUCT
            && house == REF_HOUSE
            && order.units.is_empty()
            && order.target == 0
            && (i64::from(FACTORY_INFANTRY)..=i64::from(FACTORY_AIRCRAFT)).contains(&order.value)
        {
            return Result::Ok(Unsupported);
        }
        match self.translate(house, order) {
            Some(ids) => {
                self.pending.extend(ids);
                Result::Ok(Ok)
            }
            None => Result::Ok(Refused),
        }
    }
}
