mod unit_state;
mod observations;

use std::{
    collections::{BTreeMap, HashSet},
    fmt::{self, Write},
};

/// Terrain a controller already holds for one seat: cell -> the `t` row body
/// after `x y` (land type plus negotiated marks), as of the last delivered
/// view. Ordered so removal rows come out deterministically.
pub type TerrainMemory = BTreeMap<Cell, String>;

use vera20k_core::sim::{
    miner::ResourceType,
    production::{self, ProductionCategory},
    tiberium::tiberium_cell_view,
};

use crate::{
    actions::{Checks, Extensions, Kind, LANES, Order, Scope, factory, is_building, lane_name},
    contacts::{category, health5, in_world, relation, visible_contact, visible_ground},
    launch::Cell,
    policy::{Relation, Role, in_wire_bounds},
};

// VR1 fields generated from protocol/transport/vr1.toml. Do not edit marked fields.
pub const BYTE_CAP: usize = /* limits:bytes */ 1048576;
pub const WIRE_MAX: u64 = i32::MAX as u64;

#[derive(Clone, Copy)]
#[repr(usize)]
enum Budget {
    Own,
    Terrain,
    Contact,
    Production,
    Order,
    Target,
    Transport,
    Place,
    ForceCell,
    Ally,
}

const CAPS: [usize; 10] = /* limits:caps */ [1024, 4096, 512, 1024, 1800, 384, 64, 128, 256, 1024];

struct Writer {
    bytes: String,
    row: String,
    counts: [usize; CAPS.len()],
}

impl Writer {
    fn new(frame: u64, phase: &str, ack: u64) -> Self {
        Self {
            bytes: format!(/* VR1:header */ "VR1\t{frame}\t{phase}\t{ack}\nv\t6\n"),
            row: String::with_capacity(96),
            counts: [0; CAPS.len()],
        }
    }

    fn full(&self, budget: Budget) -> bool {
        self.counts[budget as usize] >= CAPS[budget as usize]
    }

    fn append(&mut self, budgets: &[Budget], row: fmt::Arguments<'_>) -> bool {
        if budgets.iter().any(|b| self.full(*b)) {
            return false;
        }
        self.row.clear();
        self.row.write_fmt(row).expect("format to String");
        if !self.row.ends_with('\n')
            || self.bytes.len().saturating_add(self.row.len()) > BYTE_CAP
            || !self
                .row
                .bytes()
                .all(|b| matches!(b, b'\t' | b'\n' | b' '..=b'~'))
        {
            return false;
        }
        self.bytes.push_str(&self.row);
        for &b in budgets {
            self.counts[b as usize] += 1;
        }
        true
    }
}

pub fn type_token(code: &str) -> bool {
    (1..=23).contains(&code.len()) && code.bytes().all(|b| (b'!'..=b'~').contains(&b))
}

#[derive(Debug)]
pub struct Object<'a> {
    pub id: u64,
    pub cell: Cell,
    pub code: &'a str,
    pub category: &'static str,
    pub orderable: bool,
    transport: bool,
}

/// Escape UTF-8 bytes not allowed on the ASCII wire (and '%' itself).
/// Substitution or truncation could collapse distinct player identities.
fn house_token(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        if (b' '..=b'~').contains(&b) && b != b'%' {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[test]
fn house_tokens_do_not_merge_distinct_names() {
    assert_eq!(house_token("A %\t対"), "A %25%09%E5%AF%BE");
    assert_ne!(house_token("対"), house_token("%E5%AF%BE"));
}

// Only the footprint dimensions and adjacency affect the upstream origin ring.
// Share it within one seat projection. Actual placement stays type-specific.
#[derive(Default)]
struct PlacementSearch {
    sight: crate::actions::PlacementSight,
    providers: Option<Vec<Cell>>,
    origins: BTreeMap<((u16, u16), i32), Vec<Cell>>,
}

struct PlacementIndex {
    code: String,
    lane: ProductionCategory,
    ready: bool,
    keys: Vec<u32>,
}

pub struct View<'a> {
    pub tsv: String,
    pub orders: Vec<Order>,
    pub own: Vec<Object<'a>>,
    pub enemies: Vec<Object<'a>>,
    pub contacts: HashSet<u64>,
    sites: Vec<PlacementIndex>,
    capabilities: HashSet<(u64, Kind)>,
    superweapons: HashSet<String>,
    /// A delta view did not fit the byte cap; the controller's terrain copy
    /// would diverge, so the host must stop instead of sending it.
    pub overflow: bool,
}

impl View<'_> {
    pub fn offers(&self, order: &Order) -> bool {
        if self.orders.contains(order) {
            return true;
        }
        if order.kind == Kind::Place && order.subject == 0 && order.waypoints.is_empty()
            && let Some((ty, lane)) = &order.product
            && let Some((x, y)) = order.cell()
            && x < 512 && y < 512
        {
            let key = u32::from(y) * 512 + u32::from(x);
            return self.sites.iter().any(|s| s.ready && &s.code == ty && &s.lane == lane
                && s.keys.binary_search(&key).is_ok());
        }
        if order.kind == Kind::SuperWeapon {
            return order
                .superweapon
                .as_ref()
                .is_some_and(|code| self.superweapons.contains(code));
        }
        if order.kind == Kind::Board {
            return self.capabilities.contains(&(order.subject, Kind::Board))
                && order.subject != order.arg1 && order.arg2 == 0 && order.waypoints.is_empty()
                && self.own.iter().any(|o| o.id == order.arg1 && o.transport);
        }
        self.capabilities.contains(&(order.subject, order.kind))
            && (order.kind.scope() != Scope::Target
                || self.contacts.contains(&order.arg1)
                || self.own.iter().any(|o| o.id == order.arg1))
    }
}

struct Projection<'a> {
    checks: &'a Checks<'a>,
    writer: Writer,
    view: View<'a>,
    terrain: HashSet<Cell>,
    /// Visible cells selected for this view with their row body, in
    /// first-touch order. Rows are written once the projection is complete
    /// (whole set or delta).
    cells: Vec<(Cell, String)>,
    neutral: Vec<u64>,
    gem_terrain: bool,
    harvest_cargo: bool,
    map_objects: bool,
    transport_cargo: bool,
    unit_state: bool,
    observations: bool,
    providers: Option<HashSet<Cell>>,
    placeable: bool,
    player_roster: bool,
    own_veterancy: bool,
    map_knowledge: bool,
}

/// Visible map furniture on an already visibility-checked cell, as the stock
/// client draws it: the first live terrain object (trees, tiberium trees) and
/// a non-resource overlay (walls, rocks, crates, bridge decks). Resources are
/// already the cell's land type. Only type names are projected.
fn cell_objects(checks: &Checks, (x, y): Cell, row: &mut String) {
    let sim = checks.sim;
    let terrain = sim.terrain_objects();
    if let Some(object) = terrain.id_at((x, y)).and_then(|id| terrain.get(id))
        && object.is_live()
    {
        let name = sim.resolve(object.type_ref());
        if type_token(name) {
            row.push_str("\tobject\t");
            row.push_str(name);
        }
    }
    let registry = checks.rules.overlay_registry();
    if let Some(id) = sim
        .overlay_grid()
        .and_then(|grid| grid.cell(x, y).overlay_id)
        && registry.flags(id).is_some_and(|f| !f.tiberium)
        && let Some(name) = registry.name(id)
        && type_token(name)
    {
        row.push_str("\toverlay\t");
        row.push_str(name);
    }
}

/// Retail `CellClass::GetContainedTiberiumIndex() == 1` on an already
/// visibility-checked cell: its overlay resolves to tiberium slot 1 (gems).
/// Only the gem flag is projected, never density, value or price.
fn gem_cell(checks: &Checks, cell: Cell) -> bool {
    let Some(grid) = checks.sim.overlay_grid() else {
        return false;
    };
    tiberium_cell_view(
        grid,
        checks.rules.overlay_registry(),
        &checks.rules.tiberium_types,
        cell,
    )
    .ok()
    .flatten()
    .is_some_and(|view| view.resource_type == ResourceType::Gem)
}

fn visible_providers<'a>(checks: &'a Checks<'_>) -> impl Iterator<Item = Cell> + 'a {
    checks.sim.build_area_provider_cells(checks.rules, checks.owner).into_iter()
        .filter(|&cell| checks.visible_cell(cell) && observations::public_building(checks, cell))
}

impl<'a> Projection<'a> {
    // Independent sparse rows share the seat's delta mirror. They cannot
    // serve as sight proofs or displace samples used by action candidates.
    fn survey(&mut self) -> u8 {
        if !self.terrain_full() { return 0; }
        let Some(grid) = self.checks.sim.resolved_terrain() else { return 3 };
        let mut status = 0;
        for c in grid.iter() {
            let cell = (c.rx, c.ry);
            if self.terrain.contains(&cell) || !self.checks.visible_cell(cell) { continue; }
            status = 1;
            let flags = observations::site(self.checks, cell, self.providers.as_ref().is_some_and(|p| p.contains(&cell)));
            if flags & ((1 << 10) | (1 << 11) | (1 << 17)) == 0 { continue; }
            if self.cells.len() >= 8192 { return 3; }
            self.cells.push((cell, format!("{}\tsparse\t{flags}", c.land_type)));
        }
        status
    }

    fn terrain_full(&self) -> bool {
        self.cells.len() >= CAPS[Budget::Terrain as usize]
    }

    fn terrain(&mut self, cell @ (x, y): Cell) -> bool {
        if self.terrain.contains(&cell) {
            return true;
        }
        if self.terrain_full() || !self.checks.visible_cell(cell) {
            return false;
        }
        let Some(ground) = self
            .checks
            .sim
            .resolved_terrain()
            .and_then(|g| g.cell(x, y))
        else {
            return false;
        };
        let land = ground.land_type;
        if land > 11 {
            return false;
        }
        let mut row = land.to_string();
        if self.gem_terrain && land == 5 && gem_cell(self.checks, cell) {
            row.push_str("\tgems");
        }
        if self.map_objects {
            cell_objects(self.checks, cell, &mut row);
        }
        if self.observations {
            let site = self.providers.as_ref().map(|providers|
                observations::site(self.checks, cell, providers.contains(&cell)));
            if let Some(flags) = site {
                write!(row, "\tsite\t{flags}").unwrap();
            }
            observations::terrain(self.checks, cell, &mut row, site);
        }
        self.cells.push((cell, row));
        self.terrain.insert(cell);
        true
    }

    fn offer(&mut self, order: Order) -> bool {
        let (kind, id, a, b) = (order.kind.name(), order.subject, order.arg1, order.arg2);
        let budgets: &[Budget] = match order.kind.scope() {
            Scope::Target | Scope::WorldTarget => &[Budget::Order, Budget::Target],
            Scope::TransportTarget => &[Budget::Order, Budget::Target, Budget::Transport],
            Scope::Placement => &[Budget::Order, Budget::Place],
            Scope::ForceCell => &[Budget::Order, Budget::ForceCell],
            _ => &[Budget::Order],
        };
        let ok = if let Some((ty, lane)) = &order.product {
            let category = lane_name(*lane);
            type_token(ty)
                && self.writer.append(
                    budgets,
                    format_args!(/* VR1:product */ "a\t{kind}\t{id}\t{a}\t{b}\t{ty}\t{category}\n"),
                )
        } else {
            self.writer
                .append(budgets, format_args!(/* VR1:action */ "a\t{kind}\t{id}\t{a}\t{b}\n"))
        };
        if ok {
            self.view.orders.push(order);
        }
        ok
    }

    /// The seat roster every human reads off the scoreboard: one row per
    /// non-passive house with country, driver kind, defeat state, and which
    /// entry is the observing seat itself.
    fn players(&mut self) {
        let sim = self.checks.sim;
        let mut roster: Vec<_> = sim
            .houses()
            .iter()
            .filter(|(_, h)| !h.multiplay_passive())
            .map(|(id, h)| {
                let name = house_token(sim.resolve(*id));
                let country = h.country().map(|c| house_token(sim.resolve(c)));
                let kind = if h.is_human() { "human" } else { "ai" };
                let state = if h.is_defeated() || h.has_lost() { "defeated" } else { "alive" };
                let own = if *id == self.checks.owner { "own" } else { "other" };
                (name, country, kind, state, own)
            })
            .collect();
        roster.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, country, kind, state, own) in roster {
            let country = country.as_deref().unwrap_or("-");
            self.writer.append(
                &[],
                format_args!(/* VR1:player */ "P\t{name}\t{country}\t{kind}\t{state}\t{own}\n"),
            );
        }
    }

    fn objects(&mut self) {
        let checks = self.checks;
        for (id, e) in checks.sim.entities().iter_sorted() {
            if id == 0 || id > WIRE_MAX {
                continue;
            }
            let Some(ty) = vera20k_core::sim::world::entity_object_type(checks.sim.interner(), e, checks.rules) else {
                continue;
            };
            let code = ty.id.as_str();
            let (x, y) = (e.position.rx(), e.position.ry());
            let Some(hp) = crate::contacts::health_current(checks.sim, id) else {
                continue;
            };
            let max = ty.strength;
            if !type_token(code) || hp <= 0 || max <= 0 || !in_wire_bounds(x.into(), y.into()) {
                continue;
            }
            if e.owner() == checks.owner {
                if !in_world(checks.sim, id, e) || ty.invisible_in_game {
                    continue;
                }
                let category = category(e, ty);
                let orderable = checks.actor(id).is_some();
                let mode_val = checks.repair_mode(e, ty).then_some("repair");
                let mode = mode_val.map_or("", |_| "\trepair");
                // Own-harvester bale count, the same information the stock
                // client shows as cargo pips: a manual cash-out decision must
                // not guess whether the hull holds anything at all. Emitted
                // only when the controller negotiated `harvestCargo` and
                // the object is a vehicle. A deployed Slave Miner retains
                // its miner state, but the wire classifies it as a building.
                let cargo_val = if self.harvest_cargo && matches!(category, "vehicle" | "naval") {
                    checks.sim.miner_of(e).map(|m| m.cargo().len() as i32)
                } else {
                    None
                };
                let cargo = cargo_val.map_or(String::new(), |n| format!("\tcargo\t{n}"));
                // The public capacity also identifies eligible garrison
                // destinations. Newly placed or selling buildings cannot
                // admit occupants while their construction mission runs.
                let garrison_val = (self.map_objects
                    && ty.can_be_occupied
                    && category == "building"
                    && crate::contacts::mission_matches(checks.sim, id, |mission| {
                        #[cfg(vera_adaptive)]
                        {
                            let _ = mission;
                            !e.building_up() && !e.building_down()
                        }
                        #[cfg(not(vera_adaptive))]
                        {
                            !e.building_up(*mission) && !e.building_down(*mission)
                        }
                    })
                    && !crate::contacts::is_warped_out(checks.sim, id))
                .then(|| {
                    (
                        e.passenger_role().occupants().count() as i32,
                        ty.max_number_occupants as i32,
                    )
                });
                let garrison = garrison_val.map_or(String::new(), |(occ, cap)| {
                    format!("\tgarrison\t{occ}\t{cap}")
                });
                // Read the hold directly. Unload eligibility also depends on terrain and mission.
                let transport = if self.transport_cargo && ty.passengers > 0
                    && matches!(category, "vehicle" | "naval" | "aircraft")
                {
                    e.passenger_role().cargo().map_or_else(String::new, |hold| {
                        format!("\ttransport\t{}\t{}\t{}", hold.count(), hold.capacity(), hold.total_size())
                    })
                } else {
                    String::new()
                };
                let state = if self.unit_state && category != "building" {
                    unit_state::mobile_state(checks, id, e, category, !transport.is_empty())
                } else {
                    String::new()
                };
                let mut combat = String::new();
                if self.observations {
                    observations::combat(checks, id, e, category == "building", ty.has_turret, &mut combat);
                }
                let veterancy = if self.own_veterancy && category != "building" {
                    use vera20k_core::sim::combat::veterancy::VeterancyRank;
                    match e.veterancy.rank_kind() {
                        VeterancyRank::Rookie => "\tveterancy\t0",
                        VeterancyRank::Veteran => "\tveterancy\t1",
                        VeterancyRank::Elite => "\tveterancy\t3",
                    }
                } else {
                    ""
                };
                let ok = if orderable {
                    self.writer.append(&[Budget::Own], format_args!(/* VR1:controlled */ "o\t{id}\t{x}\t{y}\t{category}\t{code}\t{hp}\t{max}{mode}{cargo}{garrison}{transport}{state}{combat}{veterancy}\nu\t{id}\t{x}\t{y}\n"))
                } else {
                    self.writer.append(
                        &[Budget::Own],
                        format_args!(/* VR1:own */ "o\t{id}\t{x}\t{y}\t{category}\t{code}\t{hp}\t{max}{mode}{cargo}{garrison}{transport}{state}{combat}{veterancy}\n"),
                    )
                };
                if ok {
                    self.view.own.push(Object {
                        id,
                        cell: (x, y),
                        code,
                        category,
                        orderable,
                        transport: !transport.is_empty(),
                    });
                }
            } else if self.map_knowledge && relation(checks.sim, checks.owner, e.owner()) == Relation::Ally {
                // Script houses such as Special can be allied but have no seat in the P roster.
                if !checks.sim.houses().get(&e.owner()).is_some_and(|h| !h.multiplay_passive()) {
                    continue;
                }
                // Team telemetry shares ally state without revealing terrain or other contacts.
                if !self.writer.full(Budget::Ally) && in_world(checks.sim, id, e) && !ty.invisible && !ty.invisible_in_game &&
                    checks.playfield(x.into(), y.into()) {
                    let category = category(e, ty);
                    let health = health5(hp, max);
                    let owner = house_token(checks.sim.resolve(e.owner()));
                    use vera20k_core::sim::combat::veterancy::VeterancyRank;
                    let rank = match e.veterancy.rank_kind() {
                        VeterancyRank::Rookie => 0, VeterancyRank::Veteran => 1, VeterancyRank::Elite => 3,
                    };
                    let mode = if checks.repair_mode(e, ty) { "repair" } else { "-" };
                    let cargo = checks.sim.miner_of(e).map_or(-1, |m| m.cargo().len() as i32);
                    let (occupants, capacity) = if ty.can_be_occupied && category == "building" {
                        (e.passenger_role().occupants().count() as i32, ty.max_number_occupants as i32)
                    } else { (-1, -1) };
                    self.writer.append(
                        &[Budget::Ally],
                        format_args!(/* VR1:ally */ "L\t{id}\t{x}\t{y}\t{category}\t{code}\t{health}\t{owner}\t{rank}\t{mode}\t{cargo}\t{occupants}\t{capacity}\n"),
                    );
                }
            } else if !self.writer.full(Budget::Contact)
                && let Some((category, relation)) =
                    visible_contact(checks.sim, checks.rules, checks.owner, id)
                && self.terrain((x, y))
            {
                let row = if relation == Relation::Enemy {
                    /* tag:enemy */ 'e'
                } else {
                    /* tag:neutral */ 'n'
                };
                let health = health5(hp, max);
                // Capacity is type data the stock client shows on hover; the
                // occupant count of a building we do not own is not projected.
                let cap_val = (self.map_objects && ty.can_be_occupied && category == "building")
                    .then_some(ty.max_number_occupants as i32);
                let garrison = cap_val.map_or(String::new(), |cap| format!("\tgarrison\t{cap}"));
                // A human reads the owner's color off every visible contact;
                // the roster (`P` rows) resolves this name to a seat.
                let owner = self.player_roster.then(|| house_token(checks.sim.resolve(e.owner())));
                let owner_field = owner.as_ref().map_or(String::new(), |name| format!("\towner\t{name}"));
                if self.writer.append(
                    &[Budget::Contact],
                    format_args!(/* VR1:enemy */ "{row}\t{id}\t{x}\t{y}\t{category}\t{code}\t{health}{garrison}{owner_field}\n"),
                ) {
                    debug_assert!(checks.visible_cell((x, y)));
                    self.view.contacts.insert(id);
                    if relation == Relation::Enemy {
                        self.view.enemies.push(Object {
                            id,
                            cell: (x, y),
                            code,
                            category,
                            orderable: false,
                            transport: false,
                        });
                    } else {
                        self.neutral.push(id);
                    }
                }
            }
        }
    }

    fn production(&mut self) {
        let checks = self.checks;
        let (sim, rules, owner) = (checks.sim, checks.rules, checks.owner);
        let mut search = PlacementSearch::default();
        let mut products = BTreeMap::new();
        for lane in LANES {
            let Some(f) = factory(sim, owner, lane) else {
                continue;
            };
            let mut items = BTreeMap::new();
            for entry in f.queue {
                *items.entry(entry.type_id).or_insert(0usize) += 1;
            }
            let mut ready = None;
            if let Some(head) = f.object {
                let complete = f.complete_object().is_some();
                let state = if complete {
                    "ready"
                } else if f.on_hold || f.suspended {
                    "paused"
                } else {
                    "building"
                };
                let progress = if complete {
                    100
                } else {
                    u32::from(f.progress.min(54)) * 100 / 54
                };
                let queued = items.remove(&head.type_id).unwrap_or(0);
                let code = sim.resolve(head.type_id);
                if self.queue_row(lane, code, progress, state, queued) {
                    if self.placeable && is_building(lane) {
                        products.insert(code, (lane, complete));
                    }
                    if complete && is_building(lane) {
                        ready = Some(code);
                    }
                    for kind in [Kind::Hold, Kind::Resume] {
                        self.offer_checked(Order::product(kind, code, lane, (0, 0)));
                    }
                }
            }
            for (id, count) in items {
                if self.writer.full(Budget::Production) {
                    break;
                }
                self.queue_row(lane, sim.resolve(id), 0, "queued", count);
            }
            if let Some(code) = ready {
                let mut index = self.placement_index(lane, code, true, &mut search);
                self.placement(lane, code, index.as_mut());
                if self.placeable && !code.contains(':') { self.view.sites.extend(index); }
            }
        }
        for option in production::all_build_options_for_owner(sim, rules, sim.resolve(owner)) {
            if self.writer.full(Budget::Order) {
                break;
            }
            if option.enabled {
                let order = Order::product(
                    Kind::Produce,
                    sim.resolve(option.type_id),
                    option.queue_category,
                    (0, 0),
                );
                let before = self.view.orders.len();
                self.offer_checked(order);
                if self.placeable && is_building(option.queue_category) && self.view.orders.len() > before {
                    products.entry(sim.resolve(option.type_id)).or_insert((option.queue_category, false));
                }
            }
        }
        for (code, (lane, ready)) in products {
            if !ready {
                let preview = self.placement_index(lane, code, false, &mut search);
                self.view.sites.extend(preview);
            }
        }
    }

    fn placement_index(&self, lane: ProductionCategory, code: &str, ready: bool,
                       search: &mut PlacementSearch) -> Option<PlacementIndex> {
        if !ready && (!self.placeable || code.contains(':')) { return None; }
        let checks = self.checks;
        let sim = checks.sim;
        let ty = checks.rules.object(code)?;
        let grid = sim.resolved_terrain()?;
        let providers = search.providers.get_or_insert_with(|| match &self.providers {
            Some(cells) => cells.iter().copied().collect(),
            None => visible_providers(checks).collect(),
        });
        let origins = search.origins.entry((ty.foundation.dimensions(), ty.adjacent)).or_insert_with(|| {
            let mut cells = production::build_area_origin_cells_from_providers(
                ty, providers, grid.width(), grid.height(),
            );
            cells.retain(|&(x, y)| x < 512 && y < 512 && (x, y) != (0, 0) && checks.visible_cell((x, y)));
            cells.sort_unstable_by_key(|&(x, y)| (y, x));
            cells
        });
        let keys = origins.iter().copied()
            .filter(|&cell| checks.place_in_sight(ty, cell, None, &mut search.sight))
            .map(|(x, y)| u32::from(y) * 512 + u32::from(x))
            .collect();
        Some(PlacementIndex { code: code.to_owned(), lane, ready, keys })
    }

    fn queue_row(
        &mut self,
        lane: ProductionCategory,
        code: &str,
        progress: u32,
        state: &str,
        queued: usize,
    ) -> bool {
        let count = queued.min(8192);
        let name = lane_name(lane);
        if !type_token(code)
            || !self.writer.append(
                &[Budget::Production],
                format_args!(/* VR1:production */ "q\t{name}\t{code}\t{progress}\t{state}\t{count}\n"),
            )
        {
            return false;
        }
        self.offer_checked(Order::product(Kind::Cancel, code, lane, (0, 0)));
        true
    }

    fn placement(&mut self, lane: ProductionCategory, code: &str, index: Option<&mut PlacementIndex>) {
        let Some(ty) = self.checks.rules.object(code) else {
            return;
        };
        let reach = ty.adjacent.saturating_add(6).clamp(4, 16);
        let mut seen = HashSet::new();
        let mut listed = HashSet::new();
        let mut tested = 0;
        let bases: Vec<_> = self
            .view
            .own
            .iter()
            .filter(|o| o.category == "building")
            .map(|o| o.cell)
            .collect();
        let candidates: Box<dyn Iterator<Item = (i32, i32)> + '_> = if ty.place_anywhere {
            let Some(grid) = self.checks.sim.resolved_terrain() else {
                return;
            };
            Box::new(grid.iter().map(|c| (c.rx.into(), c.ry.into())))
        } else {
            let offset = (self.checks.sim.session().tick() / 48) as usize % bases.len().max(1);
            Box::new(
                bases
                    .iter()
                    .cycle()
                    .skip(offset)
                    .take(bases.len())
                    .flat_map(|&(x, y)| {
                        (-reach..=reach).flat_map(move |dy| {
                            (-reach..=reach).map(move |dx| (i32::from(x) + dx, i32::from(y) + dy))
                        })
                    }),
            )
        };
        for (x, y) in candidates {
            if self.writer.full(Budget::Place) || self.writer.full(Budget::Order) || tested >= 8192
            {
                break;
            }
            if !in_wire_bounds(x, y) {
                continue;
            }
            let cell = (x as u16, y as u16);
            if seen.insert(cell) && self.checks.visible_cell(cell) {
                tested += 1;
                let key = y as u32 * 512 + x as u32;
                if let Some(sites) = &index {
                    if sites.keys.binary_search(&key).is_ok()
                        && self.offer(Order::product(Kind::Place, code, lane, cell))
                    {
                        listed.insert(key);
                    }
                } else {
                    self.offer_checked(Order::product(Kind::Place, code, lane, cell));
                }
            }
        }
        // Existing action IDs own their cells. Only the remainder goes on the wire.
        if let Some(sites) = index {
            sites.keys.retain(|key| !listed.contains(key));
        }
    }

    fn offer_checked(&mut self, order: Order) {
        if self.checks.validate(&order).is_some() {
            self.offer(order);
        }
    }

    fn unit_actions(&mut self, undeploy: bool) {
        let actors: Vec<_> = self
            .view
            .own
            .iter()
            .filter(|o| o.orderable)
            .map(|o| o.id)
            .collect();
        let enemies: Vec<_> = self.view.enemies.iter().map(|o| o.id).collect();
        let neutral = self.neutral.clone();
        let buildings: Vec<_> = self
            .view
            .own
            .iter()
            .filter(|o| o.category == "building")
            .map(|o| o.id)
            .collect();
        let checks = self.checks;
        let offset = (self.checks.sim.session().tick() / 48) as usize % actors.len().max(1);
        let ids = || {
            actors
                .iter()
                .copied()
                .cycle()
                .skip(offset)
                .take(actors.len())
        };
        for &id in &buildings {
            if undeploy {
                self.offer_checked(Order::actor(Kind::Undeploy, id, 0, 0));
            }
            for kind in [Kind::Repair, Kind::Sell, Kind::Unload] {
                self.offer_checked(Order::actor(kind, id, 0, 0));
            }
        }
        let targets: Vec<_> = self
            .view
            .own
            .iter()
            .map(|o| o.id)
            .chain(self.view.contacts.iter().copied())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for target in targets {
            let Some(e) = checks.sim.entities().get(target) else {
                continue;
            };
            let order = Order::actor(Kind::Detonate, 0, target, 0);
            if !self.target_full()
                && checks.validate(&order).is_some()
                && self.terrain((e.position.rx(), e.position.ry()))
            {
                self.offer(order);
            }
        }
        if let Some(grid) = checks.sim.overlay_grid() {
            for (x, y, overlay) in grid.iter_occupied() {
                if self.writer.full(Budget::Order) {
                    break;
                }
                if overlay.wall_owner != Some(checks.owner) {
                    continue;
                }
                let order = Order::actor(Kind::SellWall, 0, x.into(), y.into());
                if checks.validate(&order).is_some() && self.terrain((x, y)) {
                    self.offer(order);
                }
            }
        }
        for id in ids() {
            for kind in [Kind::Deploy, Kind::Unload] {
                self.offer_checked(Order::actor(kind, id, 0, 0));
            }
        }
        'transport: for id in ids() {
            let Some((e, ty)) = checks.actor(id) else {
                continue;
            };
            let carrier = ty.passengers > 0;
            let repair = checks.repair_mode(e, ty);
            if !carrier && !repair {
                continue;
            }
            for other in ids().filter(|&other| other != id) {
                if self.writer.full(Budget::Transport) || self.target_full() {
                    break 'transport;
                }
                if carrier {
                    self.offer_target(Kind::Board, other, id);
                }
                if repair {
                    self.offer_target(Kind::RepairVehicle, id, other);
                }
            }
        }
        let mut fixed = buildings.iter().copied()
            .filter(|&id| checks.offers_static_fire(id)).collect::<Vec<_>>();
        if !fixed.is_empty() {
            let offset = (checks.sim.session().tick()/16) as usize % fixed.len();
            fixed.rotate_left(offset);
        }
        for role in [Role::Engineer, Role::Spy, Role::Combat] {
            if role == Role::Combat {
                self.static_targets(&fixed, &enemies);
            }
            for id in ids() {
                if self.target_full() {
                    break;
                }
                let Some((e, ty)) = checks.actor(id) else {
                    continue;
                };
                if checks.role(e, ty) != role {
                    continue;
                }
                match role {
                    Role::Engineer => {
                        for &target in neutral.iter().chain(&enemies) {
                            self.offer_target(Kind::Capture, id, target);
                        }
                        for &target in &buildings {
                            self.offer_target(Kind::EngineerRepair, id, target);
                        }
                    }
                    Role::Spy => {
                        for &target in &enemies {
                            self.offer_target(Kind::Infiltrate, id, target);
                            self.offer_target(Kind::Disguise, id, target);
                        }
                    }
                    Role::Combat => {
                        for &target in &enemies {
                            self.offer_target(Kind::Attack, id, target);
                        }
                    }
                    Role::Other => {}
                }
            }
        }
        for id in ids() {
            if self.target_full() {
                break;
            }
            let Some((e, ty)) = checks.actor(id) else {
                continue;
            };
            if checks.role(e, ty) == Role::Combat {
                for target in neutral
                    .iter()
                    .chain(&enemies)
                    .chain(&buildings)
                    .copied()
                    .chain(ids())
                {
                    self.offer_target(Kind::ForceTarget, id, target);
                }
            }
        }
        self.static_cells(&fixed);
        'moves: for id in ids() {
            let Some((e, ty)) = checks.actor(id) else {
                continue;
            };
            let combat = checks.role(e, ty) == Role::Combat;
            for cell @ (x, y) in Checks::nearby_cells(e) {
                if self.writer.full(Budget::Order) {
                    break 'moves;
                }
                let force = combat && !self.writer.full(Budget::ForceCell);
                for kind in checks
                    .cell_kinds(id, e, ty, cell, force)
                    .into_iter()
                    .flatten()
                {
                    if !matches!(kind, Kind::ForceCell | Kind::Harvest) || self.terrain(cell) {
                        self.offer(Order::actor(kind, id, x.into(), y.into()));
                    }
                }
            }
        }
    }

    fn static_targets(&mut self, fixed: &[u64], enemies: &[u64]) {
        // Leave space for unit orders even on densely fortified maps.
        let cap=self.writer.counts[Budget::Target as usize]+80;
        for &id in fixed.iter().take(16) {
            let Some(b)=self.checks.sim.entities().get(id) else {continue};
            let mut peers=enemies.iter().filter_map(|&other|{
                let u=self.checks.sim.entities().get(other)?;
                let d=b.position.rx().abs_diff(u.position.rx()).max(b.position.ry().abs_diff(u.position.ry()));
                Some((d,other))
            }).collect::<Vec<_>>();
            peers.sort_unstable_by_key(|x| x.0);
            for (_,target) in peers.into_iter().take(32) {
                for k in [Kind::Attack,Kind::ForceTarget] {
                    if self.target_full() || self.writer.counts[Budget::Target as usize]>=cap{return}
                    self.offer_target(k,id,target);
                }
            }
        }
    }

    fn static_cells(&mut self, fixed:&[u64]){
        // A deterministic rotating sample. Selection never consults the
        // occupants of a cell, including any spies and disguised vehicles.
        let step=(self.checks.sim.session().tick()/16) as usize;
        let width=(64 / fixed.len().max(1)).clamp(4,32);
        for &id in fixed.iter().take(16){
            let Some(b)=self.checks.sim.entities().get(id) else {continue};
            let (x,y)=(b.position.rx(),b.position.ry());
            for i in 0..width{
                if self.writer.full(Budget::ForceCell)||self.writer.full(Budget::Order){return}
                let ix=((step*width+i)*37%121) as i16;
                let Some(p)=x.checked_add_signed(ix%11-5).zip(y.checked_add_signed(ix/11-5)) else {continue};
                let order=Order::actor(Kind::ForceCell,id,p.0.into(),p.1.into());
                if self.checks.validate(&order).is_some()&&self.terrain(p){
                    self.offer(order);
                }
            }
        }
    }

    fn capabilities(&mut self, ext: Extensions) {
        for o in &self.view.own {
            let kinds = self.checks.actor_capabilities(o.id, ext);
            if !kinds.is_empty() {
                let names = kinds
                    .iter()
                    .map(|kind| kind.name())
                    .collect::<Vec<_>>()
                    .join(",");
                if self
                    .writer
                    .append(&[], format_args!(/* VR1:capabilities */ "c\t{}\t{names}\n", o.id))
                {
                    self.view
                        .capabilities
                        .extend(kinds.into_iter().map(|kind| (o.id, kind)));
                }
            }
        }
    }

    fn target_full(&self) -> bool {
        self.writer.full(Budget::Order) || self.writer.full(Budget::Target)
    }

    fn offer_target(&mut self, kind: Kind, actor: u64, target: u64) {
        if self.target_full() {
            return;
        }
        let order = Order::actor(kind, actor, target, 0);
        if self.checks.validate(&order).is_none() {
            return;
        }
        if let Some(e) = self.checks.sim.entities().get(target)
            && self.terrain((e.position.rx(), e.position.ry()))
        {
            self.offer(order);
        }
    }
}

pub fn observe<'a>(checks: &'a Checks<'a>, ack: u64) -> View<'a> {
    observe_with(checks, ack, Extensions::default())
}

pub fn observe_with<'a>(checks: &'a Checks<'a>, ack: u64, ext: Extensions) -> View<'a> {
    project(checks, ack, ext, None, None)
}

/// Like [`observe_with`], but terrain is a diff against `memory`: `t` rows
/// for cells that became visible or changed land type, `r x y` rows for cells
/// that left the visible set. `memory` is updated to the visible set this view
/// describes. Contacts and offers are unaffected: they still require their
/// cell in the current visible set.
pub fn observe_delta<'a>(
    checks: &'a Checks<'a>,
    ack: u64,
    ext: Extensions,
    memory: &mut TerrainMemory,
) -> View<'a> {
    project(checks, ack, ext, Some(memory), None)
}

pub struct ExplorationMap(Vec<(u16, u16, u8)>);

impl ExplorationMap {
    pub fn capture(sim: &vera20k_core::sim::world::Simulation) -> Self {
        let (Some(grid), Some(bounds)) = (sim.resolved_terrain(), sim.playfield_bounds()) else {
            return Self(Vec::new());
        };
        let mut cells = grid.iter()
            .filter(|c| {
                let (x, y) = (c.rx.into(), c.ry.into());
                // Match Checks::playfield using the cell already resolved by the grid.
                c.base_land_type <= 11 && in_wire_bounds(x, y)
                    && bounds.contains_height_aware_packed(x, y, c.level as i8, c.slope_type)
            })
            .map(|c| (c.ry, c.rx, c.base_land_type)).collect::<Vec<_>>();
        cells.sort_unstable();
        Self(cells)
    }

    fn write(&self, writer: &mut Writer, checks: &Checks, live_seat: bool) -> bool {
        if !writer.append(&[], format_args!(/* VR1:explored */ "M\n")) { return false; }
        if !live_seat { return true; }
        for row in self.0.chunk_by(|a, b| a.0 == b.0) {
            let mut known = row.iter().filter_map(|&(y, x, land)| {
                let sight = crate::contacts::ground_sight(checks.sim, checks.owner, x, y);
                sight.explored.then_some((y, x, land, sight.visible))
            });
            let Some((y, start, land, visible)) = known.next() else { continue; };
            let symbol = |visible, kind| {
                let table = if visible {
                    b"ghijklmnopqr"
                } else {
                    b"0123456789ab"
                };
                char::from(table[kind as usize])
            };
            let mut cells = String::from(symbol(visible, land));
            for (_, x, land, visible) in known {
                cells.extend(std::iter::repeat_n('f', x as usize - start as usize - cells.len()));
                cells.push(symbol(visible, land));
            }
            if !writer.append(&[], format_args!(/* VR1:span */ "m\t{y}\t{start}\t{cells}\n")) { return false; }
        }
        true
    }
}

pub fn observe_map<'a>(
    checks: &'a Checks<'a>, ack: u64, ext: Extensions,
    memory: Option<&mut TerrainMemory>, map: &ExplorationMap,
) -> View<'a> {
    project(checks, ack, ext, memory, Some(map))
}

fn project<'a>(
    checks: &'a Checks<'a>,
    ack: u64,
    ext: Extensions,
    memory: Option<&mut TerrainMemory>,
    map: Option<&ExplorationMap>,
) -> View<'a> {
    let (sim, rules) = (checks.sim, checks.rules);
    let live_seat = sim.houses().get(&checks.owner).is_some_and(|h| !h.is_defeated() && !h.has_lost());
    let owner = sim.resolve(checks.owner);
    let credits = production::credits_for_owner(sim, owner);
    let (output, drain) = production::power_balance_for_owner(sim, rules, owner);
    let mut p = Projection {
        checks,
        writer: Writer::new(sim.session().tick(), "playing", ack),
        view: View {
            tsv: String::new(),
            orders: Vec::new(),
            own: Vec::new(),
            enemies: Vec::new(),
            contacts: HashSet::new(),
            sites: Vec::new(),
            capabilities: HashSet::new(),
            superweapons: HashSet::new(),
            overflow: false,
        },
        terrain: HashSet::new(),
        cells: Vec::new(),
        neutral: Vec::new(),
        gem_terrain: ext.terrain_gems,
        harvest_cargo: ext.harvest_cargo,
        map_objects: ext.map_objects,
        transport_cargo: ext.transport_cargo || ext.unit_state,
        unit_state: ext.unit_state,
        observations: ext.observations,
        providers: (ext.terrain_intel && ext.observations).then(||
            visible_providers(checks).collect()),
        placeable: ext.placeable,
        player_roster: ext.player_roster || ext.public_visuals || map.is_some(),
        own_veterancy: ext.own_veterancy,
        map_knowledge: map.is_some() && live_seat,
    };
    p.writer
        .append(&[], format_args!(/* VR1:economy */ "p\t{credits}\t{output}\t{drain}\n"));
    if p.player_roster {
        p.players();
    }
    p.objects();
    p.capabilities(ext);
    if ext.superweapons {
        for (code, no_target) in checks.superweapon_options(ext).into_iter().take(128) {
            let shape = if no_target { "none" } else { "cell" };
            if type_token(code)
                && !code.contains(':')
                && p.writer.append(&[], format_args!(/* VR1:request */ "w\t{code}\t{shape}\n"))
            {
                p.view.superweapons.insert(code.to_owned());
            }
        }
    }
    p.production();
    p.unit_actions(ext.undeploy);
    if let Some(grid) = sim.resolved_terrain() {
        for c in grid.iter() {
            if p.terrain_full() {
                break;
            }
            p.terrain((c.rx, c.ry));
        }
    }
    let survey = p.providers.is_some().then(|| p.survey());
    let cells = std::mem::take(&mut p.cells);
    p.view.overflow |= !match memory {
        Some(memory) => write_terrain_delta(&mut p.writer, memory, cells),
        None => write_terrain(&mut p.writer, cells),
    };
    if let Some(map) = map { p.view.overflow |= !map.write(&mut p.writer, checks, live_seat); }
    if ext.superweapons {
        write_superweapon_timers(&mut p.writer, checks);
    }
    if ext.public_visuals && live_seat {
        p.view.overflow |= !write_visuals(&mut p.writer, checks);
    }
    // Append after mandatory rows. Never publish a truncated index.
    let before = p.view.sites.len();
    let reserve = if survey.is_some() { 4 } else { 0 };
    p.view.sites.retain(|site| {
        if site.keys.len() * 5 > BYTE_CAP - p.writer.bytes.len() { return false; }
        let mut row = format!("{}:{}:", site.code, lane_name(site.lane));
        row.reserve(site.keys.len() * 5);
        for key in &site.keys { write!(row, "{key:05x}").unwrap(); }
        if p.writer.bytes.len() + row.len() + 3 + reserve > BYTE_CAP { return false; }
        p.writer.append(&[], format_args!(/* VR1:sites */ "I\t{row}\n"))
    });
    if let Some(mut status) = survey {
        if p.view.sites.len() != before { status |= 4; }
        p.view.overflow |= !p.writer.append(&[], format_args!(/* VR1:survey */ "D\t{status}\n"));
    }
    p.view.tsv = p.writer.bytes;
    p.view
}

// Coordinates are 1/256 cell, rounded down to 1/16 cell. Never expose
// object handles, target data, velocity, or the engine iteration order.
pub(crate) fn projectile_points(
    sim: &vera20k_core::sim::world::Simulation,
    rules: &vera20k_core::rules::ruleset::RuleSet,
    viewer: Option<vera20k_core::sim::intern::InternedId>,
) -> Vec<(i32,i32,i32)> {
    let mut points = Vec::new();
    visit_projectiles(sim, rules, viewer, |_, point| points.push(point));
    points.sort_unstable();
    points
}

fn visit_projectiles(
    sim: &vera20k_core::sim::world::Simulation,
    rules: &vera20k_core::rules::ruleset::RuleSet,
    viewer: Option<vera20k_core::sim::intern::InternedId>,
    mut visit: impl FnMut(u64, (i32, i32, i32)),
) {
    for (&id, bullet) in sim.projectiles().iter() {
        let Some(kind) = bullet.payload().projectile_type()
            .and_then(|id| sim.interner().projectile_type(id, rules)) else { continue };
        if kind.inviso || bullet.awaiting_anim()
            || (if kind.voxel { kind.voxel_image_load().is_none() } else { kind.image_loads.is_empty() }) {
            continue;
        }
        let pos = bullet.position();
        if !(0..512*256).contains(&pos.x) || !(0..512*256).contains(&pos.y) { continue; }
        let (x,y) = ((pos.x / 256) as u16, (pos.y / 256) as u16);
        if let Some(owner) = viewer {
            if !visible_ground(sim, owner, x, y) { continue; }
            let source = bullet.payload().source_house().or(bullet.phobos_firer_house())
                .or_else(|| sim.entities().get(bullet.source_id()).map(|e| e.owner()));
            // Unknown launches are retained as anonymous hazards.
            if source.is_some_and(|h| matches!(relation(sim, owner, h), Relation::Own | Relation::Ally)) { continue; }
        }
        visit(id, (pos.x & !15, pos.y & !15, pos.z & !15));
    }
}

fn write_visuals(writer: &mut Writer, checks: &Checks<'_>) -> bool {
    use vera20k_core::rules::superweapon_targeting::HouseMask;
    let (sim, rules) = (checks.sim, checks.rules);
    let mut timers = Vec::new();
    for line in vera20k_core::sim::superweapon::super_timer_views(sim, rules) {
        if relation(sim, checks.owner, line.owner()) != Relation::Enemy { continue; }
        let sw = sim.resolve(line.sw_type());
        if !type_token(sw) || (rules.ares_form() && rules.super_weapon(sw)
            .is_some_and(|rule| !rule.presentation.timer_visibility.intersects(HouseMask::ENEMIES))) {
            continue;
        }
        timers.push((house_token(sim.resolve(line.owner())), sw, line.frames_left().max(0)/15));
    }
    timers.sort_unstable();
    if timers.len() > 1024 { return false; }
    for (house, sw, seconds) in timers {
        if !writer.append(&[], format_args!(/* VR1:publicTimer */ "S\t{house}\t{sw}\t{seconds}\n")) { return false; }
    }
    let points = projectile_points(sim, rules, Some(checks.owner));
    if points.len() > 8192 { return false; }
    for (px,py,pz) in points {
        if !writer.append(&[], format_args!(/* VR1:projectile */ "J\t{px}\t{py}\t{pz}\n")) { return false; }
    }
    true
}

fn write_superweapon_timers(writer: &mut Writer, checks: &Checks<'_>) {
    if let Some(weapons) = checks.sim.super_weapons().get(&checks.owner) {
        let frame = checks.sim.session().binary_frame() as i32;
        let mut timers: Vec<_> = weapons
            .iter()
            .filter_map(|(id, instance)| {
                let code = checks.sim.resolve(*id);
                let rule = checks.rules.super_weapon(code)?;
                if !instance.is_active() || !type_token(code) || code.contains(':') {
                    return None;
                }
                let state = if instance.is_suspended() {
                    "paused"
                } else if rule.use_charge_drain && instance.charge_drain_state() == 2 {
                    "draining"
                } else if instance.is_ready() {
                    "ready"
                } else if instance.charge_start_tick() != -1 {
                    "charging"
                } else {
                    "idle"
                };
                Some((code, state, instance.charge_remaining(frame).max(0)))
            })
            .collect();
        timers.sort_unstable_by_key(|&(code, _, _)| code);
        for (code, state, frames) in timers.into_iter().take(128) {
            writer.append(&[], format_args!(/* VR1:timer */ "W\t{code}\t{state}\t{frames}\n"));
        }
    }
}

/// The whole visible set as `t` rows in (y, x) order, the order a controller
/// rebuilds from deltas, so full and delta views present identical terrain.
/// False if a row overflowed: contact and offer rows already rely on these cells.
fn write_terrain(writer: &mut Writer, mut cells: Vec<(Cell, String)>) -> bool {
    cells.sort_unstable_by_key(|&((x, y), _)| (y, x));
    cells
        .iter()
        .all(|((x, y), row)| writer.append(&[], format_args!(/* VR1:terrain */ "t\t{x}\t{y}\t{row}\n")))
}

/// Append `t` rows for new or changed cells and `r` rows for cells no longer
/// visible, then make `memory` the new visible set. False if a row overflowed.
fn write_terrain_delta(
    writer: &mut Writer,
    memory: &mut TerrainMemory,
    cells: Vec<(Cell, String)>,
) -> bool {
    let mut ok = true;
    let visible: TerrainMemory = cells.into_iter().collect();
    for (&(x, y), row) in &visible {
        if memory.get(&(x, y)) != Some(row) {
            ok &= writer.append(&[], format_args!(/* VR1:terrain */ "t\t{x}\t{y}\t{row}\n"));
        }
    }
    for &(x, y) in memory.keys() {
        if !visible.contains_key(&(x, y)) {
            ok &= writer.append(&[], format_args!(/* VR1:remove */ "r\t{x}\t{y}\n"));
        }
    }
    *memory = visible;
    ok
}

pub fn terminal(frame: u64, phase: &str, ack: u64) -> String {
    Writer::new(frame, phase, ack).bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use vera20k_core::{
        rules::{ini_parser::IniFile, ruleset::RuleSet},
        sim::world::Simulation,
    };

    #[test]
    #[ignore = "requires retail YR assets (RA2_DIR)"]
    fn exploration_matches_terrain_at_playfield_edges() {
        use crate::config::{MatchConfig, game_dir};
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/vera-match.json");
        let mut cfg = MatchConfig::load(&path).unwrap();
        cfg.stock_mode = Some(1);
        let game = crate::launch::launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let sim = game.scene.sim();
        let checks = Checks {
            sim,
            rules: &game.scene.runtime.resources.rules,
            owner: game.owners[0],
        };
        let map = ExplorationMap::capture(sim);
        for c in sim.resolved_terrain().unwrap().iter().filter(|c| c.base_land_type <= 11) {
            let captured = map.0.binary_search(&(c.ry, c.rx, c.base_land_type)).is_ok();
            assert_eq!(
                captured, checks.playfield(c.rx.into(), c.ry.into()),
                "({}, {})", c.rx, c.ry
            );
        }
    }

    #[cfg(not(vera_adaptive))]
    #[test]
    fn identity_requires_public_endpoints_and_is_atomic() {
        use crate::identity::History;
        use vera20k_core::sim::world::ArenaChange::*;
        let mut sim = Simulation::with_seed(1);
        let owner = sim.intern("Americans");
        let ty = sim.intern("E2");
        let rules = RuleSet::from_ini(&IniFile::empty()).unwrap();
        let checks = Checks { sim: &sim, rules: &rules, owner };
        let own = |id| Object { id, code: "E2", category: "infantry", cell: (1, 2),
            orderable: true, transport: false };
        let mut history = History::default();
        let mut first = observe(&checks, 0);
        first.own.push(own(1));
        history.append(&checks, &mut first);
        let project = |hidden| {
            let mut h = history.clone();
            h.record(1, Transform { from: 1, to: hidden, deploy: true });
            h.record(2, Gained(hidden));
            h.record(3, Destroyed(hidden));
            h.record(4, Ordered { order: 100, lane: ProductionCategory::Infantry, ty, entity: None });
            h.record(5, Promoted { order: 100, entity: 42 });
            h.record(6, Delivered { held: 42, product: 42 });
            let mut v = observe(&checks, 0);
            v.own.extend([own(41), own(42)]);
            h.append(&checks, &mut v);
            v.tsv
        };
        let visible = project(12345);
        assert_eq!(visible, project(98765));
        assert!(visible.ends_with("Z\t1\t1\t0\tlost\nK\t1\t4\tinfantry\tE2\treleased\t42\nZ\n"));
        let mut full = observe(&checks, 0);
        full.tsv = "x".repeat(BYTE_CAP - 1);
        history.record(1, Destroyed(1));
        history.append(&checks, &mut full);
        assert_eq!(full.tsv.len(), BYTE_CAP - 1);
        let mut resumed = observe(&checks, 0);
        history.append(&checks, &mut resumed);
        assert!(resumed.tsv.ends_with("\nZ\n") && !resumed.tsv.contains("destroyed"));
    }

    #[test]
    fn each_order_requires_a_live_projected_actor_or_world_offer() {
        let mut sim = Simulation::with_seed(1);
        let owner = sim.intern("Americans");
        let rules = RuleSet::from_ini(&IniFile::empty()).unwrap();
        let checks = Checks {
            sim: &sim,
            rules: &rules,
            owner,
        };
        let ext = Extensions {
            superweapons: true,
            paid_superweapons: true,
            power_toggle: true,
            set_archive: true,
            chrono: None,
            terrain_gems: false,
            harvest_cargo: false,
            map_objects: true,
            transport_cargo: true,
            unit_state: true,
            observations: false,
            terrain_intel: false,
            placeable: false,
            player_roster: false,
            own_veterancy: false,
            map_knowledge: false,
            public_visuals: false,
            strategic_movement: false,
            native_paths: false,
            undeploy: false,
        };
        let view = observe_with(&checks, 0, ext);
        let mut orders: Vec<_> = Kind::PARAMETERIZED
            .iter()
            .copied()
            .chain([Kind::Deploy, Kind::Unload])
            .map(|kind| {
                let (a, b) = match kind.scope() {
                    Scope::Target | Scope::TransportTarget => (2, 0),
                    Scope::Cell => (10, 11),
                    _ => (0, 0),
                };
                Order::actor(kind, 1, a, b)
            })
            .collect();
        let mut launch = Order::actor(Kind::SuperWeapon, 0, 10, 11);
        launch.superweapon = Some("NukeSpecial".into());
        orders.extend([
            launch,
            Order::actor(Kind::SellWall, 0, 10, 11),
            Order::actor(Kind::Detonate, 0, 2, 0),
        ]);
        for order in orders {
            assert!(!view.offers(&order), "offered {order:?} in an empty world");
            assert!(
                checks.validate_with(&order, ext).is_none(),
                "accepted {order:?} in an empty world"
            );
        }
    }

    #[test]
    fn terrain_gems_stay_off_without_a_negotiated_overlay_world() {
        let mut sim = Simulation::with_seed(1);
        let owner = sim.intern("Americans");
        let rules = RuleSet::from_ini(&IniFile::empty()).unwrap();
        let checks = Checks {
            sim: &sim,
            rules: &rules,
            owner,
        };
        let ext = Extensions {
            terrain_gems: true,
            ..Extensions::default()
        };
        let view = observe_with(&checks, 0, ext);
        assert!(!view.tsv.contains("gems"), "no overlays, no gem rows");
        assert!(!observe(&checks, 0).tsv.contains("gems"));
    }

    #[test]
    fn every_cap_rejects_without_partial_output() {
        for (budget, cap) in [
            (Budget::Own, 1024),
            (Budget::Terrain, 4096),
            (Budget::Contact, 512),
            (Budget::Production, 1024),
            (Budget::Order, 1800),
            (Budget::Target, 384),
            (Budget::Transport, 64),
            (Budget::Place, 128),
            (Budget::ForceCell, 256),
        ] {
            let mut w = Writer::new(0, "playing", 0);
            for _ in 0..cap {
                assert!(w.append(&[budget], format_args!("a\n")));
            }
            let before = w.bytes.len();
            assert!(!w.append(&[budget], format_args!("b\n")));
            assert_eq!(w.bytes.len(), before);
        }
    }

    #[test]
    fn terrain_delta_sends_changes_and_removals_only() {
        let rows = |memory: &mut TerrainMemory, cells: &[(Cell, &str)]| {
            let mut w = Writer::new(0, "playing", 0);
            let head = w.bytes.len();
            let cells = cells.iter().map(|&(c, r)| (c, r.to_owned())).collect();
            assert!(write_terrain_delta(&mut w, memory, cells));
            w.bytes[head..].to_owned()
        };
        let mut memory = TerrainMemory::new();
        assert_eq!(
            rows(&mut memory, &[((2, 1), "0"), ((1, 1), "5")]),
            "t\t1\t1\t5\nt\t2\t1\t0\n"
        );
        assert_eq!(rows(&mut memory, &[((1, 1), "5"), ((2, 1), "0")]), "");
        // A mark change (tree felled) resends the cell with the same land type.
        assert_eq!(
            rows(&mut memory, &[((1, 1), "5"), ((2, 1), "0\tobject\tTREE01")]),
            "t\t2\t1\t0\tobject\tTREE01\n"
        );
        assert_eq!(
            rows(&mut memory, &[((1, 1), "0"), ((3, 3), "2")]),
            "t\t1\t1\t0\nt\t3\t3\t2\nr\t2\t1\n"
        );
        assert_eq!(
            memory,
            TerrainMemory::from([((1, 1), "0".to_owned()), ((3, 3), "2".to_owned())])
        );
        assert_eq!(rows(&mut memory, &[]), "r\t1\t1\nr\t3\t3\n");
        assert!(memory.is_empty());
    }

    // Run with RA_ARENA_SAMPLE_RUN set to a --battle output from
    // tests/check-observations.py. Only aggregate counts leave this test.
    #[test]
    #[ignore = "requires retail assets and an uncompressed combat replay"]
    fn visible_projectile_sampling_by_phase() -> anyhow::Result<()> {
        use crate::config::{MatchConfig, game_dir};
        use vera20k_core::sim::{
            replay::{ReplayLog, ReplayPlayback, prepare_authored_replay_world},
            world::FrameEffects,
        };
        let root = std::path::PathBuf::from(std::env::var("RA_ARENA_SAMPLE_RUN")?);
        let cfg = MatchConfig::load(&root.join("engine/round-1.json"))?;
        let log = ReplayLog::decode_json(&std::fs::read(root.join("replays/round-1.json"))?)?;
        let start = log.standalone_startup()?;
        let map = &log.header.map_name;
        let mut game = vera20k_core::headless_scenario::load_with_launch_and_ini(
            &game_dir(None)?, map, start.seed(), start.launch_descriptor(map)?, &Default::default(),
            start.recorded_game_mode(), Some(start.native_id_prefix()?), None,
        ).map_err(|e| anyhow::anyhow!("{e}"))?;
        prepare_authored_replay_world(&mut game.runtime.simulation);
        let mut cursor = ReplayPlayback::prepare(&mut game.runtime, std::sync::Arc::new(log),
            &game.source, game.map.ini.content_hash())?;
        let owners = crate::launch::resolve_owners(game.sim(), &cfg)?;
        let mut exposures = BTreeMap::new();
        while cursor.can_advance() {
            let sim = game.sim();
            let frame = sim.session().tick();
            for (seat, &owner) in owners.iter().enumerate() {
                visit_projectiles(sim, &game.runtime.resources.rules, Some(owner), |id, _| {
                    exposures.entry((seat,id)).or_insert_with(Vec::new).push(frame);
                });
            }
            cursor.advance(&mut game.runtime, &mut FrameEffects::empty())?;
        }
        cursor.verification(&game.runtime)?;
        assert!(!exposures.is_empty(), "fixture did not exercise projectile visibility");
        for interval in [16, 8, 6, 4] {
            let (mut seen, mut consecutive, mut lead) = (0, 0, 0);
            for frames in exposures.values() {
                for phase in 0..interval {
                    let mut samples = frames.iter().copied().filter(|f| f % interval == phase);
                    if let Some(first) = samples.next() {
                        seen += 1;
                        lead += frames.last().unwrap() - first;
                        let mut previous = first;
                        consecutive += usize::from(samples.any(|f| {
                            let pair = f == previous + interval;
                            previous = f;
                            pair
                        }));
                    }
                }
            }
            println!("interval {interval} total {} seen {seen} consecutive {consecutive} lead {lead}",
                exposures.len() as u64 * interval);
        }
        Ok(())
    }

    #[test]
    fn byte_cap_is_atomic() {
        let mut w = Writer::new(0, "playing", 0);
        let part = "o".repeat(BYTE_CAP - w.bytes.len() - 1);
        assert!(!w.append(&[Budget::Own], format_args!("{part}\nu\n")));
        assert_eq!(w.counts[Budget::Own as usize], 0);
        assert!(w.append(&[Budget::Own], format_args!("{part}\n")));
        assert_eq!(w.bytes.len(), BYTE_CAP);
        assert!(!w.append(&[], format_args!("\n")));
    }
}
