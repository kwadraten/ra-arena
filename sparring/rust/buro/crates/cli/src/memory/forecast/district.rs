//! When only the edge of a base has been seen, a pair of emplacements
//! can anchor a search, never a fire order or a claim about worker count.
use super::*;

pub(super) fn center(k: &Knowledge, owner: &str, b: &Book, home: Cell) -> Option<Cell> {
    let sites = k.contacts.iter().filter(|c| {
        c.owner == owner && c.fixed && c.health > 0 && c.quality >= 50 && c.cell.d(home) > 20 * 20
    });
    let mut posts = Vec::new();
    for c in sites {
        match b.kind(&c.code) {
            Kind::Factory | Kind::Barracks | Kind::Lab | Kind::ConYard => return Some(c.cell),
            Kind::Defense if posts.len() < 12 => posts.push(c.cell),
            _ => {}
        }
    }
    posts.sort_unstable();
    for (i, &p) in posts.iter().enumerate() {
        if posts[i + 1..]
            .iter()
            .any(|q| (1..=12 * 12).contains(&q.d(p)))
        {
            return Some(p);
        }
    }
    None
}

fn margin(g: &Geography, now: u32, p: Cell, anchor: Cell, home: Cell) -> Option<Cell> {
    // Some rooms keep previously explored ground visible. If the visible
    // middle is empty, investigate the unexplored side facing the producer.
    if fresh_gap(g, now, p, 384) {
        return Some(p);
    }
    [4, 8]
        .into_iter()
        .flat_map(|r| {
            DIRECTIONS
                .iter()
                .map(move |&(x, y)| Cell(p.0 + r * x, p.1 + r * y))
        })
        .filter(|&at| {
            fresh_gap(g, now, at, 512)
                && at.d(home) > 20 * 20
                && (7 * 7..=26 * 26).contains(&at.d(anchor))
        })
        .min_by_key(|&at| (at.d(anchor) + at.d(p), at.d(home), at))
}

pub(super) fn income(g: &Geography, w: &World, anchor: Cell, out: &mut Candidates) {
    // Keep the two strongest *different* bearings. A single glimpsed seam
    // can be too small for the general clustered income estimate.
    let nearby =
        |p: Cell| p.d(anchor) <= 26 * 26 && p.d(w.home) > 20 * 20 && p.d(anchor) < p.d(w.home);
    let mut fields: Vec<_> = g
        .atlas
        .fields
        .iter()
        .take(96)
        .filter(|f| f.cells > 0 && nearby(f.pos))
        .map(|f| (f.pos, 2 + i32::from(f.gems > 0)))
        .collect();
    for &(pos, worth) in g.atlas.lodes.iter().take(96) {
        if worth > 0
            && nearby(pos)
            && !g.has_observed_terrain(pos)
            && !fields.iter().any(|(p, _)| p.d(pos) < SEPARATION)
        {
            fields.push((pos, 1));
        }
    }
    // Bounded scan of public ore samples near that owner, including
    // isolated cells. Never extrapolate a reserve from these samples.
    if fields.len() < 2 {
        for (&pos, &value) in g
            .ore
            .range(Cell(anchor.0 - 26, 0)..=Cell(anchor.0 + 26, 511))
            .take(512)
        {
            if value > 0 && nearby(pos) && !fields.iter().any(|(p, _)| p.d(pos) < SEPARATION) {
                fields.push((pos, 0));
                if fields.len() >= 4 {
                    break;
                }
            }
        }
    }
    fields.sort_unstable_by_key(|&(p, evidence)| (Reverse(evidence), p.d(anchor), p));
    let mut chosen: Vec<Cell> = vec![];
    for (field, evidence) in fields.into_iter().take(8) {
        if chosen.iter().any(|&p| p.d(field) < SEPARATION) {
            continue;
        }
        if let Some(at) = margin(g, w.frame, field, anchor, w.home) {
            out.propose(Probe {
                at,
                question: Question::Economy,
                priority: 15 + evidence,
            });
            chosen.push(field);
            if chosen.len() == 2 {
                break;
            }
        }
    }
}
