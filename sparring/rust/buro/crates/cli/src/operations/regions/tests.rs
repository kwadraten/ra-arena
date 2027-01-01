use super::*;

fn imported(rows: &[[i32; 5]]) -> Geography {
    let mut g = Geography::default();
    g.atlas.map_hash = "geometry".into();
    g.atlas.rules_hash = "rules".into();
    g.import(&json!({"schema":1,"source":"geometry","rules":"rules","theater":"test","rows":rows}))
        .unwrap();
    g
}

fn observe(g: &mut Geography, frame: u32, (x, y): Pos, cells: &str) {
    let v = json!({"tick":frame/16,"frame":frame,"rally":[8,7],"units":[],"buildings":[],
        "actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],
        "exploredTerrain":[{"x":x,"y":y,"cells":cells}]});
    g.update(&World::read(&v).unwrap());
}

#[test]
fn cropped_graph_keeps_centers_links_and_anchors_across_block_edges() {
    // Two banks linked by a bridge, a cliff two cells wide and six water cells.
    let g = imported(&[
        [10, 10, 3, 1, 0],
        [10, 13, 1, 8, 0],
        [10, 14, 3, 1, 3],
        [11, 10, 3, 1, 0],
        [11, 14, 3, 1, 3],
        [12, 10, 2, 1, 4],
        [12, 14, 3, 4, 0],
        [13, 14, 3, 4, 0],
        [97, 101, 1, 16, 63],
    ]);
    assert_eq!(Board::default().refresh_surface(&g), Some((17, 14)));
    let mut board = Board::default();
    board.rebuild(&g, 0);
    let graph = board.graph.as_ref().unwrap();
    assert_eq!(graph.components, 3);
    assert_eq!(graph.regions.iter().map(|r| r.cells).sum::<u16>(), 21);
    assert!(graph.regions[graph.at((13, 10)).unwrap()].bridge);
    assert_eq!(graph.anchor((18, 14), Domain::Water, 3), graph.at((16, 13)));
    assert_eq!(graph.at((101, 97)), None);
    let full = Graph::build(SIDE, SIDE, &board.surface).unwrap();
    for y in 0..=15 {
        for x in 0..=18 {
            assert_eq!(graph.at((x, y)), full.at((x, y)), "cell ({x},{y})");
        }
    }
    assert_eq!(graph.regions.len(), full.regions.len());
    for (i, (r, q)) in graph.regions.iter().zip(&full.regions).enumerate() {
        assert_eq!(
            (r.center, r.cells, r.domain, r.gate, r.bridge, r.component),
            (q.center, q.cells, q.domain, q.gate, q.bridge, q.component),
            "region {i}"
        );
        assert_eq!(r.links.len(), q.links.len(), "region {i}");
        for (a, b) in r.links.iter().zip(&q.links) {
            assert_eq!(
                (a.other, a.width, a.travel),
                (b.other, b.width, b.travel),
                "region {i}"
            );
        }
    }
}

#[test]
fn the_periodic_survey_still_discovers_and_loses_far_edges() {
    let mut g = Geography::default();
    let mut board = Board::default();
    board.rebuild(&g, 0);
    observe(&mut g, 496, (511, 7), "g");
    board.rebuild(&g, 511);
    assert!(board.graph.is_none());
    board.rebuild(&g, 512);
    let first = board.graph.clone().unwrap();
    assert_eq!(first.at((511, 7)), Some(0));
    board.rebuild(&g, 1024);
    assert!(Rc::ptr_eq(&first, board.graph.as_ref().unwrap()));
    observe(&mut g, 1536, (511, 7), "j");
    board.rebuild(&g, 1536);
    assert!(board.graph.is_none());
    assert!(board.history.is_empty());
    observe(&mut g, 2048, (8, 511), "i");
    board.rebuild(&g, 2048);
    let last = board.graph.as_ref().unwrap();
    assert_eq!(last.at((511, 7)), None);
    assert_eq!(last.at((8, 511)), Some(0));
    assert_eq!(last.regions[0].domain, Domain::Water);
}

#[test]
fn a_collapsed_bridge_outside_the_graph_still_reopens_immediately() {
    let mut g = imported(&[[7, 8, 3, 1, 0], [70, 81, 1, 8, 0]]);
    let mut board = Board::default();
    let bridge = (81, 70);
    observe(&mut g, 0, bridge, "j");
    board.rebuild(&g, 0);
    assert_eq!(board.graph.as_ref().unwrap().at(bridge), None);
    board.history[0].state = Control::Ours;
    for (frame, cells, open) in [(16, "g", true), (32, "j", false), (48, "g", true)] {
        observe(&mut g, frame, bridge, cells);
        board.rebuild(&g, frame);
        assert_eq!(
            board.graph.as_ref().unwrap().at(bridge).is_some(),
            open,
            "frame {frame}"
        );
        assert_eq!(board.history[0].state, Control::Ours, "frame {frame}");
    }
}
