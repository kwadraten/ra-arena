//! A seen transport is a *possible* landing. Passenger identities, manifest
//! and exit cells are not public. Only a fresh enemy plus an attack offer can
//! trigger a targeted order. The short history never stores protocol aliases.
use super::*;

#[derive(Default)]
pub(super) struct Rear {
    tracks: Vec<Track>,
    seen: Vec<(String, String, Cell)>,
    clipped: bool,
}
struct Track {
    code: String,
    owner: String,
    pos: Cell,
    asset: Cell,
    seen: u32,
}

fn high_value(t: &Turn, b: Object) -> bool {
    matches!(
        t.book.kind(b.code),
        Kind::ConYard
            | Kind::Factory
            | Kind::Lab
            | Kind::Barracks
            | Kind::Refinery
            | Kind::Superweapon
    ) || TECH.contains(&b.code)
        || t.book.profile(b).power > 0
}
pub(super) fn production(t: &Turn, b: Object) -> bool {
    matches!(
        t.book.kind(b.code),
        Kind::Factory | Kind::Barracks | Kind::Lab
    )
}
fn transport(t: &Turn, x: Target) -> bool {
    // Enemy health is floored to buckets of five. A live carrier can still
    // have health 0. Targeted responses require a current attack offer below.
    if !x.enemy || !t.book.known(x.object.code) {
        return false;
    }
    // SHAD is an airborne VehicleType in stock rules. A PDPLANE is
    // non-selectable by its owner but can be a legal enemy target.
    (crate::knowledge::contains_code(crate::knowledge::CodeSet::Paradrop, x.object.code)
        && (x.stats.aircraft || x.object.category == "aircraft"))
        || (x.stats.seats > 0
            && x.stats.size_limit >= 1
            && (x.stats.air
                || crate::knowledge::contains_code(
                    crate::knowledge::CodeSet::AirTransport,
                    x.object.code,
                )
                || x.object.category == "aircraft"))
}
pub(super) fn near_site<'a>(t: &Turn<'_, 'a>, x: Target) -> Option<(i32, Object<'a>)> {
    if !transport(t, x) {
        return None;
    }
    t.w.bases
        .iter()
        .copied()
        .filter_map(|b| {
            let gap = b.pos.d(x.center()).isqrt();
            if gap > 19 || b.hp == Some(0) || !high_value(t, b) {
                return None;
            }
            Some((alarm_value(t, b) / 2 + (20 - gap) * 480, b))
        })
        .max_by_key(|(s, b)| (*s, b.pos))
}
fn aa_range(s: Stats) -> i32 {
    [s.primary, s.secondary]
        .iter()
        .filter(|v| v.air && v.base > 0 && !v.suicide)
        .map(|a| a.range / SCALE)
        .max()
        .unwrap_or(0)
        .clamp(0, 30)
}

pub fn rear_needs(t: &Turn) -> Vec<(u8, &'static str)> {
    let w = t.w;
    if w.units.len() > 512 || w.bases.len() > 256 || t.intel.targets.len() > 256 {
        return vec![];
    }
    let mut result = Vec::new();
    let air = t
        .intel
        .targets
        .iter()
        .copied()
        .filter_map(|x| near_site(t, x))
        .max_by_key(|q| q.0);
    let specialist = t
        .intel
        .targets
        .iter()
        .copied()
        .filter_map(|x| threat(t, x).map(|(v, b)| (v, b, x)))
        .max_by_key(|q| q.0);
    if air.is_none() && specialist.is_none() {
        return result;
    }
    let affordable = |code: &'static str| {
        if !w
            .offers
            .iter()
            .any(|o| o["kind"] == "produce" && o["type"] == code)
            || list(w.view, "production").iter().any(|o| o["type"] == code)
        {
            return false;
        }
        let s = t.book.get(code, "", 0, None);
        s.cost_known
            && s.price > 0
            && w.cash
                .is_some_and(|cash| cash >= s.price.saturating_add(100))
            && (!s.powered
                || s.power >= 0
                || w.surplus.is_some_and(|v| v.saturating_add(s.power) >= 0))
    };
    if let Some((_, b)) = air {
        let covered = w
            .units
            .iter()
            .chain(&w.bases)
            .filter(|&&u| {
                let s = t.book.profile(u);
                let r = aa_range(s);
                r > 0
                    && (!s.powered || s.power >= 0 || w.surplus.is_some_and(|p| p >= 0))
                    && u.pos.d(b.pos) <= (r + 3).pow(2)
            })
            .count();
        if covered < 2
            && let Some(code) = crate::knowledge::code_set(crate::knowledge::CodeSet::RearAntiAir)
                .iter()
                .copied()
                .find(|&c| {
                    w.count(&[c]) < 4 && affordable(c) && aa_range(t.book.get(c, "", 0, None)) > 0
                })
        {
            result.push((240, code));
        }
    }
    if let Some((_, b, x)) = specialist {
        let dog_near = w.units.iter().any(|&u| {
            SCOUT.contains(&u.code) && t.book.profile(u).detector && u.pos.d(b.pos) <= 64
        });
        if !x.stats.spy
            && (!dog_near || x.stats.demolition)
            && !w.bases.iter().any(|o| {
                crate::knowledge::rear_emplacements().any(|c| c == o.code) && o.pos.d(b.pos) <= 36
            })
            && let Some(code) = crate::knowledge::rear_emplacements().find(|&c| affordable(c))
        {
            result.push((237, code));
        }
    }
    result
}

impl Rear {
    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let now = w.frame;
        self.tracks.retain(|s| {
            now.saturating_sub(s.seen) <= 96 && w.bases.iter().any(|b| s.asset == b.pos)
        });
        // Never infer a particular cargo. Only associate *visible* infantry
        // of the same owner with a recent local pass, including after sight loss.
        for x in t
            .intel
            .targets
            .iter()
            .copied()
            .filter(|x| x.enemy && x.object.category == "infantry")
        {
            if self.clipped
                || self.seen.iter().any(|(owner, code, at)| {
                    owner == text(x.object.raw, "owner")
                        && code == x.object.code
                        && at.d(x.center()) <= 16
                })
            {
                continue;
            }
            if let Some(q) = self.tracks.iter().rev().find(|q| {
                q.seen < now
                    && !q.owner.is_empty()
                    && q.owner == text(x.object.raw, "owner")
                    && q.pos.d(x.center()) <= 49
                    && q.asset.d(x.center()) <= 144
            }) {
                a.rear_alarm.get_or_insert(q.asset);
                a.events.push("rear_possible_drop");
                if x.stats.demolition || x.stats.spy || x.stats.engineer {
                    break;
                }
                // Ordinary paratroopers only merit a local reaction, never a recall order for every tank.
                let Some((id, o)) = t.ids.units.iter().find_map(|(&id, &u)| {
                    if a.occupied.contains(&id)
                        || a.riders.contains_key(&id)
                        || u.pos.d(x.center()) > 64
                        || !crate::knowledge::contains_code(
                            crate::knowledge::CodeSet::RearResponders,
                            u.code,
                        )
                        || t.book.profile(u).hit(&x.stats).damage <= 0
                    {
                        return None;
                    }
                    w.actions(u)
                        .find(|o| o["kind"] == "attack" && o["target"] == x.object.id)
                        .map(|o| (id, o))
                }) else {
                    break;
                };
                a.occupied.insert(id);
                out.push((244, Intent::Offered(o)));
                a.events.push("rear_local_response");
                break;
            }
        }
        self.seen.clear();
        self.clipped = false;
        let mut flights = t
            .intel
            .targets
            .iter()
            .copied()
            .filter_map(|x| near_site(t, x).map(|(v, b)| (v, b, x)))
            .collect::<Vec<_>>();
        if !flights.is_empty() || !self.tracks.is_empty() {
            for x in t
                .intel
                .targets
                .iter()
                .filter(|x| x.enemy && x.object.category == "infantry")
            {
                if self.seen.len() >= 64 {
                    self.clipped = true;
                    break;
                }
                self.seen.push((
                    text(x.object.raw, "owner").to_owned(),
                    x.object.code.to_owned(),
                    x.center(),
                ));
            }
        }
        flights.sort_by_key(|(v, b, _)| (Reverse(*v), b.pos));
        let mut firing = BTreeSet::new();
        for (_, b, x) in flights.into_iter().take(3) {
            let owner = text(x.object.raw, "owner");
            let pos = x.center();
            let mut latest = self.tracks.iter().filter(|s| {
                now.saturating_sub(s.seen) == 16
                    && !owner.is_empty()
                    && s.code == x.object.code
                    && owner == s.owner
                    && s.pos.d(pos) <= 64
            });
            let old = latest.next().filter(|_| latest.next().is_none());
            let gap = pos.d(b.pos);
            let closing = old.is_some_and(|q| q.pos.d(b.pos) > gap);
            if self.tracks.len() >= 24 {
                self.tracks.remove(0);
            }
            self.tracks.push(Track {
                code: x.object.code.to_owned(),
                owner: owner.to_owned(),
                pos,
                asset: b.pos,
                seen: now,
            });
            if gap > 144 && !closing {
                continue;
            }
            a.rear_alarm.get_or_insert(b.pos);
            a.events.push(if closing {
                "rear_transport_closing"
            } else {
                "rear_transport_near"
            });
            let mut defenders = w
                .units
                .iter()
                .map(|u| (false, u))
                .chain(w.bases.iter().map(|u| (true, u)))
                .filter_map(|(base, &u)| {
                    let id = (!base).then(|| t.ids.id(u));
                    if id.is_some_and(|k| a.occupied.contains(&k) || a.riders.contains_key(&k))
                        || firing.contains(u.id)
                        || u.hp == Some(0)
                        || !base && !combatant(t.book, u.code)
                    {
                        return None;
                    }
                    let s = t.book.profile(u);
                    let r = aa_range(s);
                    if s.aircraft
                        || r == 0
                        || s.powered && s.power < 0 && w.surplus.is_none_or(|v| v < 0)
                    {
                        return None;
                    }
                    let distance = u.pos.d(pos).isqrt();
                    if distance > r + if base { 1 } else { 4 }
                        || !base && distance > r && t.intel.knowledge.avoid(u.pos, pos)
                    {
                        return None;
                    }
                    let o = w
                        .actions(u)
                        .find(|o| o["kind"] == "attack" && o["target"] == x.object.id)?;
                    Some(((distance > r, !base, distance, u.id), id, o))
                })
                .collect::<Vec<_>>();
            defenders.sort_by_key(|q| q.0);
            // A third defender may assist only if already in range at a
            // threatened post. Never pull another unit across the map.
            let urgent = gap <= 49 || closing && gap <= 144;
            for ((_, _, _, unit), id, o) in defenders
                .into_iter()
                .enumerate()
                .filter(|(index, ((outside, _, _, _), _, _))| *index < 2 || urgent && !outside)
                .take(3)
                .map(|(_, response)| response)
            {
                firing.insert(unit);
                if let Some(id) = id {
                    a.occupied.insert(id);
                }
                out.push((245, Intent::Offered(o)));
                a.events.push("rear_air_intercept");
            }
        }
    }
}
