//! Find somewhere to observe a potential shipyard foundation. The actual
//! placement still needs the current seat's legal-site grant.
use super::*;

pub(super) fn pending(io: &output::Io) -> Option<u32> {
    let c = io.c;
    let is_yard = |ty| c.shapes.get(&ty).is_some_and(|s| s.naval);
    if io.objects.values().any(|u| {
        u.pointer_house == OWN
            && u.object_type == 6
            && u.on_map
            && !u.in_limbo
            && u.health > 0
            && is_yard(u.pointer_technotypeclass)
    }) {
        return None;
    }
    array(io.d, "production").iter().find_map(|row| {
        if row["category"] != "building" || !matches!(string(&row["state"]), "building" | "ready") {
            return None;
        }
        let ty = c.models.get(string(&row["type"]))?.ptr;
        is_yard(ty).then_some(ty)
    })
}

pub(super) fn posts(
    brain: &Brain,
    snap: &Snap,
    io: &output::Io,
    ty: u32,
    sight: i32,
) -> BTreeMap<Pos, i32> {
    let shape = &io.c.shapes[&ty];
    let t = io.terrain;
    let sites = brain.survey_yard(snap, ty, |p| shape.cells(p).all(|q| t.can_build(q, true)));
    overlooks(shape, &sites, sight)
}

// Prefer posts that see several complete foundations. Reachability and
// exposure are evaluated by the same flood used for ordinary reconnaissance.
fn overlooks(shape: &catalog::Shape, sites: &[Pos], sight: i32) -> BTreeMap<Pos, i32> {
    let mut posts = BTreeMap::new();
    let r = (sight - 1).clamp(1, 16);
    for &site in sites.iter().take(64) {
        let (x, y) = site;
        for a in x + shape.w - 1 - r..=x + r {
            for b in y + shape.h - 1 - r..=y + r {
                let p = (a, b);
                if shape.cells(site).all(|q| dist(p, q) <= r * r) {
                    *posts.entry(p).or_insert(0) += 1;
                }
            }
        }
    }
    posts
}

#[test]
fn entire_yard_must_fit_in_sight() {
    let shape = catalog::Shape {
        w: 4,
        h: 4,
        adj: 12,
        naval: true,
        provider: false,
        refines: false,
        exit: (0, 0, 0),
        body: (0..4).flat_map(|x| (0..4).map(move |y| (x, y))).collect(),
    };
    let posts = overlooks(&shape, &[(24, 16), (24, 17)], 7);
    assert_eq!(posts[&(23, 18)], 2);
    assert!(!posts.contains_key(&(21, 16)));
    assert!(overlooks(&shape, &[(24, 16)], 2).is_empty());
}
