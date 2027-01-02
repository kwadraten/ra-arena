//! A live ore census from public terrain samples. It stands in for the
//! organizer-supplied atlas, so the income, expansion and territory models can
//! price a deposit once it has been seen. Unseen cells are never invented and
//! a missing sample is not evidence of depletion.
use crate::{
    atlas::{Atlas, Field},
    geography::WIDTH,
    rules::Book,
    world::*,
};
use std::collections::{BTreeMap, BTreeSet};

/// Frames between two rebuilds of the clustered fields.
const REFRESH: u32 = 64;
/// Chebyshev gap that still joins two ore cells into one deposit.
const LINK: i32 = 2;
/// Same lower bound as every consumer of [`Field`].
const MIN_CELLS: usize = 3;
const MAX_CELLS: usize = 16384;
const MAX_FIELDS: usize = 96;
/// Bales assumed when a host reports the cell but not its remaining value.
const TYPICAL_BALES: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Deposit {
    bales: i32,
    gems: bool,
}

#[derive(Default)]
pub struct Chart {
    cells: BTreeMap<Cell, Deposit>,
    dirty: bool,
    refreshed: Option<u32>,
}

impl Chart {
    fn learn(&mut self, w: &World, book: &Book) {
        for (p, row) in w.samples() {
            let Some(kind @ 0..=11) = row.kind else {
                continue;
            };
            if kind != 5 {
                self.dirty |= self.cells.remove(&p).is_some();
                continue;
            }
            let gems = row.gems;
            let unit = if gems { book.gems } else { book.ore }.max(1);
            let bales = row
                .ore
                .and_then(|n| i32::try_from(n).ok())
                .map_or(TYPICAL_BALES, |v| v.clamp(0, 100_000) / unit);
            let next = Deposit { bales, gems };
            if self.cells.get(&p) == Some(&next)
                || self.cells.len() >= MAX_CELLS && !self.cells.contains_key(&p)
            {
                continue;
            }
            self.cells.insert(p, next);
            self.dirty = true;
        }
    }

    fn clusters(&self) -> Vec<Vec<Cell>> {
        if self.cells.len() < MIN_CELLS {
            return Vec::new();
        }
        // Only observed cells enter the queue. Iterating the existing ordered
        // keys preserves the tie breaker while the temporary marks let a
        // dense field probe its 25 neighbours without a tree walk per probe.
        let index = |p: Cell| p.0 as usize * WIDTH + p.1 as usize;
        let mut open = vec![false; WIDTH * WIDTH];
        for &p in self.cells.keys() {
            open[index(p)] = true;
        }
        let mut out = Vec::new();
        for &seed in self.cells.keys() {
            if !std::mem::take(&mut open[index(seed)]) {
                continue;
            }
            let mut group = vec![seed];
            let mut next = 0;
            while let Some(&Cell(x, y)) = group.get(next) {
                next += 1;
                let span = |n: i32| (n - LINK).max(0)..=(n + LINK).min(WIDTH as i32 - 1);
                for i in span(x) {
                    for j in span(y) {
                        let p = Cell(i, j);
                        if std::mem::take(&mut open[index(p)]) {
                            group.push(p);
                        }
                    }
                }
            }
            if group.len() >= MIN_CELLS {
                out.push(group);
            }
        }
        out
    }

    /// Consumers key their memory by a field position. Keep an anchor for as
    /// long as its deposit survives, even when mining moves the center.
    fn anchor(group: &[Cell], old: &[Field], used: &BTreeSet<Cell>) -> Cell {
        let n = group.len() as i32;
        let (x, y) = group.iter().fold((0, 0), |(x, y), p| (x + p.0, y + p.1));
        let center = Cell(x / n, y / n);
        let nearest = |q: Cell| group.iter().map(|p| p.d(q)).min().unwrap_or(i32::MAX);
        old.iter()
            .map(|f| f.pos)
            .filter(|p| !used.contains(p) && nearest(*p) <= LINK * LINK)
            .min_by_key(|p| (p.d(center), *p))
            .or_else(|| group.iter().copied().min_by_key(|p| (p.d(center), *p)))
            .expect("nonempty deposit")
    }

    /// Preserve authored deposits. An empty initial layer can still grow
    /// ore after the start, independently of the static tech sites.
    pub fn observe(&mut self, w: &World, book: &Book, atlas: &mut Atlas) -> bool {
        if atlas.static_fields() || book.ore <= 0 {
            return false;
        }
        // World already indexed every ore sample. A bare view can only
        // remove old cells, and a deferred publication must still run.
        if !w.ores.is_empty() || !self.cells.is_empty() {
            self.learn(w, book);
        }
        if !self.dirty
            || self
                .refreshed
                .is_some_and(|f| w.frame.saturating_sub(f) < REFRESH)
        {
            return false;
        }
        self.dirty = false;
        self.refreshed = Some(w.frame);
        let mut used = BTreeSet::new();
        let mut fields = Vec::new();
        let mut bales = BTreeMap::new();
        let mut groups = self.clusters();
        groups.sort_by_key(|g| (std::cmp::Reverse(g.len()), g[0]));
        for group in groups.into_iter().take(MAX_FIELDS) {
            let pos = Self::anchor(&group, &atlas.fields, &used);
            used.insert(pos);
            let (mut ore, mut crystal, mut gems) = (0, 0, 0);
            for p in &group {
                let d = self.cells[p];
                if d.gems {
                    gems += 1;
                    crystal += d.bales;
                } else {
                    ore += d.bales;
                }
            }
            let cells = group.len() as i32;
            // The snapshot format counts one closing reduction step per cell.
            bales.insert(pos, (ore + cells - gems, crystal + gems));
            fields.push(Field { pos, cells, gems });
        }
        atlas.publish(fields, bales)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn book() -> Book {
        let mut b = Book::default();
        (b.ore, b.gems) = (25, 50);
        b
    }
    fn view(frame: u32, terrain: Vec<Value>) -> Value {
        json!({"tick":frame / 16,"frame":frame,"rally":[20,20],"units":[],"buildings":[],
            "enemies":[],"neutralBuildings":[],"terrain":terrain,"actions":[],"production":[],
            "maxOrdersPerStep":32,"economy":{"credits":0}})
    }
    fn ore(x: i32, y: i32, value: i32) -> Value {
        json!({"x":x,"y":y,"kind":5,"ore":value})
    }
    fn step(c: &mut Chart, a: &mut Atlas, frame: u32, terrain: Vec<Value>) -> bool {
        let v = view(frame, terrain);
        c.observe(&World::read(&v).unwrap(), &book(), a)
    }

    #[test]
    fn bounded_flood_keeps_order_and_does_not_wrap_to_the_opposite_border() {
        let mut c = Chart::default();
        let mut a = Atlas::default();
        let mut rows = vec![
            ore(0, 511, 50),
            ore(1, 0, 50),
            ore(1, 2, 50),
            ore(511, 509, 50),
            ore(509, 511, 50),
            ore(511, 511, 50),
            ore(511, 0, 50),
            ore(0, 0, 50),
            ore(2, 1, 50),
            ore(-1, 0, 50),
            ore(512, 1, 50),
        ];
        rows.reverse();
        assert!(step(&mut c, &mut a, 16, rows));
        assert_eq!(
            c.clusters(),
            [
                vec![Cell(0, 0), Cell(1, 0), Cell(1, 2), Cell(2, 1)],
                vec![Cell(509, 511), Cell(511, 509), Cell(511, 511)],
            ]
        );
        let bare = (0..=2)
            .map(|x| json!({"x":x,"y":x.min(1),"kind":0}))
            .collect();
        assert!(step(&mut c, &mut a, 80, bare));
        assert_eq!(a.fields.len(), 1);
        assert!(step(&mut c, &mut a, 144, vec![ore(0, 0, 50)]));
        assert_eq!(a.fields.len(), 2);
    }

    #[test]
    fn visible_cells_become_priced_fields_without_a_map_file() {
        let (mut c, mut a) = (Chart::default(), Atlas::default());
        let mut rows: Vec<_> = (0..4).map(|i| ore(10 + i, 10, 100)).collect();
        // A second deposit of gems beyond the joining gap.
        rows.extend((0..3).map(|i| json!({"x":30 + i,"y":10,"kind":5,"gems":true,"ore":200})));
        // Two stray cells are below the consumers' minimum.
        rows.extend([ore(50, 50, 25), ore(51, 50, 25)]);
        assert!(step(&mut c, &mut a, 16, rows));
        assert_eq!(a.fields.len(), 2);
        let near = a.fields.iter().find(|f| f.pos.0 < 20).unwrap();
        assert_eq!((near.cells, near.gems), (4, 0));
        assert_eq!(a.bales(near.pos), Some((16, 0)));
        let far = a.fields.iter().find(|f| f.pos.0 > 20).unwrap();
        assert_eq!((far.cells, far.gems), (3, 3));
        assert_eq!(a.bales(far.pos), Some((0, 12)));
        assert_eq!(a.deposits.len(), 2);
    }

    #[test]
    fn a_mined_field_shrinks_but_keeps_its_identity() {
        let (mut c, mut a) = (Chart::default(), Atlas::default());
        assert!(step(
            &mut c,
            &mut a,
            0,
            (0..9).map(|i| ore(10 + i, 10, 100)).collect()
        ));
        let pos = a.fields[0].pos;
        // Four cells at one end are now visibly bare.
        let bare = (0..4)
            .map(|i| json!({"x":10 + i,"y":10,"kind":0}))
            .collect::<Vec<_>>();
        // Too early for a rebuild, but the evidence is not lost.
        assert!(!step(&mut c, &mut a, 16, bare));
        assert!(step(&mut c, &mut a, 96, vec![]));
        assert_eq!((a.fields[0].pos, a.fields[0].cells), (pos, 5));
    }

    #[test]
    fn missing_samples_are_not_depletion() {
        let (mut c, mut a) = (Chart::default(), Atlas::default());
        assert!(step(
            &mut c,
            &mut a,
            0,
            (0..5).map(|i| ore(10 + i, 10, 100)).collect()
        ));
        for frame in [128, 256, 5120] {
            assert!(!step(&mut c, &mut a, frame, vec![]), "frame {frame}");
        }
        assert_eq!(a.fields[0].cells, 5);
    }

    #[test]
    fn plot_empty_initial_resource_layer_can_grow_and_deplete() {
        let mut c = Chart::default();
        let mut a = Atlas::default();
        a.map_hash = "static".into();
        a.sites.push(("CAOILD".into(), Cell(20, 14)));
        for (frame, value) in [(0, 100), (64, 0), (128, 200)] {
            let cells = (15..18)
                .map(|x| {
                    if value == 0 {
                        json!({"x":x,"y":16,"kind":0})
                    } else {
                        ore(x, 16, value)
                    }
                })
                .collect();
            assert!(step(&mut c, &mut a, frame, cells), "frame {frame}");
            assert_eq!(a.fields.len(), usize::from(value > 0));
            assert_eq!(a.sites.len(), 1);
        }
    }

    #[test]
    fn a_supplied_snapshot_is_never_overwritten() {
        let hash = "a".repeat(64);
        let v = json!({"schema":1,"source":hash,"rules":hash,"starts":{"0":[5,5],"1":[40,40]},
            "regions":[{"cell":[12,12],"count":20,"gems":0}],"tech":[]});
        let mut a = Atlas::parse(&v, &format!("{hash}-{hash}")).unwrap();
        let mut c = Chart::default();
        assert!(!step(
            &mut c,
            &mut a,
            0,
            (0..9).map(|i| ore(30 + i, 30, 100)).collect()
        ));
        assert_eq!(a.fields.len(), 1);
        assert_eq!(a.fields[0].pos, Cell(12, 12));
    }

    #[test]
    fn an_unpriced_cell_uses_a_typical_density() {
        let (mut c, mut a) = (Chart::default(), Atlas::default());
        let rows = (0..3)
            .map(|i| json!({"x":10 + i,"y":10,"kind":5}))
            .collect();
        assert!(step(&mut c, &mut a, 0, rows));
        assert_eq!(a.bales(a.fields[0].pos), Some((3 * TYPICAL_BALES, 0)));
    }
}
