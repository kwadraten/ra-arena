//! Two-step stock Chronosphere transaction (PreClick source -> PostClick destination).
//! Both coordinates are validated against the full 3x3 footprint inside the playfield.
use super::{Support, allied_clear, commitments_clear};
use crate::{
    combat::Turn,
    economy::TANK,
    execute::Plan,
    rules::Kind as TypeKind,
    world::{Cell, Object},
};

#[derive(Default)]
pub(super) struct State {
    staged: Option<(u32, Cell)>,
    pending_dst: Option<Cell>,
}

impl State {
    pub(super) fn observe(&mut self, frame: u32, has_warp: bool) {
        if !has_warp && self.staged.is_some_and(|(at, _)| frame > at + 16) {
            self.staged = None;
        }
    }
    pub(super) fn stage(&mut self, dst: Cell) {
        self.pending_dst = Some(dst);
    }
    pub(super) fn confirm_sphere(&mut self, frame: u32) {
        if let Some(dst) = self.pending_dst.take() {
            self.staged = Some((frame, dst));
        }
    }
    pub(super) fn confirm_warp(&mut self) {
        self.staged = None;
        self.pending_dst = None;
    }
}

pub(super) fn in_playfield_3x3(t: &Turn, c: Cell) -> bool {
    (-1..=1).all(|dx| (-1..=1).all(|dy| t.map.in_playfield(Cell(c.0 + dx, c.1 + dy))))
}

fn water_cell(t: &Turn, p: Cell) -> bool {
    t.map.surface(p).is_some_and(|(flags, _, land)| {
        flags & (8 | 16 | 32) == 0
            && match land {
                Some(k) => k == 2,
                None => t.map.has_terrain() && flags & 4 != 0,
            }
    })
}

fn land_cell(t: &Turn, p: Cell) -> bool {
    t.map.surface(p).is_some_and(|(flags, _, land)| {
        flags & (4 | 8 | 16 | 32) == 0 && land.is_none_or(|k| matches!(k, 0 | 1 | 5 | 7 | 9))
    })
}

fn in_3x3(a: Cell, b: Cell) -> bool {
    (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1
}

fn pure_water_3x3(t: &Turn, c: Cell) -> bool {
    in_playfield_3x3(t, c)
        && (-1..=1).all(|dx| (-1..=1).all(|dy| water_cell(t, Cell(c.0 + dx, c.1 + dy))))
        && allied_clear(t, c, 1)
        && !t.w.units.iter().any(|u| in_3x3(u.pos, c))
        && !t.w.bases.iter().any(|b| in_3x3(b.pos, c))
        && !t.w.targets.values().any(|o| in_3x3(o.pos, c))
}

fn clear_land_3x3(t: &Turn, c: Cell) -> bool {
    in_playfield_3x3(t, c)
        && t.map.visible(c)
        && allied_clear(t, c, 2)
        && (-1..=1).all(|dx| {
            (-1..=1).all(|dy| {
                let p = Cell(c.0 + dx, c.1 + dy);
                land_cell(t, p) && (!t.map.visible(p) || t.map.walk(p))
            })
        })
        && !t.w.units.iter().any(|u| in_3x3(u.pos, c))
        && !t.w.bases.iter().any(|b| in_3x3(b.pos, c))
        && !t.w.targets.values().any(|o| in_3x3(o.pos, c))
}

fn find_water_3x3(t: &Turn) -> Option<Cell> {
    let mut seeds = Vec::new();
    for p in
        t.w.view
            .get("terrain")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(Cell::at)
            .take(512)
    {
        if water_cell(t, p) {
            seeds.push(p);
            if seeds.len() >= 16 {
                break;
            }
        }
    }
    if seeds.is_empty() {
        let mut probed = 0;
        'outer: for y in (2_i32..254).step_by(4) {
            for x in (2_i32..254).step_by(4) {
                probed += 1;
                if probed > 4096 {
                    break 'outer;
                }
                let p = Cell(x, y);
                if t.map.in_playfield(p) && water_cell(t, p) {
                    seeds.push(p);
                    if seeds.len() >= 16 {
                        break 'outer;
                    }
                }
            }
        }
    }
    for seed in seeds {
        for dy in -2..=2 {
            for dx in -2..=2 {
                let c = Cell(seed.0 + dx, seed.1 + dy);
                if pure_water_3x3(t, c) {
                    return Some(c);
                }
            }
        }
    }
    None
}

fn is_armored_chrono(t: &Turn, u: Object) -> bool {
    TANK.contains(&u.code)
        || t.book.facts(u.code).is_crew_carrier
        || crate::knowledge::contains_code(crate::knowledge::CodeSet::ChronoArmor, u.code)
}

fn water_kill(t: &Turn, out: &Plan) -> Option<(i64, Cell, Cell)> {
    let dst = find_water_3x3(t)?;
    t.intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && !e.stats.building
                && !e.stats.air
                && !e.stats.naval
                && !e.stats.amphibious
                && e.stats.cost_known
        })
        .take(64)
        .filter_map(|e| {
            let src = e.center();
            if !in_playfield_3x3(t, src)
                || !allied_clear(t, src, 1)
                || !commitments_clear(t, out, src, 2)
                || t.w.units.iter().any(|u| in_3x3(u.pos, src))
                || t.w.bases.iter().any(|b| in_3x3(b.pos, src))
            {
                return None;
            }
            let total: i64 = t
                .intel
                .targets
                .iter()
                .filter(|x| {
                    x.enemy
                        && !x.stats.building
                        && !x.stats.air
                        && !x.stats.naval
                        && !x.stats.amphibious
                        && x.stats.cost_known
                        && in_3x3(x.center(), src)
                })
                .map(|x| i64::from(x.stats.price.clamp(0, 100000)))
                .sum();
            (total >= 1800).then_some((total, src, dst))
        })
        .max_by_key(|x| x.0)
}

fn armor_drop(t: &Turn, out: &Plan) -> Option<(i64, Cell, Cell)> {
    let src_pick =
        t.w.units
            .iter()
            .filter(|u| is_armored_chrono(t, **u))
            .take(64)
            .filter_map(|u| {
                let src = u.pos;
                if !in_playfield_3x3(t, src)
                    || !allied_clear(t, src, 1)
                    || !commitments_clear(t, out, src, 2)
                    || t.w.units.iter().any(|o| {
                        in_3x3(o.pos, src)
                            && (o.category == "infantry" || t.book.profile(*o).infantry())
                    })
                    || t.w
                        .targets
                        .values()
                        .any(|o| t.w.enemy(o.id) && in_3x3(o.pos, src))
                {
                    return None;
                }
                let mut count = 0usize;
                let mut value = 0i64;
                for v in
                    t.w.units
                        .iter()
                        .filter(|v| is_armored_chrono(t, **v) && in_3x3(v.pos, src))
                {
                    count += 1;
                    value += i64::from(t.book.profile(*v).price.clamp(0, 100000));
                }
                (count >= 2 && value >= 1800).then_some((value, src))
            })
            .max_by_key(|x| x.0)?;

    let mut targets: Vec<_> = t
        .intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && e.stats.building
                && !e.stats.naval
                && matches!(
                    t.book.kind(e.object.code),
                    TypeKind::ConYard
                        | TypeKind::Superweapon
                        | TypeKind::Lab
                        | TypeKind::Factory
                        | TypeKind::Refinery
                        | TypeKind::Power
                )
        })
        .collect();
    targets.sort_by_key(|e| std::cmp::Reverse(e.priority()));
    for e in targets.into_iter().take(16) {
        let p = e.center();
        for r in 3_i32..=6 {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dy.abs()) != r {
                        continue;
                    }
                    let dst = Cell(p.0 + dx, p.1 + dy);
                    if clear_land_3x3(t, dst) && commitments_clear(t, out, dst, 2) {
                        return Some((src_pick.0 + i64::from(e.priority()), src_pick.1, dst));
                    }
                }
            }
        }
    }
    None
}

pub(super) fn choose(state: &mut State, t: &Turn, out: &Plan) -> Option<(i64, Cell)> {
    let pick = water_kill(t, out).or_else(|| armor_drop(t, out))?;
    state.stage(pick.2);
    Some((pick.0, pick.1))
}

pub(super) fn warp_destination(state: &State, t: &Turn, out: &Plan) -> Option<Cell> {
    if let Some((_, dst)) = state.staged
        && in_playfield_3x3(t, dst)
        && (pure_water_3x3(t, dst) || clear_land_3x3(t, dst))
    {
        return Some(dst);
    }
    if let Some(dst) = find_water_3x3(t) {
        return Some(dst);
    }
    if let Some((_, _, dst)) = armor_drop(t, out) {
        return Some(dst);
    }
    for r in 2..=8 {
        for dy in -r..=r {
            for dx in -r..=r {
                let c = Cell(t.w.rally.0 + dx, t.w.rally.1 + dy);
                if in_playfield_3x3(t, c)
                    && allied_clear(t, c, 1)
                    && !t
                        .w
                        .units
                        .iter()
                        .any(|u| in_3x3(u.pos, c) && u.category == "infantry")
                {
                    return Some(c);
                }
            }
        }
    }
    let fallback = Cell(t.w.home.0.clamp(2, 509), t.w.home.1.clamp(2, 509));
    in_playfield_3x3(t, fallback).then_some(fallback)
}

impl Support {
    pub(super) fn chrono_ready(&self, code: &str, k: super::Kind) -> bool {
        let _ = (code, k);
        self.chrono.staged.is_none()
    }
}
