use super::*;

#[test]
fn a_full_party_and_one_on_its_way_need_nothing() {
    assert_eq!(lacks(5, 0, 0, 0), (true, true));
    assert_eq!(lacks(5, 5, 1, 0), (false, true));
    assert_eq!(lacks(5, 5, 5, 0), (false, false));
    assert_eq!(lacks(5, 0, 0, 2), (false, false), "the cars come back");
    assert_eq!(lacks(0, 0, 0, 0), (false, false), "nothing left to take");
}

fn goal(x: i32, kind: Kind, id: &str) -> Goal<'_> {
    Goal {
        at: Cell(x, 0),
        shape: (3, 3),
        kind,
        id,
    }
}

#[test]
fn each_car_gets_its_own_house_and_the_yard_never_waits() {
    let goals = [
        goal(10, Kind::Power, "p"),
        goal(20, Kind::Factory, "f"),
        goal(30, Kind::ConYard, "y"),
    ];
    let names = |from: &[Cell]| -> Vec<&str> {
        (assign(from, &goals).into_iter())
            .map(|g| g.map_or("none", |g| g.id))
            .collect()
    };
    assert_eq!(names(&[Cell(0, 0)]), ["y"]);
    assert_eq!(names(&[Cell(0, 0), Cell(9, 0)]), ["f", "y"]);
    let four = [Cell(0, 0), Cell(1, 0), Cell(2, 0), Cell(3, 0)];
    assert_eq!(names(&four), ["y", "p", "f", "y"], "the last one helps");
    assert!(assign(&four, &[]).iter().all(Option::is_none));
}

#[test]
fn a_man_on_foot_takes_the_closest_door_and_leaves_no_house_to_two() {
    // The first man is closer to both houses, the second one only to the last.
    assert_eq!(pair(&[vec![2, 5], vec![9, 6]]), [Some(0), Some(1)]);
    assert_eq!(pair(&[vec![4, 5], vec![1, 6]]), [Some(1), Some(0)]);
    assert_eq!(pair(&[vec![4], vec![1]]), [None, Some(0)], "one house");
    assert_eq!(pair(&[vec![], vec![]]), [None, None]);
}
