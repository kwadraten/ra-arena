use super::*;

pub(super) struct Grant {
    pub code: String,
    pub target: Option<String>,
    ready: Option<bool>,
    remaining: Option<i32>,
}

impl Grant {
    pub fn read(&self, handle: i64, prop: i32) -> (i64, Status) {
        match prop {
            PROP_TYPE => (REF_SUPER_TYPE | (handle & 65535), Ok),
            PROP_OWNER => (REF_HOUSE, Ok),
            PROP_READY => self
                .ready
                .map_or((0, Unsupported), |ready| (i64::from(ready), Ok)),
            // A remaining timer is not the full recharge duration. Do not
            // extrapolate a percentage from the first frame observed.
            PROP_CHARGE_PERCENT if self.ready == Some(true) => (100, Ok),
            _ => (0, Unsupported),
        }
    }
}

impl Seat {
    pub(super) fn project_supers(&mut self, view: &BotView) -> anyhow::Result<()> {
        self.grants.clear();
        let mut by_code = BTreeMap::new();
        for timer in view.superweapon_timers.iter().flatten() {
            by_code.insert(
                timer.type_.clone(),
                Grant {
                    code: timer.type_.clone(),
                    target: None,
                    ready: match timer.state.as_str() {
                        "ready" => Some(true),
                        "charging" => Some(false),
                        _ => None,
                    },
                    remaining: Some(timer.frames_remaining),
                },
            );
        }
        for offer in view.superweapons.iter().flatten() {
            let g = by_code.entry(offer.type_.clone()).or_insert_with(|| Grant {
                code: offer.type_.clone(),
                target: None,
                ready: Some(true),
                remaining: None,
            });
            g.target = Some(offer.target.clone());
        }
        for (code, grant) in by_code {
            let id = *self.super_ids.entry(code).or_insert_with(|| {
                self.super_serial += 1;
                self.super_serial
            });
            anyhow::ensure!(id <= 65535, "exhausted superweapon references");
            self.grants.insert(REF_SUPER | i64::from(id), grant);
        }
        Result::Ok(())
    }

    pub(super) fn super_string(&self, slot: i32) -> Option<String> {
        let offset = slot - SUPER_BASE;
        let id = offset / SUPER_STRIDE;
        let grant = self.grants.get(&(REF_SUPER | i64::from(id)))?;
        let value = match offset % SUPER_STRIDE {
            0 => match grant.target.as_deref() {
                Some("cell") => 1,
                Some("none") => 2,
                _ => 0,
            },
            1 => grant.remaining?,
            _ => return None,
        };
        Some(format!("ra-arena/super-v1/{value}"))
    }

    pub(super) fn find_supers(&self, q: &Query, cap: usize) -> HostResult<(FindPage, Status)> {
        let mut page = FindPage::default();
        if q.area != Area::Map
            || q.clauses.iter().any(|c| {
                !matches!(
                    c.subject,
                    ClauseSubject::Property(
                        PROP_TYPE | PROP_OWNER | PROP_READY | PROP_CHARGE_PERCENT
                    )
                )
            })
        {
            return Result::Ok((page, Unsupported));
        }
        if q.type_ref != 0 && q.type_ref >> 16 != REF_SUPER_TYPE >> 16 {
            return Result::Ok((page, Refused));
        }
        'supers: for (&handle, grant) in &self.grants {
            let key = handle & 65535;
            if key < q.after || (q.type_ref != 0 && q.type_ref != (REF_SUPER_TYPE | key)) {
                continue;
            }
            if page.found.len() >= cap || !page.examine(key, q) {
                break;
            }
            for clause in &q.clauses {
                let ClauseSubject::Property(prop) = clause.subject else {
                    unreachable!()
                };
                let (value, status) = grant.read(handle, prop);
                if status != Ok {
                    return Result::Ok((FindPage::default(), Unsupported));
                }
                if !clause.op.holds(value, clause.value) {
                    continue 'supers;
                }
            }
            page.found.push((key, handle));
        }
        Result::Ok((page, Ok))
    }
}
