//! NativeView.Filter assigns stable aliases to our units, including passengers.
//! Visible contacts lose their alias on loss of vision or change of owner.
//! Remember only the preceding roster, never a previous action token.
use super::catalog::{country, NEUTRAL, OWN, QUEUES};
use super::*;
use crate::wire::ra2yr::{Coordinates, Factory, House};

struct Job {
    ty: u32,
    progress: i32,
    product: u32,
    id: Option<String>,
}

fn active_job<'a>(d: &'a Value, row: &Value) -> Option<&'a str> {
    let mut matching = array(d, "productionJobs").iter().filter(|j| {
        j["category"] == row["category"]
            && j["type"] == row["type"]
            && matches!(string(&j["state"]), "building" | "paused" | "ready")
    });
    let id = matching.next()?["jobId"].as_str()?;
    (!id.is_empty() && matching.next().is_none()).then_some(id)
}

#[derive(Default)]
pub struct Track {
    next: u32,
    previous: HashMap<String, Object>,
    // Negative evidence for production attribution only. No past alias is
    // accepted as a current identity or capability after a gap in visibility.
    known_own: HashSet<String>,
    // Map objectives known at launch. Never assign one a command alias
    // until the seat observes that building.
    sites: BTreeMap<Pos, (u32, u32)>,
    jobs: HashMap<usize, Job>,
    identity: Option<(i32, i32)>,
    pub starts: HashMap<u32, Pos>,
    pub(super) base: bases::Tracker,
    pub missing: usize,
}
pub fn at(o: &Object) -> Pos {
    o.coordinates
        .map(|p| (p.x / 256, p.y / 256))
        .unwrap_or_default()
}
pub fn loc((x, y): Pos) -> Coordinates {
    Coordinates {
        x: x * 256 + 128,
        y: y * 256 + 128,
        z: 0,
    }
}
pub fn pos(v: &Value) -> Pos {
    (int(&v["x"]), int(&v["y"]))
}
pub fn valid(p: Pos) -> bool {
    (0..512).contains(&p.0) && (0..512).contains(&p.1)
}
pub fn mission(s: &str) -> i32 {
    match s {
        "Sleep" => 0,
        "Attack" => 1,
        "Move" => 2,
        "QMove" => 3,
        "Retreat" => 4,
        "Guard" => 5,
        "Sticky" => 6,
        "Enter" => 7,
        "Capture" => 8,
        "Eaten" => 9,
        "Harvest" => 10,
        "Area_Guard" => 11,
        "Return" => 12,
        "Stop" => 13,
        "Ambush" => 14,
        "Hunt" => 15,
        "Unload" => 16,
        "Sabotage" => 17,
        "Construction" => 18,
        "Selling" => 19,
        "Repair" => 20,
        "Rescue" => 21,
        "Missile" => 22,
        "Harmless" => 23,
        "Open" => 24,
        "Patrol" => 25,
        "Wait" => 28,
        "AttackMove" | "Attack_Move" => 29,
        _ => -1,
    }
}
#[derive(Default)]
pub struct Seen<'s> {
    pub id: HashMap<&'s str, u32>,
    pub raw: HashMap<u32, &'s Value>,
    pub queues: HashMap<u32, &'s Value>,
    pub ready: HashSet<u32>,
}
impl<'s> Seen<'s> {
    pub fn alias(&self, ptr: u32) -> Option<&'s str> {
        self.raw.get(&ptr)?.get("id")?.as_str()
    }
}
impl Track {
    pub(super) fn remember_sites(&mut self, tiles: &[(String, Pos)], c: &Catalog) {
        for (code, p) in tiles {
            if let Some(m) = c.models.get(code).filter(|m| m.kind == 6) {
                let ptr = self.allocate();
                self.sites.insert(*p, (m.ptr, ptr));
            }
        }
    }
    pub(super) fn cancelled(&mut self, ty: u32) {
        // On identity-v1 the job's own terminal state takes precedence over
        // a cancellation by type, which may apply to another queued copy.
        self.jobs.retain(|_, j| j.id.is_some() || j.ty != ty);
    }
    fn contiguous(&self, d: &Value) -> bool {
        let Some((tick, frame)) = self.identity else {
            return false;
        };
        let marker = &d["identityEvents"][0];
        marker["kind"] == "interval"
            && marker["frame"] == frame
            && tick.checked_add(1) == Some(int(&d["tick"]))
    }
    // The original brain binds a task to a product while it is still in
    // the factory. Arena assigns an alias only after delivery. Transfer the
    // product key exactly once when its queue ends or rolls over. A new
    // unit of the same type during an ongoing job (e.g. a crate or clone)
    // must not steal the unfinished product.
    fn released<'v>(
        &self,
        d: &'v Value,
        c: &Catalog,
        inputs: &[(u32, &'v Value)],
    ) -> HashMap<&'v str, u32> {
        let mut out = HashMap::new();
        for (&slot, job) in &self.jobs {
            let ty = c.name(job.ty);
            let target = if let Some(id) = &job.id {
                if !self.contiguous(d) {
                    continue;
                }
                let Some(done) = array(d, "productionJobs").iter().find(|j| {
                    j["jobId"] == id.as_str()
                        && j["category"] == QUEUES[slot]
                        && j["type"] == ty
                        && matches!(string(&j["state"]), "placed" | "released")
                }) else {
                    continue;
                };
                let [recipient] = array(done, "products") else {
                    continue;
                };
                Some(string(recipient))
            } else {
                // Legacy hosts have no job IDs. Only a single fresh candidate
                // and independently observed queue rollover can link a task.
                if self.identity.is_some()
                    || d["productionJobs"].is_array()
                    || d["identityEvents"].is_array()
                    || array(d, "production").iter().any(|row| {
                        row["category"] == QUEUES[slot]
                            && row["type"] == ty
                            && int(&row["progress"]) >= job.progress
                    })
                {
                    continue;
                }
                None
            };
            let mut candidates = inputs.iter().filter_map(|&(owner, row)| {
                let alias = string(&row["id"]);
                (owner == OWN
                    && row["type"] == ty
                    && !self.known_own.contains(alias)
                    && target.is_none_or(|wanted| wanted == alias))
                .then_some(alias)
            });
            if let (Some(alias), None) = (candidates.next(), candidates.next()) {
                out.insert(alias, job.product);
            }
        }
        out
    }
    fn allocate(&mut self) -> u32 {
        self.next = self.next.checked_add(1).expect("object identity pool");
        0x100_0000 + self.next
    }
    fn objects<'v>(
        &mut self,
        d: &'v Value,
        terrain: &[VisibleTile],
        s: &mut GameState,
        c: &Catalog,
        players: &HashMap<&str, u32>,
    ) -> Result<Seen<'v>> {
        let mut seen = Seen::default();
        let mut inputs: Vec<(u32, &Value)> = vec![];
        for (k, base) in [
            ("buildings", OWN),
            ("units", OWN),
            ("enemies", 0),
            ("allies", 0),
            ("neutralBuildings", NEUTRAL),
        ] {
            for row in array(d, k) {
                let default = if k == "enemies" && players.len() == 2 {
                    2
                } else {
                    base
                };
                let owner = if base == 0 {
                    players
                        .get(string(&row["owner"]))
                        .copied()
                        .unwrap_or(default)
                } else {
                    base
                };
                if owner == 0 || !valid(pos(row)) || row["id"].as_str().is_none() {
                    continue;
                }
                if !c.models.contains_key(string(&row["type"])) {
                    self.missing += 1;
                    continue;
                }
                inputs.push((owner, row));
            }
        }
        ensure!(inputs.len() <= 4096, "object budget");
        let mut current = HashMap::new();
        let mut delivered = self.released(d, c, &inputs);
        for &(owner, row) in &inputs {
            let m = &c.models[string(&row["type"])];
            let name = string(&row["id"]);
            let first_own = owner == OWN && self.known_own.insert(name.to_owned());
            let site = if m.kind == 6 {
                self.sites.remove(&pos(row))
            } else {
                None
            };
            let ptr = self
                .previous
                .get(name)
                .filter(|o| o.pointer_house == owner && o.pointer_technotypeclass == m.ptr)
                .map(|o| o.pointer_self)
                .or_else(|| {
                    if first_own {
                        delivered.remove(name)
                    } else {
                        None
                    }
                })
                .or_else(|| site.filter(|(t, _)| *t == m.ptr).map(|(_, ptr)| ptr))
                .unwrap_or_else(|| self.allocate());
            ensure!(
                !name.is_empty() && seen.id.insert(name, ptr).is_none(),
                "duplicate alias"
            );
            seen.raw.insert(ptr, row);
            let raw_hp = int(&row["health"]).clamp(1, 100);
            let job = if row["underConstruction"] == true {
                18
            } else if row["mission"].is_string() {
                mission(string(&row["mission"]))
            } else if m.kind == 6 {
                5
            } else {
                -1
            };
            let pos = pos(row);
            let destination = row["destinationX"]
                .as_i64()
                .zip(row["destinationY"].as_i64())
                .map(|(x, y)| (x as i32, y as i32))
                .filter(|p| valid(*p))
                .map(loc);
            let level = row["experienceBits"]
                .as_i64()
                .map(|x| f32::from_bits(x as u32))
                .filter(|x| x.is_finite())
                .unwrap_or(int(&row["veterancy"]) as f32)
                .clamp(0., 4.);
            let host = s.houses.iter().find(|h| h.self_ == owner);
            let cargo = int(&row["cargo"]).clamp(0, m.capacity.max(0));
            // Arena publishes bales, not the player's exact ore/gem composition.
            // Use the regular ore credit per bale as a conservative public estimate.
            let load = cargo.saturating_mul(c.value[0]);
            let object = Object {
                pointer_technotypeclass: m.ptr,
                pointer_self: ptr,
                unique_id: ptr,
                pointer_house: owner,
                pointer_initial_owner: owner,
                owner_country_index: host.map_or(-1, |h| h.type_array_index),
                health: ((raw_hp * m.max_hp + 50) / 100).max(1),
                coordinates: Some(loc(pos)),
                on_map: true,
                object_type: m.kind,
                movement_domain: m.movement,
                // The protocol does not export aircraft altitude. A deployed
                // helicopter, a reloading jet at a pad and passengers are grounded.
                airborne: m.movement == 3
                    && row["deployed"] != true
                    && !(m.kind == 2
                        && row["moving"] != true
                        && (row["reloading"] == true || matches!(job, 0 | 5 | 7 | 16 | 20))),
                cloak_state: if row["cloaked"] == true { 2 } else { 0 },
                garrison_telemetry_version: u32::from(
                    m.kind == 6
                        && row["capacity"].is_number()
                        && (row["occupants"] == 0
                            || owner == NEUTRAL && row["occupants"].is_null()),
                ),
                has_mind_control: m.controller,
                has_locomotor_attack: m.magnet,
                armor_multiplier: 1.,
                speed_multiplier: 1.,
                speed_percentage: if row["moving"] == true { 1.0 } else { 0. },
                firepower_multiplier: 1.,
                veterancy: level,
                combat_telemetry_version: 1,
                body_facing: (int(&row["facing"]) as u32 & 255) << 8,
                turret_facing: (int(&row["turretFacing"]) as u32 & 255) << 8,
                destination,
                current_mission: job,
                deployed: row["deployed"] == true,
                is_harvester: m.mineral,
                cargo_capacity_units: m.capacity,
                stored_tiberium: load,
                stored_resource_units: cargo as f32,
                is_harvesting: job == 10 && row["moving"] != true,
                unloading: job == 16,
                parasite_eating_me: u32::from(row["parasite"] == true),
                maneuver_telemetry_version: 1,
                opportunity_fire: m.fire_on_move,
                immune_radiation: m.rad,
                immune_psionics: m.psi,
                crusher: m.crusher,
                crushable: m.crushable && row["deployed"] != true,
                crush_telemetry_version: 1,
                ..Default::default()
            };
            s.objects.push(object);
        }
        // An escort can be listed first and even start closer to another
        // waypoint. Never follow the MCV into the centre with our own start.
        if !self.starts.contains_key(&OWN) {
            if let Some(o) = s
                .objects
                .iter()
                .filter(|o| o.pointer_house == OWN && o.on_map)
                .min_by_key(|o| {
                    !matches!(
                        c.name(o.pointer_technotypeclass),
                        "AMCV" | "SMCV" | "PCV" | "NACNST" | "GACNST" | "YACNST"
                    )
                })
            {
                self.starts.insert(OWN, at(o));
            }
        }
        let mut aboard = Vec::new();
        for o in &mut s.objects {
            let row = seen.raw[&o.pointer_self];
            if let Some(&target) = seen.id.get(string(&row["target"])) {
                o.target_object = target;
                if matches!(o.current_mission, 7 | 16 | 20) {
                    o.first_radio_link = target;
                }
            }
            if o.pointer_house == OWN {
                for alias in array(row, "passengers").iter().filter_map(Value::as_str) {
                    ensure!(
                        !seen.id.contains_key(alias) && !current.contains_key(alias),
                        "ambiguous passenger"
                    );
                    // The manifest contains no type or health. Carry forward
                    // only previously observed own passengers. Never allow
                    // them to submit orders while inside a carrier.
                    let Some(prev) = self.previous.get(alias).filter(|p| p.pointer_house == OWN)
                    else {
                        continue;
                    };
                    let mut rider = prev.clone();
                    rider.coordinates = o.coordinates;
                    rider.transporter = o.pointer_self;
                    rider.target_object = 0;
                    rider.destination = None;
                    rider.first_radio_link = 0;
                    rider.speed_percentage = 0.;
                    rider.on_map = false;
                    rider.in_limbo = true;
                    rider.airborne = false;
                    if c.model(o.pointer_technotypeclass).is_some_and(|m| m.gunner) {
                        if let Some(m) = c.model(rider.pointer_technotypeclass) {
                            o.current_weapon_number = m.ifv_mode;
                        }
                    }
                    current.insert(alias.to_owned(), rider.clone());
                    aboard.push(rider);
                }
            }
            current.insert(string(&row["id"]).to_owned(), o.clone());
        }
        s.objects.extend(aboard);
        // A sampled building-free foundation disproves a static objective.
        // The anchor can remain in shroud even when its near edge is seen.
        // Keep no phantom objectives once a site is gone or has been seen.
        if !self.sites.is_empty() {
            let clear: HashSet<_> = terrain
                .iter()
                .filter(|t| t.obstructed == Some(false))
                .map(|t| (t.x, t.y))
                .collect();
            self.sites.retain(|&p, &mut (ty, _)| {
                !clear.contains(&p)
                    && c.shapes.get(&ty).is_none_or(|shape| {
                        let mut observed = 0;
                        for q in shape.cells(p) {
                            if clear.contains(&q) {
                                observed += 1;
                            }
                        }
                        observed < 2
                    })
            });
            for (&p, &(ty, ptr)) in &self.sites {
                let Some(model) = c.model(ty) else { continue };
                s.objects.push(Object {
                    pointer_technotypeclass: ty,
                    pointer_self: ptr,
                    unique_id: ptr,
                    object_type: 6,
                    owner_country_index: -1,
                    pointer_house: NEUTRAL,
                    pointer_initial_owner: NEUTRAL,
                    coordinates: Some(loc(p)),
                    health: model.max_hp,
                    on_map: true,
                    current_mission: 5,
                    armor_multiplier: 1.,
                    firepower_multiplier: 1.,
                    speed_multiplier: 1.,
                    ..Default::default()
                });
            }
        }
        self.previous = current;
        Ok(seen)
    }
    fn factories<'v>(&mut self, d: &'v Value, s: &mut GameState, c: &Catalog, seen: &mut Seen<'v>) {
        let mut latest = HashMap::new();
        for row in array(d, "production") {
            let Some(slot) = QUEUES.iter().position(|&k| k == string(&row["category"])) else {
                continue;
            };
            let Some(m) = c.models.get(string(&row["type"])) else {
                continue;
            };
            let cost = c.template(m.ptr).unwrap().cost;
            let pct = int(&row["progress"]).clamp(0, 100);
            let completed = matches!(string(&row["state"]), "ready" | "completed");
            let paused = matches!(string(&row["state"]), "paused" | "hold");
            let id = active_job(d, row);
            let product = self
                .jobs
                .get(&slot)
                .filter(|j| {
                    j.ty == m.ptr
                        && match (j.id.as_deref(), id) {
                            (Some(a), Some(b)) => a == b && self.contiguous(d),
                            (None, None) => self.identity.is_none() && pct >= j.progress,
                            _ => false,
                        }
                })
                .map(|j| j.product)
                .unwrap_or_else(|| self.allocate());
            latest.insert(
                slot,
                Job {
                    ty: m.ptr,
                    progress: pct,
                    product,
                    id: id.map(str::to_owned),
                },
            );
            seen.queues.insert(m.ptr, row);
            if completed {
                seen.ready.insert(m.ptr);
            }
            let queued = int(&row["queued"]).clamp(0, 64) as usize;
            s.objects.push(Object {
                pointer_self: product,
                unique_id: product,
                pointer_technotypeclass: m.ptr,
                object_type: m.kind,
                pointer_house: OWN,
                pointer_initial_owner: OWN,
                in_limbo: true,
                health: m.max_hp,
                ..Default::default()
            });
            s.factories.push(Factory {
                is_manual: paused
                    && array(d, "actions")
                        .iter()
                        .any(|a| a["kind"] == "resume" && a["type"] == row["type"]),
                owner: OWN,
                object: product,
                self_: 0x2_0000 + slot as u32,
                completed,
                on_hold: paused,
                is_suspended: paused,
                progress_timer: 54 * pct / 100,
                original_balance: 0,
                total_cost: cost,
                balance: cost * (100 - pct) / 100,
                production_step: 1,
                production_rate: (m.frames / 54).max(1),
                production_time_left: if completed { 0 } else { (m.frames / 54).max(1) },
                production_timer_ticking: !paused && !completed,
                queued_objects: vec![m.ptr; queued],
            });
        }
        self.jobs = latest;
        if self.identity.is_some()
            || d["productionJobs"].is_array()
            || d["identityEvents"].is_array()
        {
            self.identity = Some((int(&d["tick"]), int(&d["frame"])));
        }
    }
    pub fn frame<'v>(
        &mut self,
        d: &'v Value,
        terrain: &[VisibleTile],
        c: &Catalog,
        session: u64,
        start: i32,
        tech: i32,
    ) -> Result<(GameState, Seen<'v>)> {
        let mut gs = GameState {
            current_frame: int(&d["frame"]) as u32,
            economy_session_id: session,
            stage: 2,
            tech_level: tech,
            ..Default::default()
        };
        let mut players = HashMap::new();
        let mut next = 2;
        let e = &d["economy"];
        for h in array(d, "players") {
            let own = h["own"] == true;
            let faction = string(&h["country"]);
            let ptr = if own {
                OWN
            } else {
                let p = next;
                next += 1;
                p
            };
            ensure!(ptr < NEUTRAL, "player limit");
            let name = string(&h["name"]);
            players.insert(name, ptr);
            let money = if own { int(&e["credits"]).max(0) } else { 0 };
            gs.houses.push(House {
                array_index: ptr as i32,
                self_: ptr,
                name: name.to_owned(),
                faction: faction.to_owned(),
                is_human_player: !own,
                allies_mask: 1 << ptr,
                defeated: h["defeated"] == true,
                start_credits: start,
                money,
                available_money: money,
                type_array_index: country(faction),
                power_output: if own { int(&e["powerOutput"]) } else { 0 },
                power_drain: if own { int(&e["powerDrain"]) } else { 0 },
                cost_multiplier: 1.,
                build_time_multiplier: 1.,
                ..Default::default()
            });
        }
        ensure!(
            gs.houses.len() == 2
                && gs
                    .houses
                    .iter()
                    .filter(|h| h.self_ == OWN && h.type_array_index >= 0)
                    .count()
                    == 1,
            "expected one standard 1v1 seat"
        );
        gs.houses.push(House {
            self_: NEUTRAL,
            array_index: NEUTRAL as i32,
            faction: "Neutral".into(),
            name: "Neutral".into(),
            is_human_player: true,
            type_array_index: -1,
            ..Default::default()
        });
        let mut seen = self.objects(d, terrain, &mut gs, c, &players)?;
        self.factories(d, &mut gs, c, &mut seen);
        Ok((gs, seen))
    }
}
