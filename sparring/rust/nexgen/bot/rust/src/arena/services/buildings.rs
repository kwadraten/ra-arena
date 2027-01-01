//! See repair_controller.hpp, sell_controller.hpp, primary_factory_controller.hpp.
//! Current capability and observed damage replace direct engine object reads.
use super::superweapons::Weapons;
use super::*;

#[derive(Default)]
pub(super) struct Buildings {
    history: HashMap<u32, Vec<[i32; 2]>>,
    sale_attempt: HashMap<u32, u32>,
    factory: [Factory; 4],
}
#[derive(Default)]
struct Factory {
    checked: Option<u32>,
    switched: Option<u32>,
    deferred: bool,
}
fn group(r: &Ini, code: &str) -> Option<usize> {
    match get(r, code, "Factory") {
        "InfantryType" => Some(0),
        "UnitType" => Some(if yes(get(r, code, "Naval")) { 2 } else { 1 }),
        "AircraftType" => Some(3),
        _ => None,
    }
}
fn repair(r: &Ini, id: &str, cash: i32) -> bool {
    let k = "RepairMechanism";
    if !enabled(r, k, "Enabled", true) {
        return false;
    }
    for (list, limit) in [
        ("HitRepairList", 0),
        ("CashRepairList1", number(r, k, "CashLimit1", 500)),
        ("CashRepairList2", number(r, k, "CashLimit2", 1000)),
    ] {
        if listed(r, k, list, id) {
            return cash >= limit.max(0);
        }
    }
    false
}
impl Buildings {
    pub(super) fn tick(&mut self, s: &mut Scene, weapons: &mut Weapons) {
        let entries =
            s.gs.objects
                .iter()
                .filter(|o| o.object_type == 6 && s.self_unit(o))
                .collect::<Vec<_>>();
        let cfg = &s.w.cfg.nx;
        let r = &s.w.cfg.rules;
        let f = s.io.frame;
        let cash = int(&s.io.d["economy"]["credits"]);
        let own: HashSet<_> = entries.iter().map(|b| b.pointer_self).collect();
        self.history.retain(|id, _| own.contains(id));
        self.sale_attempt
            .retain(|id, when| own.contains(id) && f.saturating_sub(*when) < 30);
        let nuclear = enabled(cfg, "SellMechanism", "SellSovietPowerAfterNuclear", true)
            && entries.iter().any(|b| s.code(b) == "NANRCT")
            && s.gs
                .houses
                .iter()
                .any(|h| h.self_ == OWN && (5..=8).contains(&h.type_array_index));
        let factories = entries
            .iter()
            .filter(|b| group(r, s.code(b)) == Some(1))
            .count();
        let mut threatened = Vec::new();
        let mut small_power = None;
        for &b in &entries {
            let code = s.code(b);
            if !s.actor(b) || self.sale_attempt.contains_key(&b.pointer_self) {
                continue;
            }
            let can_sell = s.io.granted(b.pointer_self, "sell");
            if nuclear && code == "NAPOWR" && can_sell && small_power.is_none() {
                small_power = Some(b);
            }
            if !enabled(cfg, "SellMechanism", "EmergencySell", true)
                || group(r, code) == Some(0)
                || !listed(cfg, "SellMechanism", "EmergencySellBuildings", code)
            {
                continue;
            }
            let Some(m) = s.io.c.model(b.pointer_technotypeclass) else {
                continue;
            };
            let history = self.history.entry(b.pointer_self).or_default();
            if weapons.protected(at(b), f) {
                history.clear();
                continue;
            }
            history.push([f as i32, b.health]);
            history.retain(|v| f.saturating_sub(v[0] as u32) <= 1350);
            if b.health >= m.max_hp || history.len() < 2 {
                continue;
            }
            let center = s.center(b);
            let mut cycle = 0;
            let mut attacked = false;
            for u in s.gs.objects.iter().filter(|u| s.enemy(u)) {
                if dist(at(u), center) > 64 * 64 && u.target_object != b.pointer_self {
                    continue;
                }
                let Some((reach, _)) = s.w.arena_attack(u, b) else {
                    continue;
                };
                if reach <= 0.
                    || (u.target_object != b.pointer_self
                        && (dist(at(u), center) as f64).sqrt() > reach + 2.)
                {
                    continue;
                }
                attacked = true;
                let name = get(r, s.code(u), "Primary");
                cycle = cycle.max(number(r, name, "ROF", 30).clamp(1, 440));
            }
            let minutes = scalar(r, "General", "BuildupTime", 0.06);
            if let Some(death) = native::danger(
                history,
                m.max_hp,
                if cycle == 0 { 30 } else { cycle },
                minutes,
                attacked,
            ) {
                let eligible = can_sell && !(group(r, code) == Some(1) && factories <= 1);
                threatened.push((death, b, eligible));
            }
        }
        threatened.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.unique_id.cmp(&b.1.unique_id)));
        let mut protected = false;
        let mut emergency = None;
        for &(_, b, eligible) in &threatened {
            if weapons.protect(s, b) {
                self.history.remove(&b.pointer_self);
                protected = true;
                break;
            }
            if eligible {
                emergency = Some(b);
                break;
            }
        }
        // The original controller sells at most one building per tick. A sale
        // has priority over repair. Don't compete with an active drain attempt.
        if !protected && !s.io.orders.iter().any(|q| q.op == 5) {
            if let Some(b) = emergency.or(small_power) {
                let order = Order {
                    seat: OWN as i32,
                    op: 5,
                    actor: b.pointer_self,
                    x: b.unique_id as i32,
                    ..Default::default()
                };
                if s.io.aux(
                    order,
                    if emergency.is_some() {
                        "NSELL:emergency"
                    } else {
                        "NSELL:nuclear"
                    },
                ) {
                    self.sale_attempt.insert(b.pointer_self, f);
                }
            }
        }
        for &b in &entries {
            if s.actor(b)
                && !self.sale_attempt.contains_key(&b.pointer_self)
                && s.io.granted(b.pointer_self, "repair")
                && repair(cfg, s.code(b), cash)
            {
                // The referee offers repair only while it is OFF. No stop
                // candidate exists. Never blindly send a second toggle.
                s.io.aux(
                    Order {
                        seat: OWN as i32,
                        op: 6,
                        actor: b.pointer_self,
                        ..Default::default()
                    },
                    "NREPAIR",
                );
            }
        }
        self.primary(s, &entries);
    }
    fn primary(&mut self, s: &mut Scene, buildings: &[&Object]) {
        let frame = s.io.frame;
        let r = &s.w.cfg.rules;
        let mut by_group: [Vec<&Object>; 4] = Default::default();
        for &b in buildings {
            if s.raw(b)["online"] == false {
                continue;
            }
            if let Some(k) = group(r, s.code(b)) {
                by_group[k].push(b);
            }
        }
        let selected = by_group
            .iter()
            .enumerate()
            .filter(|(i, group)| {
                group.len() > 1
                    && self.factory[*i].checked.is_none_or(|at| {
                        frame.saturating_sub(at) >= 120 || self.factory[*i].deferred
                    })
            })
            .min_by_key(|(i, _)| self.factory[*i].checked);
        let Some((k, group)) = selected else { return };
        let state = &mut self.factory[k];
        state.checked = Some(frame);
        let key = if k == 3 {
            "PrimaryAirFactoryMode"
        } else {
            "PrimaryFactoryMode"
        };
        let mode = get(&s.w.cfg.nx, "FinishingTouches", key);
        if !matches!(mode, "NearestEnemy" | "FarthestEnemy") {
            return;
        }
        let queue = ["infantry", "vehicle", "naval", "aircraft"][k];
        if array(s.io.d, "production")
            .iter()
            .any(|row| row["category"] == queue)
        {
            state.deferred = true;
            return;
        }
        let targets =
            s.gs.objects
                .iter()
                .filter(|o| s.enemy(o))
                .flat_map(|o| s.near_structure(o))
                .collect::<Vec<_>>();
        if targets.is_empty() {
            state.deferred = false;
            return;
        }
        // VERA excludes the incumbent from primary_factory grants. Never
        // infer it from construction order or select an unoffered alias.
        let current = group
            .iter()
            .position(|b| !cap(s.raw(b), "primary_factory"))
            .map_or(-1, |i| i as i32);
        let sites = group
            .iter()
            .map(|b| s.near_structure(b))
            .collect::<Vec<_>>();
        let elapsed = state
            .switched
            .map_or(i32::MAX, |f| frame.saturating_sub(f) as i32);
        let net = s.graph.snapshot(s.io.terrain, k == 2);
        let force = std::mem::take(&mut state.deferred) || state.switched.is_none();
        let Some(i) = net.primary(
            &sites,
            &targets,
            current,
            elapsed,
            mode == "FarthestEnemy",
            force,
        ) else {
            return;
        };
        let b = group[i];
        if s.actor(b)
            && cap(s.raw(b), "primary_factory")
            && s.io.aux(
                Order {
                    op: 10,
                    seat: OWN as i32,
                    actor: b.pointer_self,
                    ..Default::default()
                },
                "NPRIMARY",
            )
        {
            state.switched = Some(frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tiers_follow_the_config() {
        let mut cfg = Ini::new();
        for (k, v) in [
            ("HitRepairList", "NAPOWR,NALASR"),
            ("CashRepairList1", "NACNST"),
            ("CashRepairList2", "NAREFN"),
            ("CashLimit1", "630"),
            ("CashLimit2", "1200"),
        ] {
            cfg.entry("RepairMechanism".into())
                .or_default()
                .insert(k.into(), v.into());
        }
        assert!(repair(&cfg, "NALASR", 0));
        assert!(!repair(&cfg, "NACNST", 629));
        assert!(repair(&cfg, "NACNST", 630));
        assert!(!repair(&cfg, "NAREFN", 1199));
        assert!(repair(&cfg, "NAREFN", 1200));
        assert!(!repair(&cfg, "NAWALL", 5000));
    }
}
