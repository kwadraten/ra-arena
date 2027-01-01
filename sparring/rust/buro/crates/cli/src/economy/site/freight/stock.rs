//! Relative cost at the end of a haul. Amounts in public samples are
//! credits. A gem's price changes quality but mustn't multiply them again.
use super::*;

// A full load of the best ore is the reference. A thin fringe of ore
// loses up to three cells' advantage, and lower grades up to another three.
fn charge(t: &Turn, capacity: i32, grade: i64, credits: Option<i64>) -> u32 {
    let best = i64::from(t.book.gems.max(t.book.ore));
    if best <= 0 || grade <= 0 {
        return 0;
    }
    let load = grade * i64::from(capacity.clamp(1, 100));
    let thin = credits.map_or(10, |v| (load - v.clamp(0, load)) * 30 / load);
    (thin + 30 * (best - grade).max(0) / best) as u32
}

pub(super) fn sources(
    t: &Turn,
    market: &Investment,
    core: Cell,
    capacity: i32,
    listed: &[Cell],
) -> BTreeMap<Cell, u32> {
    let local = |p| Survey::slot(core, p).is_some();
    let mut ore = BTreeMap::new();
    let mut hints = listed
        .iter()
        .copied()
        .filter(|&p| local(p))
        .collect::<BTreeSet<_>>();
    for (p, row) in t.w.samples().filter(|(p, _)| local(*p)) {
        if matches!(row.kind, Some(0..=11)) {
            hints.remove(&p);
        }
        if row.kind == Some(5) && row.ore.is_none_or(|n| n > 0) {
            ore.insert(p, (row.gems, row.ore));
        }
    }
    let mut seeds = BTreeMap::new();
    for (&p, &(gem, amount)) in &ore {
        let grade = if gem { t.book.gems } else { t.book.ore };
        // A truck can finish loading on neighbouring cells. Stocks at
        // different candidate sites are compared, never added as income.
        let stock = amount.map(|n| {
            STEPS
                .iter()
                .filter_map(|&(x, y)| {
                    let &(other, value) = ore.get(&Cell(p.0 + x, p.1 + y))?;
                    value.filter(|_| gem == other)
                })
                .fold(n, i64::saturating_add)
        });
        seeds.insert(p, charge(t, capacity, i64::from(grade), stock));
    }
    for p in hints {
        // Only a sampled overlay, never the base tile in exploredTerrain,
        // can contradict a listed deposit.
        let left = market.remaining(p).map(|(n, _, _)| n);
        let mut price = 10;
        if let Some(&field) = t
            .map
            .atlas
            .fields
            .iter()
            .find(|f| f.pos == p && f.cells > 0)
        {
            let radius = (field.cells.isqrt() + 2).clamp(3, 14);
            if ore.keys().any(|q| q.d(p) <= radius * radius) {
                continue;
            }
            let (plain, gems) = crate::investment::volume(&t.map.atlas, field);
            let amount = plain * i64::from(t.book.ore) + gems * i64::from(t.book.gems);
            let grade = amount / (plain + gems).max(1);
            let stock = amount
                .saturating_mul(i64::from(left.unwrap_or(field.cells).clamp(0, field.cells)))
                / i64::from(field.cells);
            price += charge(t, capacity, grade, Some(stock));
        }
        seeds.insert(p, price);
    }
    seeds
}
