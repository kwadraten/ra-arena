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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
