use std::collections::HashMap;

use anyhow::{Result, bail};

use crate::{
    actions::{Kind, Order},
    launch::Cell,
    view::View,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Stdio,
    Idle,
    Scripted,
    Rush,
    Economy,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "stdio" => Self::Stdio,
            "idle" => Self::Idle,
            "scripted" => Self::Scripted,
            "builtin:rush" => Self::Rush,
            "builtin:economy" => Self::Economy,
            _ => bail!("unknown controller {s}"),
        })
    }
}

pub struct Controller {
    mode: Mode,
    last_order: HashMap<u64, u64>,
    visits: HashMap<(u64, Cell), u32>,
}

impl Controller {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            last_order: HashMap::new(),
            visits: HashMap::new(),
        }
    }

    pub fn decide(
        &mut self,
        view: &View<'_>,
        country: usize,
        enemy_start: Cell,
        frame: u64,
    ) -> Option<Order> {
        if self.mode == Mode::Idle || self.mode == Mode::Stdio {
            return None;
        }
        let deploy_mcv = view.orders.iter().find(|o| {
            o.kind == Kind::Deploy
                && view
                    .own
                    .iter()
                    .any(|e| e.id == o.subject && matches!(e.code, "AMCV" | "SMCV" | "PCV"))
        });
        if self.mode == Mode::Scripted {
            return deploy_mcv.cloned();
        }
        if let Some(o) = deploy_mcv {
            return Some(o.clone());
        }

        let (power, refinery, barracks, factory, trooper, tank, miner) = match country {
            0..=4 => ("GAPOWR", "GAREFN", "GAPILE", "GAWEAP", "E1", "MTNK", "CMIN"),
            5..=8 => ("NAPOWR", "NAREFN", "NAHAND", "NAWEAP", "E2", "HTNK", "HARV"),
            _ => (
                "YAPOWR", "YAREFN", "YABRCK", "YAWEAP", "INIT", "LTNK", "SMIN",
            ),
        };
        let count = |code: &str| view.own.iter().filter(|e| e.code == code).count();
        let produce = |code: &str| {
            view.orders.iter().find(|o| {
                o.kind == Kind::Produce
                    && o.product
                        .as_ref()
                        .is_some_and(|(ty, lane)| ty == code && !view.busy.contains(lane))
            })
        };
        let has_yard = view
            .own
            .iter()
            .any(|o| matches!(o.code, "GACNST" | "NACNST" | "YACNST"));
        if let Some(place) = view
            .orders
            .iter()
            .filter(|o| o.kind == Kind::Place)
            .min_by_key(|o| distance(o.cell().unwrap(), enemy_start))
        {
            return Some(place.clone());
        }
        let sequence = if self.mode == Mode::Rush {
            [power, barracks, refinery, factory]
        } else {
            [power, refinery, barracks, factory]
        };
        if view.credits >= 300
            && let Some(o) = sequence
                .into_iter()
                .filter(|code| count(code) == 0)
                .find_map(produce)
        {
            return Some(o.clone());
        }
        if self.mode == Mode::Economy
            && count(miner) < 2
            && view.credits >= 1600
            && let Some(o) = produce(miner)
        {
            return Some(o.clone());
        }
        if view.credits >= 400
            && let Some(o) = [tank, trooper]
                .into_iter()
                .filter(|&code| count(code) < if code == tank { 12 } else { 8 })
                .find_map(produce)
        {
            return Some(o.clone());
        }

        self.last_order
            .retain(|id, _| view.own.iter().any(|e| e.id == *id));
        if frame.is_multiple_of(4096) {
            self.visits
                .retain(|(id, _), _| self.last_order.contains_key(id));
        }
        let positions: HashMap<_, _> = view.own.iter().map(|e| (e.id, (e.cell, e.code))).collect();
        let targets: HashMap<_, _> = view.enemies.iter().map(|e| (e.id, e.cell)).collect();
        let ready = |id| {
            self.last_order
                .get(&id)
                .is_none_or(|&last| frame - last >= 64)
        };
        let score = |o: &Order| -> Option<(u32, u64, u32)> {
            let &(src, code) = positions.get(&o.subject)?;
            if code == miner || !ready(o.subject) {
                return None;
            }
            let last = self.last_order.get(&o.subject).copied().unwrap_or(0);
            match o.kind {
                Kind::Attack => Some((0, last, distance(src, *targets.get(&o.arg1)?))),
                Kind::AttackMove => {
                    let dest = o.cell()?;
                    let visits = self.visits.get(&(o.subject, dest)).copied().unwrap_or(0);
                    Some((1, last, distance(dest, enemy_start) + 10 * visits))
                }
                Kind::Move if !has_yard && matches!(code, "AMCV" | "SMCV" | "PCV") => {
                    let dest = o.cell()?;
                    let visits = self.visits.get(&(o.subject, dest)).copied().unwrap_or(0);
                    Some((2, last, distance(dest, enemy_start) + 10 * visits))
                }
                _ => None,
            }
        };
        let (_, order) = view
            .orders
            .iter()
            .filter_map(|o| score(o).map(|s| (s, o)))
            .min_by_key(|(s, _)| *s)?;
        self.last_order.insert(order.subject, frame);
        if matches!(order.kind, Kind::AttackMove | Kind::Move) {
            *self
                .visits
                .entry((order.subject, order.cell().unwrap()))
                .or_default() += 1;
        }
        Some(order.clone())
    }
}

fn distance(a: Cell, b: Cell) -> u32 {
    let (x, y) = (u32::from(a.0.abs_diff(b.0)), u32::from(a.1.abs_diff(b.1)));
    x * x + y * y
}
