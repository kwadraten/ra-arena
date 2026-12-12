//! Exercise the actual VERA20K Bots folder and seat launch, without the Arena worker.
use vera20k_core::{
    bot_files,
    headless_scenario::{battle_session, load_session},
    skirmish_launch::{AiDifficulty, BotSeat, LaunchCountry},
};

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn browser_bots_deploy() -> Result<String, String> {
    vera20k_core::bot_files::set_bots_dir(Some("/bots".into()));
    deploy(std::path::Path::new("/retail"), "minimal.wasm")
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires RA2_DIR and ARENA_TEST_BOT pointing at the compiled MoonBit opening"]
fn desktop_bots_deploy() {
    let retail = ra_arena_vera::config::game_dir(None).unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("ARENA_TEST_BOT").unwrap())
        .canonicalize()
        .unwrap();
    let name = path.file_name().unwrap().to_str().unwrap();
    bot_files::set_bots_dir(Some(path.parent().unwrap().to_owned()));
    let sha256 = deploy(&retail, name).unwrap();
    println!("Both native bot seats deployed, module {sha256}");
}

fn deploy(retail: &std::path::Path, name: &str) -> Result<String, String> {
    let sha256 = bot_files::digest_of(name).map_err(|e| e.to_string())?;
    let map = "XMP02T2.MAP";
    let mut launch = battle_session(map, &[(LaunchCountry::America, AiDifficulty::Easy); 2]);
    launch.options.unit_count = 0;
    launch.humans[0].set_observer(true);
    launch.humans[0].slot.color_index = vera20k_core::rules::skirmish_colors::OBSERVER_PRIORITY;
    launch
        .set_bot_seats(
            (1..=2)
                .map(|raw_slot_index| BotSeat {
                    raw_slot_index,
                    file: name.into(),
                    sha256: sha256.clone(),
                })
                .collect(),
        )
        .unwrap();
    let mut scene = load_session(retail, map, 0x5eed, launch)?;
    bot_files::set_bots_dir(None);
    for _ in 0..96 {
        scene.tick();
    }
    let sim = scene.sim();
    for name in ["Computer1", "Computer2"] {
        let house = sim.interner().get(name).unwrap();
        let roster: Vec<_> = sim
            .entities()
            .values()
            .filter(|e| e.owner() == house)
            .map(|e| sim.resolve(e.type_ref()))
            .collect();
        if !roster.contains(&"GACNST") {
            return Err(format!("{name}: {roster:?}"));
        }
    }
    Ok(sha256)
}
