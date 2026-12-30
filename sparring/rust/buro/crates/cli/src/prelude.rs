//! For local interventions only. All commands must be current offers from
//! the arena. Stop at the exact handoff frame and cold-start all Buro memory.
//! No extra process, engine state, communication or runtime hooks.
use crate::{
    execute::{self, Intent},
    world::*,
};
use std::{collections::VecDeque, io};
pub struct Prelude {
    handoff: u32,
    times: VecDeque<(u32, String, Option<String>)>,
}
fn frame(s: &str) -> io::Result<u32> {
    s.parse::<u32>()
        .ok()
        .filter(|&f| f <= 65536 && f % 16 == 0)
        .ok_or_else(|| bad("invalid fixture frame"))
}
impl Prelude {
    pub fn parse(s: &str) -> io::Result<Self> {
        if s.len() > 2048 || !s.is_ascii() {
            return Err(bad("fixture size"));
        }
        let mut fields = s.split(',');
        let handoff = frame(fields.next().unwrap_or(""))?;
        let mut times = VecDeque::new();
        let mut last = None;
        for command in fields {
            let mut parts = command.split(':');
            let at = frame(parts.next().unwrap_or(""))?;
            let kind = parts.next().unwrap_or("");
            let unit = parts.next();
            if !matches!(
                kind,
                "harvest" | "sell" | "produce" | "deploy" | "place" | "hold" | "cancel" | "resume"
            ) || unit.is_some_and(|v| !valid(v))
                || parts.next().is_some()
                || at >= handoff
                || last.is_some_and(|n| n >= at)
                || times.len() >= 32
            {
                return Err(bad("invalid fixture command"));
            }
            last = Some(at);
            times.push_back((at, kind.to_owned(), unit.map(str::to_owned)));
        }
        if times.is_empty() {
            return Err(bad("empty fixture"));
        }
        Ok(Self { handoff, times })
    }
    pub fn step(&mut self, w: &World) -> io::Result<Option<Vec<String>>> {
        let v = w.view;
        if w.frame > self.handoff || self.times.front().is_some_and(|c| c.0 < w.frame) {
            return Err(bad("fixture missed frame"));
        }
        if w.frame == self.handoff {
            return Ok(None);
        }
        let Some((_, kind, code)) = self.times.front().filter(|c| c.0 == w.frame) else {
            return Ok(Some(vec![]));
        };
        let valid = list(v, "actions")
            .iter()
            .find(|a| {
                if a["kind"] != *kind {
                    return false;
                }
                code.as_deref().is_none_or(|code| {
                    let unit = text(a, "unit");
                    if unit.is_empty() {
                        text(a, "type") == code
                    } else {
                        w.units
                            .iter()
                            .chain(w.bases.iter())
                            .any(|o| o.id == unit && o.code == code)
                    }
                })
            })
            .ok_or_else(|| bad("missing fixture offer"))?;
        let orders = execute::resolve(w, vec![(1, Intent::Offered(valid))]);
        if orders.len() != 1 {
            return Err(bad("unresolved fixture offer"));
        }
        self.times.pop_front();
        Ok(Some(orders))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fixture_requires_live_offers_and_hands_off_before_decision() {
        let mut p = Prelude::parse("48,0:sell:F,32:produce:G").unwrap();
        let mut v = json!({"frame":0,"tick":0,"rally":[8,7],"buildings":[{"type":"F","id":"x","x":8,"y":8}],"units":[],
            "actions":[{"id":"a","kind":"sell","unit":"x"}],"production":[],"terrain":[],"neutralBuildings":[],"enemies":[]});
        assert_eq!(p.step(&World::read(&v).unwrap()).unwrap().unwrap(), ["a"]);
        v["frame"] = 16.into();
        assert_eq!(p.step(&World::read(&v).unwrap()).unwrap(), Some(vec![]));
        v["frame"] = 32.into();
        assert!(p.step(&World::read(&v).unwrap()).is_err());
        v["actions"] = json!([{"id":"z","kind":"produce","type":"G","category":"building"}]);
        assert_eq!(p.step(&World::read(&v).unwrap()).unwrap().unwrap(), ["z"]);
        v["frame"] = 48.into();
        assert!(p.step(&World::read(&v).unwrap()).unwrap().is_none());
    }
    #[test]
    fn misses_and_unknown_instructions_abort() {
        for s in [
            "0",
            "1,0:deploy",
            "16,16:deploy",
            "48,0:deploy,0:hold",
            "16,0:arbitrary",
            "16,0:deploy:X:target",
        ] {
            assert!(Prelude::parse(s).is_err());
        }
        let mut p = Prelude::parse("32,0:deploy").unwrap();
        let v = json!({"frame":16,"tick":1,"rally":[1,1],"buildings":[],"units":[],"actions":[],"production":[],"terrain":[],"neutralBuildings":[],"enemies":[]});
        assert!(p.step(&World::read(&v).unwrap()).is_err());
    }
}
