//! SpecialTasks utility targets. Use the published range, including fractional
//! values, and the same raw 1/256-cell coordinates as the tactical client.
use super::*;
use crate::brain::{production, situation};
use crate::special::Super;

fn coverage(positions: &[Vector], radius: f64) -> HashMap<Pos, usize> {
    let mut cells = HashMap::new();
    let reach = radius.ceil() as i32;
    let mut disk = Vec::new();
    for dx in -reach..=reach {
        for dy in -reach..=reach {
            if (dx as f64).powi(2) + (dy as f64).powi(2) <= (radius + 1.).powi(2) {
                disk.push((dx, dy));
            }
        }
    }
    for &(ux, uy) in positions {
        let x = (ux / 256.).floor() as i32;
        let y = (uy / 256.).floor() as i32;
        for &(dx, dy) in &disk {
            let cell = (x + dx, y + dy);
            if cell.0 < 0 || cell.1 < 0 {
                continue;
            }
            let px = (cell.0 as f64 + 0.5) * 256.;
            let py = (cell.1 as f64 + 0.5) * 256.;
            *cells.entry(cell).or_default() +=
                usize::from((px - ux).hypot(py - uy) / 256. <= radius);
        }
    }
    cells
}
fn winner(cells: &HashMap<Pos, usize>) -> Option<Pos> {
    cells
        .iter()
        .min_by_key(|&(&cell, &n)| (Reverse(n), cell))
        .map(|(&(x, y), _)| (x * 256 + 128, y * 256 + 128))
}
fn anti_air_goal(cells: &HashMap<Pos, usize>) -> Result<Pos> {
    winner(cells).ok_or_else(|| anyhow::anyhow!("no valid reconnaissance cell for anti-air targets"))
}
struct Targets<'a> {
    owners: Vec<&'a House>,
    units: Vec<&'a Object>,
    buildings: Vec<&'a Object>,
    home: Vec<&'a Object>,
}
impl<'a> Targets<'a> {
    fn new(v: &View<'a>) -> Self {
        let mut owners = v
            .snap
            .s
            .houses
            .iter()
            .filter(|h| situation::economic_enemy(v.h, h))
            .collect::<Vec<_>>();
        owners.sort_by_key(|h| h.array_index);
        let (mut home, mut buildings, mut units) = (vec![], vec![], vec![]);
        for u in &v.snap.s.objects {
            if u.in_limbo || !v.w.types.contains_key(&u.pointer_technotypeclass) {
                continue;
            }
            if u.pointer_house == v.h.self_ {
                if u.object_type == 6 {
                    home.push(u)
                }
            } else if owners.iter().any(|h| h.self_ == u.pointer_house) {
                if u.object_type == 6 {
                    buildings.push(u)
                } else {
                    units.push(u)
                }
            }
        }
        Self {
            owners,
            units,
            buildings,
            home,
        }
    }
    fn recon(&self, v: &View, radius: f64) -> Result<Option<Pos>> {
        let aa = self
            .units
            .iter()
            .filter(|o| production::anti_air(&v.w.cfg.rules, v.w.name(o)))
            .map(|o| {
                let p = raw(o);
                (p.0 as f64, p.1 as f64)
            })
            .collect::<Vec<_>>();
        if aa.is_empty() {
            return Ok(self
                .buildings
                .first()
                .or_else(|| self.units.first())
                .or_else(|| self.home.first())
                .map(|o| raw(o)));
        }
        anti_air_goal(&coverage(&aa, radius)).map(Some)
    }
    fn undefended(&self, v: &View) -> Option<Pos> {
        for e in &self.owners {
            if e.money >= 400 {
                continue;
            }
            let b: Vec<_> = self
                .buildings
                .iter()
                .copied()
                .filter(|b| b.pointer_house == e.self_)
                .collect();
            if b.is_empty() {
                continue;
            }
            let value = v
                .snap
                .troops
                .list
                .iter()
                .filter(|g| g.owner == e.self_)
                .filter(|g| {
                    g.members
                        .iter()
                        .filter_map(|ptr| v.snap.index.get(ptr))
                        .any(|u| {
                            b.iter().any(|o| {
                                bounds_distance(
                                    raw(u),
                                    point(o),
                                    v.w.size(o.pointer_technotypeclass),
                                ) <= 20.
                            })
                        })
                })
                .flat_map(|g| g.members.iter())
                .filter_map(|ptr| v.snap.index.get(ptr))
                .map(|u| v.w.types[&u.pointer_technotypeclass].cost as i64)
                .sum::<i64>();
            if value <= 2000 {
                return b
                    .into_iter()
                    .min_by_key(|o| {
                        self.units
                            .iter()
                            .filter(|u| gap(raw(u), raw(o)) < 6.)
                            .count()
                    })
                    .map(raw);
            }
        }
        None
    }
    fn para(&self, v: &View<'a>) -> Result<Option<Pos>> {
        if let Some(p) = self.undefended(v) {
            return Ok(Some(p));
        }
        let visible = v
            .enemy
            .iter()
            .map(|&u| (u.pointer_self, u))
            .collect::<HashMap<_, _>>();
        let groups = v
            .snap
            .troops
            .list
            .iter()
            .filter_map(|g| {
                let us = g
                    .members
                    .iter()
                    .filter_map(|ptr| visible.get(ptr).copied())
                    .collect::<Vec<_>>();
                (!us.is_empty()).then_some((g.id, g.domain, us))
            })
            .collect::<Vec<_>>();
        let radius = number_setting(v, "BaseRadius", 6.);
        if !groups.is_empty() {
            if let Some(p) = reinforcement(v, &groups, radius)? {
                return Ok(Some(p));
            }
        }
        let Some(first) = self.home.first() else {
            return Ok(None);
        };
        let target = groups
            .iter()
            .flat_map(|(_, _, us)| us.iter().copied())
            .min_by_key(|u| {
                self.home
                    .iter()
                    .map(|b| gap(raw(u), raw(b)).to_bits())
                    .min()
            });
        let Some(t) = target else {
            return Ok(Some(raw(first)));
        };
        let b = self
            .home
            .iter()
            .min_by_key(|b| gap(raw(b), raw(t)).to_bits())
            .unwrap();
        let (x, y) = raw(b);
        let dx = (raw(t).0 - x) as f64;
        let dy = (raw(t).1 - y) as f64;
        let length = dx.hypot(dy);
        Ok(Some(if length < 1. {
            (x, y)
        } else {
            (
                (x as f64 + dx / length * radius * 256.) as i32,
                (y as f64 + dy / length * radius * 256.) as i32,
            )
        }))
    }
}
fn reinforcement<'a>(
    v: &View<'a>,
    groups: &[(Ptr, i32, Vec<&'a Object>)],
    radius: f64,
) -> Result<Option<Pos>> {
    let owners = v.snap.allies.cohort(v.snap.s, v.h);
    let bases = v
        .snap
        .s
        .objects
        .iter()
        .filter(|b| b.object_type == 6 && live(b) && owners.contains(&b.pointer_house))
        .collect::<Vec<_>>();
    let mut best = None;
    for g in v
        .snap
        .troops
        .list
        .iter()
        .filter(|g| g.owner == v.h.self_ && g.domain == 1)
    {
        let team = g
            .members
            .iter()
            .filter_map(|p| v.snap.index.get(p).copied())
            .collect::<Vec<_>>();
        if bases.iter().any(|b| {
            team.iter().any(|u| {
                bounds_distance(raw(u), point(b), v.w.size(b.pointer_technotypeclass)) <= radius
            })
        }) {
            continue;
        }
        let tanks = team
            .iter()
            .filter(|u| matches!(innate(v, u), "T1TANK" | "FRMOV" | "FRYAOKONG" | "FRYAOSAI"))
            .copied()
            .collect::<Vec<_>>();
        if tanks.is_empty() {
            continue;
        }
        let mut nearest = None;
        for (gid, domain, others) in groups {
            if *domain != 1 {
                continue;
            }
            for o in others {
                for &u in &tanks {
                    let cost = march::distance(v, u, raw(o), 1., f64::INFINITY);
                    let key = (cost.to_bits(), *gid, u.pointer_self);
                    if cost.is_finite() && nearest.is_none_or(|(k, _, _)| key < k) {
                        nearest = Some((key, others, u));
                    }
                }
            }
        }
        let Some((key, others, tank)) = nearest else {
            continue;
        };
        if matches!(defense_forecast(v, team, others.clone())?, Some(-1..=2))
            && best.is_none_or(|(k, _)| key < k)
        {
            best = Some((key, raw(tank)));
        }
    }
    Ok(best.map(|(_, p)| p))
}
fn available(q: &Super, seat: i32) -> bool {
    q.seat == seat && q.ready && matches!(q.kind, 4 | 6)
}
pub(super) fn orders(v: &View, p: &mut Plan) -> Result<()> {
    let mut targets = None;
    for q in v
        .snap
        .intel
        .supers
        .iter()
        .filter(|q| available(q, v.h.array_index))
    {
        let goals = targets.get_or_insert_with(|| Targets::new(v));
        let point = if q.kind == 6 {
            goals.recon(v, q.radius)?
        } else {
            anyhow::ensure!(v.snap.troops.ready(v.f), "paratrooper formations missing");
            goals.para(v)?
        };
        if let Some((x, y)) = point {
            p.orders.push(Order {
                op: 9,
                kind: 1,
                seat: q.seat,
                heap: q.index,
                x,
                y,
                ..Default::default()
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::directions::{
        campaign::fixtures::{map, state},
        tests::replay_setup,
    };
    use serde_json::json;
    #[test]
    fn drain26_one_clock_before_supers() {
        let Some((mut w,_))=replay_setup() else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":100,"houses":[[1,1,false,0],[2,2,false,0]],"units":[
            [100,1100,1,"GACNST",1,1664,5760,1000,3000,5,0,false,false,null,false],
            [101,1101,1,"GAPOWR",1,2688,2688,750,800,5,0,false,false,null,false],
            [102,1102,2,"DISK",3,3584,2944,600,1750,5,0,false,false,null,false]
        ]}));
        s.houses[0].power_output=200;s.houses[0].power_drain=50;
        s.houses[0].faction="French".into();
        let ops=missions::Operations::default();
        for (key,value,failed) in [("ReactiveDrain","no",false),("Enabled","false",false),
            ("DrainRadius","NaN",true),("DrainRadius","bad",true),("DrainRadius","",true)] {
            for (until,due) in [(None,115),(Some(120),105)]{
                let mut rx=Reaction::default();
                let mut drain=super::super::super::drain::Drain::default();
                drain.raid_until=until;
                let mut sales=Vec::new();
                for f in [100,101,105,115]{
                    let cfg=w.cfg.special.entry("Settings".into()).or_default();
                    cfg.insert("Enabled".into(),"yes".into());
                    cfg.insert("ReactiveDrain".into(),"yes".into());
                    cfg.insert("DrainRadius".into(),"２".into());
                    cfg.insert("DrainPlants".into(),"GAPOWR".into());
                    if f==100{cfg.insert(key.into(),value.into());}
                    s.current_frame=f;
                    let feed=crate::special::Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,"supers":[[1,3,6,1,2.]]})).unwrap()).unwrap();
                    let snap=Snap::new(&feed,&w,&s,&[],[0;4],0,vec![]);
                    let mut p=Plan::default();
                    rx.plan(&View::build(&snap,&s.houses[0]),&ops,&mut drain,&mut p);
                    assert_eq!(p.maneuver_error.is_some(),f==100&&failed,"{key} {value} {f}");
                    if f==100&&failed {
                        assert_eq!(rx.last,None);
                        assert!(!p.orders.iter().any(|q|q.op==9));
                    }
                    for q in p.orders.into_iter().filter(|q|q.op==5){
                        sales.push((f,q.actor));drain.sent(q);drain.reply(q,true);
                    }
                }
                assert_eq!(sales,vec![(if failed{101}else{due},101)],"{key} {value} {until:?}");
            }
        }
    }

    #[test]
    fn drain26_config_decimals() {
        use crate::config::config_float;
        for (s,n) in [("２",2.),("1_３",13.),("٠.٢e+２",20.),("-0.1_2",-0.12),("2_0",20.)]{
            assert_eq!(config_float(s).unwrap(),n);
        }
        for s in ["1__3","1_","_1","2_.0","1._0","1e_2","1e+_2","0x10","²","NaN","Inf","1e309",""]{
            assert!(config_float(s).is_err(),"{s}");
        }
    }

    #[test]
    fn utility26_invalid_setting_does_not_consume_the_tick() {
        let Some((mut w, _))=replay_setup() else{return};
        map(&mut w,false);
        let mut s=state(&mut w,&json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [100,1100,2,"HTK",1,2688,2688,180,500,5,0,false,false]
        ]}));
        let ops=missions::Operations::default();
        for (value,failed) in [(Some("maybe"),true),(Some(""),true),(Some("yes ;text"),true),
                               (Some("OFF"),false),(Some("0"),false),(None,false)] {
            let mut rx=Reaction::default();
            for f in [100,101,115] {
                let setting=w.cfg.special.entry("Settings".to_string()).or_default();
                setting.remove("Enabled");
                if let Some(v)=if f==100 {value} else {Some("On")} {setting.insert("Enabled".into(),v.into());}
                s.current_frame=f;
                let feed=crate::special::Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,"supers":[[1,3,6,1,2.]]})).unwrap()).unwrap();
                let snap=Snap::new(&feed,&w,&s,&[],[0;4],0,vec![]);
                let mut p=Plan::default();
                rx.plan(&View::build(&snap,&s.houses[0]),&ops,&mut Default::default(),&mut p);
                assert_eq!(p.maneuver_error.is_some(),failed && f==100,"{value:?} {f}");
                assert_eq!(p.orders.iter().filter(|q|q.op==9).count(),usize::from(f==if failed{101}else{115}));
                assert_eq!(rx.last,if failed {if f==100{None}else{Some(101)}}else if f==115{Some(115)}else{Some(100)});
            }
        }
    }
    #[test]
    fn utility26_failed_recon_keeps_earlier_orders_and_retries() {
        let Some((mut w, _))=replay_setup() else{return};
        map(&mut w,false);
        w.cfg.special.entry("Settings".into()).or_default().insert("Enabled".into(),"yes".into());
        let mut s=state(&mut w,&json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
            [100,1100,2,"HTK",1,-640,-640,180,500,5,0,false,false],
            [101,1101,1,"NACNST",1,2688,2688,1000,3000,5,0,false,false]
        ]}));
        s.houses[1].money=400;
        let mut rx=Reaction::default();
        let ops=missions::Operations::default();
        for f in [100,101,102,103] {
            s.current_frame=f;
            if f==102 {s.objects[0].coordinates=Some(crate::brain::ground::xy((2688,2688)));}
            let feed=crate::special::Feed::decode(f,123,&serde_json::to_vec(&json!({"pid":123,"frame":f,
                "supers":[[1,2,6,1,6.],[1,3,6,1,0.],[1,8,4,1,3.]]})).unwrap()).unwrap();
            let mut snap=Snap::new(&feed,&w,&s,&[],[0;4],0,vec![]);
            snap.troops=units::Groups::upper_bound(&s);
            let mut p=Plan::default();
            rx.plan(&View::build(&snap,&s.houses[0]),&ops,&mut Default::default(),&mut p);
            assert_eq!(p.maneuver_error.is_some(),f<102);
            assert_eq!(rx.last,if f<102{None}else{Some(102)});
            let ids=p.orders.iter().filter(|q|q.op==9).map(|q|q.heap).collect::<Vec<_>>();
            if f<102 {assert_eq!(ids,[2]);} else if f==102 {assert_eq!(&ids[..2],&[2,3]);} else {assert!(ids.is_empty());}
        }
    }
    #[test]
    fn utility_coverage() {
        let Some(root) = std::env::var_os("NX_EVIDENCE") else {
            return;
        };
        type Case = (Vec<Vector>, f64, Vec<(i32, i32, usize)>, Option<Vector>);
        let cases: Vec<Case> = serde_json::from_slice(
            &std::fs::read(Path::new(&root).join("utility-coverage.json")).unwrap(),
        )
        .unwrap();
        let mut count = 0;
        for (i, (pts, r, scores, goal)) in cases.iter().enumerate() {
            let got = coverage(pts, *r);
            assert_eq!(got.len(), scores.len(), "fixture {i}");
            for &(x, y, n) in scores {
                assert_eq!(got[&(x, y)], n, "fixture {i} at {x},{y}");
            }
            assert_eq!(
                winner(&got),
                goal.map(|(x, y)| (x as i32, y as i32)),
                "goal {i}"
            );
            assert_eq!(anti_air_goal(&got).is_err(), scores.is_empty());
            count += scores.len();
        }
        eprintln!("{} reference utility fixtures, {count} cells", cases.len());
        assert_eq!((cases.len(), count), (235, 109239));
    }
    #[test]
    fn utility_issued() {
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        map(&mut w, false);
        let s = state(
            &mut w,
            &json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
                [21,1001,2,"HTK",1,7808,7808,100,500,5,0,false,false],
                [22,1002,2,"HTK",1,8064,8064,100,500,5,0,false,false],
                [23,1003,2,"HTNK",1,12928,12928,100,900,5,0,false,false]
            ]}),
        );
        let intel=crate::special::Feed::decode(100,123,br#"{"pid":123,"frame":100,"supers":[[1,8,6,1,3.0],[2,8,6,1,3.0],[1,9,6,0,3.25],[1,10,7,1,3.0]]}"#).unwrap();
        assert_eq!(intel.supers.len(), 4);
        assert_eq!(intel.supers[2].radius, 3.25);
        let snap = Snap::new(&intel, &w, &s, &[], [0; 4], 0, vec![]);
        let v = View::build(&snap, &s.houses[0]);
        let mut p = Plan::default();
        orders(&v, &mut p).unwrap();
        assert_eq!(p.orders.len(), 1);
        let q = &p.orders[0];
        assert_eq!(
            (q.op, q.seat, q.kind, q.heap, q.x, q.y),
            (9, 1, 1, 8, 7296, 8064)
        );
    }
    #[test]
    fn utility_paratrooper_boundaries() {
        let Some((mut w, _)) = replay_setup() else {
            return;
        };
        map(&mut w, false);
        let mut s = state(
            &mut w,
            &json!({"frame":100,"houses":[[1,1,false,2],[2,2,false,4]],"units":[
                [12,2001,1,"NACNST",0,2688,2688,1000,3000,5,0,false,false],
                [31,2002,2,"GACNST",0,10368,2688,1000,3000,5,0,false,false],
                [32,2003,2,"GAPOWR",0,15488,2688,1000,800,5,0,false,false],
                [41,2004,2,"MTNK",1,10624,2688,300,1000,5,0,false,false],
                [42,2005,2,"MTNK",1,10880,2688,300,1000,5,0,false,false]
            ]}),
        );
        let intel = crate::special::Feed::decode(
            100,
            123,
            br#"{"pid":123,"frame":100,"supers":[[1,4,4,1,5.5]]}"#,
        )
        .unwrap();
        let run = |w: &World, s: &GameState| {
            let mut snap = Snap::new(&intel, w, s, &[], [0; 4], 0, vec![]);
            snap.troops = units::Groups::upper_bound(s);
            let mut p = Plan::default();
            orders(&View::build(&snap, &s.houses[0]), &mut p).unwrap();
            p.orders.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>()
        };
        s.houses[1].money = 399;
        assert_eq!(run(&w, &s), [(15488, 2688)]);
        s.houses[1].money = 400;
        assert_eq!(run(&w, &s), [(4224, 2688)]);
        s.houses[1].money = 399;
        w.types
            .get_mut(&s.objects[3].pointer_technotypeclass)
            .unwrap()
            .cost += 1;
        assert_eq!(run(&w, &s), [(4224, 2688)]);
        s.houses[1].money = 400;
        s.objects.truncate(3);
        assert_eq!(run(&w, &s), [(2688, 2688)]);
        s.objects.remove(0);
        assert!(run(&w, &s).is_empty());
    }
}
