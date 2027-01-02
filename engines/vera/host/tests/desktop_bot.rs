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
    .map(|report| report.to_string())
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
    let mut report = deploy(&retail, name).unwrap();
    if let Some(output) = std::env::var_os("ARENA_TEST_REPORT") {
        use std::io::Write;
        assert_eq!(name, "opening.wasm", "only the full opening tests movement");
        let binary = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        report["suite"] = "desktop-opening".into();
        report["probeSha256"] = vera20k_core::util::sha256::sha256_hex(&binary).into();
        let mut file = std::fs::File::create_new(output).unwrap();
        writeln!(file, "{report}").unwrap();
    }
    println!(
        "Both native bot seats passed, module {}",
        report["moduleSha256"]
    );
}

const OPENING_FRAMES: usize = 1600;

fn deploy(retail: &std::path::Path, name: &str) -> Result<serde_json::Value, String> {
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
                    policy: Default::default(),
                    file: name.into(),
                    sha256: sha256.clone(),
                })
                .collect(),
        )
        .unwrap();
    let seed = 498121141;
    let mut scene = load_session(retail, map, seed, launch)?;
    bot_files::set_bots_dir(None);
    let strategy = name == "opening.wasm";
    let mut before = std::collections::BTreeMap::new();
    let mut movement = [0; 2];
    let frames = if strategy { OPENING_FRAMES } else { 96 };
    for frame in 0..frames {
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
                for (id, e) in sim.entities().iter_sorted().filter(|(id, e)| {
                    !sim.entities().in_limbo(*id)
                        && e.owner() == owner
                        && sim.resolve(e.type_ref()) == "E1"
                }) {
                    // A second unit spawning elsewhere is not movement of the first.
                    let x = e.position.rx();
                    let start = before.entry((index, id)).or_insert(x);
                    movement[index] = movement[index].max(start.abs_diff(x));
                }
            }
        }
    }
    let sim = scene.sim();
    for name in ["Computer1", "Computer2"] {
        let house = sim.interner().get(name).unwrap();
        let roster: Vec<_> = sim
            .entities()
            .iter_sorted()
            .filter(|(id, e)| e.owner() == house && !sim.entities().in_limbo(*id))
            .map(|(_, e)| sim.resolve(e.type_ref()))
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
    if strategy && movement.iter().any(|&dx| dx < 3) {
        return Err(format!(
            "expected trained infantry to move: {before:?} {movement:?}"
        ));
    }
    Ok(serde_json::json!({
        "version": 1, "moduleSha256": sha256, "frames": frames, "seats": movement.len(),
        "map": map, "seed": seed, "maxDeltaX": movement, "trained": strategy.then_some("E1"),
    }))
}
