use anyhow::{Result, bail};

use crate::{
    actions::{Kind, Order},
    view::View,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Stdio,
    Idle,
    Scripted,
    Embedded,
}

impl Mode {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "stdio" => Self::Stdio,
            "idle" => Self::Idle,
            "scripted" => Self::Scripted,
            "embedded" => Self::Embedded,
            _ => bail!("unknown controller {s}"),
        })
    }

    pub fn scripted_order(self, view: &View<'_>) -> Option<Order> {
        if self != Self::Scripted {
            return None;
        }
        view.orders
            .iter()
            .find(|o| {
                o.kind == Kind::Deploy
                    && view
                        .own
                        .iter()
                        .any(|e| e.id == o.subject && matches!(e.code, "AMCV" | "SMCV" | "PCV"))
            })
            .cloned()
    }
}
