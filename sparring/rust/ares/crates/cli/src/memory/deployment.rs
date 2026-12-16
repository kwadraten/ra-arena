//! A newly deployed yard and the MCV that occupied its foundation must not
//! both be booked as independent survivors. Infer only unique transitions.
use super::*;
fn fits(old: &Contact, new: &Contact, book: &Book, redeploy: bool) -> bool {
    if old.owner.is_empty() || old.owner != new.owner || old.fixed == new.fixed {
        return false;
    }
    let (mcv, yard) = if !old.fixed {
        (old, new)
    } else if redeploy {
        (new, old)
    } else {
        return false;
    };
    if !book.base_unit(&mcv.code) || book.yard_for(&mcv.code) != Some(yard.code.as_str()) {
        return false;
    }
    // VERA reports the NW cell after placement. An adjacent missing MCV
    // outside the footprint is still a separate possible base.
    let (w, h) = book.get(&yard.code, "building", 0, None).footprint;
    let dx = mcv.cell.0 - yard.cell.0;
    let dy = mcv.cell.1 - yard.cell.1;
    let shape = |n: i32| {
        if n <= 1 && !book.known(&yard.code) {
            3
        } else {
            n.clamp(1, 12)
        }
    };
    (0..shape(w)).contains(&dx) && (0..shape(h)).contains(&dy)
}
pub(super) fn reconcile(
    last: &[Contact],
    known: &[Contact],
    used: &mut BTreeSet<usize>,
    now: u32,
    b: &Book,
    p: Policy,
) -> usize {
    let can_pack = p.redeploy == Some(true);
    let mut pairs = Vec::new();
    let mut by_new = BTreeMap::new();
    let mut by_old = BTreeMap::new();
    for (i, old) in last.iter().enumerate() {
        if used.contains(&i)
            || old.quality != 100
            || now.checked_sub(old.seen) != Some(16)
            || (!old.fixed && !b.base_unit(&old.code))
            || old.fixed && !can_pack
        {
            continue;
        }
        for (j, new) in known.iter().enumerate() {
            if new.first == now && fits(old, new, b, can_pack) {
                pairs.push((i, j));
                *by_new.entry(j).or_insert(0) += 1;
                *by_old.entry(i).or_insert(0) += 1;
            }
        }
    }
    let mut matched = 0;
    for (i, j) in pairs {
        if by_new[&j] == 1 && by_old[&i] == 1 && used.insert(i) {
            matched += 1;
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;
    fn contact(code: &str, cell: Cell, when: u32) -> Contact {
        Contact {
            code: code.to_owned(),
            owner: "red".into(),
            category: String::new(),
            cell,
            seen: when,
            first: when,
            fixed: code.ends_with("CNST"),
            quality: 100,
            health: 100,
            value: 3000,
            trail: Default::default(),
            previous: None,
        }
    }
    #[test]
    fn an_observed_deployment_consumes_one_unambiguous_vehicle_track() {
        let truck = contact("SMCV", Cell(82, 54), 16);
        let yard = contact("NACNST", Cell(81, 53), 32);
        let b = Book::default();
        let p = Policy::default();
        let mut used = BTreeSet::new();
        assert_eq!(
            reconcile(
                std::slice::from_ref(&truck),
                std::slice::from_ref(&yard),
                &mut used,
                32,
                &b,
                p
            ),
            1
        );
        assert_eq!(used, BTreeSet::from([0]));
        for other in [
            contact("SMCV", Cell(84, 54), 16),
            contact("AMCV", Cell(82, 54), 16),
            contact("SMCV", Cell(82, 54), 0),
            Contact {
                owner: "blue".into(),
                ..truck.clone()
            },
        ] {
            assert_eq!(
                reconcile(
                    &[other],
                    std::slice::from_ref(&yard),
                    &mut BTreeSet::new(),
                    32,
                    &b,
                    p
                ),
                0
            );
        }
        let vehicles = [truck.clone(), contact("SMCV", Cell(82, 55), 16)];
        assert_eq!(
            reconcile(
                &vehicles,
                std::slice::from_ref(&yard),
                &mut BTreeSet::new(),
                32,
                &b,
                p
            ),
            0
        );
        assert_eq!(
            reconcile(
                &vehicles,
                std::slice::from_ref(&yard),
                &mut BTreeSet::from([0]),
                32,
                &b,
                p
            ),
            1
        );
        let newer = contact("SMCV", Cell(82, 54), 48);
        for redeploy in [None, Some(false), Some(true)] {
            assert_eq!(
                reconcile(
                    std::slice::from_ref(&yard),
                    std::slice::from_ref(&newer),
                    &mut BTreeSet::new(),
                    48,
                    &b,
                    Policy { redeploy, ..p }
                ),
                usize::from(redeploy == Some(true))
            );
        }
    }
}
