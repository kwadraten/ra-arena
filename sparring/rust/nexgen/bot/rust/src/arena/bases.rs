//! Track one opponent in a two-seat match. Never retain object IDs, create
//! invisible actors, or turn a geographic estimate into a command permission.
use super::*;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Source {
    Start,
    Industry,
    Mobile,
    Yard,
}

#[derive(Default)]
pub(super) struct Tracker {
    fix: Option<(Source, Pos)>,
    // Once contradicted or replaced, the opening prior stays retired even if
    // the new base disappears. A fresh observation can always restore it.
    retired: bool,
}

impl Tracker {
    pub(super) fn observe(
        &mut self,
        w: &World,
        s: &GameState,
        starts: &HashMap<u32, Pos>,
        full_map: bool,
        visible: impl Fn(Pos) -> bool,
    ) -> Option<DuelGeometry> {
        let enemy = s
            .houses
            .iter()
            .find(|h| h.self_ != OWN && h.self_ != catalog::NEUTRAL)?;
        if enemy.defeated {
            self.fix = None;
            self.retired = true;
        } else {
            let contacts = s.objects.iter().filter_map(|o| {
                if o.pointer_house != enemy.self_ || !o.on_map || o.in_limbo || o.health <= 0 {
                    return None;
                }
                let name = w.name(o);
                let source = if o.object_type == 6 && w.yard(name) {
                    Source::Yard
                } else if w.mcv(name) && !o.deployed {
                    Source::Mobile
                } else if o.object_type == 6 && (w.war(name) || w.refn(name)) {
                    Source::Industry
                } else {
                    return None;
                };
                Some((source, view::at(o)))
            });
            self.update(starts.get(&enemy.self_).copied(), contacts, visible);
        }
        Some(DuelGeometry {
            enemy: enemy.self_,
            base: self.fix.map(|(_, p)| p),
            full_map,
        })
    }

    fn update(
        &mut self,
        start: Option<Pos>,
        contacts: impl Iterator<Item = (Source, Pos)>,
        visible: impl Fn(Pos) -> bool,
    ) {
        if !self.retired {
            self.fix = start.map(|p| (Source::Start, p));
        }
        // Keep the same yard when several are visible. A newly observed MCV
        // must still supersede a fogged yard when a player packs and moves.
        let best = contacts
            .max_by_key(|&item| (item.0, self.fix == Some(item), std::cmp::Reverse(item.1)));
        if let Some((kind, (x, y))) = self.fix {
            let cleared = match kind {
                Source::Start => (-2..=2).all(|dx| (-2..=2).all(|dy| visible((x + dx, y + dy)))),
                _ => visible((x, y)),
            };
            if cleared {
                self.fix = None;
                self.retired = true;
            }
        }
        if let Some((kind, p)) = best {
            if kind >= Source::Mobile || self.fix.is_none_or(|(old, _)| old <= kind) {
                self.fix = Some((kind, p));
                self.retired = true;
            }
        }
    }

    pub(super) fn unconfirmed(&self) -> Option<Pos> {
        self.fix
            .filter(|(kind, _)| *kind == Source::Start)
            .map(|(_, p)| p)
    }
    pub(super) fn diagnostic(&self) -> Value {
        self.fix.map_or(Value::Null, |(source, p)| {
            json!({
                "cell":p, "source":format!("{source:?}")
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Source::*, *};

    #[test]
    fn movement_redeployment_and_visible_loss() {
        let mut track = Tracker::default();
        let start = Some((146, 76));
        let fog = |_| false;
        track.update(start, [].into_iter(), fog);
        assert_eq!(track.fix, Some((Start, (146, 76))));
        track.update(start, [(Industry, (110, 84))].into_iter(), fog);
        assert_eq!(track.fix, Some((Industry, (110, 84))));
        for cell in [(111, 82), (103, 87)] {
            track.update(start, [(Mobile, cell)].into_iter(), fog);
            assert_eq!(track.fix, Some((Mobile, cell)));
        }
        let yard = (Yard, (101, 87));
        track.update(start, [yard].into_iter(), fog);
        track.update(start, [(Industry, (146, 76))].into_iter(), fog);
        assert_eq!(track.fix, Some(yard));
        track.update(start, [yard, (Yard, (70, 87))].into_iter(), |_| true);
        assert_eq!(track.fix, Some(yard));
        track.update(start, [].into_iter(), fog);
        assert_eq!(track.fix, Some(yard));
        track.update(start, [(Mobile, (97, 80))].into_iter(), fog);
        assert_eq!(track.fix, Some((Mobile, (97, 80))));
        track.update(start, [].into_iter(), |p| p == (97, 80));
        track.update(start, [].into_iter(), fog);
        assert_eq!(track.fix, None);
        track.update(start, [yard].into_iter(), fog);
        assert_eq!(track.fix, Some(yard));
    }

    #[test]
    fn only_live_sight_can_retire_a_spawn() {
        let mut track = Tracker::default();
        let start = Some((20, 9));
        let mut t = terrain::Terrain::default();
        t.install(&json!({"rows":[[9,18,5,67,1]]})).unwrap();
        let rows = |cells| {
            json!({"exploredTerrain":(7..=11).map(|y|
            json!({"x":18,"y":y,"cells":cells})).collect::<Vec<_>>()})
        };
        for row in ["000ab", "ggrfg", "ggggr"] {
            let d = packet(rows(row));
            t.update(&d, &Catalog::default(), &GameState::default())
                .unwrap();
            track.update(start, [].into_iter(), |p| t.visible(p));
            assert_eq!(track.fix.is_none(), row == "ggggr");
        }
        track.update(start, [].into_iter(), |_| false);
        assert_eq!(track.fix, None);
    }
}
