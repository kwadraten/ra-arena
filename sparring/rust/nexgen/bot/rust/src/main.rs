#![allow(dead_code)]
mod wire {
    include!(concat!(env!("OUT_DIR"), "/ra2yrproto.rs"));
    pub mod ra2yr {
        include!(concat!(env!("OUT_DIR"), "/ra2yrproto.ra2yr.rs"));
    }
    pub mod commands {
        include!(concat!(env!("OUT_DIR"), "/ra2yrproto.commands.rs"));
    }
}
mod arena;
mod brain;
mod bridge;
#[cfg(test)]
mod checks;
mod config;
#[path = "queue.rs"]
mod live;
mod nav;
mod special;
fn main() -> anyhow::Result<()> {
    arena::run()
}
