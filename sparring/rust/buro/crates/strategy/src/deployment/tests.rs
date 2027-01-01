use super::*;

fn site(x: i32, task: Task) -> Site {
    Site {
        at: (x, 10),
        exposure: 0,
        task,
    }
}

#[test]
fn camp_trades_supply_against_home_and_moving_cost() {
    let camp = |x, goal, supply, shift, prepared| {
        site(
            x,
            Task::Camp {
                goal,
                supply,
                home: x,
                shift,
                prepared,
            },
        )
    };
    for (ready, shift, expected) in [(false, 0, 10), (true, 0, 18), (true, 8, 10)] {
        let sites = [camp(10, 48, 12, 0, ready), camp(18, 40, 6, shift, ready)];
        assert_eq!(choose(select, &sites), Some((expected, 10)), "{sites:?}");
    }
}

#[test]
fn guard_breaks_ties_by_offset_then_coordinates() {
    let post = |x, offset_sq, rise| {
        site(
            x,
            Task::Guard {
                offset_sq,
                rise,
                weight: 32,
            },
        )
    };
    let mut sites = [
        post(8, 5, 2),
        post(12, 4, 2),
        post(10, 4, 2),
        post(11, 0, 0),
    ];
    assert_eq!(choose(select, &sites), Some((10, 10)));
    sites.reverse();
    assert_eq!(choose(select, &sites), Some((10, 10)));
    sites[1].exposure = 50;
    assert_eq!(choose(select, &sites), Some((12, 10)));
}

#[test]
fn replacement_cannot_invent_positions_or_keep_a_stale_index() {
    let sites = [
        site(5, Task::Fallback { goal: 20 }),
        site(10, Task::Fallback { goal: 15 }),
    ];
    let first: Select = |_| Some(0);
    assert_eq!(choose(select, &sites), Some((10, 10)));
    assert_eq!(choose(first, &sites), Some((5, 10)));
    assert_eq!(choose(first, &[]), None);
    assert_eq!(choose(|_| Some(usize::MAX), &sites), Some((5, 10)));
    assert_eq!(choose(|_| None, &sites), Some((5, 10)));
    assert_eq!(choose(first, &[sites[0]; LIMIT + 1]), None);
    assert_eq!(choose(first, &[sites[0]; LIMIT]), Some((5, 10)));
    let bad = site(-1, Task::Fallback { goal: 0 });
    assert_eq!(choose(first, &[bad]), None);
    assert_eq!(choose(first, &[bad, sites[1]]), Some((10, 10)));
    assert_eq!(choose(select, &[bad, sites[1]]), Some((10, 10)));
    assert_eq!(choose(first, &sites[1..]), Some((10, 10)));
}
