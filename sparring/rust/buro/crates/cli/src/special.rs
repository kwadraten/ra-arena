//! Table-driven special-unit actions. Capabilities come from rule-derived
//! `TypeFacts`; each handler only uses currently offered protocol actions.
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    knowledge::{self, Mechanic},
    params::P,
    rules::Stats,
    world::*,
};
use buro_search::SCALE;
use buro_tasks::Actor;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Special {
    cool: BTreeMap<Actor, u32>,
    pending: Vec<(Actor, String, u32)>,
}

struct Choice<'a> {
    action: &'a Value,
    priority: u8,
    event: &'static str,
    cooldown: u32,
}

fn action<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    kinds: &[&str],
    target: Option<&str>,
) -> Option<&'a Value> {
    t.w.actions(u).find(|a| {
        kinds.contains(&text(a, "kind")) && target.is_none_or(|id| text(a, "target") == id)
    })
}

fn lookup<'a>(t: &Turn<'_, 'a>, id: &str) -> Option<Object<'a>> {
    t.w.targets.get(id).copied().or_else(|| {
        t.w.units
            .iter()
            .chain(&t.w.bases)
            .find(|o| o.id == id)
            .copied()
    })
}

impl Special {
    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        crew: &crate::outpost::fortify::Crew<'a>,
    ) {
        let now = t.w.frame;
        self.cool
            .retain(|&id, until| *until > now && t.ids.get(id).is_some());
        self.pending.clear();
        let mut units = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| (id, u))
            .collect::<Vec<_>>();
        units.sort_by_key(|(id, _)| *id);
        for (id, u) in units {
            if self.cool.contains_key(&id)
                || tasks.occupied.contains(&id)
                || tasks.riders.contains_key(&id)
                || tasks.breaking.contains(&id)
                || t.intel.directive.trade.force.contains(&id)
            {
                continue;
            }
            let s = t.book.profile(u);
            let facts = t.book.facts(u.code);
            for mechanic in knowledge::enabled(facts) {
                if mechanic == Mechanic::Sensors {
                    if self.sensor_screen(t, id, u, tasks, out) {
                        break;
                    }
                    continue;
                }
                let choice = match mechanic {
                    Mechanic::Airstrike => self.airstrike(t, u, s),
                    Mechanic::Drain => self.drain(t, u, s),
                    Mechanic::ElectricAssault => crew.charge(id).map(|action| Choice {
                        action,
                        priority: 242,
                        event: "special_charge",
                        cooldown: t.policy.knobs.get(P::SpecialChargeCooldown).max(0) as u32,
                    }),
                    Mechanic::Deploy => self.deploy(t, u, s),
                    Mechanic::BombDisarm => self.disarm(t, u, s),
                    Mechanic::MakesDisguise | Mechanic::LimboLaunch | Mechanic::Sensors => None,
                };
                if let Some(choice) = choice {
                    let key = text(choice.action, "id").to_owned();
                    out.push((choice.priority, Intent::Offered(choice.action)));
                    tasks.occupied.insert(id);
                    tasks.opportunities += 1;
                    tasks.events.push(choice.event);
                    self.pending
                        .push((id, key, now.saturating_add(choice.cooldown)));
                    break;
                }
            }
        }
    }

    pub fn submitted(&mut self, _t: &Turn, orders: &[String]) {
        for (id, key, until) in self.pending.drain(..) {
            if orders.iter().any(|order| order == &key) {
                self.cool.insert(id, until);
            }
        }
    }

    fn airstrike<'a>(&self, t: &Turn<'_, 'a>, u: Object<'a>, s: Stats) -> Option<Choice<'a>> {
        let range = t.policy.knobs.get(P::SpecialAirstrikeRange).max(1);
        let clearance = t.policy.knobs.get(P::SpecialAirstrikeClearance).max(0);
        let target = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && !e.stats.air
                    && s.channel(&e.stats).is_some()
                    && u.pos.d(e.center()) <= range * range
                    && !t
                        .w
                        .units
                        .iter()
                        .chain(&t.w.bases)
                        .any(|o| o.id != u.id && o.pos.d(e.center()) <= clearance * clearance)
            })
            .max_by_key(|e| (e.value + i32::from(e.stats.building) * 1500, e.priority()))?;
        let target_offer = action(t, u, &["attack"], Some(target.object.id))?;
        Some(Choice {
            action: target_offer,
            priority: 246,
            event: "special_airstrike",
            cooldown: t.policy.knobs.get(P::SpecialAirstrikeCooldown).max(0) as u32,
        })
    }

    fn drain<'a>(&self, t: &Turn<'_, 'a>, u: Object<'a>, s: Stats) -> Option<Choice<'a>> {
        let range = t.policy.knobs.get(P::SpecialDrainRange).max(1);
        let margin = t.policy.knobs.get(P::SpecialDrainMargin).max(0);
        let reach = s
            .secondary
            .range
            .max(s.primary.range)
            .div_euclid(SCALE)
            .max(1)
            .saturating_add(margin);
        let target = t
            .intel
            .targets
            .iter()
            .filter(|e| {
                e.enemy
                    && !e.stats.air
                    && e.stats.drainable()
                    && u.pos.d(e.center()) <= range * range
            })
            .max_by_key(|e| (e.stats.power.max(0), e.value, e.priority()))?;
        if u.pos.d(target.center()) > reach * reach {
            return None;
        }
        let target_offer = action(t, u, &["attack"], Some(target.object.id))?;
        Some(Choice {
            action: target_offer,
            priority: 244,
            event: "special_drain",
            cooldown: t.policy.knobs.get(P::SpecialDrainCooldown).max(0) as u32,
        })
    }

    fn deploy<'a>(&self, t: &Turn<'_, 'a>, u: Object<'a>, s: Stats) -> Option<Choice<'a>> {
        if s.infantry() {
            return None;
        }
        let offer = t.w.actions(u).find(|a| text(a, "kind") == "deploy")?;
        let mobile = t.w.actions(u).any(|a| text(a, "kind") == "move");
        let margin = t.policy.knobs.get(P::SpecialDeployMargin).max(0);
        let slot = s.deployed;
        let reach = slot.range.div_euclid(SCALE).max(1).saturating_add(margin);
        let target = t.intel.targets.iter().find(|e| {
            if !e.enemy || slot.range <= 0 || u.pos.d(e.center()) > reach * reach {
                return false;
            }
            if e.stats.air {
                slot.air && slot.damage(&e.stats) > 0
            } else {
                slot.ground && slot.damage(&e.stats) > 0
            }
        });
        if mobile {
            target?;
            return Some(Choice {
                action: offer,
                priority: 241,
                event: "special_deploy",
                cooldown: t.policy.knobs.get(P::SpecialDeployCooldown).max(0) as u32,
            });
        }
        if let Some(target) = target
            && let Some(target_offer) = action(t, u, &["attack"], Some(target.object.id))
        {
            return Some(Choice {
                action: target_offer,
                priority: 241,
                event: "special_deployed_fire",
                cooldown: t.policy.knobs.get(P::SpecialDeployCooldown).max(0) as u32,
            });
        }
        Some(Choice {
            action: offer,
            priority: 235,
            event: "special_undeploy",
            cooldown: t.policy.knobs.get(P::SpecialDeployCooldown).max(0) as u32,
        })
    }

    fn disarm<'a>(&self, t: &Turn<'_, 'a>, u: Object<'a>, s: Stats) -> Option<Choice<'a>> {
        let margin = t.policy.knobs.get(P::SpecialDisarmMargin).max(0);
        let reach = s
            .primary
            .range
            .max(s.secondary.range)
            .div_euclid(SCALE)
            .max(1)
            .saturating_add(margin);
        let target = t.w.actions(u).find(|a| {
            if !matches!(text(a, "kind"), "force_attack_target" | "attack") {
                return false;
            }
            lookup(t, text(a, "target")).is_some_and(|o| {
                !t.w.enemy(o.id) && o.id != u.id && o.pos.d(u.pos) <= reach * reach
            })
        })?;
        Some(Choice {
            action: target,
            priority: 238,
            event: "special_disarm",
            cooldown: t.policy.knobs.get(P::SpecialDisarmCooldown).max(0) as u32,
        })
    }

    fn sensor_screen<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        id: Actor,
        u: Object<'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) -> bool {
        if !u.can("march") {
            return false;
        }
        let facts = t.book.facts(u.code);
        let radius = i64::from(facts.sensors_sight.max(1));
        let lead = i64::from(t.policy.knobs.get(P::SpecialSensorLead).max(0));
        let covered = (radius - lead).max(1).pow(2);
        let cooldown = t.policy.knobs.get(P::SpecialSensorCooldown).max(16) as u32;
        if t.w.frame % cooldown >= 16 {
            return false;
        }
        let Some(target) =
            t.w.units
                .iter()
                .filter(|v| {
                    let p = t.book.profile(**v);
                    v.id != u.id
                        && p.naval
                        && !p.air
                        && !t.w.units.iter().any(|sensor| {
                            sensor.id != v.id
                                && t.book.facts(sensor.code).sensors_sight > 0
                                && i64::from(sensor.pos.d(v.pos)) <= covered
                        })
                })
                .min_by_key(|v| (u.pos.d(v.pos), v.id))
        else {
            return false;
        };
        out.push((236, Intent::Route(u, target.pos, false)));
        tasks.occupied.insert(id);
        tasks.opportunities += 1;
        tasks.events.push("special_sensor_screen");
        self.cool.insert(id, t.w.frame.saturating_add(cooldown));
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::{Bot, rules::tests::compile};
    use serde_json::{Value, json};

    fn view() -> Value {
        json!({"tick":0,"frame":0,"rally":[8,7],"units":[],"buildings":[],"actions":[],
            "production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
            "maxOrdersPerStep":8,"exploredTerrain":[],
            "economy":{"credits":5000,"powerOutput":200,"powerDrain":30}})
    }

    fn unit(id: &str, code: &str, category: &str, x: i32, y: i32, caps: &[&str]) -> Value {
        json!({"id":id,"type":code,"category":category,"x":x,"y":y,"health":100,"capabilities":caps})
    }

    fn building(id: &str, code: &str, x: i32, y: i32) -> Value {
        json!({"id":id,"type":code,"category":"building","x":x,"y":y,"health":100})
    }

    fn run(book: crate::rules::Book, v: &Value) -> Vec<String> {
        let mut bot = Bot {
            book,
            ..Bot::default()
        };
        bot.decide(v).unwrap()
    }

    #[test]
    fn boris_airstrike_uses_offered_attack_on_a_clear_building_target() {
        let book = compile(
            "[InfantryTypes]\n10=BORIS\n[VehicleTypes]\n10=HTNK\n[BORIS]\nPrimary=AKM\nSecondary=Flare\nAirstrikeTeam=2\n[Flare]\nDamage=1\nROF=60\nRange=12\nWarhead=AirstrikeFlare\n[AirstrikeFlare]\nAirstrike=yes\n[AKM]\nDamage=65\nROF=20\nRange=7\nWarhead=BORISWH\n[BORISWH]\nVerses=100%,100%,100%",
        );
        let mut v = view();
        v["units"] = json!([unit("b", "BORIS", "infantry", 3, 7, &[])]);
        v["enemies"] = json!([building("site", "BASE", 12, 7)]);
        v["actions"] = json!([{"id":"air","kind":"attack","unit":"b","target":"site"}]);
        let orders = run(book, &v);
        assert!(orders.contains(&"air".to_owned()), "{orders:?}");
    }

    #[test]
    fn deployable_aircraft_toggles_and_fires_with_offered_actions() {
        let book = compile(
            "[AircraftTypes]\n10=SCHP\n[VehicleTypes]\n10=HTNK\n[SCHP]\nIsSimpleDeployer=yes\nDeployFire=yes\nDeployFireWeapon=1\nPrimary=BlackHawkCannon\nSecondary=160mm\nSpeed=6\n[BlackHawkCannon]\nDamage=35\nROF=40\nRange=6\nWarhead=SA\n[160mm]\nDamage=90\nROF=100\nRange=12\nWarhead=SCHOPWH",
        );
        let mut v = view();
        v["units"] = json!([unit("s", "SCHP", "aircraft", 2, 7, &["march"])]);
        v["enemies"] = json!([unit("t", "HTNK", "vehicle", 8, 7, &[])]);
        v["actions"] = json!([
            {"id":"dep","kind":"deploy","unit":"s"},
            {"id":"mv","kind":"move","unit":"s","x":3,"y":8}
        ]);
        let mobile = run(book, &v);
        assert!(mobile.contains(&"dep".to_owned()), "{mobile:?}");

        let book = compile(
            "[AircraftTypes]\n10=SCHP\n[VehicleTypes]\n10=HTNK\n[SCHP]\nIsSimpleDeployer=yes\nDeployFire=yes\nDeployFireWeapon=1\nPrimary=BlackHawkCannon\nSecondary=160mm\nSpeed=6\n[BlackHawkCannon]\nDamage=35\nROF=40\nRange=6\nWarhead=SA\n[160mm]\nDamage=90\nROF=100\nRange=12\nWarhead=SCHOPWH",
        );
        let mut deployed = v.clone();
        deployed["actions"] = json!([
            {"id":"dep","kind":"deploy","unit":"s"},
            {"id":"hit","kind":"attack","unit":"s","target":"t"}
        ]);
        let fire = run(book, &deployed);
        assert!(fire.contains(&"hit".to_owned()), "{fire:?}");

        let book = compile(
            "[AircraftTypes]\n10=SCHP\n[SCHP]\nIsSimpleDeployer=yes\nDeployFire=yes\nDeployFireWeapon=1\nPrimary=BlackHawkCannon\nSecondary=160mm\nSpeed=6\n[BlackHawkCannon]\nDamage=35\nROF=40\nRange=6\nWarhead=SA\n[160mm]\nDamage=90\nROF=100\nRange=12\nWarhead=SCHOPWH",
        );
        let mut idle = view();
        idle["units"] = json!([unit("s", "SCHP", "aircraft", 2, 7, &[])]);
        idle["actions"] = json!([{"id":"dep","kind":"deploy","unit":"s"}]);
        let back = run(book, &idle);
        assert!(back.contains(&"dep".to_owned()), "{back:?}");
    }

    #[test]
    fn tesla_trooper_charges_a_powered_friendly_defense() {
        let book = compile(
            "[InfantryTypes]\n10=SHK\n[BuildingTypes]\n10=TESLA\n[SHK]\nPrimary=ElectricBolt\nSecondary=AssaultBolt\n[ElectricBolt]\nDamage=50\nROF=60\nRange=3\nWarhead=Shock\n[AssaultBolt]\nDamage=10\nROF=25\nRange=1.83\nWarhead=ElectricAssault\n[ElectricAssault]\nElectricAssault=yes\n[TESLA]\nPower=-100\nPowered=yes\nStrength=400\nPrimary=Gun",
        );
        let mut v = view();
        v["units"] = json!([unit("shk", "SHK", "infantry", 3, 7, &["march"])]);
        v["buildings"] = json!([building("coil", "TESLA", 4, 7)]);
        v["actions"] =
            json!([{"id":"chg","kind":"force_attack_target","unit":"shk","target":"coil"}]);
        let orders = run(book, &v);
        assert!(orders.contains(&"chg".to_owned()), "{orders:?}");
    }

    #[test]
    fn one_electric_crew_reservation_covers_the_current_charge_offer() {
        let b = compile(
            "[InfantryTypes]\n10=SHK\n[BuildingTypes]\n10=TESLA\n[SHK]\nPrimary=Zap\nSecondary=Assault\n[Zap]\nDamage=50\nROF=60\nRange=3\n[Assault]\nDamage=10\nROF=25\nRange=1.83\nWarhead=ElectricAssault\n[ElectricAssault]\nElectricAssault=yes\n[TESLA]\nPower=-100\nPowered=yes\nStrength=400\nPrimary=Gun",
        );
        let mut bot = Bot {
            book: b,
            ..Default::default()
        };
        for (frame, first, second, want) in [
            (0, true, true, 1),
            (16, false, false, 0),
            (128, false, true, 1),
            (224, false, false, 0),
            (320, true, false, 1),
        ] {
            let mut v = view();
            v["frame"] = frame.into();
            v["tick"] = (frame / 16).into();
            v["buildings"] = json!([building("coil", "TESLA", 4, 7)]);
            let mut shots = vec![];
            let mut units = vec![];
            for (i, offered) in [first, second].into_iter().enumerate() {
                let id = format!("shk-{frame}-{i}");
                units.push(unit(
                    &id,
                    "SHK",
                    "infantry",
                    3 + 2 * i as i32,
                    7,
                    &["march"],
                ));
                shots.push(json!({"id":format!("charge-cell{i}"),"kind":"force_attack","unit":id,"x":4,"y":7}));
                if offered {
                    let kind = if frame == 0 {
                        "force_attack_target"
                    } else {
                        "force_attack"
                    };
                    shots.push(
                        json!({"id":format!("charge{i}"),"kind":kind,"unit":id,"target":"coil"}),
                    );
                }
            }
            v["actions"] = json!(shots);
            v["units"] = json!(units);
            let orders = bot.decide(&v).unwrap();
            assert_eq!(
                orders.iter().filter(|x| x.starts_with("charge")).count(),
                want,
                "{frame} {orders:?}"
            );
            assert!(!orders.iter().any(|x| x.starts_with("charge-cell")));
        }
    }

    #[test]
    fn only_overpowerable_defenses_accept_a_current_electric_crew() {
        for (code, flag, allowed) in [
            ("ATESLA", "", false),
            ("TESLA", "Overpowerable=no", false),
            ("ALTERNATE", "Overpowerable=yes", true),
        ] {
            let book = compile(&format!(
                "[InfantryTypes]\n10=SHK\n[BuildingTypes]\n10={code}\n[SHK]\nPrimary=Zap\nSecondary=Assault\n[Zap]\nDamage=50\nROF=60\nRange=3\n[Assault]\nDamage=10\nROF=25\nRange=1.83\nWarhead=ElectricAssault\n[ElectricAssault]\nElectricAssault=yes\n[{code}]\nPower=-100\nPowered=yes\nStrength=400\nPrimary=Gun\n{flag}"
            ));
            let mut v = view();
            v["buildings"] = json!([building("coil", code, 4, 7)]);
            v["units"] = json!([unit("shk", "SHK", "infantry", 3, 7, &["march"])]);
            v["actions"] =
                json!([{"id":"chg","kind":"force_attack_target","unit":"shk","target":"coil"}]);
            let orders = run(book, &v);
            assert_eq!(
                orders.iter().any(|x| x == "chg"),
                allowed,
                "{code} {orders:?}"
            );
        }
    }

    #[test]
    fn floating_disc_drains_a_powered_enemy_building() {
        let book = compile(
            "[VehicleTypes]\n10=DISK\n[BuildingTypes]\n10=PDRN\n[DISK]\nPrimary=DiskLaser\nSecondary=DiskDrain\nSpeed=15\nStrength=600\n[DiskLaser]\nDamage=50\nROF=30\nRange=6\nWarhead=AntiB\n[DiskDrain]\nDamage=1\nROF=50\nRange=2\nDrainWeapon=yes\nWarhead=AntiB\n[PDRN]\nPower=100\nDrainable=yes\nStrength=750",
        );
        let mut v = view();
        v["units"] = json!([unit("disc", "DISK", "vehicle", 3, 7, &["march"])]);
        v["enemies"] = json!([building("plant", "PDRN", 4, 7)]);
        v["actions"] = json!([{"id":"drn","kind":"attack","unit":"disc","target":"plant"}]);
        let orders = run(book, &v);
        assert!(orders.contains(&"drn".to_owned()), "{orders:?}");
    }

    #[test]
    fn engineer_disarms_an_offered_friendly_target() {
        let book = compile(
            "[InfantryTypes]\n10=ENGINEER\n[ENGINEER]\nPrimary=DefuseKit\n[DefuseKit]\nDamage=1\nROF=20\nRange=1.5\nWarhead=BombDisarm\n[BombDisarm]\nBombDisarm=yes",
        );
        let mut v = view();
        v["units"] = json!([unit("e", "ENGINEER", "infantry", 3, 7, &["march"])]);
        v["buildings"] = json!([building("site", "PLANT", 4, 7)]);
        v["actions"] =
            json!([{"id":"dis","kind":"force_attack_target","unit":"e","target":"site"}]);
        let orders = run(book, &v);
        assert!(orders.contains(&"dis".to_owned()), "{orders:?}");
    }

    #[test]
    fn sensor_unit_escorts_a_friendly_naval_unit_outside_its_radius() {
        let book = compile(
            "[VehicleTypes]\n10=DLPH\n11=SUB\n[DLPH]\nNaval=yes\nSensorsSight=8\nSpeed=8\nStrength=200\n[SUB]\nNaval=yes\nSpeed=4\nStrength=600",
        );
        assert_eq!(
            book.facts("DLPH").sensors_sight,
            8,
            "{:?}",
            book.facts("DLPH")
        );
        assert!(crate::knowledge::supports(
            book.facts("DLPH"),
            crate::knowledge::Mechanic::Sensors
        ));
        let mut v = view();
        v["units"] = json!([
            unit("sonar", "DLPH", "vehicle", 3, 7, &["march"]),
            unit("boat", "SUB", "vehicle", 10, 7, &["march"])
        ]);
        let orders = run(book, &v);
        assert!(
            orders
                .iter()
                .any(|s| s.starts_with("r:") && s.contains(":march:sonar:")),
            "{orders:?}"
        );
    }
}
