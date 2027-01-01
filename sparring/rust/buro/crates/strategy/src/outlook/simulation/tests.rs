use super::*;
use crate::outlook::{Project, plan};

fn scenario() -> Input {
    Input {
        field: 6800,
        cash: 3500,
        capacity: 1000,
        mining: 900,
        stock: 6200,
        can_attack: true,
        can_contain: true,
        travel: 240,
        control_travel: Some(160),
        enemy_field: 3000,
        enemy_income: 1200,
        enemy_capacity: 1500,
        enemy_reserve: 900,
        target_value: 14000,
        contest: 6200,
        weights: [4, 3, 2],
        projects: [
            Some(Project {
                cost: 900,
                build: 400,
                extra_income: 600,
                ..Default::default()
            }),
            None,
            None,
        ],
        ..Default::default()
    }
}

#[test]
fn paired_scripts_keep_the_live_decision_and_pay_for_every_step() {
    let mut input = scenario();
    let p = plan(&input).unwrap();
    let before = p.clone();
    let a = p.compare(LIMIT).unwrap();
    assert_eq!(a.rows.len(), 4);
    assert_eq!(a.rows[0], 0);
    assert_eq!(a.steps, LIMIT);
    assert_eq!(a.payoff.len(), a.rows.len());
    assert!(a.payoff.iter().all(|row| row.len() == REPLIES.len()));
    assert_eq!(p.compare(a.steps - 1), Err(Skip::Budget));
    assert_eq!(p.compare(0), Err(Skip::Budget));
    assert_eq!(p.compare(a.steps), Ok(a));
    assert_eq!(p, before);
    input.weights = [0, 1, 0];
    let b = plan(&input).unwrap().compare(LIMIT / 3).unwrap();
    assert_eq!(b.steps, LIMIT / 3);
}

#[test]
fn only_observed_contact_can_change_recall_behavior() {
    let p = scenario();
    let mut r = Response {
        policy: OpponentReaction::FullRecall,
        contact: false,
    };
    let mut s = Response {
        policy: OpponentReaction::PartialIntercept,
        contact: false,
    };
    assert_eq!(r.dispatch(18), (12, true));
    assert_eq!(r.dispatch(18), s.dispatch(18));
    let mut state = State::start(&p, 0);
    let distant = Input {
        travel: PERIOD + 45,
        ..p
    };
    r.contact = state.step(&distant, Goal::Attack, Goal::Attack, 0, 0, Some(r));
    assert!(!r.contact);
    assert_eq!(r.dispatch(18), s.dispatch(18), "the march is still hidden");
    r.contact = state.step(&distant, Goal::Attack, Goal::Attack, 1, 0, Some(r));
    s.contact = r.contact;
    assert!(r.contact);
    assert_eq!(r.dispatch(18), (0, false));
    assert_eq!(s.dispatch(18), (6, true));
    let hold = Alternative::default();
    assert_eq!(
        rollout(&p, &hold, r.policy, &mut Work::default()),
        rollout(&p, &hold, s.policy, &mut Work::default())
    );
    let attack = Alternative {
        path: [Goal::Attack; DEPTH],
        maneuvers: [Goal::Attack; DEPTH],
        ..Default::default()
    };
    assert_ne!(
        rollout(&p, &attack, r.policy, &mut Work::default()),
        rollout(&p, &attack, s.policy, &mut Work::default())
    );
}

#[test]
fn declines_invalid_stale_unopposed_and_truncated_comparisons() {
    let mut p = scenario();
    assert_eq!(Plan::default().compare(LIMIT), Err(Skip::Invalid));
    p.third_party = 1;
    assert_eq!(plan(&p).unwrap().compare(LIMIT), Err(Skip::ThirdParty));
    p.third_party = 0;
    p.travel = PERIOD * 2;
    assert_eq!(plan(&p).unwrap().compare(LIMIT), Err(Skip::Horizon));
    p.travel = 120;
    let mut good = plan(&p).unwrap();
    assert!(good.compare(LIMIT).is_ok());
    good.roots[0].maneuvers[0] = Goal::Technology;
    assert_eq!(good.compare(LIMIT), Err(Skip::Invalid));
    p.enemy_field = 0;
    assert_eq!(plan(&p).unwrap().compare(LIMIT), Err(Skip::NoContact));
    p.enemy_field = 3500;
    p.can_attack = false;
    p.can_contain = false;
    p.projects = [None; 3];
    assert_eq!(plan(&p).unwrap().compare(LIMIT), Err(Skip::NoChoice));
    p.can_attack = true;
    assert!(plan(&p).unwrap().compare(LIMIT).is_ok());
}

#[test]
fn lost_projects_are_cancelled_after_commitment_without_inventing_new_funds() {
    let mut p = scenario();
    let mut work = Work::default();
    let alt = Alternative {
        path: [Goal::Expand; DEPTH],
        ..Default::default()
    };
    let fixed = Alternative {
        path: [Goal::Expand, Goal::Secure, Goal::Secure],
        ..Default::default()
    };
    let x = rollout(&p, &alt, REPLIES[0], &mut work).unwrap();
    assert_eq!(work.contingencies, 6);
    assert_eq!(rollout(&p, &fixed, REPLIES[0], &mut work).unwrap(), x);
    p.projects = [None; 3];
    assert_eq!(
        rollout(&p, &fixed, REPLIES[0], &mut work),
        Err(Skip::Invalid)
    );
}
