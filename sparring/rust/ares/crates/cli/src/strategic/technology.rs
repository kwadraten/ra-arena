//! Revalue only capabilities the owner would lose with this specific structure.
use super::*;
use crate::rules::Industry;
use std::collections::BTreeSet;

#[derive(Default)]
struct Enemy<'a> {
    stock: Industry<'a>,
    aircraft: usize,
    blockers: usize,
    bombers: usize,
    armor: usize,
    ships: usize,
    pads: usize,
    sites: BTreeSet<Cell>,
}

fn aa(s: Stats) -> bool {
    [s.primary, s.secondary]
        .iter()
        .any(|slot| slot.air && slot.range > 0 && slot.base > 0)
}
impl<'a> Enemy<'a> {
    fn add(&mut self, code: &'a str, pos: Cell, s: Stats, fixed: bool) {
        if fixed && !self.sites.insert(pos) {
            return;
        }
        self.stock.add(code);
        self.aircraft += usize::from(s.air || s.aircraft);
        self.bombers += usize::from(matches!(code, "BEAG" | "ORCA"));
        self.armor += usize::from(TANK.contains(&code));
        self.ships += usize::from(s.naval && !fixed);
        self.pads += usize::from(s.factory == "aircraft");
        self.blockers += usize::from(aa(s));
    }
}
#[derive(Default)]
struct Force {
    air: usize,
    aa: usize,
    ground: usize,
    naval: usize,
}
impl Force {
    fn need(&self, enemy: &Enemy, site: &str, product: &str, s: Stats) -> i32 {
        let gate = LAB.contains(&site);
        let radar = RADAR.contains(&site);
        let exposed = self.aa <= enemy.aircraft;
        let mut weight = match product {
            // Removing a lab cuts all compatible production lines, even
            // when the opponent can keep making ordinary tanks.
            "ZEP" if gate => 4900 + 700 * i32::from(exposed),
            "SREF" if gate => 4900 + 600 * i32::from(self.ground >= 3),
            "MIND" | "DISK" if gate => 4400 + 400 * i32::from(exposed),
            "MGTK" | "BFRT" | "APOC" | "SCHP" if gate && enemy.stock.count(product) > 0 => 2350,
            "CARRIER" | "DRED" | "BSUB" if self.naval + enemy.ships > 0 => 3200,
            "ZEP" | "SREF" | "MIND" | "DISK" => 1850,
            "AMCV" | "SMCV" | "PCV" if !YARD.iter().any(|k| enemy.stock.count(k) > 0) => 2550,
            "FLAKT" if self.air > 0 => {
                if radar {
                    4150
                } else {
                    3250
                }
            }
            "ORCA" | "BEAG" if enemy.bombers > 0 => 4700,
            "JUMPJET" if enemy.stock.count(product) > 0 => 3050,
            _ if SUPER.contains(&product) => 2000,
            _ if s.building || gate => price(s).clamp(100, 1600) / 3,
            _ => price(s).clamp(150, 1600) * 2 / 3,
        };
        if self.air > 0 && aa(s) && !s.building {
            weight = weight.max(if enemy.stock.count(product) > 0 {
                3000
            } else {
                1650
            });
        }
        if enemy.aircraft > 0 && (s.air || s.aircraft) && enemy.stock.count(product) > 0 {
            weight = weight.max(if exposed { 3700 } else { 3000 });
        }
        if enemy.armor >= 3 && TANK.contains(&product) {
            weight = weight.max(2000);
        }
        // All structures need a construction lane. Do not attribute the
        // full value of every future unlock to the same construction yard.
        if YARD.contains(&site) {
            weight.min(250)
        } else {
            weight
        }
    }
}

impl Intel<'_> {
    pub fn technology(&mut self, w: &World, b: &Book, p: Policy) {
        if !p.knobs.on("technology") || !self.targets.iter().any(|e| e.enemy && building(e.object))
        {
            return;
        }
        let mut own = Force::default();
        for &u in w.units.iter().chain(&w.bases).take(512) {
            let s = b.profile(u);
            own.air += usize::from(
                s.air || s.aircraft || matches!(u.code, "ZEP" | "DISK" | "JUMPJET" | "CARRIER"),
            );
            own.aa += usize::from(aa(s));
            own.ground += usize::from(TANK.contains(&u.code) || u.category == "infantry");
            own.naval += usize::from(s.naval && !s.building);
        }
        let mut owners = BTreeMap::<&str, Enemy>::new();
        for t in self.targets.iter().filter(|t| t.enemy).take(512) {
            let o = t.object;
            let player = owner(o);
            if !valid(player) || owners.len() >= 8 && !owners.contains_key(player) {
                continue;
            }
            owners
                .entry(player)
                .or_default()
                .add(o.code, o.pos, t.stats, building(o));
        }
        for c in self.knowledge.contacts.iter().take(512) {
            let age = w.frame.saturating_sub(c.seen);
            if age == 0 || c.quality < 60 || age > if c.fixed { 900 } else { 128 } {
                continue;
            }
            if let Some(side) = owners.get_mut(c.owner.as_str()) {
                side.add(
                    &c.code,
                    c.cell,
                    b.get(&c.code, &c.category, 0, None),
                    c.fixed,
                );
            }
        }
        for (player, enemy) in owners {
            let country = list(w.view, "players")
                .iter()
                .find(|v| text(v, "name") == player)
                .map_or("", |v| text(v, "country"));
            let mut premiums = BTreeMap::<String, i32>::new();
            b.losses(
                &enemy.stock,
                country,
                p.superweapons,
                |site, k, via, depth| {
                    if YARD.contains(&site) {
                        return;
                    }
                    let score = own.need(&enemy, via, k, b.get(k, "", 0, None)) >> depth;
                    // Different possible purchases compete for the same funds.
                    let gain = premiums.entry(site.to_owned()).or_default();
                    *gain = (*gain).max(score);
                },
            );
            for target in self
                .targets
                .iter_mut()
                .filter(|t| t.enemy && building(t.object) && owner(t.object) == player)
            {
                let c = target.object.code;
                let s = target.stats;
                let mut gain = premiums.get(c).copied().unwrap_or(0);
                if FACTORY.contains(&c) && enemy.stock.count(c) == 1 {
                    gain = gain.max(1750);
                }
                if s.factory == "aircraft" && enemy.bombers > 0 {
                    // Capacity is still lost when a second airfield remains.
                    gain = gain.max(if enemy.pads == 1 { 4900 } else { 2300 });
                }
                if own.air > 0 && enemy.blockers > 0 && (aa(s) || target.outage) {
                    gain = gain.max(if target.outage { 4200 } else { 3200 });
                }
                if c == "GAROBO" && enemy.stock.count("ROBO") > 0 && enemy.stock.count(c) == 1 {
                    gain = gain.max(3000)
                }
                if YARD.contains(&c) {
                    continue;
                }
                let old = target.value;
                target.value = old.max(price(s) + gain).clamp(0, 100000);
                target.technology = target.value - old;
            }
        }
        self.objective = self
            .targets
            .iter()
            .filter(|e| e.enemy && building(e.object))
            .max_by_key(|e| e.priority())
            .map(|e| e.center());
    }
}
