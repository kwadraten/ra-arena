//! One persistent structure focus per advancing formation. Fragility uses
//! the formation's projected kill time, defense coverage uses visible enemy
//! fire that can reach the target, and a worthy target disables withdrawal.
use super::*;
use crate::{knowledge, params::P};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub(super) struct TargetChoice {
    pub pos: Cell,
    pub hard_trade: bool,
    pub bypass: bool,
    pub required: i32,
    pub value: i32,
    pub score: i32,
}

#[derive(Clone, Debug)]
struct Strike {
    pos: Cell,
    owner: String,
    code: String,
    since: u32,
    seen: u32,
    value: i32,
    score: i32,
    hard_trade: bool,
    bypass: bool,
    required: i32,
}

#[derive(Default)]
pub(super) struct Targeting {
    choices: BTreeMap<(Cell, usize), Strike>,
}

fn defense_pressure(t: &Turn, owner: &str, at: Cell, margin: i32) -> i32 {
    let extra = i64::from(margin) * i64::from(SCALE);
    t.intel
        .targets
        .iter()
        .filter(|e| {
            if !e.enemy || !e.stats.building || text(e.object.raw, "owner") != owner {
                return false;
            }
            let facts = t.book.facts(e.object.code);
            if !(facts.is_defense || e.danger > 0) {
                return false;
            }
            let reach = e
                .stats
                .primary
                .range
                .max(e.stats.secondary.range)
                .max(e.stats.deployed.range)
                .max(0) as i64;
            i64::from(point(e.center()).distance(point(at))) <= reach + extra
        })
        .map(|e| crate::valuation::strength(e.stats, e.object.hp.unwrap_or(100)).clamp(100, 6500))
        .sum::<i32>()
        .clamp(0, 200_000)
}

fn damage_rate(group: &[Member], target: &Target<'_>) -> i64 {
    group
        .iter()
        .map(|m| crate::valuation::output(m.s, &target.stats))
        .sum::<i64>()
        .max(0)
}

fn candidate<'a>(
    t: &Turn<'_, 'a>,
    target: Target<'a>,
    group: &[Member],
    at: Cell,
    power: i32,
    formation_value: i32,
) -> Option<TargetChoice> {
    if !target.acceptable_blast() {
        return None;
    }
    let knobs = &t.policy.knobs;
    let kind = t.book.kind(target.object.code);
    let owner = text(target.object.raw, "owner");
    let tech = t.policy.knobs.on("technology")
        && t.intel.knowledge.tech_threat(
            owner,
            t.w.frame,
            knobs.get(P::TechnologyPredictionHorizon).max(0) as u32,
            knobs.get(P::TechnologyThreatBeliefBps).clamp(0, 10000) as u32,
        );
    let table = knowledge::assault_value(kind);
    let tech_value = target.technology > 0 || target.value > crate::strategic::price(target.stats);
    let tech_bonus = if tech
        && tech_value
        && matches!(kind, Kind::Lab | Kind::Superweapon)
        && t.book.level_access(target.object.code) == Some(true)
    {
        knobs.get(P::FrontsTechTargetBonus).max(0)
    } else {
        0
    };
    let target_value = table.saturating_add(tech_bonus);
    let table_pct = knobs.get(P::FrontsTargetTableWeightPct).clamp(0, 100);
    let live = i64::from(target.priority().max(0));
    let base = live + i64::from(table) * i64::from(table_pct) / 100 + i64::from(tech_bonus);
    let dps = damage_rate(group, &target);
    if dps <= 0 {
        return None;
    }
    let hp_floor = knobs.get(P::FrontsTargetHpFloor).clamp(1, 100) as i64;
    let hp_pct = i64::from(target.object.hp.unwrap_or(100).clamp(1, 100)) + hp_floor;
    let fragility = 10_000 * 100 / hp_pct.max(1);
    let mut raw = base * fragility / 10_000;
    let defense = defense_pressure(
        t,
        owner,
        target.center(),
        knobs.get(P::FrontsDefenseMarginCells).clamp(0, 12),
    );
    let penalty = knobs.get(P::FrontsDefensePenaltyPct).clamp(0, 300);
    if defense > 0 && power > 0 {
        raw -= raw
            .saturating_mul(i64::from(defense))
            .saturating_mul(i64::from(penalty))
            / (i64::from(power.max(1)) * 100);
    }
    let distance = at.d(target.center()).isqrt();
    raw -= i64::from(distance) * i64::from(knobs.get(P::FrontsTargetDistanceWeight).clamp(0, 200));
    let score = raw.clamp(i32::MIN as i64 / 2, i32::MAX as i64 / 2) as i32;
    let bypass_pct = knobs.get(P::FrontsDefenseBypassPct).clamp(0, 200);
    let bypass =
        defense == 0 || i64::from(defense) * 100 <= i64::from(power) * i64::from(bypass_pct);
    let required = if bypass {
        0
    } else {
        (i64::from(defense) * i64::from(knobs.get(P::FrontsDefenseChargePct).clamp(0, 300)) / 100)
            .min(i64::from(i32::MAX)) as i32
    };
    let hard_pct = knobs.get(P::FrontsHardTradePct).clamp(0, 200);
    let hard_trade = formation_value > 0
        && i64::from(target_value) * 100 >= i64::from(formation_value) * i64::from(hard_pct);
    Some(TargetChoice {
        pos: target.center(),
        hard_trade,
        bypass,
        required,
        value: target_value,
        score,
    })
}

impl Targeting {
    pub(super) fn choose(
        &mut self,
        t: &Turn,
        objective: Cell,
        lane: usize,
        group: &[Member],
        power: i32,
        formation_value: i32,
    ) -> Option<TargetChoice> {
        if group.is_empty() {
            return None;
        }
        let now = t.w.frame;
        let at = formation::center(group);
        let key = (objective, lane);
        let prior = self.choices.get(&key).cloned();
        // A remote structure belonging to a different player must not set
        // the focus or the hard-trade threshold for this assault.
        let operation = &t.intel.directive.operation;
        let owner = operation
            .target_owner()
            .filter(|_| operation.goal == Some(objective));
        let same = |choice: &TargetChoice, target: Target<'_>| {
            choice.pos == target.center() && target.enemy && target.stats.building
        };
        let mut choices = t
            .intel
            .targets
            .iter()
            .copied()
            .filter(|target| target.enemy && target.stats.building)
            .filter(|target| owner.is_none_or(|name| text(target.object.raw, "owner") == name))
            .filter_map(|target| {
                candidate(t, target, group, at, power, formation_value).map(|c| (c, target))
            })
            .collect::<Vec<_>>();
        if choices.is_empty() {
            self.choices.remove(&key);
            return None;
        }
        let prior_owner = prior.as_ref().map(|p| p.owner.clone());
        if let Some(owner) = &prior_owner {
            let owned = choices
                .iter()
                .filter(|(_, target)| text(target.object.raw, "owner") == owner)
                .count();
            if owned > 0 {
                choices.retain(|(_, target)| text(target.object.raw, "owner") == owner);
            }
        }
        choices.sort_by_key(|(c, target)| (c.score, Reverse(target.center())));
        let best = choices.last().copied()?;
        let retained = prior.and_then(|old| {
            choices
                .iter()
                .copied()
                .find(|(c, target)| {
                    same(c, *target)
                        && target.center() == old.pos
                        && target.object.code == old.code
                        && text(target.object.raw, "owner") == old.owner
                })
                .map(|(choice, _)| (old, choice))
        });
        let switch_frames = t.policy.knobs.get(P::FrontsTargetSwitchFrames).max(0) as u32;
        let gain_pct = t
            .policy
            .knobs
            .get(P::FrontsTargetSwitchGainPct)
            .clamp(100, 300);
        let (choice, since) = match retained {
            Some((old, current)) => {
                let age = now.saturating_sub(old.since);
                let better = best.0.score > 0
                    && (current.score <= 0
                        || age >= switch_frames
                            && i64::from(best.0.score) * 100
                                >= i64::from(current.score) * i64::from(gain_pct));
                if better {
                    (best.0, now)
                } else {
                    (current, old.since)
                }
            }
            None => (best.0, now),
        };
        let selected = choices
            .iter()
            .find(|(c, _)| c.pos == choice.pos && c.score == choice.score)
            .map(|(_, target)| (*target, c_owner(target)))
            .unwrap_or((best.1, text(best.1.object.raw, "owner").to_owned()));
        let (target, owner) = selected;
        let code = target.object.code.to_owned();
        self.choices.insert(
            key,
            Strike {
                pos: choice.pos,
                owner,
                code,
                since,
                seen: now,
                value: choice.value,
                score: choice.score,
                hard_trade: choice.hard_trade,
                bypass: choice.bypass,
                required: choice.required,
            },
        );
        self.choices
            .retain(|_, v| now.saturating_sub(v.seen) <= 1024 || v.seen == now);
        Some(choice)
    }

    pub(super) fn diagnostic(&self) -> Value {
        json!(
            self.choices
                .iter()
                .take(32)
                .map(|((goal, lane), s)| json!({
                    "goal":[goal.0,goal.1],"lane":lane,"target":[s.pos.0,s.pos.1],"code":s.code,
                    "value":s.value,"score":s.score,"since":s.since,"hardTrade":s.hard_trade,
                    "bypass":s.bypass,"required":s.required
                }))
                .collect::<Vec<_>>()
        )
    }
}

fn c_owner(target: &Target<'_>) -> String {
    text(target.object.raw, "owner").to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, memory::Estimate, options::Options, rules::tests::compile,
        strategic::Intel, tracking::Registry,
    };
    use serde_json::json;

    const BOOK: &str = r#"
[General]
PrerequisiteTech=NATECH
[BuildingTypes]
20=NACNST
21=NAPOWR
22=NAWEAP
23=NAREFN
24=NALASR
25=NATECH
[VehicleTypes]
20=HTNK
[NATECH]
Strength=800
Cost=2000
Armor=wood
[NACNST]
Strength=1000
Cost=3000
ConstructionYard=yes
[NAPOWR]
Strength=750
Cost=800
Power=150
[NAWEAP]
Strength=1000
Cost=2000
Factory=UnitType
[NAREFN]
Strength=900
Cost=2000
DockUnload=yes
NumberOfDocks=1
[NALASR]
Strength=400
Cost=500
Primary=Gun
[HTNK]
Strength=400
Armor=heavy
Cost=900
Speed=6
Primary=Gun
[Gun]
Damage=90
Range=5
ROF=45
Warhead=WH
[WH]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
"#;

    fn run(
        enemies: Value,
        own: usize,
        tune: &[&str],
        test: impl FnOnce(&Turn, &mut Targeting, &[Member]),
    ) {
        let mut targeting = Targeting::default();
        run_with(&mut targeting, enemies, own, tune, test);
    }

    fn run_with(
        targeting: &mut Targeting,
        enemies: Value,
        own: usize,
        tune: &[&str],
        test: impl FnOnce(&Turn, &mut Targeting, &[Member]),
    ) {
        run_full(targeting, enemies, own, tune, false, test);
    }

    fn run_full(
        targeting: &mut Targeting,
        enemies: Value,
        own: usize,
        tune: &[&str],
        tech_seen: bool,
        test: impl FnOnce(&Turn, &mut Targeting, &[Member]),
    ) {
        let book = compile(BOOK);
        let policy = Options::parse(tune.iter().map(|s| std::ffi::OsString::from(*s)))
            .unwrap()
            .policy;
        let mut v = json!({
            "tick":300,"frame":4800,"rally":[10,10],
            "buildings":[{"id":"ownbase","type":"NACNST","category":"building","x":5,"y":10,"health":100}],
            "units":(0..own).map(|i|json!({"id":format!("u{i}"),"type":"HTNK","category":"vehicle","x":10+(i%3) as i32,"y":9+(i/3) as i32,"health":100,"capabilities":["march","attack_march","guard"]})).collect::<Vec<_>>(),
            "enemies":enemies,"actions":[],"production":[],"terrain":[],"exploredTerrain":[],
            "neutralBuildings":[],"maxOrdersPerStep":64,
            "economy":{"credits":5000,"powerOutput":200,"powerDrain":30}
        });
        v["units"].as_array_mut().unwrap();
        let w = World::read(&v).unwrap();
        let map = Geography::default();
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        if tech_seen {
            intel.knowledge.enemies.insert(
                "red".into(),
                Estimate {
                    observed_labs: 1,
                    ..Default::default()
                },
            );
            for target in &mut intel.targets {
                if target.object.code == "NATECH" {
                    target.value = 7_600;
                    target.technology = 5_600;
                }
            }
        }
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        let members: Vec<Member> =
            t.w.units
                .iter()
                .map(|&u| Member {
                    id: t.ids.id(u),
                    u,
                    s: t.book.profile(u),
                })
                .collect();
        test(&t, targeting, &members);
    }

    #[test]
    fn operation_owner_overrides_old_focus_and_never_borrows_a_third_party() {
        let site = Cell(42, 20);
        let bait = Cell(75, 20);
        let operation = |owner: &str| {
            let mut order = crate::operations::Directive::default();
            let enemy = json!([{"id":"factory","type":"NAWEAP","owner":owner,
                "category":"building","x":site.0,"y":site.1,"health":100}]);
            run(enemy, 4, &[], |t, _, _| {
                order = crate::operations::Commander::default().plan(
                    t,
                    &Default::default(),
                    &Default::default(),
                );
            });
            assert_eq!(order.goal, Some(site));
            order
        };
        let enemies = json!([
            {"id":"factory","type":"NAWEAP","owner":"red","category":"building","x":site.0,"y":site.1,"health":100},
            {"id":"yard","type":"NACNST","owner":"blue","category":"building","x":bait.0,"y":bait.1,"health":10}
        ]);
        run(enemies, 4, &[], |t, targeting, group| {
            let mut intel = Intel::read(t.w, t.book, t.policy);
            let mut pick = |order| {
                intel.directive.operation = order;
                let turn = Turn {
                    intel: &intel,
                    ..*t
                };
                targeting
                    .choose(&turn, site, 0, group, 10000, 10000)
                    .map(|c| c.pos)
            };
            assert_eq!(pick(Default::default()), Some(bait));
            assert_eq!(pick(operation("red")), Some(site));
            assert_eq!(pick(operation("green")), None);
            assert_eq!(pick(operation("red")), Some(site));
            assert_eq!(pick(operation("blue")), Some(bait));
            assert_eq!(pick(operation("")), Some(bait));
        });
    }

    #[test]
    fn damaged_high_value_building_beats_full_yard() {
        let enemies = json!([
            {"id":"yard","type":"NACNST","owner":"red","category":"building","x":48,"y":20,"health":100},
            {"id":"fab","type":"NAWEAP","owner":"red","category":"building","x":42,"y":20,"health":25}
        ]);
        run(enemies, 4, &[], |t, targeting, group| {
            let power = group.iter().map(|m| m.strength()).sum::<i32>();
            let choice = targeting
                .choose(t, Cell(42, 20), 0, group, power, power)
                .unwrap();
            assert_eq!(choice.pos, Cell(42, 20));
        });
    }

    #[test]
    fn defense_coverage_requires_bypass_or_more_power() {
        let enemies = json!([
            {"id":"fab","type":"NAWEAP","owner":"red","category":"building","x":42,"y":20,"health":100},
            {"id":"gun","type":"NALASR","owner":"red","category":"building","x":43,"y":21,"health":100}
        ]);
        run(enemies, 4, &[], |t, targeting, group| {
            let low = targeting.choose(t, Cell(42, 20), 0, group, 50, 50).unwrap();
            assert!(!low.bypass, "{low:?}");
            assert!(low.required > 50, "{low:?}");
            let high = targeting
                .choose(t, Cell(42, 20), 0, group, 100_000, 100_000)
                .unwrap();
            assert!(high.bypass, "{high:?}");
            assert_eq!(high.required, 0, "{high:?}");
        });
    }

    #[test]
    fn worthy_building_disables_retreat_for_small_formation_only() {
        let enemies = json!([
            {"id":"yard","type":"NACNST","owner":"red","category":"building","x":48,"y":20,"health":100}
        ]);
        run(enemies, 2, &[], |t, targeting, group| {
            let power = group.iter().map(|m| m.strength()).sum::<i32>();
            let small = targeting
                .choose(t, Cell(48, 20), 0, group, power, 1000)
                .unwrap();
            assert!(small.hard_trade, "{small:?}");
            let large = targeting
                .choose(t, Cell(48, 20), 0, group, power, 100_000)
                .unwrap();
            assert!(!large.hard_trade, "{large:?}");
        });
    }

    #[test]
    fn advance_focus_excludes_other_buildings_but_keeps_immediate_defenders() {
        let enemies = json!([
            {"id":"other","type":"NAWEAP","owner":"red","category":"building","x":48,"y":20,"health":100},
            {"id":"target","type":"NACNST","owner":"red","category":"building","x":42,"y":20,"health":100},
            {"id":"tank","type":"HTNK","owner":"red","category":"vehicle","x":45,"y":20,"health":100},
            {"id":"gun","type":"NALASR","owner":"red","category":"building","x":44,"y":20,"health":100}
        ]);
        run(enemies, 2, &[], |t, _, _| {
            let mut order = Assignment::new(Role::Advance, Cell(42, 20), 0, 0);
            order.focus = Some(Cell(42, 20));
            let by = |id: &str| t.intel.by_id(id).unwrap();
            assert!(order.priority(by("target"), SCALE, 5 * SCALE).is_some());
            assert!(order.priority(by("other"), SCALE, 5 * SCALE).is_none());
            assert!(order.priority(by("tank"), SCALE, 5 * SCALE).is_some());
            assert!(order.priority(by("gun"), SCALE, 5 * SCALE).is_some());
        });
    }

    #[test]
    fn no_visible_building_returns_none() {
        run(json!([]), 4, &[], |t, targeting, group| {
            assert!(
                targeting
                    .choose(t, Cell(42, 20), 0, group, 10_000, 10_000)
                    .is_none()
            );
        });
    }

    #[test]
    fn removed_target_releases_stickiness_and_selects_next_building() {
        let mut targeting = Targeting::default();
        run_with(
            &mut targeting,
            json!([{"id":"fab","type":"NAWEAP","owner":"red","category":"building","x":42,"y":20,"health":100}]),
            4,
            &[],
            |t, targeting, group| {
                let first = targeting
                    .choose(t, Cell(42, 20), 0, group, 10_000, 10_000)
                    .unwrap();
                assert_eq!(first.pos, Cell(42, 20));
            },
        );
        run_with(
            &mut targeting,
            json!([{"id":"power","type":"NAPOWR","owner":"red","category":"building","x":44,"y":20,"health":100}]),
            4,
            &[],
            |t, targeting, group| {
                let next = targeting
                    .choose(t, Cell(42, 20), 0, group, 10_000, 10_000)
                    .unwrap();
                assert_eq!(next.pos, Cell(44, 20));
            },
        );
    }

    #[test]
    fn tech_threat_moves_focus_to_lab_and_marks_hard_trade() {
        let enemies = json!([
            {"id":"lab","type":"NATECH","owner":"red","category":"building","x":42,"y":20,"health":100},
            {"id":"fab","type":"NAWEAP","owner":"red","category":"building","x":48,"y":20,"health":100}
        ]);
        let mut targeting = Targeting::default();
        run_full(
            &mut targeting,
            enemies.clone(),
            2,
            &[],
            false,
            |t, targeting, group| {
                let power = group.iter().map(|m| m.strength()).sum::<i32>();
                let choice = targeting
                    .choose(t, Cell(42, 20), 0, group, power, 2000)
                    .unwrap();
                assert_eq!(choice.pos, Cell(48, 20), "{choice:?}");
            },
        );
        targeting = Targeting::default();
        run_full(
            &mut targeting,
            enemies,
            2,
            &[],
            true,
            |t, targeting, group| {
                let power = group.iter().map(|m| m.strength()).sum::<i32>();
                let choice = targeting
                    .choose(t, Cell(42, 20), 0, group, power, 2000)
                    .unwrap();
                assert_eq!(choice.pos, Cell(42, 20), "{choice:?}");
                assert!(choice.hard_trade, "{choice:?}");
            },
        );
    }
}
