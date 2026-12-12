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
pub(crate) struct Published(BTreeSet<String>);

impl Published {
    pub fn write_new(
        &mut self,
        out: &mut impl Write,
        seat: usize,
        checks: &Checks<'_>,
        orders: &[Order],
    ) -> Result<()> {
        let mut codes: BTreeSet<_> = orders
            .iter()
            .filter(|o| o.kind == Kind::Produce)
            .filter_map(|o| o.product.as_ref().map(|(code, _)| code.as_str()))
            .collect();
        if self.0.is_empty() {
            codes.extend(stock::STOCK_TYPES.iter().copied());
        }
        let limit = checks.sim.session().game_options().tech_level as i32;
        let mut rows = vec![];
        for code in codes {
            if !self.0.insert(code.to_owned()) {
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
                                self.0.contains(id.as_str())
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
        if !rows.is_empty() {
            let data = serde_json::to_string(&rows)?;
            ensure!(
                data.len() <= stock::MAX_RULE_BYTES && self.0.len() <= stock::MAX_TYPES,
                "public type metadata exceeds limits"
            );
            writeln!(out, "RULES {seat} {data}")?;
        }
        Ok(())
    }
}
