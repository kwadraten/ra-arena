//! Offline-only, same compiled rules and combat adapter as the live planner.
//! Each row uses catalog indices. No materialized Cartesian product at boot.
use super::*;
use serde_json::json;
use std::{
    io::{self, Write},
    path::Path,
};

pub fn export(book: &Book, path: &Path) -> io::Result<()> {
    if book.registered.is_empty() || book.registered.len() > 1024 {
        return Err(crate::world::bad(
            "exchange audit needs 1..1024 registered types and --rules",
        ));
    }
    let mut file = io::BufWriter::new(std::fs::File::create_new(path)?);
    write(book, &mut file)?;
    file.flush()
}

// Bounds have separate units. They are never added to conventional HP
// damage or treated as a known chance of successfully arriving.
fn conditional(book: &Book, code: &str, a: &Stats, b: &Stats) -> Option<serde_json::Value> {
    if !a.body_known || !b.body_known {
        return None;
    }
    let mut values = serde_json::Map::new();
    if b.hit(a).suicide {
        values.insert("otherSelfDestructs".into(), json!(true));
    }
    if a.hit(b).suicide {
        values.insert("selfDestructs".into(), json!(true));
    }
    if let Some(s) = book.sortie(code, a, b) {
        values.insert("sortie".into(),json!({"children":s.passes,"events":s.events_per_pass,
            "damagePerEvent":s.damage,"intercepted":s.delivered(0,b.full),"allArrive":s.delivered(s.passes,b.full),
            "hp":s.child_hp,"regenerate":s.refill,"reload":s.reload}));
    }
    if a.can_control(b) {
        values.insert(
            "control".into(),
            json!({"slots":a.control_slots,"temporary":b.cost_known.then_some(b.price),
        "release":0,"limit":a.control_limit}),
        );
    }
    if a.can_parasite(b)
        && let Some(p) = a.selected(b)
    {
        let x = if p.grapple {
            json!({"firstUpdate":70,"period":40,"damage":p.damage(b),
            "cullPercent":if a.veteran>=3{50}else{25}})
        } else if b.infantry() {
            json!({"bite":true,"hpBound":b.full})
        } else {
            json!({"firstUpdate":1,"period":p.reload,"damage":p.damage(b)})
        };
        values.insert("parasite".into(), x);
    }
    if let Some(ch) = a.channel(b) {
        values.insert(
            "status".into(),
            json!({"name":format!("{:?}",ch.status),"updates":(ch.updates>0).then_some(ch.updates),
            "range":ch.range,"min":ch.min}),
        );
    }
    if (a.engineer || a.spy)
        && let Some(s) = book.service(a, b, 100, None)
    {
        values.insert("service".into(),json!({"captured":s.captured,"cost":s.cost,
            "stolen":s.stolen,"blackout":s.blackout,
            "netHeldEnemy":(s.captured>0).then(||s.net_enemy()),
            "netRepairAt25":book.service(a,b,25,None).filter(|x|x.repaired>0).map(|x|x.net_repair())}));
    }
    if a.seats > 0
        && b.ifv_mode >= 0
        && let Some(r) = book.rider(*a, *b)
    {
        values.insert(
            "rider".into(),
            json!({"slot":format!("{:?}",r.primary.effect),
            "status":format!("{:?}",r.primary.status),"range":r.primary.range}),
        );
    }
    (!values.is_empty()).then_some(serde_json::Value::Object(values))
}
fn write(book: &Book, mut dest: impl Write) -> io::Result<()> {
    let catalog = book
        .registered
        .iter()
        .map(|(k, reg)| (k, *reg, book.get(k, "", 0, None)))
        .collect::<Vec<_>>();
    let metadata=catalog.iter().map(|(code,reg,s)|{
        json!({"id":code,"register":reg,"defined":book.known(code),"hp":s.body_known.then_some(s.full),
              "price":s.cost_known.then_some(s.price),"queue":book.duration(*s,1),"speed":s.speed,
              "oreLoad":book.load_value(s,s.storage,0),"gemsLoad":book.load_value(s,0,s.storage),
              "discountPer1000":book.industry(s,1000),
              "stages":s.gattling().then(||(0..3).map(|k|{let stage=book.stage(code,*s,k);(stage.primary.base,stage.primary.reload,stage.secondary.base,stage.secondary.reload)}).collect::<Vec<_>>()),
              "fragments":([1,2].map(|depth|book.fragments(code,0,depth).map(|(count,p)|(count,p.base,p.range)))),
              "control":s.primary.effect==Effect::Control,"parasite":s.primary.effect==Effect::Parasite,
              "rack":book.spawn(code).map(|r|r.kind.as_str()),"air":s.air,"naval":s.naval,
              "crush":s.crush,"omniCrush":s.omni_crush,"omniResistant":s.omni_crush_resistant,"building":s.building,"retailBuilding":s.counts_as_building(),"baseUnit":book.base_unit(code),"stationaryDefense":s.powered,
              "immuneToControl":s.immune_to_control(),"immuneToParasite":s.immune_to_parasite(),
              "suicideSlots":[s.primary.suicide,s.secondary.suicide],"capacity":s.control_slots,"leash":s.control_limit,"passive":s.passive,
              "primary":format!("{:?}",s.primary.status),"secondary":format!("{:?}",s.secondary.status)})
    }).collect::<Vec<_>>();
    writeln!(
        dest,
        "{}",
        json!({"schema":2,"source":book.source,"model":book.digest,
        "catalog":metadata,"horizon":640,"step":4,"scenarios":["close5","close12","hold12","cross12","retreat12","intercept12"],
        "columns":["a","b","a_model","b_model","conventional","trials","conditional"],
        "trialColumns":["lostHpA","lostHpB","proportionalCostA","proportionalCostB",
                        "fallA","fallB","firedA","firedB","missA","missB"]})
    )?;
    let trials = [
        scenario(5, Stance::Close),
        scenario(12, Stance::Close),
        scenario(12, Stance::Hold),
        scenario(12, Stance::Cross),
        scenario(12, Stance::Retreat),
        Trial {
            intercept: true,
            ..scenario(12, Stance::Hold)
        },
    ];
    for (i, (a, _, left)) in catalog.iter().enumerate() {
        let aa = Profile::new(book, a, left);
        for (j, (b, _, right)) in catalog.iter().enumerate() {
            let pair = Pair::new(aa, Profile::new(book, b, right));
            let mut prev = None;
            let row = trials.map(|trial| {
                let scores =
                    if trial.intercept && !pair.arms.iter().any(|x| x.model == Model::Spawn) {
                        prev
                    } else {
                        pair.run(trial)
                    };
                if trial.stance[1] == Stance::Hold {
                    prev = scores;
                }
                let [l, r] = scores?;
                let [ca, cb] = pair.debits([l, r]);
                Some((
                    l.damage, r.damage, ca, cb, l.fell, r.fell, l.fired, r.fired, l.evaded,
                    r.evaded,
                ))
            });
            serde_json::to_writer(
                &mut dest,
                &(
                    i,
                    j,
                    pair.arms[0].model.label(),
                    pair.arms[1].model.label(),
                    pair.direct(),
                    row,
                    conditional(book, a, left, right),
                ),
            )?;
            writeln!(dest)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_registration_ids_including_undefined_are_accounted_for_once() {
        let b = crate::rules::tests::compile(
            "[BuildingTypes]\n4=BLANK\n5=PLANT\n[PLANT]\nStrength=50\nArmor=wood\nCost=300\n",
        );
        let mut out = vec![];
        write(&b, &mut out).unwrap();
        let lines = std::str::from_utf8(&out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        let n = b.registered.len();
        assert_eq!(lines.len(), 1 + n * n);
        let meta = &lines[0]["catalog"];
        let blank = meta
            .as_array()
            .unwrap()
            .iter()
            .position(|v| v["id"] == "BLANK")
            .unwrap();
        for (i, row) in lines[1..].iter().enumerate() {
            assert_eq!(row[0], i / n);
            assert_eq!(row[1], i % n);
            assert_eq!(row[5].as_array().unwrap().len(), 6);
            if i / n == blank || i % n == blank {
                assert!(row[5][0].is_null());
                assert_eq!(row[2], "unknown_body");
            }
        }
    }
}
