//! Revalue only capabilities the owner would lose with this specific structure.
use super::*;
use crate::knowledge::{self, CodeSet, TechContext, TechPremium};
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
        self.bombers += usize::from(knowledge::contains_code(CodeSet::TechBombers, code));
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
    fn need(&self, b: &Book, enemy: &Enemy, site: &str, product: &str, s: Stats) -> i32 {
        let gate = b.kind(site) == Kind::Lab;
        let radar = b.kind(site) == Kind::Radar;
        let exposed = self.aa <= enemy.aircraft;
        let enemy_yard = b
            .codes_of_kind(Kind::ConYard)
            .iter()
            .any(|k| enemy.stock.count(k.as_str()) > 0);
        let owned = enemy.stock.count(product) > 0;
        let ctx = TechContext {
            lab: gate,
            radar,
            air: self.air,
            aa: self.aa,
            ground: self.ground,
            naval: self.naval,
            enemy_ships: enemy.ships,
            enemy_aircraft: enemy.aircraft,
            enemy_bombers: enemy.bombers,
            enemy_yard,
            owned,
        };
        let mut weight = knowledge::tech_weight(product, &ctx).unwrap_or_else(|| {
            if b.kind(product) == Kind::Superweapon {
                2000
            } else if s.building || gate {
                price(s).clamp(100, 1600) / 3
            } else {
                price(s).clamp(150, 1600) * 2 / 3
            }
        });
        if self.air > 0 && aa(s) && !s.building {
            weight = weight.max(if owned { 3000 } else { 1650 });
        }
        if enemy.aircraft > 0 && (s.air || s.aircraft) && owned {
            weight = weight.max(if exposed { 3700 } else { 3000 });
        }
        if enemy.armor >= 3 && TANK.contains(&product) {
            weight = weight.max(2000);
        }
        // All structures need a construction lane. Do not attribute the
        // full value of every future unlock to the same construction yard.
        if b.kind(site) == Kind::ConYard {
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
                s.air || s.aircraft || knowledge::contains_code(CodeSet::TechAir, u.code),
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
                    if b.kind(site) == Kind::ConYard {
                        return;
                    }
                    let score = own.need(b, &enemy, via, k, b.get(k, "", 0, None)) >> depth;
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
                if b.kind(c) == Kind::Factory && enemy.stock.count(c) == 1 {
                    gain = gain.max(knowledge::tech_premium(TechPremium::SingleFactory));
                }
                if s.factory == "aircraft" && enemy.bombers > 0 {
                    // Capacity is still lost when a second airfield remains.
                    gain = gain.max(if enemy.pads == 1 {
                        knowledge::tech_premium(TechPremium::SinglePad)
                    } else {
                        knowledge::tech_premium(TechPremium::ExtraPad)
                    });
                }
                if own.air > 0 && enemy.blockers > 0 && (aa(s) || target.would_cut_power) {
                    gain = gain.max(if target.would_cut_power {
                        knowledge::tech_premium(TechPremium::AirBlockerOutage)
                    } else {
                        knowledge::tech_premium(TechPremium::AirBlocker)
                    });
                }
                if c == knowledge::ROBO_CONTROL.0
                    && enemy.stock.count(knowledge::ROBO_CONTROL.1) > 0
                    && enemy.stock.count(c) == 1
                {
                    gain = gain.max(knowledge::tech_premium(TechPremium::RoboControl))
                }
                if b.kind(c) == Kind::ConYard {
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
