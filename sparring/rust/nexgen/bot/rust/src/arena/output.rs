//! One action sink and one admission/budget gate for every NexGen director.
//! Rebuild all capabilities and aliases from this observation, never the atlas.
use super::*;
use super::{
    terrain::Terrain,
    view::{at, loc, pos, valid, Seen},
};
use crate::{
    brain::expansion::Engine,
    wire::commands::{ManeuverProbe, ManeuverQuery, PlaceQuery},
};
pub struct Io<'a> {
    pub world: Option<&'a World>,
    pub(super) movement: Option<&'a feedback::Movement>,
    pub d: &'a Value,
    pub seen: &'a Seen<'a>,
    pub c: &'a Catalog,
    pub terrain: &'a Terrain,
    pub objects: &'a HashMap<u32, &'a Object>,
    pub tick: i32,
    pub frame: u32,
    actions: HashMap<(u32, &'a str, u32), &'a Value>,
    points: HashMap<(u32, Pos), &'a Value>,
    extra: HashMap<u32, HashSet<Pos>>,
    queues: HashSet<String>,
    used: HashSet<u32>,
    max: usize,
    pub orders: Vec<Order>,
    pub ids: Vec<String>,
    pub events: Vec<Value>,
    pub probes: usize,
    pub sites: usize,
    pub(super) iron: Option<(u32, Pos)>,
    pub(super) service_orders: HashSet<usize>,
    pub(super) consumed: HashSet<u32>,
    pub diagnostic: bool,
    pub denied: BTreeMap<String, usize>,
}
pub(super) fn cap(r: &Value, k: &str) -> bool {
    array(r, "capabilities").iter().any(|v| v == k)
}
impl<'a> Io<'a> {
    pub fn new(
        d: &'a Value,
        c: &'a Catalog,
        t: &'a Terrain,
        objects: &'a HashMap<u32, &'a Object>,
        seen: &'a Seen<'a>,
        diagnostic: bool,
    ) -> Self {
        let mut actions = HashMap::new();
        let mut points = HashMap::new();
        let mut extra = HashMap::new();
        for offer in array(d, "actions") {
            let kind = string(&offer["kind"]);
            let get = |k: &str| seen.id.get(string(&offer[k])).copied().unwrap_or(0);
            let p = if matches!(kind, "place" | "produce" | "cancel" | "resume" | "hold") {
                let Some(m) = c.models.get(string(&offer["type"])) else {
                    continue;
                };
                m.ptr
            } else {
                get("unit")
            };
            if p == 0 {
                continue;
            }
            if kind == "place" {
                points.insert((p, pos(offer)), offer);
                continue;
            }
            actions.entry((p, kind, get("target"))).or_insert(offer);
        }
        for row in array(d, "placeable") {
            let Some(m) = c.models.get(string(&row["type"])) else {
                continue;
            };
            let set = extra.entry(m.ptr).or_insert_with(HashSet::new);
            for p in array(row, "keys") {
                if let Some(k) = p.as_i64().filter(|&k| (0..512 * 512).contains(&k)) {
                    set.insert((k as i32 % 512, k as i32 / 512));
                }
            }
        }
        Self {
            world: None,
            movement: None,
            d,
            seen,
            c,
            terrain: t,
            objects,
            tick: int(&d["tick"]),
            frame: int(&d["frame"]) as u32,
            actions,
            points,
            extra,
            max: int(&d["maxOrdersPerStep"]).clamp(0, 128) as usize,
            queues: HashSet::new(),
            used: HashSet::new(),
            ids: vec![],
            orders: vec![],
            events: vec![],
            probes: 0,
            sites: 0,
            iron: None,
            service_orders: HashSet::new(),
            consumed: HashSet::new(),
            diagnostic,
            denied: BTreeMap::new(),
        }
    }
    fn offered(&self, ty: u32, p: Pos) -> bool {
        self.points.contains_key(&(ty, p)) || self.extra.get(&ty).is_some_and(|v| v.contains(&p))
    }
    pub(super) fn has_site(&self, ty: u32) -> bool {
        self.points.keys().any(|&(id, _)| id == ty)
            || self.extra.get(&ty).is_some_and(|v| !v.is_empty())
    }
    pub(super) fn can_produce(&self, reg: &str) -> bool {
        self.c
            .models
            .get(reg)
            .is_some_and(|m| self.actions.contains_key(&(m.ptr, "produce", 0)))
    }
    fn factory(&self, q: Order) -> Option<(String, String)> {
        let key = q.target;
        let type_name = self.c.name(key);
        let p = (q.x.div_euclid(256), q.y.div_euclid(256));
        if q.op == 2 {
            if !self.seen.ready.contains(&key) || !self.offered(key, p) {
                return None;
            }
            if let Some(place) = self.points.get(&(key, p)) {
                return Some((
                    string(&place["id"]).into(),
                    string(&place["category"]).into(),
                ));
            }
            return Some((
                format!("r:{}:place:{}:{}:{}", self.tick, type_name, p.0, p.1),
                string(&self.seen.queues.get(&key)?["category"]).into(),
            ));
        }
        let kind = if q.op == 8 {
            "cancel"
        } else if self.actions.contains_key(&(key, "resume", 0)) {
            "resume"
        } else {
            "produce"
        };
        let offer = self.actions.get(&(key, kind, 0))?;
        Some((
            string(&offer["id"]).into(),
            string(&offer["category"]).into(),
        ))
    }
    fn unit(&self, q: Order) -> Option<String> {
        let actor = q.actor;
        let o = *self.objects.get(&actor)?;
        if o.pointer_house != OWN || !o.on_map {
            return None;
        }
        if matches!(q.op, 3 | 7) && q.heap != 0 && q.heap != o.unique_id {
            return None;
        }
        let row = *self.seen.raw.get(&actor)?;
        let id = self.seen.alias(actor)?;
        let offer = |k: &str, t| {
            self.actions
                .get(&(actor, k, t))
                .and_then(|a| a["id"].as_str())
                .map(String::from)
        };
        let req = |k: &str| cap(row, k).then(|| format!("r:{}:{k}:{id}", self.tick));
        let p = (q.x.div_euclid(256), q.y.div_euclid(256));
        let march = |attack: bool| -> Option<String> {
            if !self.terrain.playable(p) {
                return None;
            }
            let k = if attack { "attack_march" } else { "march" };
            let base = if self.d["exploredTerrain"].is_array() && cap(row, k) {
                req(k)
            } else if self.terrain.live.contains(&p) {
                req(if attack { "attack_move" } else { "move" })
            } else {
                None
            }?;
            Some(format!("{base}:{}:{}", p.0, p.1))
        };
        let target = q.target;
        if q.op == 7
            && target != 0
            && q.flag != 0
            && self
                .objects
                .get(&target)
                .is_none_or(|o| !o.on_map || o.unique_id != q.flag)
        {
            return None;
        }
        let aimed = |v: &[&str]| v.iter().find_map(|k| offer(k, target));
        match q.op {
            3 => {
                if q.kind == 1 && o.deployed || q.kind == 2 && !o.deployed {
                    return None;
                }
                if o.object_type == 6 {
                    offer("undeploy", 0)
                } else {
                    offer("deploy", 0).or_else(|| offer("unload", 0))
                }
            }
            5 => {
                if q.x as u32 == o.unique_id {
                    offer("sell", 0)
                } else {
                    None
                }
            }
            6 => offer("repair", 0),
            // Private adapter code for the removed primary-factory hook.
            10 if o.object_type == 6 => req("primary_factory"),
            7 => match q.kind {
                1 | 0x76 | 0x78 | 0x7b | 0x7a if target != 0 => {
                    aimed(&["attack", "repair_vehicle"])
                }
                0x72 if o.object_type == 6 && target != 0 => offer("sell", 0),
                0x74 if target != 0 => aimed(&["attack", "force_attack"]),
                // A side shot must not replace a movement command. Actors
                // en route keep the engine's own opportunity fire.
                0x7e if target != 0
                    && row["moving"] == false
                    && row["weaponReady"] == true
                    && !matches!(o.current_mission, 2 | 3 | 29) =>
                {
                    aimed(&["attack"])
                }
                0x75 if target != 0 => aimed(&["attack", "force_attack", "repair_vehicle"]),
                0x77 if q.z == 0x484f4c44 => req("stop").or_else(|| req("guard")),
                2 | 0x77 => march(false),
                // Unarmed egress uses the same destination even on seats without
                // an attack-move capability (notably engineers after training).
                29 | 0x79 => march(true).or_else(|| {
                    if !cap(row, "attack_march") && !cap(row, "attack_move") {
                        march(false)
                    } else {
                        None
                    }
                }),
                7 | 8 | 17 | 0x73 if target != 0 => {
                    if let Some(act) = aimed(&[
                        "capture",
                        "infiltrate",
                        "engineer_repair",
                        "board",
                        "repair_vehicle",
                    ]) {
                        return Some(act);
                    }
                    let subject = self.objects.get(&target)?;
                    let alias = self.seen.alias(target)?;
                    let held = self.seen.raw.get(&target)?;
                    let key = match (subject.pointer_house, subject.object_type) {
                        (OWN, 6)
                            if cap(row, "recycle")
                                && self
                                    .c
                                    .model(subject.pointer_technotypeclass)
                                    .is_some_and(|m| m.grinding) =>
                        {
                            "recycle"
                        }
                        (OWN | catalog::NEUTRAL, 6)
                            if cap(row, "garrison")
                                && held["capacity"]
                                    .as_i64()
                                    .is_some_and(|n| n > int(&held["occupants"]) as i64) =>
                        {
                            "garrison"
                        }
                        (OWN, 6) if cap(row, "enter") => "enter",
                        (OWN, 1 | 2)
                            if held["passengers"].is_array() || held["capacity"].is_number() =>
                        {
                            "board"
                        }
                        (owner, 6)
                            if owner != OWN
                                && owner != catalog::NEUTRAL
                                && cap(row, "plant_c4")
                                && self
                                    .c
                                    .model(subject.pointer_technotypeclass)
                                    .is_some_and(|m| m.can_c4) =>
                        {
                            "plant_c4"
                        }
                        _ => return None,
                    };
                    req(key).map(|s| format!("{s}:{alias}"))
                }
                10 => array(self.d, "actions")
                    .iter()
                    .filter(|v| v["kind"] == "harvest" && v["unit"] == id)
                    .min_by_key(|v| {
                        crate::nav::dist(if q.x > 0 || q.y > 0 { p } else { at(o) }, pos(v))
                    })
                    .and_then(|v| v["id"].as_str())
                    .map(str::to_string),
                13 => req("stop"),
                0x7a => req("guard"),
                16 => offer("unload", 0),
                0x7d if !o.deployed => offer("deploy", 0),
                _ => None,
            },
            _ => None,
        }
    }
    fn select(&self, q: Order) -> Result<(String, String), &'static str> {
        if q.seat != OWN as i32 {
            return Err("seat");
        }
        if self.orders.len() >= self.max {
            return Err("capacity");
        }
        if matches!(q.op, 1 | 2 | 8) {
            let (id, queue) = self.factory(q).ok_or("no-offer")?;
            if queue.is_empty() || self.queues.contains(&queue) {
                return Err("queue-busy");
            }
            return Ok((id, queue));
        }
        if q.op == 9 && matches!(q.kind, 1 | 2) {
            if self.consumed.contains(&q.heap) {
                return Err("duplicate-charge");
            }
            if self.queues.contains("superweapon") {
                return Err("ability-busy");
            }
            let (name, grant) = self
                .c
                .utilities(self.d)
                .find(|(_, s)| s.index == q.heap)
                .ok_or("no-grant")?;
            let p = (q.x.div_euclid(256), q.y.div_euclid(256));
            if (q.kind == 2) != (grant.kind == 9) {
                return Err("ability-shape");
            }
            if matches!(grant.kind, 9 | 10) {
                let fits = |p: Pos| {
                    (-1..=1)
                        .all(|dx| (-1..=1).all(|dy| self.terrain.playable((p.0 + dx, p.1 + dy))))
                };
                if !fits(p) || (q.kind == 2 && !fits((q.z & 65535, q.z >> 16))) {
                    return Err("chrono-footprint");
                }
            }
            if !self.terrain.playable(p) {
                return Err("off-map");
            }
            return Ok((
                format!("r:{}:superweapon:{name}:{}:{}", self.tick, p.0, p.1),
                "superweapon".into(),
            ));
        }
        if q.op == 4 {
            return Err("automatic-delivery");
        }
        if self.used.contains(&q.actor) {
            return Err("unit-busy");
        }
        let id = self.unit(q).ok_or("unavailable")?;
        Ok((id, String::new()))
    }
    pub(super) fn available(&self, ptr: u32) -> bool {
        self.orders.len() < self.max && !self.used.contains(&ptr)
    }
    pub(super) fn granted(&self, ptr: u32, kind: &str) -> bool {
        self.actions.contains_key(&(ptr, kind, 0))
    }
    pub(super) fn aux(&mut self, q: Order, why: &str) -> bool {
        let index = self.orders.len();
        if !self.submit(q, why) {
            return false;
        }
        self.service_orders.insert(index);
        true
    }
    fn verify_site(&self, q: Order) -> Option<Order> {
        let target = *self.objects.get(&q.target)?;
        let actor = *self.objects.get(&q.actor)?;
        if target.pointer_house != catalog::NEUTRAL
            || target.object_type != 6
            || !target.on_map
            || self.seen.raw.contains_key(&q.target)
            || self.seen.alias(q.target).is_some()
            || actor.pointer_house != OWN
            || actor.object_type != 15
            || !actor.on_map
            || q.flag != target.unique_id
            || q.heap != actor.unique_id
            || self.used.contains(&q.actor)
        {
            return None;
        }
        let anchor = at(target);
        let shape = self.c.shapes.get(&target.pointer_technotypeclass)?;
        let from = at(actor);
        // Approach a different cell with line of sight to the anchor. The
        // original order stays unacknowledged until the public object appears.
        if matches!(actor.current_mission, 2 | 3) && actor.destination.is_some() {
            return None;
        }
        let mut perimeter = Vec::new();
        for dx in -1..=shape.w {
            for dy in -1..=shape.h {
                if dx >= 0 && dx < shape.w && dy >= 0 && dy < shape.h {
                    continue;
                }
                let p = (anchor.0 + dx, anchor.1 + dy);
                if p != from && self.terrain.playable(p) && !self.terrain.occupied.contains(&p) {
                    perimeter.push(p);
                }
            }
        }
        perimeter
            .sort_unstable_by_key(|&p| (crate::nav::dist(anchor, p), crate::nav::dist(from, p), p));
        for p in perimeter.into_iter().take(8) {
            if self
                .terrain
                .route(from, p, actor.movement_domain, 0., 18., 320)
                .is_some()
            {
                let point = loc(p);
                return Some(Order::unit(q.seat, actor, 2).pos(point.x, point.y));
            }
        }
        None
    }
    pub fn submit(&mut self, q: Order, why: &str) -> bool {
        if q.op == 7 && q.kind == 7 && !self.seen.raw.contains_key(&q.target) {
            if let Some(probe) = self.verify_site(q) {
                self.emit(probe, "verify site");
                return false;
            }
        }
        self.emit(q, why)
    }
    fn emit(&mut self, q: Order, why: &str) -> bool {
        // Intercept NexGen's private Iron Team lease locally. A lease is
        // not a grant, consumes no action and can never launch by itself.
        if q.op == 9 && q.kind == 0 {
            if q.seat != OWN as i32 || q.heap > 2 {
                return false;
            }
            self.iron = Some((q.heap, (q.x.div_euclid(256), q.y.div_euclid(256))));
            return true;
        }
        let (id, channel) = match self.select(q) {
            Ok(v) => v,
            Err(e) => {
                *self
                    .denied
                    .entry(format!("{}:{}:{e}", q.op, q.kind))
                    .or_default() += 1;
                if self.diagnostic && self.events.len() < 100 {
                    self.events.push(json!([
                        e,
                        why,
                        q.op,
                        q.kind,
                        self.c.name(q.target),
                        q.actor,
                        q.target,
                        q.x / 256,
                        q.y / 256
                    ]));
                }
                return false;
            }
        };
        if id.is_empty() || id.len() > 96 || self.ids.contains(&id) {
            return false;
        }
        if channel.is_empty() {
            self.used.insert(q.actor);
        } else {
            self.queues.insert(channel);
        }
        if self.diagnostic {
            let name = if matches!(q.op, 1 | 2 | 8) {
                self.c.name(q.target)
            } else {
                self.objects
                    .get(&q.actor)
                    .map_or("", |o| self.c.name(o.pointer_technotypeclass))
            };
            self.events.push(json!([
                "emit",
                why,
                q.op,
                q.kind,
                name,
                q.actor,
                q.target,
                q.x / 256,
                q.y / 256,
                &id
            ]));
        }
        self.orders.push(q);
        self.ids.push(id);
        true
    }
    fn probe_one(&mut self, p: &mut ManeuverProbe) {
        self.probes += 1;
        p.valid = false;
        p.reachable = false;
        p.waypoint = None;
        let Some(&u) = self.objects.get(&p.unit) else {
            return;
        };
        if !u.on_map || u.unique_id != p.unique_id || u.pointer_house != p.owner {
            return;
        }
        let goal = p.goal.map(|v| (v.x.div_euclid(256), v.y.div_euclid(256)));
        if p.target != 0 {
            let Some(&target) = self.objects.get(&p.target) else {
                return;
            };
            if !target.on_map || target.unique_id != p.target_id {
                return;
            }
            let Some(m) = self.c.model(u.pointer_technotypeclass) else {
                return;
            };
            let range = m
                .hits
                .iter()
                .filter(|(_, ag, aa)| if target.airborne { *aa } else { *ag })
                .map(|r| r.0)
                .max()
                .unwrap_or(0);
            let dist = (crate::nav::dist(at(u), at(target)) as f64).sqrt();
            p.can_crush = m.crusher
                && target.crushable
                && target.object_type == 15
                && target.pointer_house != u.pointer_house;
            let (reach, verses) = self
                .world
                .and_then(|w| w.arena_attack(u, target))
                .unwrap_or((range as f64 / 256., 1.));
            p.range_cells = reach;
            p.can_attack = reach > 0. && target.pointer_house != u.pointer_house;
            p.verses = if p.can_attack { verses } else { 0. };
            p.in_range = p.can_attack && dist <= p.range_cells;
            if u.target_object == p.target && u.pointer_house == OWN {
                if let Some(row) = self.seen.raw.get(&p.unit) {
                    p.in_range = row["targetInRange"].as_bool().unwrap_or(p.in_range);
                }
            }
        }
        p.valid = true;
        let Some(dest) = goal else { return };
        if self.probes > 4096 {
            p.search_exhausted = true;
            return;
        }
        let stop = p.stop_cells.clamp(0., 30.);
        let limit = if p.max_cells > 0. {
            p.max_cells.min(512.)
        } else {
            512.
        };
        let budget = if limit > 16. { 3300 } else { 440 };
        if let Some((distance, point)) =
            self.terrain
                .route(at(u), dest, u.movement_domain, stop, limit, budget)
        {
            if p.target == 0
                && self
                    .movement
                    .is_some_and(|m| m.stalled(u, point, self.frame))
            {
                *self
                    .denied
                    .entry("probe:no-progress".to_owned())
                    .or_default() += 1;
                return;
            }
            p.reachable = true;
            p.distance_cells = distance;
            p.waypoint = Some(
                p.goal
                    .filter(|_| point == dest)
                    .unwrap_or_else(|| loc(point)),
            );
        }
    }
}
impl TacticalIO for Io<'_> {
    fn hold_marker(&self) -> bool {
        true
    }
    fn write(&mut self, q: Order, reason: &str) -> bool {
        self.submit(q, reason)
    }
    fn query(&mut self, mut q: ManeuverQuery) -> Result<ManeuverQuery> {
        q.version = 1;
        q.frame = self.frame;
        for p in &mut q.probes {
            self.probe_one(p);
        }
        // The planner groups fallback legs under the failed primary. Only
        // populate the continuation after both preceding legs failed.
        q.initial_recovery.retain_mut(|g| {
            if !q
                .probes
                .get(g.primary_index as usize)
                .is_some_and(|p| p.valid && !p.reachable)
            {
                return false;
            }
            for p in &mut g.probes {
                self.probe_one(p);
            }
            if g.probes.len() == 2 && g.probes.iter().all(|p| p.valid && !p.reachable) {
                for p in &mut g.following {
                    self.probe_one(p);
                }
            } else {
                g.following.clear();
            }
            true
        });
        Ok(q)
    }
}
impl Engine for Io<'_> {
    fn requires_placeable(&self) -> bool {
        true
    }
    fn pending(
        &mut self,
        owner: u32,
        (ptr, uid, ty): (u32, u32, u32),
    ) -> Result<Option<(bool, u32)>> {
        let present = owner == OWN
            && self.seen.ready.contains(&ty)
            && self.objects.get(&ptr).is_some_and(|o| {
                o.pointer_house == owner
                    && o.unique_id == uid
                    && o.pointer_technotypeclass == ty
                    && o.in_limbo
            });
        Ok(Some((present, self.frame)))
    }

    fn place(&mut self, mut q: PlaceQuery) -> Result<PlaceQuery> {
        ensure!(q.house_class == OWN, "wrong placement owner");
        let sh = self
            .c
            .shapes
            .get(&q.type_class)
            .context("unknown foundation")?;
        self.sites += q.coordinates.len();
        q.coordinates.retain(|v| {
            let p = (v.x.div_euclid(256), v.y.div_euclid(256));
            if !valid(p) {
                return false;
            }
            if q.terrain_only {
                sh.cells(p)
                    .all(|cell| self.terrain.can_build(cell, sh.naval))
            } else {
                self.offered(q.type_class, p)
            }
        });
        Ok(q)
    }
    fn probe(&mut self, q: ManeuverQuery) -> Result<(ManeuverQuery, Option<GameState>)> {
        Ok((self.query(q)?, None))
    }
}
