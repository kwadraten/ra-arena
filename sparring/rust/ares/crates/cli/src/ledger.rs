//! Optional private log of the current seat's public observation. The bot has no
//! reader for this format. Cross-seat comparison is an offline experiment.
use crate::knowledge::{self, CodeSet};
use crate::{combat::Turn, rules::Role, strategic::building, world::*};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn snapshot(turn: &Turn, orders: &[String]) -> Value {
    let w = turn.w;
    let mut own: BTreeMap<&str, usize> = BTreeMap::new();
    for u in &w.units {
        *own.entry(u.code).or_default() += 1;
    }
    let assets = w
        .bases
        .iter()
        .map(|&o| {
            let s = turn.book.profile(o);
            (
                o.code,
                o.pos.0,
                o.pos.1,
                o.hp,
                s.power,
                s.factory,
                s.income,
                s.frequency,
            )
        })
        .collect::<Vec<_>>();
    let unlocks = w
        .offers
        .iter()
        .filter(|a| a["kind"] == "produce")
        .map(|a| text(a, "type"))
        .filter(|code| knowledge::contains_code(CodeSet::LedgerUnlocks, code))
        .take(3)
        .collect::<Vec<_>>();
    let queues = list(w.view, "production")
        .iter()
        .map(|q| {
            (
                text(q, "category"),
                text(q, "type"),
                num(q, "progress"),
                text(q, "state"),
                num(q, "queued"),
            )
        })
        .collect::<Vec<_>>();
    let mut intent = Vec::new();
    // Record accepted-for-submission endpoints, not intermediate A* goals.
    // No alias survives the step. Only a subsequent position proves motion.
    let mut travel = Vec::new();
    for order in orders.iter().take(128) {
        let mut pieces = order.split(':');
        if pieces.next() != Some("r") {
            continue;
        }
        let Some(kind @ ("march" | "attack_march" | "march_path" | "attack_march_path")) =
            pieces.nth(1)
        else {
            continue;
        };
        let Some(unit) = pieces.next() else {
            continue;
        };
        let Some((x, y)) = pieces.next().zip(pieces.next()) else {
            continue;
        };
        if let (Ok(x), Ok(y)) = (x.parse::<i32>(), y.parse::<i32>())
            && let Some((&id, &u)) = turn.ids.units.iter().find(|(_, u)| u.id == unit)
        {
            travel.push((id.0, u.code, u.pos.0, u.pos.1, kind, x, y));
        }
    }
    let mut attacks = Vec::new();
    let interesting = |code: &str| {
        knowledge::contains_code(CodeSet::WatchContacts, code)
            || turn.book.has_role(code, Role::Engineer)
    };
    let contacts = turn
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && interesting(e.object.code))
        .take(48)
        .map(|e| {
            (
                e.object.code,
                e.center().0,
                e.center().1,
                e.object.hp,
                text(e.object.raw, "owner"),
            )
        })
        .collect::<Vec<_>>();
    let sentries = w
        .units
        .iter()
        .filter(|u| knowledge::contains_code(CodeSet::Sentries, u.code))
        .take(48)
        .map(|o| (o.code, o.pos.0, o.pos.1, o.hp))
        .collect::<Vec<_>>();
    let harvest = w
        .units
        .iter()
        .filter(|u| turn.book.has_role(u.code, Role::Miner))
        .take(64)
        .map(|u| {
            (
                u.code,
                u.pos.0,
                u.pos.1,
                u.hp,
                num(u.raw, "cargo"),
                w.ores.iter().filter(|(p, _)| p.d(u.pos) <= 64).count(),
            )
        })
        .collect::<Vec<_>>();
    let wings = w
        .units
        .iter()
        .filter(|u| knowledge::contains_code(CodeSet::TechBombers, u.code))
        .take(48)
        .map(|o| (o.code, o.pos.0, o.pos.1, o.hp))
        .collect::<Vec<_>>();
    let threats = turn
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && (e.stats.power > 0 || e.stats.primary.air || e.stats.secondary.air))
        .map(|e| {
            (
                e.object.code,
                e.center().0,
                e.center().1,
                e.object.hp,
                text(e.object.raw, "owner"),
            )
        })
        .take(128)
        .collect::<Vec<_>>();
    let carriers = w
        .units
        .iter()
        .filter(|u| {
            turn.book.facts(u.code).is_crew_carrier
                || knowledge::contains_code(CodeSet::TrackedCarriers, u.code)
        })
        .take(36)
        .collect::<Vec<_>>();
    let guards = turn
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && (e.object.category == "infantry"
                    || knowledge::contains_code(CodeSet::MainTanks, e.object.code))
                && carriers.iter().any(|v| v.pos.d(e.center()) <= 100)
        })
        .take(48)
        .map(|e| (e.object.code, e.center().0, e.center().1, e.object.hp))
        .collect::<Vec<_>>();
    let sites = turn
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && (e.stats.engineer || building(e.object)))
        .map(|e| (e.object.code, e.center().0, e.center().1, e.object.hp))
        .take(192)
        .collect::<Vec<_>>();
    let crossings = orders
        .iter()
        .filter_map(|s| {
            let mut f = s.split(':');
            if f.next()? != "r" || f.nth(1)? != "move_target" {
                return None;
            }
            let unit = f.next()?;
            let v = w.units.iter().find(|v| v.id == unit)?;
            let target = w.targets.get(f.next()?)?;
            Some((
                v.code,
                v.pos.0,
                v.pos.1,
                target.code,
                target.pos.0,
                target.pos.1,
            ))
        })
        .collect::<Vec<_>>();
    let runners = w
        .units
        .iter()
        .filter(|u| {
            turn.book.has_role(u.code, Role::Engineer)
                || turn.book.facts(u.code).is_crew_carrier
                || knowledge::contains_code(CodeSet::MainTanks, u.code)
                || knowledge::contains_code(CodeSet::Spy, u.code)
        })
        .map(|u| {
            (
                u.code,
                u.pos.0,
                u.pos.1,
                u.hp,
                text(u.raw, "mode"),
                w.actions(*u).any(|v| v["kind"] == "unload"),
            )
        })
        .take(48)
        .collect::<Vec<_>>();
    for b in &w.bases {
        if orders.iter().any(|s| {
            s.starts_with("r:")
                && s.split(':').nth(2) == Some("primary_factory")
                && s.split(':').nth(3) == Some(b.id)
        }) {
            intent.push(("primary_factory", b.code, b.pos.0, b.pos.1, "", b.hp));
        }
    }
    let mut build = Vec::new();
    let vehicles = w
        .units
        .iter()
        .filter_map(|&u| {
            let yard = turn.book.yard_for(u.code)?;
            let anchor = crate::construction::origin(u.pos, crate::construction::shape(turn, yard));
            let sent = w
                .actions(u)
                .any(|a| a["kind"] == "deploy" && orders.iter().any(|x| a["id"] == *x));
            Some((u.code, u.pos.0, u.pos.1, yard, anchor.0, anchor.1, sent))
        })
        .collect::<Vec<_>>();
    let visible_boxes = list(w.view, "terrain")
        .iter()
        .filter_map(|tile| {
            let at = Cell::at(tile)?;
            turn.book.water_crate(text(tile, "overlay"))?;
            Some([at.0, at.1])
        })
        .take(64)
        .collect::<Vec<_>>();
    for a in list(w.view, "actions") {
        if !orders.iter().any(|x| a["id"] == *x) {
            continue;
        }
        let kind = text(a, "kind");
        let code = text(a, "unit");
        if kind == "move"
            && let Some(p) = Cell::at(a)
            && let Some((&id, &u)) = turn.ids.units.iter().find(|(_, u)| u.id == code)
        {
            travel.push((id.0, u.code, u.pos.0, u.pos.1, kind, p.0, p.1));
        }
        if matches!(kind, "board" | "repair_vehicle" | "unload")
            && let Some(u) = w.units.iter().find(|u| u.id == code)
        {
            let target = w
                .units
                .iter()
                .find(|v| v.id == text(a, "target"))
                .unwrap_or(u);
            intent.push((
                kind,
                target.code,
                target.pos.0,
                target.pos.1,
                u.code,
                target.hp,
            ));
        }
        if matches!(kind, "produce" | "place" | "hold" | "resume" | "cancel") {
            build.push((kind, text(a, "type"), num(a, "x"), num(a, "y")));
        }
        let subject = match kind {
            "attack" | "capture" | "infiltrate" | "force_attack" => {
                w.targets.get(text(a, "target")).copied()
            }
            "sell" | "repair" | "undeploy" => w.bases.iter().copied().find(|o| o.id == code),
            "engineer_repair" => w.bases.iter().copied().find(|o| o.id == text(a, "target")),
            _ => None,
        };
        if let Some(o) = subject
            && kind == "attack"
            && let Some(u) = w.units.iter().find(|u| u.id == code)
        {
            attacks.push((u.code, u.pos.0, u.pos.1, o.code, o.pos.0, o.pos.1, o.hp));
        }
        if let Some(o) = subject
            && (building(o)
                || kind == "attack"
                    && (interesting(o.code)
                        || knowledge::contains_code(CodeSet::MainTanks, o.code)
                        || o.category == "infantry"))
        {
            let who = w.units.iter().find(|u| u.id == code).map_or("", |u| u.code);
            intent.push((kind, o.code, o.pos.0, o.pos.1, who, o.hp));
        }
    }
    let mut tower_targets = Vec::new();
    let mut tower_orders = Vec::new();
    for &b in &w.bases {
        for o in w
            .actions(b)
            .filter(|o| matches!(text(o, "kind"), "attack" | "force_attack"))
        {
            let enemy = w.targets.get(text(o, "target"));
            if let Some(e) = enemy
                && w.enemy(e.id)
                && tower_targets.len() < 192
            {
                tower_targets.push((b.code, b.pos.0, b.pos.1, e.code, e.pos.0, e.pos.1, e.hp));
            }
            if orders.iter().any(|s| o["id"] == *s)
                && let Some(p) = enemy.map(|e| e.pos).or_else(|| Cell::at(o))
            {
                tower_orders.push((
                    text(o, "kind"),
                    b.code,
                    b.pos.0,
                    b.pos.1,
                    enemy.map_or("", |e| e.code),
                    p.0,
                    p.1,
                ))
            }
        }
    }
    let economy = &w.view["economy"];
    let ranks = w
        .units
        .iter()
        .filter(|u| u.hp != Some(0) && num(u.raw, "veterancy").is_some())
        .take(128)
        .map(|u| (u.code, u.pos.0, u.pos.1, num(u.raw, "veterancy")))
        .collect::<Vec<_>>();
    let roster = turn
        .ids
        .units
        .iter()
        .filter(|(_, u)| crate::combat::combatant(turn.book, u.code))
        .take(128)
        .map(|(id, u)| (id.0, u.code, u.pos.0, u.pos.1, u.hp))
        .collect::<Vec<_>>();
    let controllers = w
        .units
        .iter()
        .chain(&w.bases)
        .filter(|&&u| turn.book.profile(u).control_slots > 0)
        .take(48)
        .map(|&u| {
            let stat = turn.book.profile(u);
            let host = crate::psychic::Host::owned(turn, u);
            let targets = w
                .actions(u)
                .filter(|a| a["kind"] == "attack")
                .filter_map(|a| turn.intel.by_id(text(a, "target")))
                .filter(|e| {
                    e.enemy
                        && stat.can_control(&e.stats)
                        && crate::calibration::distance(u, *e) <= stat.primary.range
                })
                .map(|e| (e.object.code, e.center().0, e.center().1))
                .take(16)
                .collect::<Vec<_>>();
            (
                u.code,
                u.pos.0,
                u.pos.1,
                u.hp,
                stat.control_slots,
                turn.intel.knowledge.links.count(host),
                targets,
            )
        })
        .collect::<Vec<_>>();
    let launches = w
        .units
        .iter()
        .filter(|u| {
            turn.book.spawn(u.code).is_some()
                || knowledge::contains_code(CodeSet::Projectiles, u.code)
        })
        .take(96)
        .map(|u| {
            (
                u.code,
                u.pos.0,
                u.pos.1,
                u.hp,
                num(u.raw, "veterancy"),
                text(u.raw, "mode"),
                w.actions(*u).filter(|a| a["kind"] == "attack").count(),
            )
        })
        .collect::<Vec<_>>();
    json!({"schema":1,"balance":w.cash,"output":num(economy,"powerOutput"),"drain":num(economy,"powerDrain"),
        "unlocks":unlocks,"launchers":launches,"controllers":controllers,"ranks":ranks,"roster":roster,"travel":travel,
        "units":own,"assets":assets,"queues":queues,"intents":intent,"harvest":harvest,"attacks":attacks,
        "tower_targets":tower_targets,"tower_orders":tower_orders,
        "vehicles":vehicles,"build":build,"boxes":visible_boxes,"runners":runners,"watch_contacts":contacts,"guards_own":sentries,
        "guards":guards,"crossings":crossings,"sites":sites,"wings":wings,"threats":threats})
}
