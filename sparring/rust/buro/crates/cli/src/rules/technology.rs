//! Estimate the marginal loss of production choices. Only current offers
//! authorize commands. A recipe forecasts what a given house can unlock.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Default)]
pub(super) struct Change {
    level: Option<i32>,
    banned: bool,
    unknown: bool,
    needs: Option<Vec<String>>,
    lanes: Option<Vec<String>>,
    limit: Option<i32>,
}

#[derive(Default, Clone)]
pub(crate) struct PublicTech {
    cap: Option<i32>,
    mode: String,
    rows: BTreeMap<String, Change>,
}
pub(super) type Modes = BTreeMap<String, BTreeMap<String, Change>>;

/// Resolve the same room revision for marginal gains and losses. Factories,
/// counts and the ability to supply each prerequisite belong to the caller.
pub(super) struct Recipe<'a> {
    pub(super) entry: &'a Entry,
    pub(super) needs: &'a [String],
    pub(super) lane: &'static str,
    pub(super) lanes: Option<&'a [String]>,
    pub(super) limit: i32,
    pub(super) unknown: bool,
}

fn terms(row: &Value, key: &str) -> io::Result<Option<Vec<String>>> {
    if row[key].is_null() {
        return Ok(None);
    }
    let a = row[key]
        .as_array()
        .filter(|a| a.len() <= 64)
        .ok_or_else(|| bad("invalid technology list"))?;
    a.iter()
        .map(|x| {
            let s = x
                .as_str()
                .filter(|x| valid(x))
                .ok_or_else(|| bad("invalid technology term"))?;
            Ok(if key == "factories" {
                if s == "defense" {
                    "building".into()
                } else {
                    s.to_owned()
                }
            } else {
                s.strip_prefix("Prerequisite")
                    .unwrap_or(s)
                    .to_ascii_uppercase()
            })
        })
        .collect::<io::Result<Vec<_>>>()
        .map(Some)
}
impl PublicTech {
    pub fn options(&mut self, v: &Value) -> io::Result<()> {
        let options = &v["currentOptions"];
        if !options["techLevel"].is_null() {
            self.cap = Some(
                num(options, "techLevel")
                    .filter(|n| (0..=100000).contains(n))
                    .ok_or_else(|| bad("invalid technology cap"))?,
            );
        }
        if let Some(mode) = v["mode"]["id"].as_str() {
            if mode.len() > 96 {
                return Err(bad("invalid mode"));
            }
            self.mode = match text(&v["mode"], "domain") {
                "yr" | "" => mode.trim_start_matches("yr:").to_ascii_lowercase(),
                _ => String::new(),
            };
        }
        Ok(())
    }
    pub fn insert(&mut self, code: &str, row: &Value) -> io::Result<()> {
        let banned = match text(row, "access") {
            "banned" => true,
            "allowed" | "unknown" | "" => false,
            _ => return Err(bad("invalid access")),
        };
        let integer = |key: &str| {
            if row[key].is_null() {
                Ok(None)
            } else {
                num(row, key)
                    .map(Some)
                    .ok_or_else(|| bad("invalid tech field"))
            }
        };
        self.rows.insert(
            code.to_owned(),
            Change {
                level: integer("techLevel")?,
                banned,
                unknown: row["access"] == "unknown",
                needs: terms(row, "prerequisites")?,
                lanes: terms(row, "factories")?,
                limit: integer("buildLimit")?,
            },
        );
        Ok(())
    }
}

impl Book {
    // Only stock companions of an explicitly selected retail rules file.
    // Read once before BOOT. Neither a room nor a player supplies a path.
    pub fn load_modes(&mut self, src: &Sources, overlay: Option<&Value>) -> io::Result<()> {
        let Some(file) = src.base.as_ref().filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("rulesmd.ini"))
        }) else {
            return Ok(());
        };
        let mut explicit = Ini::new();
        for path in &src.layers {
            merge(&mut explicit, &read(path)?)?;
        }
        for (mode, name) in [
            ("meatgrind", "MPMeatMD.ini"),
            ("navalwar", "MPNavalMD.ini"),
            ("megawealth", "MPMWMD.ini"),
        ] {
            let path = file.with_file_name(name);
            if !path.try_exists()? {
                continue;
            }
            let mut layer = Ini::new();
            merge(&mut layer, &read(&path)?)?;
            for (code, s) in layer {
                let use_key = |key: &str| {
                    s.contains_key(key)
                        && !explicit.get(&code).is_some_and(|e| e.contains_key(key))
                        && !overlay.is_some_and(|v| v[&code].get(key).is_some())
                };
                let level = use_key("TechLevel").then(|| value(&s, "TechLevel", -1));
                let needs = use_key("Prerequisite").then(|| {
                    field(&s, "Prerequisite")
                        .split(',')
                        .take(64)
                        .map(|k| k.trim().to_ascii_uppercase())
                        .collect()
                });
                if level.is_some() || needs.is_some() {
                    self.modes.entry(mode.into()).or_default().insert(
                        code,
                        Change {
                            level,
                            needs,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub fn permitted(&self, product: &str) -> bool {
        self.technology_access(product) == Some(true)
    }

    /// A missing recipe cannot establish a ban. Planning can leave the
    /// question open. Forecasting new unlocks still needs positive evidence.
    pub(crate) fn technology_access(&self, product: &str) -> Option<bool> {
        if self.tech.rows.get(product).is_some_and(|r| r.banned) {
            return Some(false);
        }
        self.level_access(product)
    }

    /// The global technology cap and effective product level apply to
    /// forecasts for every seat. A level check alone cannot grant access.
    pub(crate) fn level_access(&self, product: &str) -> Option<bool> {
        let level = self
            .tech
            .rows
            .get(product)
            .and_then(|r| r.level)
            .or_else(|| self.modes.get(&self.tech.mode)?.get(product)?.level)
            .or_else(|| self.entries.get(product).map(|e| e.access.level));
        level.map(|l| (0..=self.tech.cap.unwrap_or(10)).contains(&l))
    }

    pub(super) fn requirements<'a>(&'a self, k: &str, e: &'a Entry) -> &'a [String] {
        self.tech
            .rows
            .get(k)
            .and_then(|p| p.needs.as_deref())
            .or_else(|| self.modes.get(&self.tech.mode)?.get(k)?.needs.as_deref())
            .unwrap_or(&e.required)
    }

    pub(super) fn recipe(&self, k: &str, country: &str, superweapons: bool) -> Option<Recipe<'_>> {
        let entry = self.entries.get(k)?;
        if !self.permitted(k)
            || !entry.access.allows(country)
            || !superweapons && crate::strategic::SUPER.contains(&k)
        {
            return None;
        }
        let lane = match self.registered.get(k).copied()? {
            "BuildingTypes" => "building",
            "InfantryTypes" => "infantry",
            "AircraftTypes" => "aircraft",
            "VehicleTypes" if entry.levels[0].naval => "naval",
            "VehicleTypes" => "vehicle",
            _ => return None,
        };
        let public = self.tech.rows.get(k);
        Some(Recipe {
            entry,
            needs: self.requirements(k, entry),
            lane,
            lanes: public.and_then(|r| r.lanes.as_deref()),
            limit: public.and_then(|p| p.limit).unwrap_or(entry.access.limit),
            unknown: public.is_some_and(|p| p.unknown),
        })
    }

    /// Time for a single construction yard to supply an unopposed opening,
    /// then for one factory to finish its first product. The short provider
    /// list is in dependency order, beginning with the existing yard.
    /// Resolve each prerequisite once across the whole branch. No income,
    /// movement or placement delay is assumed. A missing rule is not a bid.
    pub(crate) fn opening_time(
        &self,
        country: &str,
        providers: &[&str],
        product: &str,
    ) -> Option<u32> {
        if !(2..=16).contains(&providers.len()) || self.kind(providers[0]) != Kind::ConYard {
            return None;
        }
        let end = self.recipe(product, country, false)?;
        let mut frames = 0u32;
        let mut selected = 0u32;
        for i in (1..=providers.len()).rev() {
            let code = if i == providers.len() {
                product
            } else if selected & (1 << i) != 0 {
                providers[i]
            } else {
                continue;
            };
            let row = self.recipe(code, country, false)?;
            if row.unknown || row.limit <= 0 || i < providers.len() && row.lane != "building" {
                return None;
            }
            let stats = row.entry.levels[0];
            frames = frames.checked_add(self.duration(stats, 1)? as u32)?;
            for term in row.needs {
                let at = providers[..i].iter().position(|p| {
                    self.groups.meets(term, p)
                        && (*p == providers[0]
                            || self.permitted(p)
                                && self
                                    .entries
                                    .get(*p)
                                    .is_some_and(|e| e.access.allows(country)))
                })?;
                selected |= 1 << at;
            }
        }
        // A ship, for example, cannot be trained without a dock even if
        // the public prerequisite list only specified its technology.
        providers
            .iter()
            .enumerate()
            .any(|(i, p)| (i == 0 || selected & (1 << i) != 0) && self.supplies(&end, p))
            .then_some(frames)
    }

    // Reverse every currently satisfiable recipe once per owner. A missing
    // upstream node cannot take away an already built downstream producer.
    pub fn losses(
        &self,
        site: &Industry,
        country: &str,
        superweapons: bool,
        mut emit: impl FnMut(&str, &str, &str, u32),
    ) {
        let mut providers = BTreeMap::<String, Option<&str>>::new();
        for (&code, &count) in &site.owned {
            let mut register = |token: &str| {
                providers
                    .entry(token.to_owned())
                    .and_modify(|p| *p = None)
                    .or_insert((count == 1).then_some(code));
            };
            register(code);
            for key in ["POWER", "BARRACKS", "FACTORY", "TECH", "PROC", "RADAR"] {
                if self.groups.meets(key, code) && key != code {
                    register(key)
                }
            }
            if let Some(producer) = self.entries.get(code) {
                let lane = producer.levels[0].factory;
                if !lane.is_empty() {
                    register(lane)
                }
            }
        }
        let mut next = Vec::new();
        let mut available = BTreeMap::new();
        for code in &self.products {
            let k = code.as_str();
            let Some(r) = self.recipe(k, country, superweapons) else {
                continue;
            };
            if r.limit > 0 && site.count(k) >= r.limit as usize {
                continue;
            }
            let lane = r.lane;
            let mut unique = BTreeSet::new();
            if let Some(rows) = r.lanes {
                let mut active = rows.iter().filter_map(|l| providers.get(l.as_str()));
                let Some(first) = active.next() else { continue };
                if active.next().is_none()
                    && let Some(p) = *first
                {
                    unique.insert(p);
                }
            } else {
                let Some(provider) = providers.get(lane) else {
                    continue;
                };
                if let Some(p) = *provider {
                    unique.insert(p);
                }
            }
            let mut missing = Vec::new();
            let mut gates = BTreeSet::new();
            for term in r.needs {
                match providers.get(term.as_str()) {
                    None => missing.push(term.as_str()),
                    Some(Some(p)) => {
                        gates.insert(*p);
                    }
                    Some(None) => (),
                }
            }
            // Override bypasses the prerequisites, never the production lane.
            let mut overrides = r
                .entry
                .access
                .alternatives
                .iter()
                .filter_map(|p| providers.get(p.as_str()));
            if let Some(override_site) = overrides.next() {
                if overrides.next().is_none()
                    && let Some(p) = *override_site
                    && (!missing.is_empty() || gates.contains(p))
                {
                    unique.insert(p);
                }
                missing.clear();
            } else {
                unique.extend(gates);
            }
            if !missing.is_empty() {
                if providers.contains_key("building") {
                    next.push((k, unique, missing));
                }
                continue;
            }
            for &provider in &unique {
                emit(provider, k, provider, 0);
            }
            if lane == "building" && site.count(k) == 0 {
                available.insert(k, unique);
            }
        }
        // Walk outward from currently buildable structures. Intersect the
        // dependencies of interchangeable suppliers at the same depth.
        // Count potential follow-ups at a discount, never as live production.
        for depth in 1..=8 {
            if next.is_empty() || available.is_empty() {
                break;
            }
            let mut unlocked = BTreeMap::new();
            next.retain(|(product, direct, missing)| {
                let mut chain = BTreeMap::new();
                for &term in missing {
                    if let Some(deps) = available.get(term) {
                        for &p in deps {
                            chain.insert(p, term);
                        }
                    } else if self.groups.is_group(term) {
                        let mut alternatives = available
                            .iter()
                            .filter(|(code, _)| self.groups.meets(term, code));
                        let Some((&first, deps)) = alternatives.next() else {
                            return true;
                        };
                        let mut shared = deps.clone();
                        for (_, other) in alternatives {
                            shared.retain(|p| other.contains(p));
                        }
                        for p in shared {
                            chain.insert(p, first);
                        }
                    } else {
                        return true;
                    }
                }
                for &p in direct {
                    chain.entry(p).or_insert(p);
                }
                for (&p, &via) in &chain {
                    emit(p, product, via, depth);
                }
                if self.registered[*product] == "BuildingTypes" && site.count(product) == 0 {
                    unlocked.insert(*product, chain.into_keys().collect());
                }
                false
            });
            if unlocked.is_empty() {
                break;
            }
            available.extend(unlocked);
        }
    }
}

#[derive(Default)]
pub(crate) struct Industry<'a> {
    pub owned: BTreeMap<&'a str, usize>,
}
impl<'a> Industry<'a> {
    pub fn add(&mut self, k: &'a str) {
        *self.owned.entry(k).or_default() += 1
    }
    pub fn count(&self, k: &str) -> usize {
        self.owned.get(k).copied().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests::compile;
    use serde_json::json;
    const DATA: &str = "[BuildingTypes]\n1=F\n2=A\n3=B\n[VehicleTypes]\n1=U\n[F]\nFactory=UnitType\n[A]\nCost=500\n[B]\nCost=500\n[U]\nPrerequisite=F,A\nPrerequisiteOverride=B\nRequiredHouses=French\nBuildLimit=1\nTechLevel=6\nCost=500";

    #[test]
    fn only_reachable_providers_count_once_and_the_factory_must_match() {
        let mut b = compile(
            "[General]\nPrerequisiteTech=L\nPrerequisitePower=P\n[BuildingTypes]\n10=Y\n11=P\n12=D\n13=L\n14=R\n[VehicleTypes]\n15=BOAT\n[Y]\nConstructionYard=yes\nTechLevel=-1\nFactory=BuildingType\n[P]\nCost=800\nPrerequisite=Y\n[D]\nCost=1000\nFactory=UnitType\nNaval=yes\nPrerequisite=POWER,Y\n[L]\nCost=2000\nPrerequisite=P,D,Y\n[R]\nTechLevel=11\n[BOAT]\nCost=1800\nTechLevel=6\nNaval=yes\nRequiredHouses=French\nPrerequisite=D,TECH",
        );
        let chain = ["Y", "P", "R", "D", "L"];
        let time = |c| b.duration(b.get(c, "", 0, None), 1).unwrap() as u32;
        let base = time("P") + time("D") + time("BOAT");
        assert_eq!(
            b.opening_time("French", &chain, "BOAT"),
            Some(base + time("L"))
        );
        assert_eq!(b.opening_time("British", &chain, "BOAT"), None);
        assert_eq!(b.opening_time("French", &["Y", "D", "L"], "BOAT"), None);
        b.tech.insert("L", &json!({"techLevel":11})).unwrap();
        assert_eq!(b.opening_time("French", &chain, "BOAT"), None);
        b.tech
            .insert("BOAT", &json!({"prerequisites":["D"]}))
            .unwrap();
        assert_eq!(b.opening_time("French", &chain, "BOAT"), Some(base));
        b.tech
            .insert(
                "BOAT",
                &json!({"prerequisites":["D"],"factories":["vehicle"]}),
            )
            .unwrap();
        assert_eq!(b.opening_time("French", &chain, "BOAT"), None);
    }

    fn lost(book: &Book, buildings: &[&str], seat: &str) -> Vec<String> {
        let mut stock = Industry::default();
        for &code in buildings {
            stock.add(code);
        }
        let mut result = Vec::new();
        book.losses(&stock, seat, false, |p, k, _, depth| {
            if k == "U" && depth == 0 {
                result.push(p.to_owned());
            }
        });
        result
    }
    #[test]
    fn override_preserves_lane_and_respects_country_and_limit() {
        let b = compile(DATA);
        for (stock, seat, expected) in [
            (&["F", "A"][..], "French", vec!["A", "F"]),
            (&["F", "A"], "British", vec![]),
            (&["F", "A", "B"], "French", vec!["F"]),
            (&["F", "B"], "French", vec!["B", "F"]),
            (&["A", "B"], "French", vec![]),
            (&["F", "A", "U"], "French", vec![]),
        ] {
            assert_eq!(lost(&b, stock, seat), expected, "{stock:?} {seat}");
        }
    }
    #[test]
    fn only_the_current_stock_mode_uses_its_layer_and_public_values_win() {
        let mut b = compile(DATA);
        b.modes.entry("navalwar".into()).or_default().insert(
            "U".into(),
            Change {
                level: Some(11),
                ..Default::default()
            },
        );
        for (domain, mode, allowed) in [
            ("yr", "navalwar", false),
            ("custom", "navalwar", true),
            ("yr", "battle", true),
            ("yr", "navalwar", false),
        ] {
            b.tech
                .options(
                    &json!({"mode":{"domain":domain,"id":mode},"currentOptions":{"techLevel":10}}),
                )
                .unwrap();
            assert_eq!(b.permitted("U"), allowed, "{domain} {mode}");
        }
        b.tech
            .insert("U", &json!({"access":"allowed","techLevel":4}))
            .unwrap();
        assert!(b.permitted("U"));
    }
}
