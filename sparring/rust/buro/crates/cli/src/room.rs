//! Transactional cache of public per-seat rule revisions for explicit game modes.
use crate::{
    options::Policy,
    rules::{Book, PublicTech, Quote},
    world::*,
};
use serde_json::Value;
use std::{collections::BTreeMap, io};

#[derive(Default)]
pub struct Room {
    revision: Option<i32>,
}
fn term(v: &Value, k: &str, min: i32) -> io::Result<Option<i32>> {
    if v[k].is_null() {
        return Ok(None);
    }
    Ok(Some(
        num(v, k)
            .filter(|n| (min..=100000).contains(n))
            .ok_or_else(|| bad("matchInfo value range"))?,
    ))
}
/// The box around the cells that a house covers. They are listed as offsets
/// from the cell it is placed at, so holes and odd shapes are possible.
fn footprint(row: &Value) -> Option<(i32, i32)> {
    let cells = row["foundation"].as_array()?;
    let mut size = (0, 0);
    for pair in cells.chunks(2) {
        let (x, y) = (pair[0].as_i64()?, pair.get(1)?.as_i64()?);
        if !(0..8).contains(&x) || !(0..8).contains(&y) {
            return None;
        }
        size = (size.0.max(x as i32 + 1), size.1.max(y as i32 + 1));
    }
    (size != (0, 0)).then_some(size)
}
impl Room {
    pub fn apply(&mut self, v: &Value, frame: u32, b: &mut Book, p: &mut Policy) -> io::Result<()> {
        let rev = num(v, "revision")
            .filter(|&n| n >= 1)
            .ok_or_else(|| bad("matchInfo revision"))?;
        if num(v, "effectiveFrame") != Some(frame as i32) {
            return Err(bad("matchInfo frame"));
        }
        let mut quotes = if v["baseRevision"].is_null() {
            if self.revision.is_some_and(|r| rev <= r) {
                return Err(bad("stale match snapshot"));
            }
            BTreeMap::new()
        } else {
            if self.revision != Some(rev - 1) || num(v, "baseRevision") != Some(rev - 1) {
                return Err(bad("lost matchInfo delta"));
            }
            b.live.clone()
        };
        let options = &v["currentOptions"];
        let flag = |k: &str| options[k].as_bool().ok_or_else(|| bad("missing room flag"));
        let short = flag("shortGame")?;
        let redeploy = flag("mcvRedeploy")?;
        let superweapons = flag("superWeapons")?;
        let rows = v["typeRules"]
            .as_array()
            .ok_or_else(|| bad("missing type rules"))?;
        let mut tech = if v["baseRevision"].is_null() {
            PublicTech::default()
        } else {
            b.tech.clone()
        };
        tech.options(v)?;
        for row in rows {
            let code = text(row, "code");
            if !valid(code) || quotes.len() >= 1024 || quotes.contains_key(code) {
                return Err(bad("invalid public type"));
            }
            let q = Quote {
                price: term(row, "price", 0)?,
                frames: term(row, "buildFrames", 0)?,
                power: term(row, "power", -100000)?,
                footprint: footprint(row),
            };
            tech.insert(code, row)?;
            quotes.insert(code.to_owned(), q);
        }
        p.short_game = Some(short);
        p.redeploy = Some(redeploy);
        p.superweapons = superweapons;
        if let Some(enabled) = options["crates"].as_bool() {
            p.crates = enabled;
        }
        b.live = quotes;
        b.tech = tech;
        self.revision = Some(rev);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_foundation_gives_the_size_of_a_house() {
        let size = |v: Value| footprint(&json!({"foundation": v}));
        assert_eq!(size(json!([0, 0, 1, 0, 0, 1, 1, 1, 2, 0])), Some((3, 2)));
        assert_eq!(size(json!([])), None);
        assert_eq!(size(Value::Null), None, "an old referee sends nothing");
        assert_eq!(size(json!([0, 0, 1])), None, "half a pair");
        assert_eq!(size(json!([-1, 0])), None, "the anchor is a corner here");
        assert_eq!(size(json!([0, 0, 9, 0])), None);
    }
    #[test]
    fn missed_snapshot_can_recover_without_stale_types() {
        let mut b = Book::default();
        let mut p = Policy::default();
        let mut room = Room::default();
        let mut v = json!({"revision":1,"effectiveFrame":0,"currentOptions":{"shortGame":true,"mcvRedeploy":false,"superWeapons":true},
 "typeRules":[{"code":"HTNK","price":111,"buildFrames":120}]});
        room.apply(&v, 0, &mut b, &mut p).unwrap();
        assert_eq!(b.get("HTNK", "vehicle", 0, None).price, 111);
        assert!(p.superweapons);
        v["baseRevision"] = json!(1);
        v["revision"] = json!(2);
        v["effectiveFrame"] = json!(16);
        assert!(room.apply(&v, 16, &mut b, &mut p).is_err());
        v["typeRules"] = json!([{"code":"FV","price":222}]);
        room.apply(&v, 16, &mut b, &mut p).unwrap();
        assert_eq!(b.live.len(), 2);
        v["revision"] = json!(4);
        v["baseRevision"] = json!(3);
        v["effectiveFrame"] = json!(64);
        assert!(room.apply(&v, 64, &mut b, &mut p).is_err());
        assert_eq!(b.live.len(), 2);
        v["baseRevision"] = Value::Null;
        v["typeRules"] = json!([]);
        assert!(room.apply(&v, 16, &mut b, &mut p).is_err());
        room.apply(&v, 64, &mut b, &mut p).unwrap();
        assert!(b.live.is_empty());
    }
}
