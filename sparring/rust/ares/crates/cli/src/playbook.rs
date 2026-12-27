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
    /// Where the construction vehicle of each starting place unfolds, if a
    /// short drive beats the starting cell itself.
    camps: &'static [Drive],
    /// The field that decides the map, and where each start unfolds beside it.
    heart: Option<Heart>,
}

/// A rich field in the middle. With starting units the yard goes there first.
/// Without them the vehicle would drive alone, so the plant at home comes
/// first and the yard follows with the first tanks.
#[derive(Debug, PartialEq, Eq)]
pub struct Heart {
    ore: (i32, i32),
    pads: &'static [Drive],
}

/// A construction vehicle this close to a listed start belongs to it.
const NEAR: i32 = 5;

const PAGES: &[Page] = &[
    // From these camps a shipyard fits into the open water at once, while the
    // starting cells lie two or three buildings too far inland.
    Page {
        name: "XTSUNAMI",
        sea: true,
        camps: &[
            ((56, 99), (57, 106)),
            ((100, 58), (106, 55)),
            ((134, 98), (131, 106)),
            ((106, 141), (107, 145)),
        ],
        heart: None,
    },
    Page {
        name: "XMP21S2",
        sea: true,
        camps: &[((67, 81), (74, 79)), ((135, 102), (142, 110))],
        heart: None,
    },
    Page {
        name: "XMP10S4",
        sea: true,
        camps: &[
            ((84, 40), (88, 42)),
            ((44, 87), (44, 83)),
            ((80, 124), (82, 127)),
        ],
        heart: None,
    },
    // The gems in the middle are worth about twice the ore next to any start.
    Page {
        name: "XMP32S8",
        sea: false,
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
        }),
    },
];

#[derive(Default)]
pub struct Playbook {
    page: Option<&'static Page>,
    /// Units that every seat owns besides its construction vehicle.
    pub escorted: bool,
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
        }
        if let Some(n) = num(&info["initialOptions"], "unitCount") {
            self.escorted = n > 0;
        }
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

    /// The field in the middle and the pad beside it, seen from a start.
    pub fn heart(&self, at: Cell) -> Option<(Cell, Cell)> {
        let heart = self.page?.heart.as_ref()?;
        Some((Cell(heart.ore.0, heart.ore.1), of_start(heart.pads, at)?))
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
    fn a_known_name_opens_its_page_and_any_other_map_none() {
        let mut book = Playbook::default();
        assert!(!book.sea(), "nothing is known before the announcement");
        book.announce(&json!({"map":{"name":"XTsunami.MAP","width":80,"height":80}}));
        assert!(book.sea());
        // A later message without the map keeps the page.
        book.announce(&json!({"revision":2}));
        assert!(book.sea());
        for name in ["PCOFDUNE.MAP", "XTSUNAMI2.MAP", "", "MY-XTSUNAMI.MAP"] {
            book.announce(&json!({"map":{"name":name}}));
            assert_eq!(book.page, None, "{name}");
            assert_eq!(book.camp(Cell(56, 99)), None);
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
