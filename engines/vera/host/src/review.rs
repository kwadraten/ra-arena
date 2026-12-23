//! Opt-in offline projection. No stable entity identifiers cross this boundary.
use crate::{
    actions::{Checks, Extensions, Kind, LANES, Order, Scope, factory, lane_name},
    contacts::{category, health5, in_world},
    seat_label,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};
use vera20k_core::{
    rules::{object_type::ObjectCategory, ruleset::RuleSet},
    sim::{
        combat::{KillSource, TargetKind, veterancy::VeterancyRank},
        command::{Command, CommandEnvelope},
        intern::InternedId,
        miner::ResourceType,
        production,
        tiberium::tiberium_cell_view,
        world::{Simulation, entity_object_type},
    },
};

// Only the replay verifier installs this observer, one committed step at a time.
// Discard attacker handles immediately, before the victim loses its sight.
thread_local! {
    static DEATHS: std::cell::RefCell<Vec<(InternedId, Value)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn death(sim: &Simulation, rules: &RuleSet, id: u64, source: KillSource, warhead: i32) {
    use crate::{contacts::visible_contact, policy::Relation};
    let Some(victim) = sim.entities().get(id) else { return };
    let Some(ty) = entity_object_type(sim.interner(), victim, rules) else { return };
    if ty.invisible_in_game || ty.strength <= 0 { return; }
    let owner = victim.owner();
    let visible = match source {
        KillSource::Techno(Some(attacker)) => sim.entities().get(attacker).and_then(|e| {
            let side = if attacker == id { "self" }
                else if owner == e.owner() { "own" }
                else if matches!(visible_contact(sim, rules, owner, attacker), Some((_, Relation::Enemy))) {
                    "enemy"
                } else { return None };
            let kind = entity_object_type(sim.interner(), e, rules)?;
            (!kind.invisible && !kind.invisible_in_game).then_some((side, kind.id.as_str()))
        }),
        _ => None,
    };
    let (side, code) = visible.unwrap_or(("unknown", "unknown"));
    // Only recognizable effects have a public name. No raw damage indices,
    // launcher references, invisible firer types or source positions.
    let effect = if warhead >= 0 && rules.radiation_site_warhead()
        .is_some_and(|w| rules.warhead_index(&w.id) == Some(warhead as u32)) { "radiation" }
        else if warhead >= 0 && rules.warhead_index("NUKE") == Some(warhead as u32) { "nuclear" }
        else if visible.is_some() && warhead >= 0 { "damage" }
        else { "unknown" };
    let row = json!({"kind":"destroyed","category":category(victim,ty),"type":ty.id,
        "cell":[victim.position.rx(),victim.position.ry()],
        "cause":{"relation":side,"type":code,"effect":effect}});
    DEATHS.with_borrow_mut(|rows| rows.push((owner, row)));
}

pub fn capture<T>(run: impl FnOnce() -> T) -> T {
    DEATHS.with_borrow_mut(Vec::clear);
    Simulation::arena_observe_deaths(death, run)
}

pub struct Rows(BufWriter<File>);
impl Rows {
    // Don't expose either seat's orders in the run directory during play.
    pub fn private() -> Result<Self> {
        Ok(Self(BufWriter::new(tempfile::tempfile()?)))
    }

    pub fn save(mut self, path: &Path) -> Result<()> {
        use std::io::Seek;
        self.flush()?;
        let src = self.0.get_mut();
        src.rewind()?;
        std::io::copy(src, &mut File::create_new(path)?)?;
        Ok(())
    }

    pub fn create(path: &Path) -> Result<Self> {
        Ok(Self(BufWriter::new(File::create_new(path)?)))
    }
    pub fn flush(&mut self) -> Result<()> {
        Ok(self.0.flush()?)
    }
    fn write(&mut self, row: &Value) -> Result<()> {
        serde_json::to_writer(&mut self.0, row)?;
        self.0.write_all(b"\n")?;
        Ok(())
    }
}

fn object(checks: &Checks, owners: &[InternedId], id: u64) -> Option<Value> {
    let e = checks.sim.entities().get(id)?;
    let ty = entity_object_type(checks.sim.interner(), e, checks.rules)?;
    let owner = owners.iter().position(|&o| o == e.owner()).map(seat_label);
    Some(json!({"player":owner,"type":ty.id,"cell":[e.position.rx(),e.position.ry()]}))
}

pub fn describe(
    checks: &Checks,
    owners: &[InternedId],
    ext: Extensions,
    index: usize,
    o: &Order,
    command: &Command,
) -> Value {
    let frame = checks.sim.session().tick();
    let seat = owners
        .iter()
        .position(|&owner| owner == checks.owner)
        .unwrap();
    let name = if o.kind == Kind::ForceCell {
        "force_attack_cell"
    } else {
        o.kind.name()
    };
    let mut row = json!({"player":seat_label(seat),"issuedFrame":frame,"executeFrame":frame+1,"batchIndex":index,"kind":name,"status":"admitted"});
    if o.kind.path() {
        // The click sequence is public input. Never log positions fetched
        // from the live planning graph or infer which nodes were reached.
        row["waypoints"] = json!(o.cell().into_iter().chain(o.waypoints.iter().copied()).collect::<Vec<_>>());
        row["scheduledCommitFrame"] = json!(frame + 2);
    }
    if o.subject != 0 {
        row["actor"] = json!(object(checks, owners, o.subject));
    }
    if let Some((code, lane)) = &o.product {
        row["type"] = json!(code);
        row["category"] = json!(lane_name(*lane));
    }
    if let Some(code) = &o.superweapon {
        row["type"] = json!(code);
    }
    match o.kind.scope() {
        Scope::Target | Scope::WorldTarget | Scope::TransportTarget => {
            row["target"] = json!(object(checks, owners, o.arg1))
        }
        Scope::SuperWeapon
            if checks
                .superweapon_options(ext)
                .iter()
                .any(|(code, none)| *none && Some(*code) == o.superweapon.as_deref()) => {}
        Scope::Cell
        | Scope::WorldCell
        | Scope::ForceCell
        | Scope::Placement
        | Scope::SuperWeapon => {
            row["target"] = json!({"cell":[o.arg1,o.arg2]});
            let resolved = match command {
                Command::Move {
                    target_rx,
                    target_ry,
                    ..
                } => Some((*target_rx, *target_ry)),
                Command::AttackMove {
                    destination: Some(TargetKind::Cell(x, y)),
                    ..
                } => Some((*x, *y)),
                _ => None,
            };
            if let Some(cell) = resolved
                && Some(cell) != o.cell()
            {
                row["commandCell"] = json!(cell);
            }
        }
        _ => {}
    }
    row
}

pub fn admitted(
    out: &mut Rows,
    pending: &mut Vec<(usize, Value)>,
    commands: &[CommandEnvelope],
    accepted: &[CommandEnvelope],
) -> Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let mut used = vec![false; accepted.len()];
    for (pos, row) in pending.drain(..) {
        if consume(&commands[pos], accepted, &mut used) {
            out.write(&row)?;
        }
    }
    Ok(())
}

// Match each admission at most once. The engine can also admit generated
// commands, so simply zipping the live batch and the replay is incorrect.
fn consume(command: &CommandEnvelope, accepted: &[CommandEnvelope], used: &mut [bool]) -> bool {
    let Some(i) = (0..accepted.len()).find(|&i| !used[i] && &accepted[i] == command) else {
        return false;
    };
    used[i] = true;
    true
}

fn player(sim: &Simulation, rules: &RuleSet, owner: InternedId, orders: bool) -> Value {
    let h = &sim.houses()[&owner];
    // Separate kill columns are serialized by the engine but only have test accessors.
    let totals = json!(h.stats());
    let stats = h.stats();
    let mut built = BTreeMap::new();
    for cat in [
        ObjectCategory::Building,
        ObjectCategory::Vehicle,
        ObjectCategory::Infantry,
        ObjectCategory::Aircraft,
    ] {
        for (i, code) in rules.type_array_ids(cat).iter().enumerate() {
            let n = h.produced_count(cat, i as i32);
            if n > 0 {
                built.insert(code, n);
            }
        }
    }
    let mut queue = vec![];
    for lane in LANES {
        let Some(f) = factory(sim, owner, lane) else {
            continue;
        };
        if let Some(head) = f.object {
            let ready = f.complete_object().is_some();
            let state = if ready {
                "ready"
            } else if f.on_hold || f.suspended {
                "paused"
            } else {
                "building"
            };
            let percent = if ready {
                100
            } else {
                u32::from(f.progress.min(54)) * 100 / 54
            };
            queue.push(json!([
                lane_name(lane),
                sim.resolve(head.type_id),
                state,
                percent
            ]));
        }
        for item in f.queue {
            queue.push(json!([
                lane_name(lane),
                sim.resolve(item.type_id),
                "queued",
                0
            ]));
        }
    }
    let mut timers = BTreeMap::new();
    for (id, sw) in sim.super_weapons().get(&owner).into_iter().flatten() {
        if sw.is_active() {
            timers.insert(
                sim.resolve(*id),
                sw.charge_remaining(sim.session().binary_frame() as i32)
                    .max(0),
            );
        }
    }
    let mut objects = vec![];
    let mut value = 0i64;
    let mut structures = 0i64;
    let mut units = 0;
    for (id, e) in sim.entities().iter_sorted() {
        let hp = crate::contacts::health_current(sim, id).unwrap_or(0);
        if e.owner() != owner || !in_world(sim, id, e) || hp <= 0 {
            continue;
        }
        let Some(ty) = entity_object_type(sim.interner(), e, rules) else {
            continue;
        };
        if ty.invisible_in_game || ty.strength <= 0 {
            continue;
        }
        let kind = category(e, ty);
        let cost = i64::from(ty.cost.max(0));
        if kind == "building" {
            structures += cost;
        } else {
            value += cost;
            units += 1;
        }
        let rank = match e.veterancy.rank_kind() {
            VeterancyRank::Rookie => 0,
            VeterancyRank::Veteran => 1,
            VeterancyRank::Elite => 3,
        };
        objects.push((
            ty.id.as_str(),
            e.position.rx(),
            e.position.ry(),
            health5(hp, ty.strength),
            rank,
            kind,
        ));
    }
    // Sort by visible fields, never leak the stable iteration order.
    objects.sort_unstable();
    json!({
        "objects": objects,
        "credits": production::credits_for_owner(sim, sim.resolve(owner)),
        "power": production::power_balance_for_owner(sim, rules, sim.resolve(owner)),
        "production": queue,
        "superweaponFrames": timers,
        "orderCoverage": if orders { "arena" } else { "unavailable" },
        "stats": {
            "unitsKilled": totals["units_killed"],
            "buildingsKilled": totals["buildings_killed"],
            "unitsLost": stats.units_lost(),
            "buildingsLost": stats.buildings_lost(),
            "built": stats.built(),
            "producedByType": built,
            "spent": h.economy().spent_credits(),
            "units": units,
            "unitValue": value,
            "buildingValue": structures
        }
    })
}

impl Rows {
    pub fn deaths(&mut self, owners: &[InternedId], frame: u64) -> Result<()> {
        DEATHS.with_borrow_mut(|rows| {
            for (sequence, (owner, mut row)) in rows.drain(..).enumerate() {
                row["frame"] = json!(frame);
                row["sequence"] = json!(sequence);
                row["player"] = json!(owners.iter().position(|&o| o == owner).map(seat_label));
                self.write(&row)?;
            }
            Ok(())
        })
    }

    pub fn snapshot(&mut self, sim: &Simulation, rules: &RuleSet, owners: &[InternedId],
                    controlled: usize, hz: u64) -> Result<()> {
        self.write(&Self::sample(sim, rules, owners, controlled, hz))
    }

    pub fn sample(
        sim: &Simulation,
        rules: &RuleSet,
        owners: &[InternedId],
        controlled: usize,
        hz: u64,
    ) -> Value {
        let mut players = BTreeMap::new();
        for (i, &owner) in owners.iter().enumerate() {
            players.insert(seat_label(i), player(sim, rules, owner, i < controlled));
        }
        let mut resources = vec![];
        if let (Some(grid), Some(overlays)) = (sim.resolved_terrain(), sim.overlay_grid()) {
            for c in grid.iter() {
                if c.land_type == 5
                    && let Some(resource) = tiberium_cell_view(
                        overlays,
                        rules.overlay_registry(),
                        &rules.tiberium_types,
                        (c.rx, c.ry),
                    )
                    .ok()
                    .flatten()
                {
                    resources.push((
                        c.rx,
                        c.ry,
                        if resource.resource_type == ResourceType::Gem {
                            "gems"
                        } else {
                            "ore"
                        },
                    ));
                }
            }
        }
        json!({"frame":sim.session().tick(),"hz":hz,"players":players,"resources":resources,
               "projectiles":crate::view::projectile_points(sim, rules, None)})
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatEndgameScore {
    pub kill_score: f64,
    pub survival_score: f64,
    pub total_score: f64,
    pub building_value: i64,
    pub unit_value: i64,
    pub veteran_bonus: f64,
}

/// Computes per-seat endgame scores: 50% VERA20K raw kill score + 50% surviving asset value
/// (buildings + units with veterancy bonus; remaining credits excluded).
pub fn seat_endgame_scores(
    sim: &Simulation,
    rules: &RuleSet,
    owners: &[InternedId],
) -> Vec<SeatEndgameScore> {
    let mut out: Vec<SeatEndgameScore> = owners
        .iter()
        .map(|owner| {
            let kill_score = sim
                .houses()
                .get(owner)
                .map_or(0.0, |h| f64::from(h.economy().score().max(0)));
            SeatEndgameScore {
                kill_score,
                survival_score: 0.0,
                total_score: 0.0,
                building_value: 0,
                unit_value: 0,
                veteran_bonus: 0.0,
            }
        })
        .collect();

    for (id, e) in sim.entities().iter_sorted() {
        let Some(seat) = owners.iter().position(|&o| o == e.owner()) else {
            continue;
        };
        let hp = crate::contacts::health_current(sim, id).unwrap_or(0);
        if !in_world(sim, id, e) || hp <= 0 {
            continue;
        }
        let Some(ty) = entity_object_type(sim.interner(), e, rules) else {
            continue;
        };
        if ty.invisible_in_game || ty.strength <= 0 {
            continue;
        }
        let cost = i64::from(ty.cost.max(0));
        if category(e, ty) == "building" {
            out[seat].building_value += cost;
        } else {
            out[seat].unit_value += cost;
            let bonus = match e.veterancy.rank_kind() {
                VeterancyRank::Rookie => 0.0,
                VeterancyRank::Veteran => (cost as f64) * 0.25,
                VeterancyRank::Elite => (cost as f64) * 0.50,
            };
            out[seat].veteran_bonus += bonus;
        }
    }

    for s in &mut out {
        s.survival_score = (s.building_value + s.unit_value) as f64 + s.veteran_bonus;
        s.total_score = 0.5 * s.kill_score + 0.5 * s.survival_score;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vera20k_core::rules::ini_parser::IniFile;

    #[test]
    fn orders_stay_private_until_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orders.jsonl");
        let mut rows = Rows::private().unwrap();
        rows.write(&json!({"player":"p2"})).unwrap();
        rows.flush().unwrap();
        assert!(!path.exists());
        rows.save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{\"player\":\"p2\"}\n");
    }

    #[test]
    fn preserve_click_kind_and_requested_cell_without_ids() {
        let mut sim = Simulation::with_seed(1);
        let owner = sim.intern("Americans");
        let rules = RuleSet::from_ini(&IniFile::empty()).unwrap();
        let checks = Checks {
            sim: &sim,
            rules: &rules,
            owner,
        };
        let describe_order = |kind, cmd| {
            describe(
                &checks,
                &[owner],
                Extensions::default(),
                2,
                &Order::actor(kind, 123456, 15, 0),
                cmd,
            )
        };
        let attack = Command::Attack {
            attacker_id: 123456,
            target_id: 15,
        };
        let ordinary = describe_order(Kind::Attack, &attack);
        let force = describe_order(Kind::ForceTarget, &attack);
        assert_eq!(ordinary["kind"], "attack");
        assert_eq!(force["kind"], "force_attack_target");
        assert_eq!(force["batchIndex"], 2);
        assert!(!force.to_string().contains("123456"));
        let ground = describe_order(
            Kind::ForceCell,
            &Command::ForceAttackCell {
                attacker_id: 123456,
                target_rx: 15,
                target_ry: 0,
            },
        );
        assert_eq!(ground["kind"], "force_attack_cell");
        let march = describe_order(
            Kind::March,
            &Command::Move {
                entity_id: 123456,
                target_rx: 9,
                target_ry: 2,
            },
        );
        assert_eq!(march["target"]["cell"], json!([15, 0]));
        assert_eq!(march["commandCell"], json!([9, 2]));
        assert!(march.get("waypoints").is_none());
    }

    #[test]
    #[ignore = "requires retail YR assets"]
    fn lethal_observer_filters_hidden_sources_and_duplicates() -> Result<()> {
        use crate::config::{MatchConfig, game_dir};
        use vera20k_core::sim::{combat::KillCallback, world::UninitContext};
        let cfg = MatchConfig::load(&Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../examples/vera-match.json"))?;
        let mut game = crate::launch::launch(&game_dir(None)?, &cfg)?;
        let (x,y) = game.starts[0];
        let (ex,ey) = game.starts[1];
        let (owner,foe) = (game.owners[0], game.owners[1]);
        let rt = &mut game.scene.runtime;
        let rules = &rt.resources.rules;
        let sim = &mut rt.simulation;
        let building = sim.spawn_object_with_map_overlays("GAPOWR", owner, x-4, y+2, 0, rules).unwrap();
        let hidden = sim.spawn_object_at_height("MGTK", foe, ex-2, ey, 0, 0, rules).unwrap();
        let other = sim.spawn_object_at_height("HTNK", foe, ex+2, ey, 0, 0, rules).unwrap();
        let reason = |attacker| {
            capture(|| death(sim, rules, building, KillSource::Techno(Some(attacker)), -1));
            DEATHS.with_borrow(|rows| rows[0].1.clone())
        };
        let row = reason(hidden);
        assert_eq!(row, reason(other));
        assert_eq!(row["cause"]["type"], "unknown");
        assert_eq!(row["category"], "building");
        capture(|| {
            for _ in 0..2 {
                sim.record_the_kill(building, KillSource::Techno(Some(hidden)),
                    KillCallback::Terminal, UninitContext::new(rules));
            }
        });
        DEATHS.with_borrow(|rows| {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].1, row);
        });
        Ok(())
    }

    #[test]
    fn admissions_respect_seat_and_multiplicity() {
        let make = |owner| {
            CommandEnvelope::new(
                InternedId::from_index(owner),
                3,
                Command::Move {
                    entity_id: 100,
                    target_rx: 9,
                    target_ry: 2,
                },
            )
        };
        let accepted = [make(1), make(2), make(1)];
        let mut used = [false; 3];
        for seat in [1, 1, 2] {
            assert!(consume(&make(seat), &accepted, &mut used));
        }
        assert!(!consume(&make(1), &accepted, &mut used));
    }
}
