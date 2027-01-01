//! Original nxminer field/capacity policy plus observed mission transitions.
//! Dock handling, harvest legality, teleport and deployment are engine-owned.
use super::native::{Travel, TripRules};
use super::*;

const CFG: &str = "HarvesterMicro";
#[derive(Default)]
pub(super) struct Miners {
    active: HashMap<u32, Trip>,
}
#[derive(Default)]
struct Trip {
    target: Option<Pos>,
    // Distinguish outbound travel from native return and unloading.
    last: Option<(Pos, i32, i32)>,
    changed: u32,
    retry: u32,
    safe_after: u32,
    threats: HashSet<u32>,
    launch: Option<Pos>,
}

fn trip_rules(r: &Ini, slave: bool) -> TripRules {
    let per = number(r, CFG, "OreCellsPerMiner", 4).clamp(1, 512);
    let minimum = if slave {
        1
    } else {
        number(r, CFG, "MinimumOreFieldCells", 3).clamp(1, 512)
    };
    let cells = if slave {
        number(r, CFG, "SlaveMinerGemExtraDistanceCells", 15)
    } else {
        number(r, CFG, "GemExtraDistanceCells", 6)
    };
    TripRules {
        per,
        minimum,
        bonus: 1000 * cells.clamp(0, 512),
    }
}
fn approaching(o: &Object) -> Option<Pos> {
    o.destination
        .map(|a| (a.x.div_euclid(256), a.y.div_euclid(256)))
}
fn movement(o: &Object, mission: i32, p: Pos) -> Order {
    Order::unit(OWN as i32, o, mission).pos(p.0 * 256 + 128, p.1 * 256 + 128)
}
fn danger(hp: i32, max_hp: i32, rate: f64, reference: f64) -> bool {
    reference > 0. && hp as f64 * reference <= max_hp as f64 * rate
}

impl Miners {
    pub(super) fn tick(&mut self, s: &mut Scene) {
        let cfg = &s.w.cfg.nx;
        if !enabled(cfg, CFG, "AiMinerOptimize", true) {
            return;
        }
        let f = s.io.frame;
        let mut fleet =
            s.gs.objects
                .iter()
                .filter(|o| s.self_unit(o) && matches!(o.object_type, 1 | 6))
                .filter_map(|o| {
                    let id = s.code(o);
                    let slave = listed(cfg, CFG, "SlaveMinerTypes", id)
                        || listed(
                            cfg,
                            CFG,
                            "SlaveMinerTypes",
                            get(&s.w.cfg.rules, id, "UndeploysInto"),
                        )
                        || id == "YAREFN" && listed(cfg, CFG, "SlaveMinerTypes", "SMIN");
                    let chrono = listed(cfg, CFG, "ChronoMinerTypes", id);
                    (slave || chrono || listed(cfg, CFG, "StandardMinerTypes", id))
                        .then_some((o, slave, chrono))
                })
                .collect::<Vec<_>>();
        fleet.sort_by_key(|v| v.0.unique_id);
        self.active
            .retain(|id, _| fleet.iter().any(|(o, _, _)| o.pointer_self == *id));
        if fleet.is_empty() {
            return;
        }
        let terrain = s.io.terrain;
        let mut travel = None;
        for (o, slave, chrono) in fleet {
            if !s.actor(o) {
                continue;
            }
            let mut trip = self.active.remove(&o.pointer_self).unwrap_or_default();
            let p = at(o);
            let cargo = o.stored_resource_units.floor() as i32;
            let hit = trip.last.is_some_and(|(_, _, hp)| hp > o.health);
            let moved = trip.last.is_none_or(|(q, c, _)| q != p || c != cargo);
            if moved {
                trip.changed = f;
            }
            if trip.last.is_some_and(|(_, c, _)| c > 0 && cargo == 0) {
                trip.target = None;
                trip.retry = f;
            }
            trip.last = Some((p, cargo, o.health));
            let mut work = || {
                if !slave && trip.evade(s, o, hit, chrono) {
                    return;
                }
                if f < trip.retry {
                    return;
                }
                let reserved = self
                    .active
                    .values()
                    .filter_map(|t| t.target)
                    .collect::<Vec<_>>();
                let network = travel.get_or_insert_with(|| s.graph.snapshot(terrain, false));
                if slave {
                    trip.slave(s, o, network, &reserved);
                    return;
                }
                if matches!(o.current_mission, 7 | 12 | 16) || o.unloading {
                    if !moved && f.saturating_sub(trip.changed) > 180 && cargo > 0 {
                        trip.to_dock(s, o, None);
                    }
                    return;
                }
                if o.cargo_capacity_units > 0 && cargo >= o.cargo_capacity_units {
                    trip.target = None;
                    if o.current_mission != 10 || f.saturating_sub(trip.changed) > 90 {
                        trip.to_dock(s, o, None);
                    }
                    return;
                }
                // The host has no harvest-destination RPC. Retain the current
                // gathering animation and let its vanilla docking cycle finish.
                if o.current_mission == 10 && cargo > 0 && f.saturating_sub(trip.changed) < 90 {
                    if terrain.minerals.contains_key(&p) {
                        trip.target = Some(p);
                    }
                    return;
                }
                if let Some(dest) = trip.target {
                    if terrain.minerals.contains_key(&dest)
                        && f.saturating_sub(trip.changed) < 90
                        && (o.current_mission == 10
                            || o.speed_percentage > 0. && dist(p, dest) > 25)
                    {
                        return;
                    }
                }
                let cfg = trip_rules(&s.w.cfg.nx, false);
                let Some((target, cost)) = network.choose(terrain, p, &reserved, trip.target, cfg)
                else {
                    trip.target = None;
                    trip.retry = f + 45;
                    return;
                };
                if trip.target != Some(target) {
                    trip.launch = None
                }
                trip.target = Some(target);
                if chrono
                    && cargo == 0
                    && cost > 6000
                    && trip.launch.is_none()
                    && enabled(&s.w.cfg.nx, CFG, "ChronoMinerShortcut", true)
                {
                    if let Some((b, _)) =
                        s.gs.objects
                            .iter()
                            .filter(|b| dock(s, o, b) && dist(p, at(b)) > 9)
                            .filter_map(|b| {
                                terrain
                                    .route(at(b), target, 1, 1., 128., 4000)
                                    .map(|(d, _)| (b, d))
                            })
                            .filter(|(_, d)| d * 1000. + 3000. < cost as f64)
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                    {
                        if trip.to_dock(s, o, Some(b)) {
                            trip.launch = Some(at(b));
                            return;
                        }
                    }
                }
                if o.current_mission == 10
                    && (target == p || approaching(o) == Some(target))
                    && f.saturating_sub(trip.changed) < 90
                {
                    return;
                }
                let alias = s.io.seen.alias(o.pointer_self).unwrap_or("");
                let nearby = array(s.io.d, "actions")
                    .iter()
                    .filter(|a| {
                        a["kind"] == "harvest"
                            && a["unit"] == alias
                            && !reserved.contains(&pos(a))
                            && dist(pos(a), target) <= 4
                    })
                    .min_by_key(|a| dist(pos(a), target))
                    .map(pos);
                if let Some(cell) = nearby {
                    if s.io.aux(movement(o, 10, cell), "NMIN:harvest") {
                        trip.target = Some(cell);
                        trip.retry = f + 30;
                    }
                } else if target != p
                    && dist(target, p) > 4
                    && approaching(o) != Some(target)
                    && (o.current_mission != 10 || dist(target, p) > 25)
                {
                    if s.io.aux(movement(o, 2, target), "NMIN:approach") {
                        trip.retry = f + 30;
                    }
                } else {
                    trip.retry = f + 30;
                }
            };
            work();
            self.active.insert(o.pointer_self, trip);
        }
    }
}
fn dock(s: &Scene, o: &Object, b: &Object) -> bool {
    b.object_type == 6 && s.self_unit(b) && listed(&s.w.cfg.rules, s.code(o), "Dock", s.code(b))
}
impl Trip {
    fn to_dock(&mut self, s: &mut Scene, o: &Object, b: Option<&Object>) -> bool {
        let Some(base) = b.or_else(|| {
            s.gs.objects
                .iter()
                .filter(|b| dock(s, o, b))
                .min_by_key(|b| dist(at(o), at(b)))
        }) else {
            return false;
        };
        self.retry = s.io.frame + 45;
        s.io.aux(Order::unit(OWN as i32, o, 7).aim(base), "NMIN:return")
    }
    fn evade(&mut self, s: &mut Scene, o: &Object, hit: bool, chrono: bool) -> bool {
        let f = s.io.frame;
        let following = !self.threats.is_empty();
        if !hit && !following {
            return false;
        }
        let cfg = &s.w.cfg.nx;
        let (key, ref_key) = if chrono {
            ("ChronoMinerEscape", "ChronoMinerThreatUnit")
        } else {
            ("StandardMinerEscape", "StandardMinerThreatUnit")
        };
        if !enabled(cfg, CFG, key, true) || o.current_mission == 16 {
            return false;
        }
        let Some(profile) = s.io.c.model(o.pointer_technotypeclass) else {
            return false;
        };
        let p = at(o);
        let mut threats = Vec::new();
        let mut rate = 0.;
        for u in
            s.gs.objects
                .iter()
                .filter(|u| s.enemy(u) && dist(at(u), p) < 64 * 64)
        {
            let Some((reach, _)) = s.w.arena_attack(u, o) else {
                continue;
            };
            let aimed = u.target_object == o.pointer_self;
            let ongoing = self.threats.contains(&u.pointer_self);
            let gap = (dist(at(u), p) as f64).sqrt();
            // Enemy target locks are not always disclosed. In-range weapons
            // are considered only on observed damage or while following.
            if reach <= 0.
                || (!aimed && !ongoing && !hit)
                || gap > reach + if ongoing { 3. } else { 0.75 }
            {
                continue;
            }
            let damage = s.w.arena_damage_rate(u, o);
            if damage > 0. {
                threats.push(u);
                rate += damage;
            }
        }
        let reference = s.io.c.models.get(get(cfg, CFG, ref_key)).map_or(0., |m| {
            let attacker = Object {
                pointer_technotypeclass: m.ptr,
                object_type: m.kind,
                health: m.max_hp,
                firepower_multiplier: 1.,
                armor_multiplier: 1.,
                movement_domain: m.movement,
                on_map: true,
                ..Default::default()
            };
            s.w.arena_damage_rate(&attacker, o)
        });
        if !following && !danger(o.health, profile.max_hp, rate, reference) {
            return false;
        }
        if threats.is_empty() {
            if f < self.safe_after {
                return true;
            }
            self.threats.clear();
            self.target = None;
            self.retry = f;
            return false;
        }
        self.threats = threats.iter().map(|u| u.pointer_self).collect();
        self.safe_after = f + 24;
        self.target = None;
        let closest = |p: Pos| {
            threats
                .iter()
                .map(|u| dist(at(u), p))
                .min()
                .unwrap_or_default()
        };
        if chrono && !following {
            if let Some(b) =
                s.gs.objects
                    .iter()
                    .filter(|b| dock(s, o, b))
                    .max_by_key(|b| closest(at(b)))
            {
                if self.to_dock(s, o, Some(b)) {
                    return true;
                }
            }
        }
        let mut best = (closest(p), p);
        for (dx, dy) in DIR {
            let mut q = p;
            for _ in 0..5 {
                let next = (q.0 + dx, q.1 + dy);
                if s.io.terrain.occupied.contains(&next)
                    || s.io.terrain.route(q, next, 1, 0., 1.5, 16).is_none()
                    || closest(next) <= closest(q)
                {
                    break;
                }
                q = next;
                if closest(q) > best.0 {
                    best = (closest(q), q);
                }
            }
        }
        if best.1 != p && Some(best.1) != approaching(o) {
            s.io.aux(movement(o, 2, best.1), "NMIN:escape");
        }
        true
    }
    fn slave(&mut self, s: &mut Scene, o: &Object, net: &Travel, reserved: &[Pos]) {
        let f = s.io.frame;
        let p = at(o);
        let t = s.io.terrain;
        let cfg = trip_rules(&s.w.cfg.nx, true);
        let gate = number(&s.w.cfg.nx, CFG, "SlaveMinerRedeployDistanceCells", 3).clamp(1, 32);
        if o.object_type == 6 {
            self.retry = f + 90;
            // Keep a productive base. Undeploy only with a known route to
            // another field, a second remaining building and an actual grant.
            if t.minerals.keys().any(|&q| dist(q, p) <= (gate + 2).pow(2))
                || !s.io.granted(o.pointer_self, "undeploy")
                || !s.gs.objects.iter().any(|b| {
                    s.self_unit(b) && b.object_type == 6 && b.pointer_self != o.pointer_self
                })
            {
                return;
            }
            let reachable = s
                .near_structure(o)
                .into_iter()
                .take(4)
                .any(|x| net.choose(t, x, reserved, None, cfg).is_some());
            if reachable {
                s.io.aux(Order::posture(OWN as i32, o, false), "NSLAVE:relocate");
            }
            return;
        }
        let Some((ore, _)) = net.choose(t, p, reserved, self.target, cfg) else {
            self.retry = f + 60;
            return;
        };
        self.target = Some(ore);
        if dist(p, ore) <= (gate + 1).pow(2) && s.io.granted(o.pointer_self, "deploy") {
            if s.io
                .aux(Order::posture(OWN as i32, o, true), "NSLAVE:deploy")
            {
                self.retry = f + 64;
            }
            return;
        }
        if o.speed_percentage > 0. && f.saturating_sub(self.changed) < 90 {
            return;
        }
        let mut best = None;
        for x in -3..=3 {
            for y in -3..=3 {
                let q = (ore.0 + x, ore.1 + y);
                if !t.playable(q) || x.abs().max(y.abs()) == 0 {
                    continue;
                }
                let cells = [q, (q.0 + 1, q.1), (q.0, q.1 + 1), (q.0 + 1, q.1 + 1)];
                if cells
                    .iter()
                    .any(|&k| t.occupied.contains(&k) || !t.known(k) || k == ore)
                {
                    continue;
                }
                let cost = 10 * x.abs().max(y.abs())
                    + 6 * cells.iter().filter(|k| t.minerals.contains_key(k)).count() as i32;
                let key = (cost, dist(q, p), q);
                if best.is_none_or(|old| key < old) {
                    best = Some(key)
                }
            }
        }
        if let Some((_, _, q)) = best {
            if q != p {
                s.io.aux(movement(o, 2, q), "NSLAVE:travel");
            }
        }
        self.retry = f + 45;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn miner_escape_checks_relative_survival_time() {
        assert!(danger(500, 1000, 0.5, 1.));
        assert!(!danger(501, 1000, 0.5, 1.));
        assert!(!danger(250, 1000, 2., 0.));
    }
}
