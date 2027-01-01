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
    // This process owns one house. Run the upstream team iterators on the
    // seat thread even when launched without a RAYON_NUM_THREADS setting.
    rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .use_current_thread()
        .build_global()?;
    arena::run()
}
