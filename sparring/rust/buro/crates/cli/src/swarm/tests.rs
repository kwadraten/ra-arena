use super::*;

#[test]
fn three_barracks_come_before_the_refinery() {
    assert_eq!(next(0, 0, HALLS), Some(Kind::Barracks));
    assert_eq!(next(2, 1, HALLS), Some(Kind::Barracks));
    assert_eq!(next(3, 0, HALLS), Some(Kind::Refinery));
    assert_eq!(next(3, 1, HALLS), None);
}

const OPEN: (bool, bool) = (false, false);
const REACH: (bool, bool) = (true, false);
const CLOSED: (bool, bool) = (false, true);

#[test]
fn a_man_walks_digs_in_before_his_enemy_and_stays_while_he_has_a_target() {
    assert_eq!(act(false, None, false, None, OPEN), Act::Walk);
    assert_eq!(act(false, Some(HUNT + 1), false, None, OPEN), Act::Walk);
    assert_eq!(act(false, Some(HUNT), false, None, OPEN), Act::Hunt);
    assert_eq!(act(false, Some(DIG), false, None, OPEN), Act::Toggle);
    assert_eq!(act(true, Some(DIG), true, Some(900), OPEN), Act::Stay);
    // The next one comes in a moment.
    assert_eq!(act(true, Some(GUARDED), false, Some(64), OPEN), Act::Stay);
}

#[test]
fn a_man_who_hits_nobody_gets_up_and_does_not_lie_down_again_at_once() {
    // The enemy sits in a bunker, where no rifle can hit him.
    let bunker = Some(9);
    let turn = act(true, bunker, false, Some(REST_UP), OPEN);
    assert_eq!(turn, Act::Toggle);
    assert_eq!(act(false, bunker, false, Some(TURN), OPEN), Act::Walk);
    assert_eq!(act(false, bunker, false, Some(REST_UP), OPEN), Act::Toggle);
    assert_eq!(act(true, None, false, Some(TURN), OPEN), Act::Toggle);
}

#[test]
fn a_house_is_shot_at_lying_down_and_a_closed_wall_only_watched() {
    assert_eq!(act(false, None, false, Some(TURN), REACH), Act::Toggle);
    assert_eq!(act(true, None, false, Some(TURN), REACH), Act::Shoot);
    assert_eq!(act(true, None, true, Some(TURN), REACH), Act::Stay);
    assert_eq!(act(false, None, false, Some(TURN), CLOSED), Act::Toggle);
    assert_eq!(act(true, None, false, Some(9_000), CLOSED), Act::Stay);
}

#[test]
fn a_house_that_takes_no_harm_is_given_up() {
    let mut s = Swarm::default();
    assert!(!s.futile((Cell(10, 10), "yard"), 100, 8, 0, 1_000));
    assert!(!s.futile((Cell(10, 10), "yard"), 100, 8, 0, 1_000 + FUTILE - 1));
    assert!(s.futile((Cell(10, 10), "yard"), 100, 8, 0, 1_000 + FUTILE));
    // It starts all over afterwards.
    assert!(!s.futile((Cell(10, 10), "yard"), 100, 8, 0, 1_016 + FUTILE));
}

#[test]
fn harm_another_house_and_too_few_men_start_the_clock_again() {
    let mut s = Swarm::default();
    assert!(!s.futile((Cell(10, 10), "yard"), 100, 8, 0, 0));
    assert!(!s.futile((Cell(10, 10), "yard"), 95, 8, 0, 400));
    assert!(
        !s.futile((Cell(10, 10), "yard"), 95, 8, 0, 400 + FUTILE - 1),
        "it burns"
    );
    assert!(!s.futile((Cell(10, 10), "power"), 100, 8, 0, 900));
    assert!(!s.futile((Cell(10, 10), "power"), 100, REST - 1, 0, 900 + FUTILE));
    assert!(
        !s.futile((Cell(10, 10), "power"), 100, 8, 0, 2_000),
        "they came back"
    );
    // The way around a wall takes twice as long.
    assert!(!s.futile((Cell(10, 10), "yard"), 100, 8, 4, 3_000));
    assert!(!s.futile((Cell(10, 10), "yard"), 100, 8, 4, 3_000 + FUTILE));
    assert!(s.futile((Cell(10, 10), "yard"), 100, 8, 4, 3_000 + 2 * FUTILE));
}

/// A yard of four by four cells at (10, 10) with walls on some of its sides.
fn places(wall: impl Fn(Cell) -> bool) -> Vec<Cell> {
    sides(Cell(10, 10), (4, 4), |_| true, wall)
}

#[test]
fn the_men_look_for_the_side_without_a_wall() {
    let all = places(|_| false);
    assert!(all.contains(&Cell(12, 9)) && all.contains(&Cell(12, 14)));
    assert!(!all.contains(&Cell(12, 12)), "inside the house");
    // A wall along the upper side.
    let below = places(|c| c.1 == 9 && (9..=14).contains(&c.0));
    assert!(!below.is_empty() && below.len() < all.len());
    assert!(!below.contains(&Cell(12, 8)), "right behind it");
    assert!(below.contains(&Cell(12, 14)));
    let ring = |c: Cell| gap(Cell(10, 10), (4, 4), c) == 1;
    assert!(places(ring).is_empty(), "walls all around");
    let gate = Cell(12, 9);
    let through = places(|c| ring(c) && c != gate);
    assert!(through.contains(&gate) || through.contains(&Cell(12, 8)));
    assert!(!through.contains(&Cell(12, 15)));
}

#[test]
fn nobody_is_sent_to_a_place_that_he_cannot_reach() {
    let west = sides(Cell(10, 10), (4, 4), |c| c.0 < 10, |_| false);
    assert!(!west.is_empty() && west.iter().all(|c| c.0 < 10));
}

#[test]
fn a_place_takes_only_a_few_men_and_each_keeps_his_own() {
    let mut s = Swarm::default();
    let (near, far) = (Cell(1, 0), Cell(5, 0));
    let men = [1, 2, 3, 4].map(|id| s.post(Actor(id), Cell(0, 0), &[near, far]));
    assert_eq!(men, [Some(near), Some(near), Some(near), Some(far)]);
    assert_eq!(s.post(Actor(4), Cell(0, 0), &[near, far]), Some(far));
    assert_eq!(s.post(Actor(5), Cell(0, 0), &[near]), None, "it is full");
    assert_eq!(s.post(Actor(6), Cell(0, 0), &[]), None);
}

#[test]
fn a_breaker_lies_only_in_front_of_a_wall() {
    assert!(turns(false, Some(BLAST.0)) && !turns(true, Some(BLAST.0)));
    assert!(!turns(false, Some(BLAST.0 + 1)), "still on his way");
    assert!(!turns(true, Some(BLAST.1)) && turns(true, Some(BLAST.1 + 1)));
    // No wall is left, so he goes on with the others.
    assert!(turns(true, None) && !turns(false, None));
}

#[test]
fn the_way_to_a_house_is_measured_to_its_middle() {
    let yard = (Cell(10, 10), (4, 4));
    assert_eq!(middle(yard.0, yard.1, Cell(9, 11)), 25 + 1);
    assert_eq!(middle(yard.0, yard.1, Cell(14, 12)), 25 + 1);
    assert_eq!(middle(Cell(5, 5), (0, 0), Cell(4, 5)), 4, "a single cell");
}

#[test]
fn a_rejected_or_preempted_order_does_not_start_a_cooldown() {
    use crate::execute::Issued;
    let mut s = Swarm::default();
    let mut tasks = Activity::default();
    let mut orders = Dispatch::new();
    let id = Actor(7);
    for (frame, author, received, expected) in [
        (32, "swarm", false, None),
        (48, "retreat", true, None),
        (64, "swarm", true, Some(64)),
        (80, "swarm", false, Some(64)),
        (96, "swarm", true, Some(96)),
    ] {
        tasks.authors.insert(id, author);
        orders.clear();
        if received {
            orders.insert(id, Issued::Deploy);
        }
        s.pending.push((id, Pace::Turn));
        s.submitted(frame, &tasks, &orders);
        assert_eq!(s.turned.get(&id).copied(), expected, "frame {frame}");
        assert!(s.shots.is_empty());
        assert!(s.pending.is_empty());
        assert_eq!(tasks.verified, 0, "receipt with no observed deployment");
    }
    s.pending.push((id, Pace::Shot));
    s.submitted(144, &tasks, &orders);
    assert!(
        s.shots.is_empty(),
        "a turn receipt cannot acknowledge a shot"
    );
    orders.insert(id, Issued::Fire(Some(Cell(10, 12))));
    s.pending.push((id, Pace::Shot));
    s.submitted(160, &tasks, &orders);
    assert_eq!(s.shots[&id], 160);
    orders.insert(id, Issued::Other);
    s.pending.push((id, Pace::Turn));
    s.submitted(176, &tasks, &orders);
    assert_eq!(s.turned[&id], 96);
}

#[test]
fn another_house_of_the_same_type_starts_a_fresh_siege() {
    let mut s = Swarm::default();
    assert!(!s.futile((Cell(1, 2), "barracks"), 100, REST, 0, 128));
    assert!(!s.futile((Cell(3, 4), "barracks"), 100, REST, 0, 128 + FUTILE));
    assert!(s.futile((Cell(3, 4), "barracks"), 100, REST, 0, 128 + 2 * FUTILE));
}
