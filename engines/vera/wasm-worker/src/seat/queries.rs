use super::*;

pub(super) fn valid_area(area: Area, cells: bool) -> bool {
    match area {
        Area::Map => true,
        Area::Rect {
            cell,
            width,
            height,
        } => width >= 0 && height >= 0 && cell >> 32 == REF_CELL >> 32,
        // Object locations in BotView have cell precision only. Never guess
        // the sub-cell positions that the native circle predicate needs.
        Area::Circle { cell, radius } => cells && radius >= 0 && cell >> 32 == REF_CELL >> 32,
    }
}

pub(super) fn contains(area: Area, x: i32, y: i32) -> bool {
    let origin = match area {
        Area::Map => return true,
        Area::Rect { cell, .. } | Area::Circle { cell, .. } => cell,
    };
    let dx = i64::from(x) - ((origin >> 16) & 65535);
    let dy = i64::from(y) - (origin & 65535);
    match area {
        Area::Rect { width, height, .. } => {
            (0..i64::from(width)).contains(&dx) && (0..i64::from(height)).contains(&dy)
        }
        Area::Circle { radius, .. } => (dx * dx + dy * dy) * 65536 <= i64::from(radius).pow(2),
        Area::Map => true,
    }
}

impl Seat {
    pub(super) fn find_types(&self, q: &Query, cap: usize) -> HostResult<(FindPage, Status)> {
        let mut page = FindPage::default();
        if q.area != Area::Map
            || q.owner != 0
            || q.type_ref >> 32 != REF_TYPE >> 32
            || q.clauses.iter().any(|c| {
                !matches!(
                    c.subject,
                    ClauseSubject::Property(PROP_NAME | PROP_POWER | PROP_COST | PROP_TECH_LEVEL)
                ) && !(q.viewpoint == REF_HOUSE
                    && matches!(c.subject, ClauseSubject::Property(PROP_PRODUCTION_QUEUED)))
            })
        {
            return Result::Ok((page, Unsupported));
        }
        let all = q.type_ref == REF_TYPE | i64::from(u32::MAX);
        'types: for (&handle, code) in &self.type_names {
            let key = handle & 0xffff_ffff;
            if key < q.after || (!all && q.type_ref != handle) {
                continue;
            }
            if page.found.len() >= cap || !page.examine(key, q) {
                break;
            }
            for clause in &q.clauses {
                let ClauseSubject::Property(prop) = clause.subject else {
                    unreachable!()
                };
                let (value, status) = if prop == PROP_PRODUCTION_QUEUED {
                    let count = self
                        .snapshot
                        .as_ref()
                        .unwrap()
                        .production
                        .iter()
                        .filter(|row| row.type_ == *code)
                        .map(|row| i64::from(row.queued) + i64::from(row.state != "queued"))
                        .sum();
                    (count, Ok)
                } else {
                    self.read(handle, prop)
                };
                if status != Ok {
                    return Result::Ok((FindPage::default(), Unsupported));
                }
                if !clause.op.holds(value, clause.value) {
                    continue 'types;
                }
            }
            page.found.push((key, handle));
        }
        Result::Ok((page, Ok))
    }
}
