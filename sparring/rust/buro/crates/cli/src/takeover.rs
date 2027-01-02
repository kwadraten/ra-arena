//! Compare the *future* uses of a newly acquired asset. The enemy's loss
//! belongs to the capture decision and cannot be credited again to sale.
//! Only commands in the current observation can realize any valuation.
use crate::{
    combat::{Activity, Turn},
    economy::{TANK, TECH},
    execute::{Intent, Plan},
    rules::{Kind, Role, Stats},
    strategic::{output, point, price},
    world::*,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// One observation's defense lane. A tentative position can be withdrawn
/// before the economy spends the lane. Diagnostic events have no authority.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reserve {
    #[default]
    Open,
    Waiting,
    Intercept(Cell),
}
impl Reserve {
    pub(crate) fn pending(self) -> bool {
        self != Self::Open
    }
    pub(crate) fn positioned(self) -> bool {
        matches!(self, Self::Intercept(_))
    }
}

#[cfg(test)]
mod tests;

#[derive(Default)]
pub struct Manager {
    attempts: BTreeMap<Cell, (String, u32)>,
    sites: BTreeMap<Cell, Site>,
    previous: BTreeSet<Cell>,
    reserve_ready: Option<(String, u32)>,
    placing: Option<(String, Cell, u32)>,
    pub records: Vec<Value>,
}
struct Site {
    code: String,
    first: u32,
    health: Option<i32>,
    at: u32,
    net: i64,
    hits: u32,
    sell: Option<u32>,
    cooldown: u32,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Use {
    Keep,
    Produce,
    Extend,
    Sell,
}
#[derive(Clone, Copy)]
struct Placement {
    at: Cell,
    drain: i32,
}
#[derive(Clone, Copy)]
struct Offer {
    sell: Option<i32>,
    refund: Option<i32>,
    crew: i32,
    life: i32,
    train_in: Option<i32>,
    keep: i32,
    produce: Option<i32>,
    extend: Option<i32>,
}
impl Offer {
    fn best(&self) -> Use {
        let mut pick = (self.keep, Use::Keep);
        for (value, reason) in [(self.produce, Use::Produce), (self.extend, Use::Extend)] {
            if let Some(v) = value
                && v > pick.0
            {
                pick = (v, reason);
            }
        }
        if self.sell.is_some_and(|s| s > pick.0 + 65) {
            Use::Sell
        } else {
            pick.1
        }
    }
}
pub fn enabled(t: &Turn) -> bool {
    t.policy.knobs.on("captured")
}
fn unique(t: &Turn, b: Object) -> bool {
    let kind = t.book.kind(b.code);
    matches!(
        kind,
        Kind::ConYard | Kind::Barracks | Kind::Factory | Kind::Refinery
    ) && t.w.count_codes(t.book.codes_of_kind(kind)) <= 1
}

// An owned oil derrick, an unfinished item in a production queue or a
// merely suspected survivor is not a reliable short-game fallback.
fn can_sell(t: &Turn, b: Object, s: Stats, placement: Option<Placement>) -> bool {
    // A sale and a placement use independent command channels. Neither has
    // changed the public power balance when we price the other.
    let drain = placement.map_or(0, |p| p.drain);
    if s.unsellable
        || unique(t, b)
        || s.power > 0
            && t.w
                .surplus
                .is_none_or(|x| x.saturating_sub(drain) < output(s, b))
    {
        return false;
    }
    let home = t.w.bases.iter().any(|&o| {
        o.id != b.id
            && matches!(
                t.book.kind(o.code),
                Kind::ConYard | Kind::Barracks | Kind::Factory | Kind::Power
            )
            && t.book.profile(o).critical
            && o.hp.unwrap_or(0) > 15
    });
    home && t.w.actions(b).any(|x| x["kind"] == "sell")
}

fn crew(t: &Turn, s: Stats, refund: i32) -> (i32, i32) {
    if !s.crewed || refund <= 0 {
        return (0, 0);
    }
    let Some(faction) = t.intel.directive.country.faction() else {
        return (0, 0);
    };
    let side = faction.slot();
    let div = t.book.survivors[side].saturating_mul(2);
    if div <= 0 {
        return (0, 0);
    }
    let n = (refund / div).clamp(1, 5);
    // Captured yards have no engineer draw. Placement, unit mix and survival
    // are uncertain, so do not add the nominal infantry price to cash.
    let code = &t.book.crew[side];
    let price = t.book.get(code, "infantry", 0, None).price;
    (n, n * price.clamp(0, 500) / 4)
}
fn loss_rate(t: &Turn, b: Object, s: Stats) -> i64 {
    let mut loss = 0;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0)
        .take(96)
    {
        let h = e.stats.hit(&s);
        if h.damage <= 0 || h.reload <= 0 {
            continue;
        }
        let distance = point(e.center()).distance(point(b.pos));
        let extra = (distance - h.range).max(0);
        if extra > 0 && (e.stats.speed <= 0 || extra / e.stats.speed > 80) {
            continue;
        }
        // Enemy aim is unknown. Current damage supersedes the proxy.
        let weight = if extra == 0 { 630 } else { 245 };
        loss += i64::from(h.damage) * i64::from(h.burst.max(1)) * weight / i64::from(h.reload);
    }
    loss
}
fn lifetime(t: &Turn, b: Object, site: &mut Site, s: Stats) -> i32 {
    let now = t.w.frame;
    let elapsed = now.saturating_sub(site.at);
    if let Some((start, end)) = site.health.zip(b.hp)
        && (1..=64).contains(&elapsed)
    {
        let loss = i64::from((start - end).max(0)) * i64::from(s.full) * 10 / i64::from(elapsed);
        if loss > 0 {
            site.hits += 1;
        }
        site.net = if site.net == 0 {
            loss
        } else {
            (site.net * 2 + loss) / 3
        };
    }
    site.at = now;
    site.health = b.hp;
    let rate = site.net.max(loss_rate(t, b, s));
    if rate <= 0 {
        2400
    } else {
        (i64::from(s.hp(b)) * 1000 / rate).clamp(1, 2400) as i32
    }
}

fn next_unit(t: &Turn, b: Object, s: Stats) -> Option<(i32, i32)> {
    let kind = t.book.kind(b.code);
    let cat = match kind {
        Kind::Barracks => "infantry",
        Kind::Factory => "vehicle",
        _ => return None,
    };
    let q = list(t.w.view, "production")
        .iter()
        .find(|r| r["category"] == cat);
    let requested = q.map(|r| text(r, "type")).or_else(|| {
        t.w.offers
            .iter()
            .filter(|a| a["kind"] == "produce" && a["category"] == cat)
            .map(|a| text(a, "type"))
            .max_by_key(|c| {
                if t.book.has_role(c, Role::Engineer) {
                    3
                } else if TANK.contains(c) {
                    2
                } else {
                    1
                }
            })
    })?;
    let product = t.book.get(requested, cat, 0, None);
    if q.is_none() && t.w.cash.unwrap_or(0) < product.price.min(400) {
        return None;
    }
    let remaining = 100
        - q.and_then(|r| num(r, "progress"))
            .unwrap_or(0)
            .clamp(0, 100);
    let delay = if t.w.surplus.is_some_and(|p| p < 0) {
        16
    } else {
        10
    };
    let eta = t
        .book
        .duration(product, t.w.count_codes(t.book.codes_of_kind(kind)))
        .unwrap_or(324)
        .saturating_mul(remaining)
        .saturating_mul(delay)
        / 1000
        + 16;
    let nearby = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.building && e.center().d(b.pos) < 225)
        .take(5)
        .count() as i32;
    let followup = if product.engineer && nearby > 0 {
        350 + 310 * nearby
    } else if kind == Kind::Factory && !s.factory.is_empty() {
        475
    } else {
        210
    };
    Some((eta, followup))
}

fn offered<'a>(t: &Turn<'_, 'a>, b: Object, kind: &str) -> Option<&'a Value> {
    t.w.actions(b).find(|a| a["kind"] == kind)
}
fn value(t: &Turn, b: Object, site: &mut Site, placement: Option<Placement>, eco: bool) -> Offer {
    let s = t.book.profile(b);
    let life = lifetime(t, b, site, s);
    let refund = t.book.refund(s);
    let (crew, infantry) = crew(t, s, refund.unwrap_or(0));
    let sell = refund
        .filter(|_| eco && can_sell(t, b, s, placement))
        .map(|cash| {
            let liquidity = if t.w.cash.unwrap_or(0) < 550 {
                125
            } else {
                100
            };
            let risk = if life < 48 {
                50
            } else if life < 96 {
                80
            } else {
                100
            };
            (cash * liquidity / 100 + infantry) * risk / 100
        });
    let kind = t.book.kind(b.code);
    let installed = if kind == Kind::ConYard {
        1150
    } else if kind == Kind::Factory {
        780
    } else if !s.factory.is_empty() {
        360
    } else if s.power > 0 {
        output(s, b).clamp(0, 500) * 5
    } else if s.primary.base > 0 {
        price(s).min(3000)
    } else if matches!(kind, Kind::Lab | Kind::Radar) {
        700
    } else {
        180
    };
    let stream = life
        .checked_div(s.frequency)
        .unwrap_or(0)
        .saturating_mul(s.income)
        .clamp(0, 4000);
    let keep = (installed + price(s).min(10000) / 3) * life.min(800) / 800 + stream;
    let train = next_unit(t, b, s);
    let produce = train.filter(|(eta, _)| life >= *eta).map(|(eta, benefit)| {
        let retained = (life - eta).clamp(0, 384);
        keep + benefit * (192 + retained) / 576
    });
    let extend = if s.base_normal && placement.is_some_and(|p| p.at.d(b.pos) < 100) && life >= 16 {
        Some(keep + 1000 + if train.is_some() { 350 } else { 0 })
    } else {
        None
    };
    Offer {
        sell,
        refund,
        crew,
        life,
        train_in: train.map(|x| x.0),
        keep,
        produce,
        extend,
    }
}

// A completed defense remains on its own lane until a useful currently
// offered placement appears. A value is never attached to an invented cell.
pub(crate) fn ready<'a>(t: &Turn<'_, 'a>) -> Option<&'a str> {
    list(t.w.view, "production")
        .iter()
        .find(|q| q["category"] == "defense" && q["state"] == "ready")
        .map(|q| text(q, "type"))
}
/// Visible engineers can take a yard without dealing any weapon damage.
/// Evaluate the nearest exposed wall once, outside the placement loop.
fn yard_threat<'a>(t: &Turn<'_, 'a>) -> Option<(crate::strategic::Target<'a>, Cell)> {
    let mut best = None;
    for &e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.engineer && e.object.hp != Some(0) && !e.stats.building)
    {
        for b in &t.w.bases {
            if t.book.kind(b.code) != Kind::ConYard || b.hp == Some(0) {
                continue;
            }
            let door =
                crate::ballistics::edge(b.pos, crate::construction::shape(t, b.code), e.center());
            let d = door.d(e.center());
            if d <= 10 * 10 && t.intel.directive.operation.connected(door, e.center()) {
                let key = (d, door, e.center());
                if best.as_ref().is_none_or(|(old, _)| key < *old) {
                    best = Some((key, (e, door)));
                }
            }
        }
    }
    best.map(|(_, threat)| threat)
}

fn defense<'a>(
    t: &Turn<'_, 'a>,
    code: &str,
    sites: &[Cell],
    bridgehead: Option<Cell>,
    surplus: Option<i32>,
    departures: &crate::extension::Departures,
    home: Option<&crate::outpost::fortify::Pickets>,
) -> Option<(&'a Value, Placement)> {
    let w = t.w;
    let s = t.book.get(code, "building", 0, None);
    let drain = s.power.saturating_neg().max(0);
    if s.powered && drain > 0 && surplus.is_none_or(|p| p < drain) {
        return None;
    }
    let mut offers = w
        .offers
        .iter()
        .filter(|v| v["kind"] == "place" && v["category"] == "defense" && v["type"] == code)
        .take(256)
        .peekable();
    offers.peek()?;
    // The weapons, armour and value of each sighting are identical across
    // the offered sites. Only the distance and the forward anchor vary.
    const INFANTRY_SHOT: i64 = 900;
    let ground = s.guns(false).next().is_some();
    let contacts = t
        .intel
        .targets
        .iter()
        .enumerate()
        .filter(|(_, e)| e.enemy && e.object.hp != Some(0))
        .take(112);
    let mut line = home.and_then(|guard| {
        let (last, _) = contacts.clone().last()?;
        crate::outpost::fortify::Assault::read_through(t, code, guard, last)
    });
    let targets: Vec<_> = contacts
        .map(|(target, e)| {
            let h = s.hit(&e.stats);
            let aim = crate::ballistics::middle(e.center(), e.stats.footprint);
            let reply = if ground
                && e.object.raw["online"] != false
                && e.object.raw["underConstruction"] != true
                && !(e.stats.ammo > 0 && e.object.raw["ammo"] == 0)
            {
                let back = e.stats.hit(&s);
                (back.damage > 0 && !back.suicide).then(|| {
                    let arcing = e.stats.selected(&s).is_some_and(|gun| gun.arcing);
                    let extra = crate::ballistics::footprint_radius(s.footprint, arcing);
                    back.min..=back.range + extra
                })
            } else {
                None
            };
            let hp = i64::from(e.stats.hp(e.object));
            let volley = i64::from(h.damage) * i64::from(h.burst.max(1));
            let useful = volley.min(hp);
            let worth = i64::from(crate::valuation::strength(
                e.stats,
                e.object.hp.unwrap_or(100),
            ))
            .clamp(120, 4000);
            let infiltrator = e.stats.engineer || e.stats.demolition || e.stats.spy;
            let payoff = if infiltrator {
                6200
            } else if e.object.category == "infantry" {
                INFANTRY_SHOT + worth * useful / hp.max(1)
            } else if e.stats.building {
                650 + worth * useful / hp.max(1)
            } else if !e.stats.building && e.danger > 0 {
                500 + worth * useful / hp.max(1)
            } else {
                0
            };
            let rifle = !infiltrator && line.as_ref().is_some_and(|wave| wave.contains(target));
            (aim, e.stats.building, h, payoff, reply, infiltrator, rifle)
        })
        .collect();
    let breach = yard_threat(t).and_then(|(e, door)| {
        let h = s.hit(&e.stats);
        (h.damage > 0 && h.range > h.min && h.reload > 0).then_some((
            e.center(),
            door,
            h.min..=h.range,
        ))
    });
    let mut best = (false, false, false, false, 0);
    let mut action = None;
    let mut post = None;
    for &v in offers {
        let Some(p) = Cell::at(v) else { continue };
        let advance =
            bridgehead.is_some_and(|q| q.d(p) <= 144) || sites.iter().any(|at| at.d(p) < 100);
        let mut score = 0;
        let mut present = !ground;
        let mut replies = 0;
        let mut ordinary = !advance;
        for (aim, building, h, payoff, reply, infiltrator, rifle) in &targets {
            let distance = crate::ballistics::structure_center_distance(*aim, p, s.footprint);
            if reply.as_ref().is_some_and(|r| r.contains(&distance)) {
                replies += 1;
                ordinary &= *rifle;
            }
            if h.damage <= 0 || *payoff == 0 || *building && !advance || distance < h.min {
                continue;
            }
            if distance <= h.range {
                present = true;
                ordinary &= *rifle;
                score += *payoff;
            } else if !*building
                && (home.is_none() || *infiltrator)
                && distance <= h.range + buro_search::SCALE
            {
                // A possible shot at a straggler must not steal a post
                // from the assault or landing. An infiltrator can still
                // take a building before the next placement opportunity.
                ordinary = false;
                score += *payoff / 2;
            }
        }
        let (intercept, covers) = breach.as_ref().map_or((false, false), |(man, door, arc)| {
            let hits = |q| {
                arc.contains(&crate::ballistics::structure_center_distance(
                    q,
                    p,
                    s.footprint,
                ))
            };
            (hits(*man), hits(*door))
        });
        if intercept || covers {
            // A shot now is preferable to waiting at the door. Either
            // can be necessary even when a rifle column is also visible.
            line = None;
            score += 6200;
        }
        if score == 0 {
            continue;
        }
        if advance {
            score += 900;
        }
        for &b in w.bases.iter().take(96) {
            let d = b.pos.d(p);
            if t.book.kind(b.code) == Kind::Refinery && d < 20
                || matches!(t.book.kind(b.code), Kind::Factory | Kind::Barracks) && d < 9
            {
                score -= 1300;
            }
            if d < 36
                && t.book
                    .profile(b)
                    .blast(&s)
                    .at(point(p).distance(point(b.pos)))
                    > s.full / 2
            {
                score -= 650;
            }
        }
        // A single gun can take one shot while the whole line can reply.
        // Keep an actual shot ahead of a possible one after an advance.
        // Exposure discounts the rank only, never the last usable offer.
        let rank = (
            !departures.exposed(t, code, p),
            intercept,
            covers,
            present,
            score * 256 / (1 + replies),
        );
        if score <= 0 {
            continue;
        }
        let offer = (v, Placement { at: p, drain });
        if rank > best {
            best = rank;
            action = Some(offer);
        }
        // Compare the whole menu on one scale. A forward post, an
        // intruder or mixed fire keeps the tactical ranking for all sites.
        if !ordinary {
            line = None;
        } else if let Some(wave) = &line {
            // Against one rifle column, each reply costs one shot. Dividing
            // the whole column by the reply count favours a few stragglers
            // over a much wider arc with a handful of return shots.
            let margin =
                score - replies * INFANTRY_SHOT - wave.approach_loss(p, s.footprint, INFANTRY_SHOT);
            let cover = (rank.0, present, margin, rank.4);
            if post.as_ref().is_none_or(|(old, _)| cover > *old) {
                post = Some((cover, offer));
            }
        }
    }
    if line.is_some()
        && let Some((_, offer)) = post
    {
        return Some(offer);
    }
    action
}
pub fn buy<'a>(t: &Turn<'_, 'a>, relay: bool) -> Option<&'a str> {
    let w = t.w;
    if !t.policy.knobs.on("reserve-defense")
        || w.count_codes(t.book.codes_of_kind(Kind::Barracks)) == 0
        || list(w.view, "production")
            .iter()
            .any(|q| q["category"] == "defense")
    {
        return None;
    }
    if let Some((e, door)) = yard_threat(t) {
        let covered = w.bases.iter().any(|&b| {
            if b.hp == Some(0) || b.raw["online"] == false || b.raw["underConstruction"] == true {
                return false;
            }
            let gun = t.book.profile(b);
            let h = gun.hit(&e.stats);
            h.damage > 0
                && h.reload > 0
                && h.range > h.min
                && [door, e.center()].into_iter().any(|p| {
                    (h.min..=h.range).contains(&crate::ballistics::structure_center_distance(
                        p,
                        b.pos,
                        gun.footprint,
                    ))
                })
        });
        if !covered {
            // Use the cheapest working anti-infantry gun. A distant
            // battery or an empty garrison cannot protect this approach.
            return w
                .offers
                .iter()
                .filter(|q| q["kind"] == "produce" && q["category"] == "defense")
                .filter_map(|q| {
                    let code = text(q, "type");
                    let s = t.book.get(code, "building", 0, None);
                    let h = s.hit(&e.stats);
                    (s.cost_known
                        && s.price > 0
                        && s.price <= w.cash.unwrap_or(0)
                        && (!s.powered
                            || s.power >= 0
                            || w.surplus.is_some_and(|p| p + s.power >= 0))
                        && h.damage > 0
                        && h.reload > 0
                        && h.range > h.min)
                        .then_some((s.price, code))
                })
                .min()
                .map(|(_, code)| code);
        }
    }
    let owned_defense = w
        .bases
        .iter()
        .filter(|&&b| {
            let s = t.book.profile(b);
            s.building && s.primary.base > 0
        })
        .count();
    if owned_defense >= if relay { 3 } else { 1 }
        || w.cash.unwrap_or(0) < if relay { 1350 } else { 2750 }
        || (w.frame > 6200
            && !relay
            && t.intel
                .knowledge
                .contacts
                .iter()
                .all(|c| c.category != "infantry"))
    {
        return None;
    }
    let probe = t.book.get("ENGINEER", "infantry", 0, None);
    let threats = t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0)
        .take(16)
        .collect::<Vec<_>>();
    w.offers
        .iter()
        .take(256)
        .filter(|x| x["kind"] == "produce" && x["category"] == "defense")
        .filter_map(|x| {
            let c = text(x, "type");
            let s = t.book.get(c, "building", 0, None);
            if s.powered && s.power < 0 && w.surplus.is_none_or(|x| x + s.power < 0) {
                return None;
            }
            let mut score = 0i64;
            for e in &threats {
                let h = s.hit(&e.stats);
                if h.damage <= 0 || h.range <= 0 || h.reload <= 0 {
                    continue;
                }
                let hp = i64::from(e.stats.hp(e.object)).max(1);
                let volley = i64::from(h.damage) * i64::from(h.burst.max(1));
                let worth = i64::from(crate::valuation::strength(
                    e.stats,
                    e.object.hp.unwrap_or(100),
                ))
                .clamp(120, 4000);
                score += worth * volley.min(hp) / hp * i64::from((h.range / 256).clamp(1, 12))
                    / i64::from(h.reload);
            }
            if score == 0 {
                let h = s.hit(&probe);
                if h.damage <= 0 || h.range <= 0 || h.reload <= 0 {
                    return None;
                }
                score = i64::from(h.damage) * i64::from(h.range.max(1));
            }
            Some((score / i64::from(price(s).max(1)), c))
        })
        .max_by_key(|(score, code)| (*score, std::cmp::Reverse(*code)))
        .map(|p| p.1)
}

impl Manager {
    fn track(&mut self, t: &Turn, a: &mut Activity) {
        let w = t.w;
        self.records.clear();
        self.attempts
            .retain(|_, x| w.frame.saturating_sub(x.1) < 2600);
        self.sites.retain(|at, s| {
            let held = w.bases.iter().any(|b| b.pos == *at && s.code == b.code);
            if !held {
                a.events.push(if s.sell.is_some() {
                    "sale_site_vacated"
                } else {
                    "acquired_site_lost"
                });
                return false;
            }
            if let Some(now) = s.sell {
                if w.frame.saturating_sub(now) < 384 {
                    a.retiring.insert(*at);
                } else {
                    s.sell = None;
                    s.cooldown = w.frame.saturating_add(240);
                    a.events.push("sale_unconfirmed");
                    a.interrupted += 1;
                }
            }
            true
        });
        for &b in &w.bases {
            if self.previous.contains(&b.pos) || self.sites.len() >= 32 {
                continue;
            }
            if self.attempts.get(&b.pos).is_some_and(|x| x.0 == b.code) {
                self.attempts.remove(&b.pos);
                self.sites.insert(
                    b.pos,
                    Site {
                        code: b.code.to_owned(),
                        first: w.frame,
                        health: b.hp,
                        at: w.frame,
                        net: 0,
                        hits: 0,
                        sell: None,
                        cooldown: 0,
                    },
                );
                a.events.push("acquired_site_observed");
            }
        }
        self.previous = w.bases.iter().map(|o| o.pos).collect();
        if let Some((code, at, frame)) = &self.placing {
            if w.bases.iter().any(|b| b.code == code && b.pos == *at) {
                a.verified += 1;
                a.events.push("reserve_observed");
                self.placing = None;
            } else if w.frame.saturating_sub(*frame) > 96 {
                a.events.push("reserve_unconfirmed");
                a.interrupted += 1;
                self.placing = None;
            }
        }
    }

    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        self.track(t, a);
        let w = t.w;
        // A raid sale or a yard packing up can precede this valuation. Do
        // not spend that same site again, even if it is still on screen.
        let departing = out
            .iter()
            .filter_map(|&(_, i)| match i {
                Intent::Offered(v) if matches!(text(v, "kind"), "sell" | "undeploy") => {
                    Some(text(v, "unit"))
                }
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let previous = &a.deploying.departures;
        let held = |b: Object| {
            b.hp != Some(0)
                && b.raw["underConstruction"] != true
                && !previous.contains(b.pos)
                && !a.retiring.contains(&b.pos)
                && !departing.contains(b.id)
        };
        let captured = enabled(t);
        let mut at = None;
        // The first gun of a new place waits for nobody: it was kept back for
        // 370 frames, and then stood beside the old houses.
        let can_place = t.policy.knobs.on("reserve-defense") && a.landing.is_none();
        if can_place && let Some(code) = ready(t) {
            if self.reserve_ready.as_ref().is_none_or(|(k, _)| k != code) {
                self.reserve_ready = Some((code.to_owned(), w.frame));
            }
            let age = w
                .frame
                .saturating_sub(self.reserve_ready.as_ref().expect("recorded").1);
            let emergency = t.policy.short_game == Some(true)
                && w.bases
                    .iter()
                    .filter(|&&o| t.book.profile(o).critical && !TECH.contains(&o.code))
                    .count()
                    <= 1;
            let mut bridgehead = None;
            let mut anchors = Vec::new();
            let mut surplus = w.surplus;
            for &b in &w.bases {
                if !held(b) {
                    if b.raw["underConstruction"] != true && !previous.contains(b.pos) {
                        let loss = output(t.book.profile(b), b).max(0);
                        surplus = surplus.map(|p| p.saturating_sub(loss));
                    }
                    continue;
                }
                if a.bridgehead == Some(b.pos)
                    && t.policy.knobs.on("outpost")
                    && t.book.kind(b.code) == Kind::ConYard
                {
                    bridgehead = Some(b.pos);
                }
                if captured && self.sites.contains_key(&b.pos) && t.book.profile(b).base_normal {
                    anchors.push(b.pos);
                }
            }
            let home_post = a.assessment.home_post(t, code);
            if let Some((action, p)) = defense(
                t,
                code,
                &anchors,
                bridgehead,
                surplus,
                previous,
                home_post.then(|| a.assessment.pickets(t)),
            ) {
                at = Some(p);
                a.events.push("reserve_intercept");
                a.reserve = Reserve::Intercept(p.at);
                out.push((252, Intent::Offered(action)));
            } else if !emergency
                // A crowd is stopped by a standing battery, and a held gun
                // blocks the lane that should build the next one.
                && !crate::outpost::fortify::battery(t)
                && !home_post
                // Missiles come from beyond every gun, so there is no moment to
                // wait for. One site lay here for 1,400 frames under fire.
                && !crate::economy::flak::awaited(t, code)
                && age < 1408
                && !t
                    .intel
                    .targets
                    .iter()
                    .any(|e| e.enemy && e.stats.air && e.danger > 0)
            {
                a.reserve = Reserve::Waiting;
                a.events.push("reserve_held");
            }
        } else {
            self.reserve_ready = None;
        }
        if !captured {
            return;
        }
        let mut sale = None;
        let free_to_sell = a.retiring.is_empty() && departing.is_empty();
        for &b in &w.bases {
            let Some(site) = self.sites.get_mut(&b.pos) else {
                continue;
            };
            if site.sell.is_some() || !held(b) {
                continue;
            }
            let rating = value(t, b, site, at, free_to_sell && w.frame >= site.cooldown);
            let best = rating.best();
            if best != Use::Sell
                && match t.book.kind(b.code) {
                    Kind::Factory => best == Use::Produce,
                    Kind::ConYard => can_place && t.book.profile(b).base_normal,
                    _ => false,
                }
            {
                a.assessment.acquired.push(b.pos);
            }
            if t.policy.record_economy {
                self.records.push(json!({"site":[b.code,b.pos.0,b.pos.1],"age":w.frame.saturating_sub(site.first),
                    "life":rating.life,"eta":rating.train_in,"use":format!("{best:?}"),
                    "keep":rating.keep,"produce":rating.produce,"extend":rating.extend,
                    "sell":rating.sell,"refund":rating.refund,"crewAttempts":rating.crew,"damageSteps":site.hits}));
            }
            if best == Use::Sell
                && let Some(order) = offered(t, b, "sell")
            {
                let gain = rating.sell.unwrap_or(0) - rating.keep;
                if sale.is_none_or(|(score, _, _)| gain > score) {
                    sale = Some((gain, b.pos, order));
                }
            }
        }
        if let Some((_, p, order)) = sale {
            a.retiring.insert(p);
            out.push((253, Intent::Offered(order)));
            a.events.push("sale_preferred");
        }
    }
    pub fn submitted(&mut self, t: &Turn, orders: &[String], a: &mut Activity) {
        let w = t.w;
        for v in list(w.view, "actions")
            .iter()
            .filter(|v| orders.iter().any(|s| v["id"] == *s))
        {
            match text(v, "kind") {
                "capture" => {
                    if let Some(&b) = w.targets.get(text(v, "target"))
                        && (self.attempts.len() < 128 || self.attempts.contains_key(&b.pos))
                    {
                        self.attempts.insert(b.pos, (b.code.to_owned(), w.frame));
                    }
                }
                "sell" => {
                    if let Some(b) = w.bases.iter().find(|o| o.id == text(v, "unit"))
                        && let Some(s) = self.sites.get_mut(&b.pos)
                    {
                        s.sell = Some(w.frame);
                        a.events.push("sale_submitted");
                    }
                }
                "place" => {
                    if let Some(p) = Cell::at(v) {
                        self.attempts.remove(&p);
                        let code = text(v, "type");
                        let s = t.book.get(code, "building", 0, None);
                        if s.building && s.primary.base > 0 {
                            a.events.push("reserve_placed_order");
                            self.placing = Some((code.to_owned(), p, w.frame));
                            self.reserve_ready = None;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
