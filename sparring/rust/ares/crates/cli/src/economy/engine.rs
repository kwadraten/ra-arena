//! Rivals that the engine runs. Such a house starts with several times the
//! usual bank, but it spends the money only as fast as its yards work. An
//! Allied one owns half a dozen soldiers for the first five thousand frames,
//! so an early crowd meets nobody, and every later battle is lost to the bank.
use super::*;

/// Whether every rival still standing is run by the engine. The players' list
/// says so in public, and the belief about the rival's bank rests on it too.
pub(crate) fn mechanical(t: &Turn) -> bool {
    engine_run(list(t.w.view, "players"))
}

fn engine_run(players: &[serde_json::Value]) -> bool {
    let mut foes = players
        .iter()
        .filter(|p| p["own"] == false && p["defeated"] != true)
        .peekable();
    foes.peek().is_some() && foes.all(|p| p["human"] == false)
}

/// Whether such a house belongs to a side that trains conscripts. Its barracks
/// turns out one every 64 frames from the first minute on.
pub(crate) fn conscripts(t: &Turn) -> bool {
    mechanical(t) && drills(list(t.w.view, "players"))
}

pub(super) fn drills(players: &[serde_json::Value]) -> bool {
    const SOVIET: [&str; 4] = ["Russians", "Confederation", "Africans", "Arabs"];
    players
        .iter()
        .any(|p| p["own"] == false && p["defeated"] != true && SOVIET.contains(&text(p, "country")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn conscripts_come_from_soviet_houses_only() {
        let foe = |country: &str| json!({"own": false, "human": false, "country": country});
        let own = json!({"own": true, "human": true, "country": "Arabs"});
        assert!(drills(&[own.clone(), foe("Russians")]));
        assert!(!drills(&[own.clone(), foe("Americans")]));
        assert!(!drills(&[own.clone(), foe("YuriCountry")]));
        assert!(
            !drills(std::slice::from_ref(&own)),
            "the own side does not count"
        );
        let mut gone = foe("Arabs");
        gone["defeated"] = json!(true);
        assert!(!drills(&[own, gone, foe("French")]));
    }

    #[test]
    fn only_a_field_of_engine_houses_counts() {
        let own = json!({"own": true, "human": true});
        let engine = json!({"own": false, "human": false});
        let bot = json!({"own": false, "human": true});
        let gone = json!({"own": false, "human": true, "defeated": true});
        assert!(engine_run(&[own.clone(), engine.clone()]));
        assert!(!engine_run(&[own.clone(), bot.clone()]));
        assert!(!engine_run(&[own.clone(), engine.clone(), bot]));
        assert!(engine_run(&[own.clone(), engine, gone]));
        assert!(!engine_run(&[own]), "nobody is left to judge");
    }
}
