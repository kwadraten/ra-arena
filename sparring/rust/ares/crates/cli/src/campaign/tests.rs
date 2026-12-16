use super::*;
fn after_loss(assets: &[&str], credits: i32, army: usize, hp: i32) -> Phase {
    let buildings = assets
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"type":c,"id":format!("b{i}"),"x":3+i,"y":2,"health":hp}))
        .collect::<Vec<_>>();
    let units = (0..army)
        .map(|i| json!({"id":format!("u{i}"),"type":"HTNK","x":i+4,"y":5}))
        .collect::<Vec<_>>();
    let v = json!({"tick":1000,"frame":16000,"rally":[8,7],"units":units,"buildings":buildings,
        "actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],"economy":{"credits":credits}});
    let w = World::read(&v).unwrap();
    let b = crate::rules::tests::compile(
        "[VehicleTypes]\n12=HTNK\n[HTNK]\nSpeed=6\nCost=900\nPrimary=Gun\n",
    );
    let policy = Policy::default();
    let intel = Intel::read(&w, &b, policy);
    Director::default()
        .decide(&w, &Geography::default(), &b, &intel, policy)
        .phase
}
#[test]
fn existing_funded_lines_outlive_their_construction_yard() {
    assert_eq!(after_loss(&["NAWEAP"], 3000, 3, 100), Phase::Regroup);
    assert_eq!(after_loss(&["NAWEAP"], 3000, 6, 100), Phase::Advance);
    assert_eq!(after_loss(&["NAWEAP"], 3000, 6, 50), Phase::Contain);
    assert_eq!(after_loss(&["NAHAND", "CAOILD"], 0, 1, 100), Phase::Regroup);
    assert_eq!(
        after_loss(&["NAWEAP", "NADEPT"], 3000, 6, 100),
        Phase::Rebuild
    );
    assert_eq!(after_loss(&["NAWEAP"], 0, 2, 100), Phase::Finish);
    assert_eq!(after_loss(&[], 3000, 2, 100), Phase::Finish);
}
