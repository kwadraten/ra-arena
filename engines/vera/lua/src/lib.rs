#![forbid(unsafe_code)]

pub mod log;
pub mod observation;
pub mod payload;
pub mod runtime;

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use crate::{
        log::StepLog,
        observation::{ActionDto, EconomyDto, EntityDto, ObservationDto, PlayerDto, SuperWeaponDto},
        payload::{BotMetadata, BotPayload},
        runtime::{ErrorCategory, LuaBot},
    };

    fn make_payload(files: &[(&str, &str)]) -> BotPayload {
        let mut map = BTreeMap::new();
        for (k, v) in files {
            map.insert((*k).to_string(), v.as_bytes().to_vec());
        }
        BotPayload::new(BotMetadata::default(), "main.lua".to_string(), true, map).unwrap()
    }

    #[test]
    fn declared_sides_metadata_matches_controller_validation() {
        for (json, valid) in [
            (r#"{}"#, true), (r#"{"sides":[0,9]}"#, true),
            (r#"{"sides":[]}"#, false), (r#"{"sides":[10]}"#, false),
            (r#"{"sides":[-1]}"#, false),
        ] {
            let metadata = serde_json::from_str(json).unwrap();
            let sources = BTreeMap::from([("main.lua".to_string(), b"return function() end".to_vec())]);
            assert_eq!(BotPayload::new(metadata, "main.lua".to_string(), true, sources).is_ok(), valid);
        }
    }

    fn sample_obs() -> ObservationDto {
        ObservationDto {
            tick: 2,
            frame: 32,
            rally: Some(vec![10, 10]),
            units: Some(vec![EntityDto {
                id: Some("u1".into()),
                x: 10,
                y: 10,
                category: Some("vehicle".into()),
                unit_type: Some("MTNK".into()),
                health: Some(100),
                mode: None,
                cargo: None,
                occupants: None,
                capacity: None,
                capabilities: Some(vec!["move".into(), "stop".into()]),
                owner: None,
            }]),
            economy: Some(EconomyDto {
                credits: 5000,
                power_output: 100,
                power_drain: 50,
            }),
            buildings: Some(vec![]),
            terrain: Some(vec![]),
            production: Some(vec![]),
            enemies: Some(vec![]),
            neutral_buildings: Some(vec![]),
            actions: Some(vec![
                ActionDto {
                    id: Some("wait".into()),
                    kind: Some("wait".into()),
                    unit: None,
                    x: None,
                    y: None,
                    action_type: None,
                    category: None,
                    target: None,
                },
                ActionDto {
                    id: Some("a2_0".into()),
                    kind: Some("move".into()),
                    unit: Some("u1".into()),
                    x: Some(12),
                    y: Some(12),
                    action_type: None,
                    category: None,
                    target: None,
                },
            ]),
            max_orders_per_step: 3,
            superweapons: Some(vec![SuperWeaponDto {
                kind_type: "NukeSpecial".into(),
                target: "cell".into(),
            }]),
            players: Some(vec![
                PlayerDto {
                    name: "Arena1".into(),
                    country: Some("Americans".into()),
                    human: true,
                    defeated: false,
                    own: true,
                },
                PlayerDto {
                    name: "Arabs".into(),
                    country: Some("Arabs".into()),
                    human: false,
                    defeated: false,
                    own: false,
                },
            ]),
        }
    }

    #[test]
    fn sandbox_and_api_work() {
        let payload = make_payload(&[(
            "main.lua",
            r#"
            return function(api)
                assert(io == nil and os == nil and debug == nil and package == nil)
                assert(dofile == nil and loadfile == nil and load == nil and collectgarbage == nil)
                assert(string.dump == nil)
                assert(type(require) == 'function')
                assert(bit32.band(6, 3) == 2)
                local ok = pcall(function() api.tick = 1 end)
                assert(not ok)
                assert(api.tick() == 2 and api.frame() == 32)
                assert(api.economy().credits == 5000)
                assert(api.unit('u1').type == 'MTNK')
                local roster = api.players()
                assert(#roster == 2 and roster[1].name == 'Arena1' and roster[1].own == true)
                assert(roster[2].name == 'Arabs' and roster[2].human == false and roster[2].country == 'Arabs')
                assert(api.unit('u1').owner == nil)
                return { api.order('move', 'u1', {x=15, y=16}), api.order('superweapon', 'NukeSpecial', {x=20, y=21}) }
            end
            "#,
        )]);
        let mut bot = LuaBot::load(&payload, true).unwrap();
        let res = bot.decide(&sample_obs()).unwrap();
        assert_eq!(
            res.actions,
            vec!["r:2:move:u1:15:16", "r:2:superweapon:NukeSpecial:20:21"]
        );
    }

    #[test]
    fn require_cycles_rejected() {
        let payload = make_payload(&[
            ("main.lua", "return require('loop')"),
            ("loop.lua", "return require('main')"),
        ]);
        let err = LuaBot::load(&payload, false).err().unwrap();
        assert_eq!(err.category, ErrorCategory::RuntimeError);
        assert!(err.message.contains("cyclic module dependency"));
    }

    #[test]
    fn budget_cannot_be_caught_by_pcall() {
        let payload = make_payload(&[(
            "main.lua",
            "return function(api) while true do pcall(function() while true do end end) end end",
        )]);
        let mut bot = LuaBot::load(&payload, false).unwrap();
        let err = bot.decide(&sample_obs()).err().unwrap();
        assert_eq!(err.category, ErrorCategory::CpuLimit);
    }

    #[test]
    fn step_log_truncates_safely() {
        let mut log = StepLog::new();
        log.begin();
        log.add_parts(&["🙂".repeat(2000)]);
        let lines = log.end().unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), 4092);
        assert!(log.truncated);
    }
}
