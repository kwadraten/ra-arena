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
    ) -> Result<()> {
        // Check the seat's own buildings only. Engine rules, including group
        // alternatives, decide this independently from costs and tech level.
        let house = checks
            .sim
            .houses()
            .get(&checks.owner)
            .ok_or_else(|| anyhow::anyhow!("missing seat house"))?;
        let mut mask = 0u64;
        for (bit, code) in stock::STOCK_TYPES.iter().enumerate() {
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
            codes.extend(stock::STOCK_TYPES.iter().copied());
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
                                    || stock::STOCK_TYPES.contains(&id.as_str())
                            })
                            .cloned(),
                        Prerequisite::GenericGroup(_) => None,
                    })
                    .collect::<Option<Vec<_>>>()
            } else {
                None
            };
            rows.push(json!({
                "code":code, "access":if (0..=limit).contains(&obj.tech_level) { "allowed" } else { "banned" },
                "techLevel":obj.tech_level, "startingUnit":obj.allowed_to_start_in_multiplayer, "price":obj.cost,
                "buildFrames":production::type_build_time(obj, checks.rules, checks.sim.production().live_rules()),
                "power":obj.power, "buildLimit":obj.build_limit,
                "prerequisites":prerequisites
            }));
        }
        if !rows.is_empty() || self.prerequisites != Some(mask) {
            self.prerequisites = Some(mask);
            let data = serde_json::to_string(&json!({ "types": rows, "prerequisites": mask }))?;
            ensure!(
                data.len() <= stock::MAX_RULE_BYTES && self.known.len() <= stock::MAX_TYPES,
                "public type metadata exceeds limits"
            );
            writeln!(out, "RULES {seat} {data}")?;
        }
        Ok(())
    }
}
