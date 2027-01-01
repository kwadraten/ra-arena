//! What players know about a map before the first cell is revealed. A page is
//! used only when the public name and the public size agree. Every other map
//! follows the standard opening, which learns the ground by looking at it.
use crate::world::{Cell, num, text};
use serde_json::Value;

/// A starting cell and the cell where its construction vehicle unfolds.
type Drive = ((i32, i32), (i32, i32));

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    /// Public file name in capitals, without its extension.
    name: &'static str,
    /// Water parts the starting places from each other.
    pub sea: bool,
    /// Every starting cell of the map.
    starts: &'static [(i32, i32)],
    /// Starts that public duels put against each other. The published fixtures
    /// name them, so they are the first guess and nothing more than that.
    duels: &'static [Drive],
    /// Where the construction vehicle of each starting place unfolds, if a
    /// short drive beats the starting cell itself.
    camps: &'static [Drive],
    /// The field that decides the map, and where each start unfolds beside it.
    heart: Option<Heart>,
    /// Starts and the oil derricks that an engineer reaches from them on foot.
    /// The capture pays the engineer back twice, so they come before the
    /// second refinery.
    wells: &'static [Drive],
    /// Derricks on the islets in between. Only a boat gets there.
    islets: &'static [(i32, i32)],
    /// Other neutral buildings that serve whoever takes them.
    tech: &'static [(&'static str, (i32, i32))],
    /// Middle of each ore field with its value, for maps on which a boat
    /// decides who gets the fields of the empty seats.
    lodes: &'static [((i32, i32), i32)],
}

/// A rich field in the middle. With starting units the yard goes there first.
/// Without them the vehicle would drive alone, so the plant at home comes
/// first and the yard follows with the first tanks.
#[derive(Debug, PartialEq, Eq)]
pub struct Heart {
    ore: (i32, i32),
    pads: &'static [Drive],
    /// Start and pad half way to the middle, and the field there, for whoever is
    /// too far from the middle to be there in time.
    halts: &'static [(Drive, (i32, i32))],
}

/// A construction vehicle this close to a listed start belongs to it.
const NEAR: i32 = 5;

/// Cells to the middle beyond which the yard stays at home without starting
/// units. It arrives with the first column of the rival, and two places sixty
/// cells apart need two armies.
const HAUL: i32 = 55;

/// No listed derrick lies farther from its start.
pub const WELL: i32 = 40;

const PAGES: &[Page] = &[
    // From these camps a shipyard fits into the open water at once, while the
    // starting cells lie two or three buildings too far inland.
    Page {
        name: "XTSUNAMI",
        sea: true,
        starts: &[(56, 99), (100, 58), (134, 98), (106, 141)],
        duels: &[((56, 99), (134, 98)), ((100, 58), (106, 141))],
        camps: &[
            ((56, 99), (57, 106)),
            ((100, 58), (106, 55)),
            ((134, 98), (131, 106)),
            ((106, 141), (107, 145)),
        ],
        heart: None,
        wells: &[
            ((56, 99), (50, 106)),
            ((56, 99), (51, 109)),
            ((100, 58), (84, 52)),
            ((100, 58), (86, 49)),
            ((134, 98), (143, 93)),
            ((134, 98), (145, 96)),
            ((106, 141), (100, 149)),
            ((106, 141), (83, 136)),
        ],
        islets: &[],
        tech: &[],
        lodes: &[
            ((62, 83), 40_250),
            ((99, 47), 23_675),
            ((144, 86), 21_950),
            ((118, 134), 20_300),
            ((93, 136), 19_325),
            ((96, 66), 18_975),
            ((141, 112), 17_825),
        ],
    },
    Page {
        name: "XMP21S2",
        sea: true,
        starts: &[(67, 81), (135, 102)],
        duels: &[],
        camps: &[((67, 81), (74, 79)), ((135, 102), (142, 110))],
        heart: None,
        wells: &[],
        islets: &[
            (98, 79),
            (90, 106),
            (61, 119),
            (119, 139),
            (111, 56),
            (92, 34),
            (25, 101),
            (91, 166),
        ],
        tech: &[],
        lodes: &[
            ((125, 108), 21_825),
            ((68, 90), 21_800),
            ((83, 142), 15_275),
            ((68, 65), 13_800),
            ((154, 106), 12_750),
        ],
    },
    Page {
        name: "XMP10S4",
        sea: true,
        starts: &[(125, 81), (84, 40), (44, 87), (80, 124)],
        duels: &[((125, 81), (44, 87)), ((84, 40), (80, 124))],
        camps: &[
            ((84, 40), (88, 42)),
            ((44, 87), (44, 83)),
            ((80, 124), (82, 127)),
        ],
        heart: None,
        wells: &[],
        // Six of them stand on the empty island in the middle.
        islets: &[
            (72, 73),
            (78, 72),
            (71, 79),
            (96, 95),
            (90, 96),
            (97, 90),
            (112, 51),
            (56, 116),
        ],
        tech: &[],
        lodes: &[],
    },
    // It is played as a sea map, but a road joins the two western starts, and
    // vehicles took it from both ends. No derricks stand here.
    Page {
        name: "XMP23T4",
        sea: false,
        starts: &[(103, 46), (33, 101), (96, 140), (153, 84)],
        duels: &[],
        camps: &[],
        heart: None,
        wells: &[],
        islets: &[],
        tech: &[],
        lodes: &[],
    },
    // The gems in the middle are worth about twice the ore next to any start.
    Page {
        name: "XMP32S8",
        sea: false,
        starts: &[
            (39, 82),
            (88, 34),
            (151, 119),
            (87, 157),
            (50, 121),
            (119, 152),
            (146, 76),
            (120, 83),
        ],
        duels: &[((39, 82), (146, 76)), ((88, 34), (87, 157))],
        camps: &[],
        heart: Some(Heart {
            ore: (93, 89),
            pads: &[
                ((39, 82), (90, 78)),
                ((88, 34), (90, 78)),
                ((151, 119), (100, 82)),
                ((87, 157), (83, 96)),
                ((50, 121), (81, 88)),
                ((119, 152), (100, 82)),
                ((146, 76), (100, 82)),
                ((120, 83), (100, 82)),
            ],
            // From the south it is eighty cells to the middle. At home the next
            // field lies twenty-four cells away, and five of eight matches were
            // lost there against none from the other starts. The largest field
            // of the south has a flat terrace beside it.
            halts: &[
                (((87, 157), (79, 122)), (92, 125)),
                (((119, 152), (148, 140)), (139, 136)),
                (((151, 119), (148, 140)), (139, 136)),
            ],
        }),
        wells: &[],
        islets: &[],
        tech: &[],
        lodes: &[],
    },
    // Neither a derrick nor any other neutral building stands here.
    Page {
        name: "TOUROFEGYPT",
        sea: false,
        starts: &[(22, 72), (41, 91), (62, 111), (72, 22), (91, 41), (111, 61)],
        duels: &[((41, 91), (91, 41))],
        camps: &[],
        heart: None,
        wells: &[],
        islets: &[],
        tech: &[],
        lodes: &[],
    },
    // Two derricks lie behind each base, out of sight and off every road.
    Page {
        name: "XHAILMARY",
        sea: false,
        starts: &[(79, 109), (89, 61)],
        duels: &[],
        camps: &[],
        heart: None,
        wells: &[
            ((79, 109), (79, 144)),
            ((79, 109), (89, 144)),
            ((89, 61), (88, 24)),
            ((89, 61), (78, 24)),
        ],
        islets: &[],
        tech: &[],
        lodes: &[],
    },
    // One derrick stands in view of each base, the other one on its flank.
    Page {
        name: "PCOFDUNE",
        sea: false,
        starts: &[(56, 81), (82, 54)],
        duels: &[],
        camps: &[],
        heart: None,
        wells: &[
            ((56, 81), (56, 67)),
            ((56, 81), (74, 85)),
            ((82, 54), (68, 55)),
            ((82, 54), (86, 73)),
        ],
        islets: &[],
        tech: &[("CAAIRP", (49, 48))],
        lodes: &[],
    },
];

#[derive(Default)]
pub struct Playbook {
    page: Option<&'static Page>,
    oil_only: bool,
    ore_seen: bool,
    /// Units that every seat owns besides its construction vehicle.
    pub escorted: bool,
    /// Whether a lone yard only drives as far as its men can follow.
    pub brief: bool,
    /// Whether it goes half way instead of staying at home then.
    pub halfway: bool,
}

fn find(name: &str) -> Option<&'static Page> {
    let name = name.to_ascii_uppercase();
    let stem = [".MAP", ".YRM", ".MPR"]
        .iter()
        .find_map(|x| name.strip_suffix(x))
        .unwrap_or(&name);
    PAGES.iter().find(|p| p.name == stem)
}

/// The entry of the start next to `at`.
fn of_start(table: &[Drive], at: Cell) -> Option<Cell> {
    table
        .iter()
        .map(|&((x, y), (a, b))| (Cell(x, y).d(at), Cell(a, b)))
        .filter(|x| x.0 <= NEAR * NEAR)
        .min_by_key(|x| x.0)
        .map(|x| x.1)
}

impl Playbook {
    pub fn announce(&mut self, info: &Value) {
        if let Some(map) = info.get("map").filter(|v| !v.is_null()) {
            self.page = find(text(map, "name"));
            // The ore-tree edition has the same dimensions and also starts
            // empty. Only the original has no way to generate ore.
            self.oil_only = text(map, "name").eq_ignore_ascii_case("YiKuaiDi.yrm")
                && num(map, "width") == Some(50)
                && num(map, "height") == Some(54);
        }
        if let Some(n) = num(&info["initialOptions"], "unitCount") {
            self.escorted = n > 0;
        }
    }

    /// A same-name custom map can contradict the page. Losing the satellite
    /// afterwards must not make us forget a deposit we actually saw.
    pub fn oil_only(&mut self, has_ore: bool) -> bool {
        self.ore_seen |= has_ore;
        self.oil_only && !self.ore_seen
    }

    /// All starting cells, if the own one is among them. A map that only
    /// borrows the name has other ones.
    pub fn starts(&self, at: Cell) -> Vec<Cell> {
        let all = self.page.map_or(&[][..], |p| p.starts);
        let all: Vec<Cell> = all.iter().map(|&(x, y)| Cell(x, y)).collect();
        if all.iter().any(|p| p.d(at) <= NEAR * NEAR) {
            all
        } else {
            vec![]
        }
    }

    /// The start that public duels put against this one.
    pub fn rival(&self, at: Cell) -> Option<Cell> {
        let duels = self.page?.duels;
        let back: Vec<Drive> = duels.iter().map(|&(a, b)| (b, a)).collect();
        of_start(duels, at).or_else(|| of_start(&back, at))
    }

    /// Where to unfold when the vehicle still stands at its starting place.
    pub fn camp(&self, at: Cell) -> Option<Cell> {
        if self.escorted
            && let Some((_, pad)) = self.heart(at)
        {
            return Some(pad);
        }
        of_start(self.page?.camps, at)
    }

    /// The central field before accounting for a shorter route.
    pub(crate) fn middle(&self, at: Cell) -> Option<(Cell, Cell)> {
        let heart = self.page?.heart.as_ref()?;
        Some((Cell(heart.ore.0, heart.ore.1), of_start(heart.pads, at)?))
    }

    /// The field in the middle and the pad beside it, seen from a start.
    pub fn heart(&self, at: Cell) -> Option<(Cell, Cell)> {
        let (ore, pad) = self.middle(at)?;
        let far = self.brief && !self.escorted && at.d(pad) > HAUL * HAUL;
        if !far {
            return Some((ore, pad));
        }
        let heart = self.page?.heart.as_ref()?;
        let mut halts = heart.halts.iter().filter(|_| self.halfway);
        let &((_, pad), ore) = halts.find(|((s, _), _)| Cell(s.0, s.1).d(at) <= NEAR * NEAR)?;
        Some((Cell(ore.0, ore.1), Cell(pad.0, pad.1)))
    }

    /// Derricks within a walk of this start.
    pub fn wells(&self, at: Cell) -> Vec<Cell> {
        self.page.map_or(vec![], |p| {
            p.wells
                .iter()
                .filter(|((x, y), _)| Cell(*x, *y).d(at) <= NEAR * NEAR)
                .map(|&(_, (x, y))| Cell(x, y))
                .collect()
        })
    }

    /// Derricks that a boat from this start can fetch. The page lists starts
    /// that it knows, and nobody else gets directions. `seats` also counts the
    /// starts whose vehicle unfolds on the spot: one of them never sent a boat.
    pub fn islets(&self, at: Cell, seats: bool) -> Vec<Cell> {
        self.page
            .filter(|p| {
                of_start(p.camps, at).is_some() || seats && p.sea && !self.starts(at).is_empty()
            })
            .map_or(vec![], |p| {
                // The derricks of a start that nobody took are free as well.
                let others = p
                    .wells
                    .iter()
                    .filter(|((x, y), _)| p.sea && Cell(*x, *y).d(at) > NEAR * NEAR)
                    .map(|x| &x.1);
                p.islets
                    .iter()
                    .chain(others)
                    .map(|&(x, y)| Cell(x, y))
                    .collect()
            })
    }

    /// Neutral buildings other than derricks, for a start that the page knows.
    pub fn tech(&self, at: Cell) -> Vec<(&'static str, Cell)> {
        self.page
            .filter(|_| !self.starts(at).is_empty())
            .map_or(vec![], |p| {
                p.tech.iter().map(|&(c, (x, y))| (c, Cell(x, y))).collect()
            })
    }

    /// Ore fields of the whole map with their value at the start.
    pub fn lodes(&self) -> Vec<(Cell, i64)> {
        let listed = self.page.map_or(&[][..], |p| p.lodes);
        listed
            .iter()
            .map(|&((x, y), ore)| (Cell(x, y), i64::from(ore)))
            .collect()
    }

    pub fn sea(&self) -> bool {
        self.page.is_some_and(|p| p.sea)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn oil_only_production_keeps_the_unlock_and_respects_new_ore_even_after_shroud() {
        for (name, width, dry) in [
            ("YiKuaiDi.yrm", 50, true),
            ("yikuaidi.YRM", 50, true),
            ("YiKuaiDiOre.yrm", 50, false),
            ("YiKuaiDi.yrm", 51, false),
            ("Unknown.yrm", 50, false),
        ] {
            let mut bot = crate::Bot {
                mode_only: true,
                ..Default::default()
            };
            let mut v = json!({"tick":0,"frame":0,"rally":[34,55],"units":[],"buildings":[
                {"id":"yard","type":"NACNST","category":"building","x":32,"y":54},
                {"id":"power","type":"NAPOWR","category":"building","x":35,"y":54}],
                "actions":[{"id":"dock","kind":"produce","category":"building","type":"NAREFN"}],
                "production":[],"terrain":[],"enemies":[],"neutralBuildings":[],"maxOrdersPerStep":4,
                "exploredTerrain":[],"economy":{"credits":7000,"powerOutput":200,"powerDrain":30},
                "matchInfo":{"map":{"name":name,"width":width,"height":54}}});
            assert_eq!(
                bot.decide(&v).unwrap(),
                ["dock"],
                "{name} {width} first dock"
            );
            v["matchInfo"] = json!(null);
            v["buildings"].as_array_mut().unwrap().extend([
                json!({"id":"ref","type":"NAREFN","category":"building","x":30,"y":57}),
                json!({"id":"factory","type":"NAWEAP","category":"building","x":36,"y":58}),
            ]);
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"worker","kind":"produce","category":"vehicle","type":"HARV"}));
            for (tick, visible) in [(200, false), (300, true), (400, false)] {
                v["tick"] = tick.into();
                v["frame"] = (tick * 16).into();
                v["terrain"] = if visible {
                    json!([{"x":37,"y":52,"kind":5,"ore":100}])
                } else {
                    json!([])
                };
                let orders = bot.decide(&v).unwrap();
                assert_eq!(
                    orders.is_empty(),
                    dry && tick == 200,
                    "{name} {width} tick={tick} {orders:?}"
                );
            }
        }
    }

    #[test]
    fn a_known_name_opens_its_page_and_any_other_map_none() {
        let mut book = Playbook::default();
        assert!(!book.sea(), "nothing is known before the announcement");
        book.announce(&json!({"map":{"name":"XTsunami.MAP","width":80,"height":80}}));
        assert!(book.sea());
        // A later message without the map keeps the page.
        book.announce(&json!({"revision":2}));
        assert!(book.sea());
        for name in ["TOUROFEGYPT2.MAP", "XTSUNAMI2.MAP", "", "MY-XTSUNAMI.MAP"] {
            book.announce(&json!({"map":{"name":name}}));
            assert_eq!(book.page, None, "{name}");
            assert_eq!(book.camp(Cell(56, 99)), None);
        }
    }

    #[test]
    fn a_published_pairing_works_from_both_ends_and_only_on_its_starts() {
        let mut book = Playbook::default();
        assert_eq!(book.rival(Cell(39, 82)), None, "no page is open");
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"}}));
        assert_eq!(book.rival(Cell(39, 82)), Some(Cell(146, 76)));
        assert_eq!(book.rival(Cell(146, 76)), Some(Cell(39, 82)));
        assert_eq!(book.rival(Cell(120, 83)), None, "nobody starts here");
        for page in PAGES {
            let known = |p| page.starts.contains(p);
            assert!(page.duels.iter().all(|(a, b)| known(a) && known(b)));
        }
    }

    #[test]
    fn a_camp_belongs_to_the_start_next_to_the_vehicle() {
        let mut book = Playbook::default();
        assert_eq!(book.camp(Cell(56, 99)), None);
        book.announce(&json!({"map":{"name":"xtsunami"}}));
        assert_eq!(book.camp(Cell(56, 99)), Some(Cell(57, 106)));
        assert_eq!(book.camp(Cell(58, 98)), Some(Cell(57, 106)));
        assert_eq!(book.camp(Cell(80, 80)), None, "between the starts");
    }

    #[test]
    fn the_yard_goes_to_the_middle_at_once_only_with_an_escort() {
        let start = Cell(39, 82);
        let mut book = Playbook::default();
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"},"initialOptions":{"unitCount":0}}));
        assert_eq!(book.camp(start), None, "a lone vehicle stays at home");
        assert_eq!(book.heart(start), Some((Cell(93, 89), Cell(90, 78))));
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"},"initialOptions":{"unitCount":10}}));
        assert_eq!(book.camp(start), Some(Cell(90, 78)));
        assert_eq!(book.camp(Cell(70, 70)), None, "not a listed start");
    }

    #[test]
    fn a_lone_yard_far_from_the_middle_stays_at_home() {
        let (far, near) = (Cell(87, 157), Cell(39, 82));
        let mut book = Playbook::default();
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"},"initialOptions":{"unitCount":0}}));
        assert!(book.heart(far).is_some() && book.heart(near).is_some());
        book.brief = true;
        assert_eq!(book.heart(far), None);
        assert!(book.heart(near).is_some());
        // Half way there is a field of its own.
        book.halfway = true;
        assert_eq!(book.heart(far), Some((Cell(92, 125), Cell(79, 122))));
        assert_eq!(book.heart(near), Some((Cell(93, 89), Cell(90, 78))));
        assert_eq!(book.heart(Cell(70, 70)), None, "not a listed start");
        for p in PAGES.iter().filter_map(|p| p.heart.as_ref()) {
            for &(((x, y), (c, d)), (a, b)) in p.halts {
                let (start, ore, pad) = (Cell(x, y), Cell(a, b), Cell(c, d));
                assert!(ore.d(pad) <= 16 * 16, "beside the field");
                assert!((18 * 18..HAUL * HAUL).contains(&start.d(pad)), "{x} {y}");
            }
        }
        // Tanks from the start ride along.
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"},"initialOptions":{"unitCount":10}}));
        assert!(book.heart(far).is_some());
    }

    #[test]
    fn every_start_of_tsunami_owns_two_derricks_and_other_maps_none() {
        let mut book = Playbook::default();
        assert!(book.wells(Cell(56, 99)).is_empty());
        book.announce(&json!({"map":{"name":"XTsunami.MAP"}}));
        for &((x, y), _) in PAGES[0].camps {
            assert_eq!(book.wells(Cell(x, y)).len(), 2, "{x} {y}");
        }
        assert_eq!(book.wells(Cell(100, 58)), [Cell(84, 52), Cell(86, 49)]);
        assert!(book.wells(Cell(95, 100)).is_empty(), "in the open sea");
        for p in PAGES {
            for &((x, y), (a, b)) in p.wells {
                assert!(Cell(x, y).d(Cell(a, b)) <= WELL * WELL, "{}", p.name);
            }
        }
        book.announce(&json!({"map":{"name":"XHAILMARY.MAP"}}));
        assert_eq!(book.wells(Cell(89, 61)), [Cell(88, 24), Cell(78, 24)]);
        assert!(!book.sea());
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"}}));
        assert!(book.wells(Cell(39, 82)).is_empty());
    }

    #[test]
    fn starts_are_told_only_to_somebody_who_stands_on_one() {
        let mut book = Playbook::default();
        assert!(book.starts(Cell(56, 99)).is_empty(), "no page");
        book.announce(&json!({"map":{"name":"XTsunami.MAP"}}));
        assert_eq!(book.starts(Cell(56, 99)).len(), 4);
        assert_eq!(book.starts(Cell(57, 102)).len(), 4);
        assert!(
            book.starts(Cell(80, 80)).is_empty(),
            "another map of that name"
        );
        for p in PAGES {
            let known = |x: &Drive| p.starts.contains(&x.0);
            assert!(p.camps.iter().all(known) && p.wells.iter().all(known));
            assert!(p.heart.iter().all(|h| h.pads.iter().all(known)));
        }
    }

    #[test]
    fn derricks_of_other_starts_need_a_boat_too() {
        let mut book = Playbook::default();
        book.announce(&json!({"map":{"name":"XTSUNAMI.MAP"}}));
        let far = book.islets(Cell(56, 99), true);
        assert_eq!(far.len(), 6);
        assert!(far.iter().all(|p| !book.wells(Cell(56, 99)).contains(p)));
        // On dry land an engineer walks, and the other base lies in between.
        let mut land = Playbook::default();
        land.announce(&json!({"map":{"name":"XHAILMARY.MAP"}}));
        assert!(land.islets(Cell(79, 109), true).is_empty());
    }

    #[test]
    fn islets_need_a_boat_and_a_start_that_the_page_knows() {
        let mut book = Playbook::default();
        book.announce(&json!({"map":{"name":"XMP10S4.MAP"}}));
        for seats in [true, false] {
            assert_eq!(book.islets(Cell(84, 40), seats).len(), 8);
        }
        // This start needs no drive, and for that it was once left out.
        assert_eq!(book.camp(Cell(125, 81)), None);
        assert_eq!(book.islets(Cell(125, 81), true).len(), 8);
        assert!(book.islets(Cell(125, 81), false).is_empty());
        assert!(book.wells(Cell(84, 40)).is_empty(), "nobody walks there");
        assert!(book.islets(Cell(10, 10), true).is_empty());
        book.announce(&json!({"map":{"name":"XMP32S8.MAP"}}));
        assert!(book.islets(Cell(39, 82), true).is_empty());
    }

    #[test]
    fn every_seat_at_sea_has_ore_of_its_own_on_the_page() {
        let mut book = Playbook::default();
        assert!(book.lodes().is_empty());
        for name in ["XTsunami.MAP", "XMP21S2.MAP"] {
            book.announce(&json!({"map":{"name":name}}));
            let lodes = book.lodes();
            assert!(lodes.iter().all(|x| x.1 >= 10_000), "{name}");
            for p in PAGES.iter().filter(|p| name.starts_with(p.name)) {
                assert!(p.sea && !p.camps.is_empty());
                for &((x, y), _) in p.camps {
                    let near = lodes.iter().any(|l| l.0.d(Cell(x, y)) <= 20 * 20);
                    assert!(near, "{name} {x} {y}");
                }
            }
        }
        book.announce(&json!({"map":{"name":"Other.MAP"}}));
        assert!(book.lodes().is_empty(), "nobody knows that map");
    }

    #[test]
    fn the_airport_is_on_one_page_only() {
        let mut book = Playbook::default();
        assert!(book.tech(Cell(56, 81)).is_empty(), "no page");
        book.announce(&json!({"map":{"name":"PCOFDUNE.MAP"}}));
        for (x, y) in [(56, 81), (82, 54)] {
            assert_eq!(book.tech(Cell(x, y)), [("CAAIRP", Cell(49, 48))]);
        }
        assert!(book.tech(Cell(10, 10)).is_empty(), "not a listed start");
        book.announce(&json!({"map":{"name":"XHAILMARY.MAP"}}));
        assert!(book.tech(Cell(79, 109)).is_empty());
    }

    #[test]
    fn starting_units_are_a_public_option() {
        let mut book = Playbook::default();
        for (n, escorted) in [(0, false), (10, true)] {
            book.announce(&json!({"initialOptions":{"unitCount":n}}));
            assert_eq!(book.escorted, escorted);
        }
    }

    #[test]
    fn names_are_unique_and_normalised() {
        for (i, p) in PAGES.iter().enumerate() {
            assert_eq!(p.name, p.name.to_ascii_uppercase());
            assert!(!p.name.contains('.'));
            assert!(PAGES[..i].iter().all(|q| q.name != p.name));
        }
    }
}
