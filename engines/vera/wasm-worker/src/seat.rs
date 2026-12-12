use crate::{
    abi::*,
    model::{BotUnit, BotView},
};
use Status::*;
use std::collections::BTreeMap;
use vera20k_wasm_ext::{
    ActionParams, Area, ClauseSubject, FindPage, Invalid, Order, Query, SimHost, Status,
};

#[derive(Default)]
pub struct Seat {
    snapshot: Option<BotView>,
    objects: BTreeMap<i64, (bool, BotUnit)>,
    types: BTreeMap<String, i64>,
    serial: i64,
    rng: u64,
    pub pending: Vec<String>,
    pub refused: bool,
}

fn cell(x: i32, y: i32) -> i64 {
    REF_CELL | ((x as i64) << 16) | y as i64
}

impl Seat {
    pub fn observe(&mut self, view: BotView) {
        self.pending.clear();
        self.refused = false;
        let previous = std::mem::take(&mut self.objects)
            .into_iter()
            .map(|(handle, (own, u))| ((own, u.id, u.owner), handle))
            .collect::<BTreeMap<_, _>>();
        for (own, units) in [
            (true, view.units.as_slice()),
            (true, &view.buildings),
            (false, &view.enemies),
            (false, &view.neutral_buildings),
            (false, view.allies.as_deref().unwrap_or_default()),
        ] {
            for unit in units {
                let id = previous
                    .get(&(own, unit.id.clone(), unit.owner.clone()))
                    .copied()
                    .unwrap_or_else(|| {
                        self.serial += 1;
                        self.serial
                    });
                self.objects.insert(id, (own, unit.clone()));
            }
        }
        for name in self
            .objects
            .values()
            .filter_map(|(_, u)| u.type_.as_ref())
            .chain(view.actions.iter().filter_map(|a| a.type_.as_ref()))
        {
            let next = REF_TYPE + self.types.len() as i64 + 1;
            self.types.entry(name.clone()).or_insert(next);
        }
        self.snapshot = Some(view);
    }

    fn read(&self, r: i64, p: i32) -> (i64, Status) {
        let v = self.snapshot.as_ref().unwrap();
        let unsupported = (0, Unsupported);
        if r == REF_GLOBAL {
            return match p {
                PROP_SEAT_HOUSE => (REF_HOUSE, Ok),
                PROP_FRAME => (v.frame as i64, Ok),
                _ => unsupported,
            };
        }
        if r == REF_HOUSE {
            if p == PROP_IS_DEFEATED {
                return v
                    .players
                    .iter()
                    .flatten()
                    .find(|h| h.own)
                    .map_or(unsupported, |h| (h.defeated as i64, Ok));
            }
            let Some(e) = &v.economy else {
                return unsupported;
            };
            return match p {
                PROP_MONEY => (e.credits as i64, Ok),
                PROP_POWER_OUTPUT => (e.power_output as i64, Ok),
                PROP_POWER_DRAIN => (e.power_drain as i64, Ok),
                _ => unsupported,
            };
        }
        let Some((own, obj)) = self.objects.get(&r) else {
            return (0, Gone);
        };
        let value = match p {
            PROP_OWNER if *own => REF_HOUSE,
            PROP_CELL => cell(obj.x, obj.y),
            PROP_TYPE => match obj.type_.as_ref().and_then(|s| self.types.get(s)) {
                Some(&ty) => ty,
                None => return unsupported,
            },
            PROP_CATEGORY => match obj.category.as_deref() {
                Some("building") => CATEGORY_STRUCTURE,
                Some("vehicle" | "naval") => CATEGORY_UNIT,
                Some("aircraft") => CATEGORY_AIRCRAFT,
                Some("infantry") => CATEGORY_INFANTRY,
                _ => return unsupported,
            },
            _ => return unsupported,
        };
        (value, Ok)
    }

    fn translate(&self, house: i64, order: &Order) -> Option<Vec<String>> {
        let view = self.snapshot.as_ref()?;
        if house != REF_HOUSE || self.refused {
            return None;
        }
        let n = order.units.len().max(1);
        if self.pending.len() + n > view.max_orders_per_step.clamp(0, 128) as usize {
            return None;
        }
        let target = order.target;
        let is_cell =
            |x: Option<i32>, y: Option<i32>| x.zip(y).is_some_and(|(x, y)| cell(x, y) == target);
        let mut ids = Vec::new();
        if matches!(order.kind, CMD_QUEUE_PRODUCTION | CMD_PLACE_READY_BUILDING) {
            if !order.units.is_empty() {
                return None;
            }
            let a = view.actions.iter().find(|a| {
                a.type_.as_ref().and_then(|s| self.types.get(s)) == Some(&order.value)
                    && if order.kind == CMD_QUEUE_PRODUCTION {
                        a.kind == "produce" && target == 0
                    } else {
                        a.kind == "place" && is_cell(a.x, a.y)
                    }
            })?;
            return Some(vec![a.id.clone()]);
        }
        if order.units.is_empty() || order.value != 0 {
            return None;
        }
        for unit in &order.units {
            let (true, obj) = self.objects.get(unit)? else {
                return None;
            };
            let kind = match order.kind {
                CMD_DEPLOY_MCV if target == 0 => "deploy",
                CMD_MOVE => "move",
                CMD_ATTACK_MOVE => "attack_move",
                CMD_ATTACK => "attack",
                CMD_STOP if target == 0 => "stop",
                _ => return None,
            };
            let candidate = view.actions.iter().find(|a| {
                a.unit.as_ref() == Some(&obj.id)
                    && a.kind == kind
                    && match order.kind {
                        CMD_ATTACK => self
                            .objects
                            .get(&target)
                            .is_some_and(|(own, o)| !*own && a.target.as_ref() == Some(&o.id)),
                        CMD_MOVE | CMD_ATTACK_MOVE => is_cell(a.x, a.y),
                        _ => true,
                    }
            });
            let id = if let Some(a) = candidate {
                a.id.clone()
            } else {
                if !obj.capabilities.as_ref()?.iter().any(|s| s == kind) {
                    return None;
                }
                let prefix = format!("r:{}:{kind}:{}", view.tick, obj.id);
                match order.kind {
                    CMD_STOP => prefix,
                    CMD_MOVE | CMD_ATTACK_MOVE if target >> 32 == REF_CELL >> 32 => {
                        let x = (target >> 16) & 65535;
                        let y = target & 65535;
                        if x > 511 || y > 511 {
                            return None;
                        }
                        format!("{prefix}:{x}:{y}")
                    }
                    _ => return None,
                }
            };
            if self.pending.contains(&id) || ids.contains(&id) {
                return None;
            }
            ids.push(id)
        }
        Some(ids)
    }
}

type HostResult<T> = Result<T, Invalid>;
impl SimHost for Seat {
    fn frame(&mut self) -> i32 {
        self.snapshot.as_ref().unwrap().frame
    }
    fn random(&mut self, lo: i32, hi: i32) -> i32 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (lo as i64 + (self.rng % (hi as i64 - lo as i64 + 1) as u64) as i64) as i32
    }
    fn log(&mut self, _: &str) {}
    fn has_kind(&mut self, _: i32, _: i32) -> bool {
        false
    }
    fn lookup(&mut self, _: i32, _: &str) -> HostResult<(i32, Status)> {
        Result::Ok((0, Unsupported))
    }
    fn name_of(&mut self, _: i32, _: i32) -> HostResult<(String, Status)> {
        Result::Ok((String::new(), Unsupported))
    }
    fn get(&mut self, r: i64, p: i32) -> HostResult<(i64, Status)> {
        Result::Ok(self.read(r, p))
    }
    fn set(&mut self, _: i64, _: i32, _: i64) -> HostResult<Status> {
        Result::Ok(Unsupported)
    }
    fn var_get(&mut self, _: i64, _: i32) -> HostResult<(i64, Status)> {
        Result::Ok((0, Unsupported))
    }
    fn var_set(&mut self, _: i64, _: i32, _: i64) -> HostResult<Status> {
        Result::Ok(Unsupported)
    }
    fn action(&mut self, _: i32, _: i64, _: &ActionParams, _: &str) -> HostResult<(i64, Status)> {
        Result::Ok((0, Unsupported))
    }
    fn find(&mut self, q: &Query, cap: usize) -> HostResult<(FindPage, Status)> {
        let mut page = FindPage::default();
        if !matches!(q.viewpoint, 0 | REF_HOUSE) || !matches!(q.owner, 0 | REF_HOUSE) {
            return Result::Ok((page, Refused));
        }
        if !matches!(q.area, Area::Map)
            || q.clauses
                .iter()
                .any(|c| !matches!(c.subject, ClauseSubject::Property(_)))
        {
            return Result::Ok((page, Unsupported));
        }
        if q.scope == SCOPE_HOUSES && q.type_ref == 0 && q.owner == 0 && q.clauses.is_empty() {
            if q.after <= REF_HOUSE && page.examine(REF_HOUSE, q) {
                page.found.push((REF_HOUSE, REF_HOUSE))
            }
        } else if q.scope == SCOPE_OBJECTS {
            for (&r, (own, _)) in self.objects.range(q.after..) {
                if !page.examine(r, q) {
                    break;
                }
                if q.owner != 0 && !own
                    || q.type_ref != 0 && self.read(r, PROP_TYPE) != (q.type_ref, Ok)
                {
                    continue;
                }
                if !q.clauses.iter().all(|c| {
                    let ClauseSubject::Property(id) = c.subject else {
                        return false;
                    };
                    let (val, status) = self.read(r, id);
                    status == Ok && c.op.holds(val, c.value)
                }) {
                    continue;
                }
                page.found.push((r, r));
                if page.found.len() >= cap {
                    break;
                }
            }
        } else {
            return Result::Ok((page, Unsupported));
        }
        Result::Ok((page, Ok))
    }
    fn order(&mut self, house: i64, order: &Order) -> HostResult<Status> {
        match self.translate(house, order) {
            Some(ids) => {
                self.pending.extend(ids);
                Result::Ok(Ok)
            }
            None => {
                self.refused = true;
                self.pending.clear();
                Result::Ok(Refused)
            }
        }
    }
}
