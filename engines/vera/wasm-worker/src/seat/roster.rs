use super::*;
use crate::model::BotPlayer;

#[derive(Default)]
pub(super) struct Roster {
    // Numbering depends only on the public roster. Never expose engine house indices.
    ids: BTreeMap<String, i64>,
    pub players: BTreeMap<i64, BotPlayer>,
    pub countries: BTreeMap<String, i32>,
    serial: i64,
    country_serial: i32,
}

impl Roster {
    pub fn project(&mut self, v: &BotView) {
        self.players.clear();
        if v.match_info
            .as_ref()
            .is_some_and(|m| m.base_revision.is_none())
        {
            self.ids.clear();
            self.countries.clear();
        }
        for p in v.players.iter().flatten() {
            let handle = if p.own {
                REF_HOUSE
            } else {
                *self.ids.entry(p.name.clone()).or_insert_with(|| {
                    self.serial += 1;
                    REF_HOUSE | self.serial
                })
            };
            if let Some(code) = &p.country {
                self.countries.entry(code.clone()).or_insert_with(|| {
                    self.country_serial += 1;
                    self.country_serial
                });
            }
            self.players.insert(handle, p.clone());
        }
    }

    pub fn owner(&self, unit: &BotUnit) -> Option<i64> {
        let id = *self.ids.get(unit.owner.as_ref()?)?;
        self.players.contains_key(&id).then_some(id)
    }

    pub fn read(&self, handle: i64, prop: i32) -> (i64, Status) {
        if handle == REF_HOUSE && prop == PROP_INDEX {
            return (0, Ok);
        }
        let Some(p) = self.players.get(&handle) else {
            return (
                0,
                if handle == REF_HOUSE {
                    Unsupported
                } else {
                    Gone
                },
            );
        };
        let value = match prop {
            PROP_INDEX => handle & !REF_HOUSE,
            PROP_IS_HUMAN => i64::from(p.human),
            PROP_IS_DEFEATED => i64::from(p.defeated),
            PROP_COUNTRY => match p.country.as_ref().and_then(|c| self.countries.get(c)) {
                Some(&id) => REF_COUNTRY_TYPE | i64::from(id),
                None => return (0, NotFound),
            },
            _ => return (0, Unsupported),
        };
        (value, Ok)
    }

    pub fn find(&self, q: &Query, cap: usize) -> HostResult<(FindPage, Status)> {
        let mut page = FindPage::default();
        if q.type_ref != 0
            || q.owner != 0
            || q.area != Area::Map
            || q.clauses.iter().any(|c| {
                !matches!(
                    c.subject,
                    ClauseSubject::Property(
                        PROP_INDEX | PROP_COUNTRY | PROP_IS_HUMAN | PROP_IS_DEFEATED
                    )
                )
            })
        {
            return Result::Ok((page, Unsupported));
        }
        for handle in std::iter::once(REF_HOUSE)
            .chain(self.players.keys().copied().filter(|&h| h != REF_HOUSE))
        {
            let index = handle & !REF_HOUSE;
            if index < q.after {
                continue;
            }
            if page.found.len() >= cap || !page.examine(index, q) {
                break;
            }
            if q.clauses.iter().all(|c| {
                let ClauseSubject::Property(prop) = c.subject else {
                    return false;
                };
                let (value, status) = self.read(handle, prop);
                status == Ok && c.op.holds(value, c.value)
            }) {
                page.found.push((index, handle));
            }
        }
        Result::Ok((page, Ok))
    }
}
