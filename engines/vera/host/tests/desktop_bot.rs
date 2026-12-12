//! Exercise the actual VERA20K Bots folder and seat launch, without the Arena worker.
use vera20k_core::{
    bot_files,
    headless_scenario::{battle_session, load_session},
    skirmish_launch::{AiDifficulty, BotSeat, LaunchCountry},
};

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn browser_bots_deploy(strategy: bool) -> Result<String, String> {
    vera20k_core::bot_files::set_bots_dir(Some("/bots".into()));
    deploy(
        std::path::Path::new("/retail"),
        if strategy {
            "opening.wasm"
        } else {
            "minimal.wasm"
        },
    )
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
    println!("Both native bot seats passed, module {sha256}");
}

fn deploy(retail: &std::path::Path, name: &str) -> Result<String, String> {
    let sha256 = bot_files::digest_of(name).map_err(|e| e.to_string())?;
    let map = "XMP02T2.MAP";
    let mut launch = battle_session(map, &[(LaunchCountry::America, AiDifficulty::Easy); 2]);
    launch.options.unit_count = 0;
    launch.options.starting_credits = 10000;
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
    let mut scene = load_session(retail, map, 498121141, launch)?;
    bot_files::set_bots_dir(None);
    let strategy = name == "opening.wasm";
    let mut before = [None; 2];
    let mut moved = [false; 2];
    for frame in 0..if strategy { 1600 } else { 96 } {
        scene.tick();
        if let Some((_, Some(reason))) = scene
            .sim()
            .ext_modules()
            .status()
            .into_iter()
            .find(|(_, fault)| fault.is_some())
        {
            return Err(format!("frame {frame}: {reason}"));
        }
        if frame >= 1023 {
            let sim = scene.sim();
            for (index, house) in ["Computer1", "Computer2"].iter().enumerate() {
                let owner = sim.interner().get(house).unwrap();
                for e in sim.entities().values().filter(|e| {
                    !e.in_limbo() && e.owner() == owner && sim.resolve(e.type_ref()) == "E1"
                }) {
                    let pos = (e.position.rx(), e.position.ry());
                    let start = before[index].get_or_insert(pos);
                    moved[index] |= start.0.abs_diff(pos.0) >= 3;
                }
            }
        }
    }
    let sim = scene.sim();
    for name in ["Computer1", "Computer2"] {
        let house = sim.interner().get(name).unwrap();
        let roster: Vec<_> = sim
            .entities()
            .values()
            .filter(|e| e.owner() == house && !e.in_limbo())
            .map(|e| sim.resolve(e.type_ref()))
            .collect();
        if !roster.contains(&"GACNST")
            || strategy
                && !["GAPOWR", "GAPILE", "E1"]
                    .iter()
                    .all(|ty| roster.contains(ty))
        {
            return Err(format!("{name}: {roster:?}"));
        }
    }
    if strategy && moved != [true, true] {
        return Err(format!(
            "expected trained infantry to move: {before:?} {moved:?}"
        ));
    }
    Ok(sha256)
}
