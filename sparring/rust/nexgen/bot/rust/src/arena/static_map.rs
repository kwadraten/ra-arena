//! The same public Atlas v1 & Terrain v1 snapshots can be supplied to both
//! executables. Selected player spawns, owners and live terrain are not inputs.
use super::*;
use super::{terrain::Terrain, view::valid};
use sha2::{Digest, Sha256};
fn read(path: &Path, limit: u64) -> Result<Value> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "map input too large");
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn digest(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    ensure!(f.metadata()?.len() < 16 << 20, "rules input too large");
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}
#[derive(Default)]
pub struct PublicMap {
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub theater: String,
    pub starts: Vec<Pos>,
    pub pairs: Vec<(Pos, Pos)>,
    pub tech: Vec<(String, Pos)>,
    pub source: String,
}
impl PublicMap {
    fn pairs(table: &Value, name: &str, starts: &Value) -> Vec<(Pos, Pos)> {
        let point = |slot: &Value| {
            let id = slot.as_u64()?.to_string();
            let [x, y] = serde_json::from_value::<[i32; 2]>(starts.get(&id)?.clone()).ok()?;
            Some((x, y))
        };
        table
            .as_object()
            .into_iter()
            .flat_map(|t| t.values())
            .filter(|row| !name.is_empty() && name.eq_ignore_ascii_case(string(&row["file"])))
            .flat_map(|row| array(row, "diagonals"))
            .filter_map(|slots| {
                let [left, right] = slots.as_array()?.as_slice() else {
                    return None;
                };
                let (a, b) = (point(left)?, point(right)?);
                (a != b).then_some((a, b))
            })
            .collect()
    }
    fn opposite(&self, own: Pos) -> Option<Pos> {
        if self.starts.len() == 2 {
            return self.starts.iter().copied().find(|&p| p != own);
        }
        let mut matches = self.pairs.iter().filter_map(|&(a, b)| {
            if a == own {
                Some(b)
            } else if b == own {
                Some(a)
            } else {
                None
            }
        });
        let first = matches.next()?;
        matches.all(|p| p == first).then_some(first)
    }
    pub fn load(
        path: &Path,
        key: &str,
        tiles: &Path,
        game: &Path,
        terrain: &mut Terrain,
        catalog: &mut Catalog,
    ) -> Result<Self> {
        let a = read(path, 1 << 20)?;
        let t = read(tiles, 8 << 20)?;
        let source = string(&a["source"]);
        let rules = digest(&game.join("../data/rulesmd.ini"))?;
        let art = digest(&game.join("../data/artmd.ini"))?;
        ensure!(
            source.len() == 64
                && source.bytes().all(|b| b.is_ascii_hexdigit())
                && a["schema"] == 1
                && t["schema"] == 1
                && key == format!("{source}-{rules}")
                && t["source"] == a["source"]
                && t["rules"] == rules
                && a["rules"] == rules
                && t.get("art_sha256").is_none_or(|x| x == &art),
            "map key, rules, terrain or art mismatch"
        );
        catalog.load_layer(&a["layer"])?;
        let values = catalog.value;
        let rect = string(&a["size"])
            .split(',')
            .map(|s| s.trim().parse::<i32>())
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(
            rect.len() == 4 && rect[2] > 0 && rect[3] > 0 && rect[2] <= 512 && rect[3] <= 512,
            "bad size"
        );
        let mut result = Self {
            name: string(&a["name"]).into(),
            source: source.into(),
            width: rect[2],
            height: rect[3],
            theater: string(&t["theater"]).into(),
            ..Default::default()
        };
        ensure!(!result.theater.is_empty(), "missing theater");
        for v in a["starts"].as_object().context("missing starts")?.values() {
            let [x, y] = serde_json::from_value::<[i32; 2]>(v.clone())?;
            ensure!(
                valid((x, y)) && !result.starts.contains(&(x, y)),
                "invalid starts"
            );
            result.starts.push((x, y));
        }
        ensure!((2..=8).contains(&result.starts.len()), "start count");
        let table = read(&game.join("../data/duel_maps.json"), 1 << 20)?;
        ensure!(table.is_object(), "invalid public draw table");
        result.pairs = Self::pairs(&table, &result.name, &a["starts"]);
        for v in array(&a, "tech") {
            let (k, x, y) = serde_json::from_value::<(String, i32, i32)>(v.clone())?;
            ensure!(valid((x, y)) && !k.is_empty(), "invalid tech site");
            result.tech.push((k, (x, y)));
        }
        if let Some(local) = a["local"].as_str() {
            let v = local
                .split(',')
                .map(|x| x.trim().parse::<i32>())
                .collect::<Result<Vec<_>, _>>()?;
            terrain.restrict(
                result.width,
                result.height,
                v.try_into()
                    .map_err(|_| anyhow::anyhow!("local rectangle"))?,
            )?;
        }
        terrain.install(&t)?;
        ensure!(
            result
                .starts
                .iter()
                .all(|p| terrain.known(*p) && terrain.playable(*p)),
            "start off map"
        );
        if let Some(ore) = a.get("ore") {
            let cells = ore.as_array().context("ore extension format")?;
            ensure!(cells.len() <= 512 * 512, "too many mineral cells");
            for v in cells {
                let [x, y, bales, gem] = serde_json::from_value::<[i32; 4]>(v.clone())?;
                ensure!(
                    valid((x, y)) && (0..=1).contains(&gem) && (1..=256).contains(&bales),
                    "bad ore"
                );
                ensure!(
                    terrain
                        .minerals
                        .insert((x, y), (bales * values[gem as usize], gem == 1))
                        .is_none(),
                    "duplicate ore"
                );
            }
        } else {
            // Older v1 atlas records only regional stock. Preserve the centroid
            // as an estimate, never generate tiles or legal build sites around it.
            for r in array(&a, "regions") {
                let [x, y] = serde_json::from_value::<[i32; 2]>(r["cell"].clone())?;
                let [o, g] =
                    serde_json::from_value::<[i32; 2]>(r["bales"].clone()).unwrap_or([0, 0]);
                ensure!(valid((x, y)) && o >= 0 && g >= 0, "bad mineral estimate");
                let v = o
                    .saturating_mul(values[0])
                    .saturating_add(g.saturating_mul(values[1]));
                if v > 0 {
                    terrain.minerals.insert((x, y), (v, g > 0));
                }
            }
        }
        Ok(result)
    }
    // A local room need not follow ladder draws. A uniquely identified early
    // yard can correct the prior. Later relocations affect the live base only.
    pub fn resolve_starts(&self, starts: &mut HashMap<u32, Pos>, s: &GameState, c: &Catalog) {
        let Some(&origin) = starts.get(&OWN) else {
            return;
        };
        let nearest = |p: Pos| {
            let mut candidates = self
                .starts
                .iter()
                .copied()
                .filter(|&(x, y)| (x - p.0).pow(2) + (y - p.1).pow(2) <= 36);
            candidates.next().filter(|_| candidates.next().is_none())
        };
        let Some(own) = nearest(origin) else { return };
        starts.insert(OWN, own);
        let Some(enemy) = s
            .houses
            .iter()
            .find(|h| h.self_ != OWN && h.self_ != catalog::NEUTRAL)
            .map(|h| h.self_)
        else {
            return;
        };
        let other = s
            .objects
            .iter()
            .filter(|o| {
                s.current_frame <= 3000
                    && o.on_map
                    && !o.in_limbo
                    && o.health > 0
                    && o.pointer_house == enemy
                    && matches!(
                        c.name(o.pointer_technotypeclass),
                        "NACNST" | "GACNST" | "YACNST"
                    )
            })
            .filter_map(|o| nearest(view::at(o)))
            .filter(|&p| p != own)
            .min()
            .or_else(|| starts.get(&enemy).copied())
            .or_else(|| self.opposite(own));
        if let Some(p) = other {
            starts.insert(enemy, p);
        }
    }
    pub fn check(&self, v: &Value) -> Result<()> {
        ensure!(
            self.width == int(&v["width"])
                && self.height == int(&v["height"])
                && (self.name.is_empty() || string(&v["name"]).eq_ignore_ascii_case(&self.name))
                && self.theater.eq_ignore_ascii_case(string(&v["theater"])),
            "match announced a different map"
        );
        Ok(())
    }
}

#[test]
fn public_pairs_are_symmetric_and_require_one_answer() {
    let starts = json!({"0":[39,82], "1":[88,34], "3":[87,157], "6":[146,76]});
    let table = json!({
        "ice":{"file":"XMP32S8.MAP","diagonals":[[0,6],[1,3],[5,7],[0,0]]},
        "other":{"file":"OTHER.MAP","diagonals":[[0,3]]}
    });
    let mut map = PublicMap {
        starts: vec![(39, 82), (88, 34), (87, 157), (146, 76)],
        pairs: PublicMap::pairs(&table, "xmp32s8.map", &starts),
        ..Default::default()
    };
    assert_eq!(map.pairs.len(), 2);
    for (a, b) in [((39, 82), (146, 76)), ((88, 34), (87, 157))] {
        assert_eq!(map.opposite(a), Some(b));
        assert_eq!(map.opposite(b), Some(a));
    }
    map.pairs.push(((39, 82), (87, 157)));
    assert_eq!(map.opposite((39, 82)), None);
    assert_eq!(map.opposite((50, 121)), None);
    assert!(PublicMap::pairs(&table, "unknown.map", &starts).is_empty());
}
