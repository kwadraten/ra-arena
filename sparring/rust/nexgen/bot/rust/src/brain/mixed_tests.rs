use super::*;
use serde_json::{json,Value};
use crate::brain::directions::tests::replay_setup;

// Record the actual special simulation calls made by evaluate, including the
// reload clock at each target draw. Only this test enables the trace.
#[derive(Default)]
struct TriggerLog{shots:Vec<(usize,u64,usize)>,runs:Vec<Value>}
thread_local!{
    static TRACE:std::cell::RefCell<Option<TriggerLog>>=const{std::cell::RefCell::new(None)};
}
pub(super) fn record_trigger(s:&Sim,i:usize){
    let Some(h)=&s.heat[i]else{return};
    TRACE.with(|cell|if let Some(log)=cell.borrow_mut().as_mut(){
        log.shots.push((i,h.last.to_bits(),h.slot));
    });
}
pub(super) fn record_end(s:&Sim,d:&Duel,code:i32){
    TRACE.with(|cell|if let Some(log)=cell.borrow_mut().as_mut(){
        let status=match code{1=>"完成",2=>"无法继续有效交战",3=>"推演时限",_=>unreachable!()};
        log.runs.push(json!({"scenario":s.scenario,"start_seed":d.forces.each_ref().map(|f|f.seed),
            "shots":std::mem::take(&mut log.shots),"after":state(s),"heat":heat(s),"guns":guns(s),"status":status}));
    });
}

#[test]
fn gattling_shared_clock_and_legacy_settings(){
    use std::fs;
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let data:Value=serde_json::from_slice(&fs::read(root.join("resume25/end-cap3.json")).unwrap()).unwrap();
    let base=root.join("reload-receipts").join(format!("tune-{}-{}",std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let game=base.join("YURI");
    fs::create_dir_all(&game).unwrap();fs::create_dir(base.join("data")).unwrap();
    fs::copy(root.join("reference/data/rulesmd.ini"),base.join("data/rulesmd.ini")).unwrap();
    w.listener=Default::default();
    let mut tuning=vec![];
    for (i,text) in data["files"].as_array().unwrap().iter().enumerate(){
        let path=game.join("CombatEstimate.ini");
        fs::write(&path,text.as_str().unwrap()).unwrap();
        let at=std::time::UNIX_EPOCH+std::time::Duration::from_secs(1700000000+2*i as u64);
        fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(at).unwrap();
        assert!(w.refresh_combat(&game).is_some());
        assert!(w.listener.issue.is_none());
        let p=&w.catalog.settings;
        tuning.push(json!([p.controls,p.weight,p.crush,w.listener.model_rev]));
        assert!(w.refresh_combat(&game).is_none());
    }
    let input=&data["inputs"][0];
    w.catalog=Arc::new(Catalog::estimate_fixture(&game,serde_json::from_value(input["diff"].clone()).unwrap(),
        input["setup"][0].as_i64().unwrap()as i32));
    let mut gs=GameState::default();
    for group in input["forces"].as_array().unwrap(){
        for u in group.as_array().unwrap(){gs.objects.push(object(&w,u));}
    }
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,&w,&gs,&[],[0;4],0,vec![]);
    let refs=gs.objects.iter().collect::<Vec<_>>();
    let cut=input["forces"][0].as_array().unwrap().len();
    let groups=[&refs[..cut],&refs[cut..]];
    let d=Duel::new(&snap,groups,false,false,None).unwrap();
    assert!(d.staged&&!d.special);
    TRACE.with(|cell|cell.replace(Some(TriggerLog::default())));
    d.simulate(&w,input["scenario"].as_u64().unwrap()as usize).unwrap();
    let status=super::super::evaluate(&snap,groups,false,false,None).unwrap().status;
    let runs=TRACE.with(|cell|cell.take().unwrap().runs);
    let out=json!({"runs":runs,"status":status,"tuning":tuning});
    if let Some(name)=std::env::var_os("NX_END_RESULTS"){
        serde_json::to_writer(fs::File::create_new(name).unwrap(),&out).unwrap();
    }
    assert_eq!(runs.len(),4);
    assert!(runs.iter().all(|r|r["shots"].as_array().unwrap().len()==26));
    assert_eq!(out,data["out"]);
    println!("two config generations, one isolated and three scheduled runs, 104 trigger times");
}

fn state(s:&Sim)->Value{
    let bits=|v:&[f64]|v.iter().map(|x|x.to_bits()).collect::<Vec<_>>();
    let idx=|v:&[Option<usize>]|v.iter().map(|x|x.map_or(-1,|n|n as i32)).collect::<Vec<_>>();
    json!({"hp":bits(&s.hp),"next_fire":bits(&s.next),"lift_end":bits(&s.end),
        "lift_reload":bits(&s.reload),"overload_next":bits(&s.over),"owners":s.side,
        "controller":idx(&s.control),"lifter":idx(&s.held),"ever_lifted":s.lifted,"counters":s.events})
}

fn heat(s:&Sim)->Value{
    Value::Array(s.heat.iter().map(|u|match u{
        None=>Value::Null,
        Some(h)=>json!([h.value.to_bits(),h.slot,h.last.to_bits(),h.active]),
    }).collect())
}
fn guns(s:&Sim)->Value{
    Value::Array(s.units.iter().map(|u|json!(u.p.weapons.iter()
        .map(|a|(&a.name,a.cliffs,a.aa)).collect::<Vec<_>>())).collect())
}
fn object(w:&World,r:&Value)->Object {
    let n=|i:usize|r[i].as_f64().unwrap() as i32;
    let t=w.by(r[0].as_str().unwrap()).unwrap();
    assert_eq!(t.strength,n(7));assert_eq!(t.cost,n(8));
    Object{pointer_self:n(1)as u32,unique_id:n(1)as u32,pointer_technotypeclass:t.pointer_self,
        object_type:n(2),pointer_house:n(3)as u32,coordinates:Some(crate::brain::ground::xy((n(4)+512,n(5)+512))),
        // test_combat_estimates.troop has no raw.airborne field, so target_domain
        // falls back to movement_domain. Protobuf always has the boolean field.
        health:n(6),movement_domain:n(9),airborne:n(9)==3,deployed:r[10].as_bool().unwrap(),
        veterancy:r[11].as_f64().unwrap()as _,current_weapon_number:n(12),on_map:true,
        combat_telemetry_version:1,firepower_multiplier:1.,armor_multiplier:1.,..Default::default()}
}
fn exercise(w:&mut World,c:&Value)->Value{
    let ops=c["ops"].as_array().unwrap();
    let cfg=&c["setup"];
    let settings=&mut Arc::get_mut(&mut w.catalog).unwrap().settings;
    // max_frames is read only inside compute, which the test invokes last.
    settings.max_frames=ops.last().unwrap()["setup"][0].as_i64().unwrap()as i32;
    settings.controls=cfg[1].as_i64().unwrap()as i32;
    settings.crush=cfg[2].as_f64().unwrap();
    settings.hold=cfg[3].as_i64().unwrap()as i32;
    settings.weight=cfg[4].as_f64().unwrap();
    let intel=crate::special::Intel::default();
    let mut gs=GameState::default();
    let cut=c["forces"][0].as_array().unwrap().len();
    for group in c["forces"].as_array().unwrap(){
        for u in group.as_array().unwrap(){gs.objects.push(object(w,u));}
    }
    let snap=Snap::new(&intel,w,&gs,&[],[0;4],0,vec![]);
    let all=gs.objects.iter().collect::<Vec<_>>();
    let d=Duel::new(&snap,[&all[..cut],&all[cut..]],false,false,None).unwrap();
    assert_eq!(json!(d.forces.each_ref().map(|f|f.seed)),c["seeds"]);
    let mut s=initialize(w,&d,c["scenario"].as_u64().unwrap()as usize).unwrap();
    assert!(s.units.iter().zip(all).all(|(u,o)|u.obj.pointer_self==o.pointer_self));
    let start=state(&s);
    assert_eq!(start,c["start"]);
    let actions=c.get("initial_heat").is_some();
    let mut result=json!({"start":start});
    if actions{
        result["initial_heat"]=heat(&s);result["initial_guns"]=guns(&s);
        if c.get("matrix").is_some(){
            result["matrix"]=json!(d.tables[0].values.each_ref().map(|v|v.iter().map(|x|x.to_bits()).collect::<Vec<_>>()));
        }
    }
    let mut out=vec![];
    for (step,op) in ops.iter().enumerate(){
        let a=&op["args"];
        assert_eq!(&op["setup"].as_array().unwrap()[1..],&cfg.as_array().unwrap()[1..]);
        if step==0 {
            // The original tests explicitly put a weapon on cooldown before the first call.
            for (t,n) in s.next.iter_mut().zip(op["before"]["next_fire"].as_array().unwrap()){
                *t=f64::from_bits(n.as_u64().unwrap());
                assert!(matches!(*t,0.|20.|65.));
            }
        }
        assert_eq!(state(&s),op["before"],"{} step {step}",c["test"]);
        if actions{
            if op["cliff"]==true&&!s.terrain{s.terrain=true;s.cache.clear();}
            for (n,h) in s.heat.iter_mut().enumerate(){
                if let Some(h)=h{
                    let flag=op["prior_heat"][n][3].as_bool().unwrap();
                    if h.active!=flag{h.switch(flag);}
                }
            }
            assert_eq!(heat(&s),op["prior_heat"],"{} heat step {step}",c["test"]);
        }
        let mut entry=json!({});
        let num=|i:usize|a[i].as_f64().unwrap();
        let i=||num(0)as usize;
        match op["method"].as_str().unwrap(){
            "advance_gattling"=>{s.clock=num(0);s.heat_step(true);}
            "direct_damage"=>{
                // Two identical heavy tanks. Compare the actual direct salvo damage
                // before and after releasing the captured shooter.
                let j=(0..s.units.len()).find(|&j|j!=i()&&s.units[j].p.reg==s.units[i()].p.reg).unwrap();
                let shot=s.options(i(),j).iter().find(|x|x.kind==Effect::Direct).unwrap();
                assert_eq!(shot.damage,num(1));
                entry["return"]=json!(shot.damage.to_bits());
            }
            "apply_salvo"=>{
                s.clock=num(0);
                let pending:Vec<f64>=serde_json::from_value(a[1].clone()).unwrap();
                let links=|j:usize|serde_json::from_value::<Vec<(usize,usize)>>(a[j].clone()).unwrap();
                s.salvo(&pending,&links(2),&links(3));
            }
            "release_invalid"=>{s.clock=num(0);s.clear();}
            "update_overload"=>{s.clock=num(0);s.overload(op["kw"]["apply"].as_bool().unwrap());}
            "run"=>entry["return"]=json!(match s.compute(){1=>"完成",2=>"无法继续有效交战",3=>"推演时限",_=>unreachable!()}),
            "options"=>{
                let shots=s.options(i(),num(1)as usize).to_vec();
                entry["return"]=Value::Array(shots.iter().map(|v|json!([
                    s.units[i()].p.weapons[v.slot].name,v.damage.to_bits(),v.delay.to_bits()])).collect());
            }
            "candidates"=>{
                let picks=s.candidates(i());
                entry["return"]=Value::Array(picks.iter().map(|v|json!([
                    v.j,s.units[i()].p.weapons[v.shot.slot].name,v.shot.damage.to_bits(),
                    v.shot.delay.to_bits(),v.weight.to_bits()])).collect());
            }
            name=>panic!("unknown operation {name}"),
        }
        entry["after"]=state(&s);
        if actions{entry["heat"]=heat(&s);entry["guns"]=guns(&s);}
        out.push(entry);
    }
    result["ops"]=Value::Array(out);
    result
}

#[test]
fn focus_guns_capture_and_gattling(){
    let Some((mut w,dir))=replay_setup()else{return};
    let path=dir.parent().unwrap().join("resume25/action-cap1.json");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let map=NavalMapQuery{width:108,height:6,cells:(0..107).flat_map(|x|(0..5).map(move|y|NavalTerrainCell{
        x,y,land:true,level:if x>=4{2}else{0},land_edges:0,transport_edges:0,..Default::default()
    })).collect(),..Default::default()};
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    w.nav=crate::brain::Nav::new(&game,&map).unwrap();
    let outputs:Vec<_>=cases.iter().map(|c|exercise(&mut w,c)).collect();
    if let Some(name)=std::env::var_os("NX_ACTION_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(name).unwrap(),&outputs).unwrap();
    }
    let mut n=0;
    for (i,c)in cases.iter().enumerate(){
        for name in ["initial_heat","initial_guns","matrix","start"]{
            assert_eq!(outputs[i][name],c[name],"case {i} {name}");
        }
        for (j,op)in c["ops"].as_array().unwrap().iter().enumerate(){
            n+=1;
            for name in ["heat","guns","return","after"]{
                assert_eq!(outputs[i]["ops"][j][name],op[name],"case {i} step {j} {name}");
            }
        }
    }
    assert_eq!((cases.len(),n),(10,27));
    println!("10 special simulations, {n} calls, weapon selections, active stages and complete states");
}

#[test]
fn score_cutoffs_reversals_and_stopping_reasons(){
    let Some((mut w,dir))=replay_setup()else{return};
    let path=dir.parent().unwrap().join("resume25/grade-cap2.json");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let intel=crate::special::Intel::default();
    let mut checks=0;
    for (index,c) in cases.iter().enumerate(){
        let mut settings=w.catalog.settings.clone();
        settings.close=c["limits"][0].as_f64().unwrap();
        settings.strong=c["limits"][1].as_f64().unwrap();
        let mut s=GameState::default();
        for i in 0..2usize{
            let ty=w.ids[c["reg"][i].as_str().unwrap()];
            let t=w.types.get_mut(&ty).unwrap();
            t.strength=1024;t.cost=1024;
            let id=if i==0{1}else{200};
            s.objects.push(Object{pointer_self:id,unique_id:id,pointer_house:i as u32+1,
                pointer_technotypeclass:ty,health:1024,object_type:1,on_map:true,
                coordinates:Some(crate::brain::ground::xy((0,0))),movement_domain:1,
                armor_multiplier:1.,firepower_multiplier:1.,combat_telemetry_version:1,..Default::default()});
        }
        let disabled:HashSet<Pair>=serde_json::from_value(c["disabled"].clone()).unwrap();
        let op=(!disabled.is_empty()).then_some(Opening{disabled,..Default::default()});
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let d=Duel::new(&snap,[&[&s.objects[0]],&[&s.objects[1]]],true,false,op).unwrap();
        assert_eq!(json!(d.special),c["special"]);
        assert_eq!(json!(d.forces.each_ref().map(|a|a.passive)),c["passive"]);
        if !d.special{
            for i in 0..2usize{
                for (k,v)in d.tables[i].values.iter().enumerate(){
                    assert_eq!(v.len(),1);
                    assert_eq!(v[0].to_bits(),c["matrix"][i][k][0].as_u64().unwrap(),"case {index} {i} column {k}");
                    checks+=1;
                }
            }
        }
        let runs=std::array::from_fn(|i|{
            let hp=std::array::from_fn(|side|vec![f64::from_bits(c["hp"][i][side].as_u64().unwrap())]);
            Run{hp,events:[0;10],state:c["states"][i].as_i64().unwrap()as i32,steps:0,
                owners:d.special.then(||serde_json::from_value(c["owners"][i].clone()).unwrap())}
        });
        let got=d.score(&settings,&runs);
        let mut scores:[u64;3]=serde_json::from_value(c["scores"].clone()).unwrap();
        scores.sort_by(|&x,&y|f64::from_bits(x).total_cmp(&f64::from_bits(y)));
        assert_eq!([got.lo,got.median,got.hi].map(f64::to_bits),scores,"case {index}");
        assert_eq!(json!(got.grade),c["grade"],"case {index}");
        assert_eq!(got.status,c["status"].as_str().unwrap(),"case {index}");
    }
    assert_eq!(cases.len(),425);
    println!("425 grade decisions, {checks} ordinary matrix values, three terminal scores each");
}

#[test]
fn special_actions_and_complete_state(){
    let Some((mut w,dir))=replay_setup()else{return};
    let file=dir.parent().unwrap().join("resume25/mixed-cap1-data.json");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let outputs:Vec<_>=cases.iter().map(|c|exercise(&mut w,c)).collect();
    if let Some(name)=std::env::var_os("NX_MIXED_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(name).unwrap(),&outputs).unwrap();
    }
    let mut diff=0;let mut n=0;
    for (i,c)in cases.iter().enumerate(){
        for (j,op)in c["ops"].as_array().unwrap().iter().enumerate(){
            n+=1;
            for (k,v)in &*op["after"].as_object().unwrap(){
                let got=&outputs[i]["ops"][j]["after"][k];
                if got!=v{eprintln!("case {i}/{j} {k} got {got} expected {v}");diff+=1;}
            }
            assert_eq!(outputs[i]["ops"][j]["return"],op["return"],"case {i}/{j}");
        }
    }
    assert_eq!((outputs.len(),n,diff),(14,31,0));
    println!("14 initial states and {n} actions with all owner, lock, clock and HP fields");
}
