//! An actual gun, legal target and shroud, with no dependence on any bot.
use super::*;
use ra_arena_vera::launch::Match;
use vera20k_core::sim::runtime::SimRuntime;

struct Site {
    cfg: MatchConfig,
    game: Match,
    gun: u64,
    power: Option<u64>,
    near: u64,
    remote: u64,
}

impl Site {
    fn new(powered: bool, shroud: bool) -> Self {
        let mut cfg = fixture();
        cfg.map = "PCOFDUNE.MAP".into();
        cfg.seed = 42;
        cfg.shroud = Some(shroud);
        cfg.fog_of_war = Some(shroud);
        let mut game = launch(&game_dir(None).unwrap(), &cfg).unwrap();
        let [owner, foe] = game.owners[..] else {
            unreachable!()
        };
        let rt = &mut game.scene.runtime;
        let mut put = |name: &str, player, x, y| {
            rt.simulation
                .spawn_object_with_map_overlays(name, player, x, y, 0, &rt.resources.rules)
                .unwrap_or_else(|| panic!("could not spawn {name} at ({x},{y})"))
        };
        let power = powered.then(|| put("GAPOWR", owner, 59, 83));
        let gun = put("ATESLA", owner, 62, 81);
        let near = put("HTNK", foe, 65, 81);
        let remote = rt
            .simulation
            .entities()
            .iter_sorted()
            .find(|(_, e)| e.owner() == foe && (e.position.rx(), e.position.ry()) == game.starts[1])
            .unwrap()
            .0;
        for _ in 0..16 {
            advance(rt, &cfg, &[]);
        }
        Self {
            cfg,
            game,
            gun,
            power,
            near,
            remote,
        }
    }
    fn checks(&self, index: usize) -> Checks<'_> {
        let rt = &self.game.scene.runtime;
        Checks {
            sim: &rt.simulation,
            rules: &rt.resources.rules,
            owner: self.game.owners[index],
        }
    }
    fn fire(&mut self, order: Order) {
        let checks = self.checks(0);
        assert!(observe(&checks, 0).offers(&order), "absent {order:?}");
        let payload = checks.validate(&order).unwrap();
        let cmd = CommandEnvelope::new(checks.owner, checks.sim.session().tick() + 1, payload);
        assert!(advance(&mut self.game.scene.runtime, &self.cfg, &[cmd]) > 0);
    }
}

fn advance(rt: &mut SimRuntime, cfg: &MatchConfig, cmd: &[CommandEnvelope]) -> usize {
    rt.advance_frame(
        cmd,
        cfg.tick_ms,
        TickLane::Ordinary,
        &mut FrameEffects::empty(),
    )
    .unwrap()
    .tick
    .executed_commands as usize
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn static_orders_need_real_range_even_during_charge_and_do_not_enable_movement() {
    for shroud in [false, true] {
        let mut s = Site::new(true, shroud);
        let c = s.checks(0);
        let view = observe(&c, 0);
        let tower = s.gun;
        let attack = Order::actor(Kind::Attack, tower, s.near, 0);
        assert!(view.own.iter().any(|o| o.id == tower && !o.orderable));
        assert!(
            view.offers(&attack),
            "tower should see a nearby tank, shroud={shroud}"
        );
        for denied in [
            Order::actor(Kind::Attack, tower, s.remote, 0),
            Order::actor(Kind::Attack, tower, tower, 0),
            Order::actor(Kind::Attack, tower, s.power.unwrap(), 0),
            Order::actor(Kind::Attack, s.power.unwrap(), s.near, 0),
            Order::actor(Kind::Attack, tower, s.near, 1),
            Order::actor(Kind::ForceTarget, tower, s.power.unwrap(), 0),
            Order::actor(Kind::ForceTarget, tower, s.near, 0),
            Order::actor(Kind::ForceCell, tower, 62, 81),
            Order::actor(Kind::ForceCell, tower, 81, 53),
            Order::actor(Kind::ForceCell, tower, 512, 79),
            Order::actor(Kind::Move, tower, 62, 83),
            Order::actor(Kind::AttackMove, tower, 62, 83),
            Order::actor(Kind::Harvest, tower, 62, 83),
            Order::actor(Kind::Capture, tower, s.remote, 0),
        ] {
            assert!(
                !view.offers(&denied) && c.validate(&denied).is_none(),
                "{denied:?}"
            );
        }
        assert!(s.checks(1).validate(&attack).is_none());
        let original = c.sim.entities().health(s.near).unwrap().current();
        s.fire(attack);
        let mut damage = false;
        for i in 1..=128 {
            advance(&mut s.game.scene.runtime, &s.cfg, &[]);
            let c = s.checks(0);
            if i % 16 == 0 {
                let far = Order::actor(Kind::Attack, s.gun, s.remote, 0);
                assert!(
                    c.validate(&far).is_none() && !observe(&c, 0).offers(&far),
                    "far at {i}"
                );
            }
            damage |= c
                .sim
                .entities()
                .health(s.near)
                .is_none_or(|h| h.current() < original);
        }
        assert!(damage, "no engine damage");
    }
}

#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn powered_gun_offers_scoped_ground_fire_but_hidden_spy_cannot_supply_a_handle() {
    let mut s = Site::new(true, true);
    let rt = &mut s.game.scene.runtime;
    let spy = [(64, 82), (64, 81), (63, 81), (64, 80)]
        .into_iter()
        .find_map(|(x, y)| {
            rt.simulation.spawn_object_with_map_overlays(
                "SPY",
                s.game.owners[1],
                x,
                y,
                0,
                &rt.resources.rules,
            )
        })
        .expect("a legal spy spawn beside the tower");
    for _ in 0..16 {
        advance(rt, &s.cfg, &[]);
    }
    let c = s.checks(0);
    let view = observe(&c, 0);
    let hidden = c.sim.entities().get(spy).unwrap();
    assert!(c.sim.entities().is_alive(spy) && c.visible_cell((hidden.position.rx(), hidden.position.ry())));
    assert!(!view.contacts.contains(&spy));
    for k in [Kind::Attack, Kind::ForceTarget] {
        let order = Order::actor(k, s.gun, spy, 0);
        assert!(c.validate(&order).is_none() && !view.offers(&order));
    }
    let cell = view
        .orders
        .iter()
        .find(|o| o.subject == s.gun && o.kind == Kind::ForceCell)
        .expect("missing ground sample")
        .clone();
    assert!(c.visible_cell(cell.cell().unwrap()));
    assert!(matches!(
        c.validate(&cell),
        Some(Command::ForceAttackCell { .. })
    ));
    let ext = ra_arena_vera::actions::Extensions {
        map_knowledge: true, terrain_intel: true, observations: true, ..Default::default()
    };
    let direct = Order::actor(Kind::TurretFire, s.gun, cell.arg1, cell.arg2);
    assert!(c.validate(&direct).is_none());
    assert!(c.actor_capabilities(s.gun, ext).contains(&Kind::TurretFire));
    assert!(matches!(c.validate_with(&direct, ext), Some(Command::ForceAttackCell { .. })));
    assert!(c.validate_with(&Order::actor(Kind::TurretFire, s.gun, 511, 511), ext).is_none());
    assert!(c.validate_with(&Order::actor(Kind::TurretFire, spy, cell.arg1, cell.arg2), ext).is_none());
    s.fire(cell);
}
#[test]
#[ignore = "requires retail YR assets (RA2_DIR)"]
fn low_power_removes_powered_gun_orders() {
    let s = Site::new(false, false);
    let c = s.checks(0);
    assert!(c.visible_cell((65, 81)));
    assert!(
        c.validate(&Order::actor(Kind::Attack, s.gun, s.near, 0))
            .is_none()
    );
    assert!(!observe(&c, 0).orders.iter().any(|o| o.subject == s.gun
        && matches!(o.kind, Kind::Attack | Kind::ForceCell | Kind::ForceTarget)));
}
