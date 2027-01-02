//! Only audited stock codes and this seat's newly offered products. Never enumerate the
//! full registry, other players' rosters or the scenario's private rule names.
use crate::actions::{Checks, Kind, Order};
use anyhow::{Result, ensure};
use serde_json::json;
use std::{collections::BTreeSet, io::Write};
use vera20k_core::{rules::prerequisite::Prerequisite, sim::production};

#[path = "../../../../protocol/generated/rust/stock.rs"]
mod stock;

#[derive(Default)]
pub(crate) struct Published {
    known: BTreeSet<String>,
    prerequisites: Option<u64>,
}

impl Published {
    pub fn write_new(
        &mut self,
        out: &mut impl Write,
        seat: usize,
        checks: &Checks<'_>,
        orders: &[Order],
        chunks: bool,
    ) -> Result<()> {
        if let Some((rows, mask)) = self.advance(checks, orders)? {
            let data = serde_json::to_string(&json!({ "types": rows, "prerequisites": mask }))?;
            write_packet(out, seat, &data, chunks)?;
        }
        Ok(())
    }

    fn advance(
        &mut self,
        checks: &Checks<'_>,
        orders: &[Order],
    ) -> Result<Option<(Vec<serde_json::Value>, u64)>> {
        // Check the seat's own buildings only. Engine rules, including group
        // alternatives, decide this independently from costs and tech level.
        let house = checks
            .sim
            .houses()
            .get(&checks.owner)
            .ok_or_else(|| anyhow::anyhow!("missing seat house"))?;
        // Keep the wire bit positions fixed. YR-only types are not part
        // of RA2's opening catalogue, even when a map defines them.
        let in_catalog = |code: &str| !checks.rules.ra2() || !matches!(code, "GGI" | "INIT" | "LTNK");
        let mut mask = 0u64;
        for (bit, code) in stock::STOCK_TYPES.iter().enumerate() {
            if !in_catalog(code) {
                continue;
            }
            let Some(obj) = checks.rules.object(code) else {
                anyhow::bail!("missing stock product {code}");
            };
            if production::owns_prerequisites(
                checks.sim.entities(),
                checks.sim.interner(),
                checks.rules,
                house,
                obj,
            ) {
                mask |= 1u64 << bit;
            }
        }
        let mut codes: BTreeSet<_> = orders
            .iter()
            .filter(|o| o.kind == Kind::Produce)
            .filter_map(|o| o.product.as_ref().map(|(code, _)| code.as_str()))
            .collect();
        if self.known.is_empty() {
            codes.extend(stock::STOCK_TYPES.iter().copied().filter(|code| in_catalog(code)));
        }
        let limit = checks.sim.session().game_options().tech_level as i32;
        let mut rows = vec![];
        for code in codes {
            if !self.known.insert(code.to_owned()) {
                continue;
            }
            let Some(obj) = checks.rules.object(code) else {
                anyhow::bail!("missing public product {code}");
            };
            // A mapped prerequisite list is valid only when every alternative
            // can be expressed. Never expose arbitrary script group identifiers.
            let prerequisites = if obj.prerequisite_override.is_empty() {
                obj.prerequisite
                    .iter()
                    .map(|p| match p {
                        Prerequisite::Group(group) => Some(group.general_key().to_owned()),
                        Prerequisite::Building(index) => checks
                            .rules
                            .building_ids
                            .get(*index as usize)
                            .filter(|id| {
                                self.known.contains(id.as_str())
                                    || (in_catalog(id) && stock::STOCK_TYPES.contains(&id.as_str()))
                            })
                            .cloned(),
                        Prerequisite::GenericGroup(_) => None,
                    })
                    .collect::<Option<Vec<_>>>()
            } else {
                None
            };
            // Static type flags, never current order authorization or a list
            // of houses that can build this product.
            let mut capabilities = Vec::new();
            for (enabled, name) in [
                (obj.naval, "naval"),
                (obj.harvester, "harvester"),
                (obj.deploys_into.is_some(), "deploys_into"),
                (obj.passengers > 0, "transport"),
                (obj.can_be_occupied, "occupiable"),
                (obj.cloakable, "cloakable"),
            ] {
                if enabled {
                    capabilities.push(name);
                }
            }
            let lane = crate::actions::lane_name(production::category_for_object(obj));
            let weapon = |i| obj.weapon_at(i).and_then(|name| checks.rules.weapon(name));
            let (primary, secondary) = (weapon(0), weapon(1));
            // Ground multipliers in thousandths, indexed by LandType. Only
            // emit the selected public product's row, never a map scan.
            let costs = checks.sim.resolved_terrain().map(|grid| (0..12)
                .map(|land| grid.land_speed_costs(land).cost_for_speed_type(obj.speed_type)
                    .map_or(-1, |v| (f32::from_bits(v.bits()) * 1000.0).round() as i32))
                .collect::<Vec<_>>());
            let building = crate::actions::is_building(production::category_for_object(obj));
            let footprint = building.then(|| obj.foundation.cell_offsets()
                .flat_map(|(x,y)| [i32::from(x), i32::from(y)])
                .collect::<Vec<_>>());
            rows.push(json!({
                "speedType": obj.speed_type as i32, "movementZone": obj.movement_zone as i32,
                "landCosts": costs, "foundation": footprint, "adjacent": building.then_some(obj.adjacent),
                "baseProvider": building.then_some(obj.base_normal),
                "speed":obj.speed, "sight":obj.sight,
                "primaryDamage":primary.map(|w|w.damage), "primaryRange":primary.map(|w|w.range_leptons),
                "primaryRof":primary.map(|w|w.rof), "secondaryDamage":secondary.map(|w|w.damage),
                "secondaryRange":secondary.map(|w|w.range_leptons), "secondaryRof":secondary.map(|w|w.rof),
                "code":code, "access":if (0..=limit).contains(&obj.tech_level) { "allowed" } else { "banned" },
                "techLevel":obj.tech_level, "startingUnit":obj.allowed_to_start_in_multiplayer, "price":obj.cost,
                "buildFrames":production::type_build_time(obj, checks.rules, checks.sim.production().live_rules()),
                "power":obj.power, "buildLimit":obj.build_limit,
                "prerequisites":prerequisites, "factories":[lane], "capabilities":capabilities
            }));
        }
        if !rows.is_empty() || self.prerequisites != Some(mask) {
            self.prerequisites = Some(mask);
            ensure!(
                self.known.len() <= stock::MAX_TYPES,
                "too many public types"
            );
            return Ok(Some((rows, mask)));
        }
        Ok(None)
    }
}

// Retain rows in first-disclosure order, including products no longer offered.
// No per-seat history is retained by the ordinary verifier.
#[derive(Default)]
pub(crate) struct RuleHistory {
    published: Published,
    rows: Vec<serde_json::Value>,
    revisions: usize,
}

impl RuleHistory {
    pub fn observe(&mut self, checks: &Checks<'_>, orders: &[Order]) -> Result<()> {
        if let Some((rows, _)) = self.published.advance(checks, orders)? {
            self.rows.extend(rows);
            self.revisions += 1;
        }
        Ok(())
    }

    pub fn snapshot(&self, seat: usize, frame: u64) -> serde_json::Value {
        let mask = self.published.prerequisites.unwrap_or_default();
        let met = stock::STOCK_TYPES
            .iter()
            .enumerate()
            .filter_map(|(i, code)| (mask & (1 << i) != 0).then_some(code))
            .collect::<Vec<_>>();
        json!({"seat":seat,"effectiveFrame":frame,"ruleUpdates":self.revisions,
            "typeRules":self.rows,"stockPrerequisitesMet":met})
    }
}

fn write_packet(out: &mut impl Write, seat: usize, data: &str, chunks: bool) -> Result<()> {
    use stock::{MAX_RULE_PARTS, RULE_CHUNK_BYTES};
    if !chunks || data.len() <= RULE_CHUNK_BYTES {
        ensure!(
            data.len() <= stock::MAX_RULE_BYTES,
            "public type metadata exceeds limits"
        );
        writeln!(out, "RULES {seat} {data}")?;
        return Ok(());
    }
    let parts = data.as_bytes().chunks(RULE_CHUNK_BYTES);
    ensure!(
        parts.len() <= MAX_RULE_PARTS,
        "public type metadata exceeds chunk limit"
    );
    let sha = vera20k_core::util::sha256::sha256_hex(data.as_bytes());
    writeln!(out, "RULESET {seat} {} {} {sha}", data.len(), parts.len())?;
    for (index, bytes) in parts.enumerate() {
        use std::fmt::Write;
        let mut line = format!("RULEPART {seat} {index} ");
        for b in bytes {
            write!(line, "{b:02x}")?;
        }
        writeln!(out, "{line}")?;
    }
    Ok(())
}

#[test]
fn rule_parts_preserve_bytes_and_bound_the_whole_update() {
    use stock::{MAX_RULE_PARTS, RULE_CHUNK_BYTES};
    let mut out = Vec::new();
    let first = "a".repeat(RULE_CHUNK_BYTES);
    let data = format!("{first}b");
    write_packet(&mut out, 1, &data, false).unwrap();
    assert_eq!(out, format!("RULES 1 {data}\n").as_bytes());
    out.clear();
    write_packet(&mut out, 1, &data, true).unwrap();
    let digest = vera20k_core::util::sha256::sha256_hex(data.as_bytes());
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!(
            "RULESET 1 {} 2 {digest}\nRULEPART 1 0 {}\nRULEPART 1 1 62\n",
            data.len(),
            "61".repeat(RULE_CHUNK_BYTES)
        )
    );
    let mut out = Vec::new();
    assert!(
        write_packet(
            &mut out,
            0,
            &"a".repeat(RULE_CHUNK_BYTES * MAX_RULE_PARTS + 1),
            true
        )
        .is_err()
    );
    assert!(out.is_empty());
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn hidden_building_preserves_opposing_opening_and_quiet_delta() {
    use crate::actions::Extensions;
    use crate::config::{MatchConfig, game_dir};
    use crate::view::{ExplorationMap, TerrainMemory, observe_map};
    use std::path::Path;
    use vera20k_core::sim::world::Simulation;

    let retail = game_dir(None).unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../examples/vera-match.json");
    let mut cfg = MatchConfig::load(&path).unwrap();
    cfg.stock_mode = Some(1);
    for seat in 0..2 {
        let mut game = crate::launch::launch(&retail, &cfg).unwrap();
        let rules = &game.scene.runtime.resources.rules;
        let sim = &mut game.scene.runtime.simulation;
        let map = ExplorationMap::capture(sim);
        let project =
            |s: &Simulation, index: usize, cache: &mut Published, grid: &mut TerrainMemory| {
                let checks = Checks {
                    sim: s,
                    rules,
                    owner: game.owners[index],
                };
                let ext = Extensions {
                    terrain_gems: true,
                    map_objects: true,
                    map_knowledge: true,
                    player_roster: true,
                    strategic_movement: true,
                    own_veterancy: true,
                    harvest_cargo: true,
                    ..Extensions::default()
                };
                let view = observe_map(&checks, 0, ext, Some(grid), &map);
                assert!(!view.overflow);
                let mut packet = Vec::new();
                cache
                    .write_new(&mut packet, index, &checks, &view.orders, true)
                    .unwrap();
                (packet, view.tsv)
            };
        let opening = |s: &Simulation, index| {
            project(
                s,
                index,
                &mut Published::default(),
                &mut TerrainMemory::new(),
            )
        };
        let mut cache = Published::default();
        let mut grid = TerrainMemory::new();
        let before = project(sim, seat, &mut cache, &mut grid);
        assert!(!before.0.is_empty());
        let quiet = project(sim, seat, &mut cache, &mut grid);
        assert!(quiet.0.is_empty());
        let other = 1 - seat;
        let own_before = opening(sim, other);
        let (x, y) = game.starts[other];
        assert!(!sim.fog().is_cell_visible(game.owners[seat], x + 3, y + 1));
        sim.spawn_object_at_height("GAPILE", game.owners[other], x + 3, y + 1, 0, 0, rules)
            .unwrap();
        let own_after = opening(sim, other);
        assert_ne!(own_before.0, own_after.0, "owner must see a rule change");
        assert_ne!(own_before.1, own_after.1);
        assert_eq!(before, opening(sim, seat));
        assert_eq!(quiet, project(sim, seat, &mut cache, &mut grid));
    }
}
