//! Opt-in organizer-supplied static snapshot, never inferred from the map name.
use crate::world::*;
use serde_json::Value;
use std::{
    io::{self, Read},
    path::Path,
};

#[derive(Default)]
pub struct Atlas {
    /// Absent in legacy snapshots. An empty, known baseline differs from unknown.
    pub furniture: Option<std::collections::BTreeMap<Cell, String>>,
    pub(crate) starts: Vec<Cell>,
    pub rules_hash: String,
    pub map_hash: String,
    pub layer: Option<Value>,
    pub fields: Vec<Field>,
    /// Positive evidence of no mineral income. Unsurveyed fields do not count.
    pub(crate) oil_only: bool,
    pub(crate) bales_by_region: std::collections::BTreeMap<Cell, (i32, i32)>,
    pub sites: Vec<(String, Cell)>,
    geometry: Option<[i32; 5]>,
    /// Announced width and height of the map, for matches without a snapshot.
    pub(crate) rim: Option<(i32, i32)>,
    pub deposits: Vec<Cell>,
    pub objectives: Vec<Cell>,
    pub opposite: Option<Cell>,
    /// The seat above is only a guess, and scouts should keep looking.
    pub(crate) unsettled: bool,
    /// Open hypotheses for that seat with the probability a visit settles.
    pub(crate) leads: Vec<(Cell, u64)>,
    /// Where the map book wants the first yard.
    pub(crate) camp: Option<Cell>,
    /// The field in the middle and the pad beside it, by the same book.
    pub(crate) heart: Option<(Cell, Cell)>,
    /// Derricks on the own ground that the same book lists.
    pub(crate) wells: Vec<Cell>,
    /// Other neutral buildings that the page lists.
    pub(crate) tech: Vec<Cell>,
    /// Derricks on other islets that the same book lists.
    pub(crate) islets: Vec<Cell>,
    /// Ore fields of the whole map with their value, by the same book.
    pub(crate) lodes: Vec<(Cell, i64)>,
    /// Dolphins have found an enemy house near the water.
    pub(crate) shells: bool,
    /// Since when only a few houses of the enemy are left.
    pub(crate) finale: Option<u32>,
    /// Derricks that our boats leave alone for the moment.
    pub(crate) barred: Vec<Cell>,
    /// Bumped when a live survey replaces the fields. Zero for a snapshot.
    pub revision: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub pos: Cell,
    pub cells: i32,
    pub gems: i32,
}

fn bounds(size: &str, local: &str) -> io::Result<[i32; 5]> {
    fn rect(s: &str) -> io::Result<[i32; 4]> {
        let mut coords = s.split(',');
        let mut out = [0; 4];
        for c in &mut out {
            *c = coords
                .next()
                .and_then(|v| v.trim().parse().ok())
                .filter(|v| (0..=512).contains(v))
                .ok_or_else(|| bad("map bounds"))?;
        }
        if coords.next().is_some() {
            return Err(bad("oversized map rectangle"));
        }
        Ok(out)
    }
    let [_, _, w, h] = rect(size)?;
    let [x, y, a, b] = rect(local)?;
    let (x, y) = (x.max(2), y.max(2));
    let (a, b) = (a.min(w - x - 2), b.min(h - y - 6));
    if a <= 0 || b <= 0 {
        return Err(bad("empty playable area"));
    }
    Ok([w, x, y, a, b])
}

fn point(v: &Value, i: usize) -> io::Result<Cell> {
    let read = |j: usize| {
        v[j].as_u64()
            .filter(|&n| n < 512)
            .map(|n| n as i32)
            .ok_or_else(|| bad("invalid map cell"))
    };
    Ok(Cell(read(i)?, read(i + 1)?))
}
impl Atlas {
    pub fn load(path: &Path, expected: &str) -> io::Result<Self> {
        let mut data = vec![];
        std::fs::File::open(path)?
            .take(1048577)
            .read_to_end(&mut data)?;
        if data.len() > 1048576 {
            return Err(bad("atlas too large"));
        }
        Self::parse(&serde_json::from_slice(&data)?, expected)
    }
    pub fn parse(v: &Value, expected: &str) -> io::Result<Self> {
        let fields = ["source", "rules"];
        if v["schema"] != 1
            || fields.iter().any(|k| {
                let s = text(v, k);
                s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit())
            })
            || expected != format!("{}-{}", text(v, "source"), text(v, "rules"))
        {
            return Err(bad("atlas version or source mismatch"));
        }
        let starts = v["starts"]
            .as_object()
            .ok_or_else(|| bad("missing starts"))?;
        if !(2..=8).contains(&starts.len())
            || !v["regions"].is_array()
            || !v["tech"].is_array()
            || list(v, "regions").len() > 4096
            || list(v, "tech").len() > 4096
        {
            return Err(bad("invalid atlas shape"));
        }
        let mut result = Self {
            rules_hash: text(v, "rules").to_owned(),
            map_hash: text(v, "source").to_owned(),
            layer: v.get("layer").cloned(),
            geometry: if v.get("local").is_some() {
                Some(bounds(text(v, "size"), text(v, "local"))?)
            } else {
                None
            },
            ..Self::default()
        };
        for value in starts.values() {
            let p = point(value, 0)?;
            if result.starts.contains(&p) {
                return Err(bad("duplicate map start"));
            }
            result.starts.push(p);
        }
        if let Some(rows) = v.get("objects") {
            let mut static_objects = std::collections::BTreeMap::new();
            for row in rows
                .as_array()
                .filter(|a| a.len() <= 32768)
                .ok_or_else(|| bad("invalid furniture"))?
            {
                let key = row[0]
                    .as_str()
                    .filter(|s| valid(s))
                    .ok_or_else(|| bad("invalid terrain object"))?;
                let p = point(row, 1)?;
                if static_objects.insert(p, key.to_owned()).is_some() {
                    return Err(bad("duplicate furniture cell"));
                }
            }
            result.furniture = Some(static_objects);
        }
        for g in list(v, "regions") {
            let pos = point(&g["cell"], 0)?;
            let cells = num(g, "count").unwrap_or(1);
            let gems = num(g, "gems").unwrap_or(0);
            if !(1..=262144).contains(&cells) || !(0..=cells).contains(&gems) {
                return Err(bad("map resources"));
            }
            if let Some(data) = g.get("bales") {
                let [ore, crystal]: [i32; 2] =
                    serde_json::from_value(data.clone()).map_err(|_| bad("invalid density"))?;
                if !(cells - gems..=(cells - gems) * 256).contains(&ore)
                    || !(gems..=gems * 256).contains(&crystal)
                    || result.bales_by_region.insert(pos, (ore, crystal)).is_some()
                {
                    return Err(bad("invalid region bales"));
                }
            }
            result.deposits.push(pos);
            result.fields.push(Field { pos, cells, gems });
        }
        for b in list(v, "tech") {
            let pos = point(b, 1)?;
            let k = b[0]
                .as_str()
                .filter(|s| valid(s))
                .ok_or_else(|| bad("unknown tech"))?;
            result.objectives.push(pos);
            result.sites.push((k.to_owned(), pos));
        }
        Ok(result)
    }
    /// Whether the resource layout came from a supplied static snapshot.
    pub fn authored(&self) -> bool {
        !self.map_hash.is_empty()
    }
    pub(crate) fn static_fields(&self) -> bool {
        self.authored() && self.revision == 0 && !self.fields.is_empty()
    }
    /// Replace the surveyed fields. A change below a fifth of the published
    /// stock keeps the old revision, so cached distances are not rebuilt for
    /// every mined cell.
    pub(crate) fn publish(
        &mut self,
        fields: Vec<Field>,
        bales: std::collections::BTreeMap<Cell, (i32, i32)>,
    ) -> bool {
        let same = self.fields.len() == fields.len()
            && fields.iter().all(|f| {
                self.fields
                    .iter()
                    .any(|o| o.pos == f.pos && (o.cells - f.cells).abs() * 5 <= o.cells)
            });
        if same {
            return false;
        }
        self.deposits = fields.iter().map(|f| f.pos).collect();
        self.fields = fields;
        self.bales_by_region = bales;
        self.revision = self.revision.wrapping_add(1);
        true
    }
    pub fn bales(&self, p: Cell) -> Option<(i32, i32)> {
        // The map packs density + 1 as the number of reduction steps.
        // The final zero-density overlay still blocks building, but yields
        // zero cargo to the harvester. Keep the wire format unchanged.
        let (ore, crystals) = self.bales_by_region.get(&p).copied()?;
        let f = self.fields.iter().find(|f| f.pos == p)?;
        Some((
            (ore - (f.cells - f.gems)).max(0),
            (crystals - f.gems).max(0),
        ))
    }
    pub fn inside(&self, p: Cell) -> bool {
        self.at_height(p, 0, false)
    }
    /// Inside the announced diamond, less a margin for its hidden border.
    pub(crate) fn within_rim(&self, Cell(x, y): Cell) -> bool {
        self.rim
            .is_some_and(|(w, h)| x + y > w + 4 && x + y <= w + 2 * h - 4 && (x - y).abs() < w - 4)
    }
    /// The map projects an elevated cell upward. A ramp can shift the
    /// near boundary by one more row. It has no effect on the far boundary.
    pub fn at_height(&self, Cell(x, y): Cell, level: i8, maybe_ramp: bool) -> bool {
        (0..512).contains(&x)
            && (0..512).contains(&y)
            && self.geometry.is_none_or(|[base, l, t, w, h]| {
                let row = x + y - i32::from(level);
                row > base + 2 * t + i32::from(maybe_ramp)
                    && row <= base + 2 + 2 * (h + t)
                    && x - y < 2 * (w + l) - base
                    && y - x < base - 2 * l
            })
    }
    pub fn bind(&mut self, home: Cell) -> io::Result<()> {
        if self.starts.is_empty() {
            return Ok(());
        }
        if !self.starts.contains(&home) || !self.inside(home) {
            return Err(bad("atlas start mismatch"));
        }
        self.opposite = self
            .starts
            .iter()
            .copied()
            .filter(|&p| p != home)
            .min_by_key(|p| home.d(*p));
        Ok(())
    }
}
