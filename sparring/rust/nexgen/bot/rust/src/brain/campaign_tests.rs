use super::*;
use super::super::tests::{march_data,replay_setup};
use serde_json::{Value,from_value,json};
use prost::Message;

fn compare(roster:&Roster,r:&Value,k:&str,failures:&mut Vec<String>){
    let obs=json!(roster.squads.iter().map(|s|(s.id,s.target,s.gate,&s.members,&s.rear,s.launched)).collect::<Vec<_>>());
    let expected=json!(r[k].as_array().unwrap().iter().map(|s|&s.as_array().unwrap()[..6]).collect::<Vec<_>>());
    if obs!=expected{failures.push(format!("{} {k} {obs} vs {expected}",r["f"]))}
}

fn inputs(v:&View,r:&Value)->Vec<Ptr>{
    v.own.iter().filter(|o|{
        let name=v.w.name(o);
        let tree=&v.w.cfg.tactical;
        let key=if tree.contains_key(&v.h.faction){v.h.faction.as_str()}else{side(&v.h.faction)};
        let r=get(tree,key,name);let r=if r.is_empty(){get(tree,"Default",name)}else{r};
        matches!(r.split(',').next(),Some("T1TANK"|"YURITANK"))&&!o.immobilized&&
            !super::super::super::fire::lifted(o)&&!o.is_harvester&&!yes(v.w.catalog.get(name,"Spawned"))
    }).map(|o|o.pointer_self).filter(|id|!r["excluded"].as_array().unwrap().iter().any(|p|p==id)).collect()
}

#[test]
fn heck_campaign(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"director");let encounters=march_data(&dir,"engage");
    let mut events=HashMap::<u32,Vec<&Value>>::new();
    for e in &encounters{events.entry(e["f"].as_u64().unwrap()as u32).or_default().push(e);}
    let mut planner=Director::default();
    let mut failures=vec![];let mut tally=[0;6];
    for r in rows{
        let f=r["f"].as_u64().unwrap()as u32;
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
        let ids=inputs(&v,&r);
        if json!(ids)!=r["tanks"]{failures.push(format!("{f} roster {ids:?} vs {}",r["tanks"]));}
        let tanks:Vec<_>=ids.iter().map(|p|snap.index[p]).collect();
        let owners=[h.self_];let priority=from_value::<HashSet<Ptr>>(r["priority"].clone()).unwrap();
        let mut out=Actions::new();
        planner.begin(&v,&tanks);
        let mut claimed=HashSet::new();
        for (p,o)in r["start"].as_object().unwrap(){
            if o[2]!="reinforce squad"{claimed.insert(p.parse::<u32>().unwrap());}
        }
        // Supply the contact and priority inputs only. Never inject a squad, turn result, launch,
        // waypoint, reinforcement identity, or any assignment decision from the reference.
        for i in 0..planner.roster.squads.len(){
            planner.members(&v,i,&priority,&mut out);
            planner.roster.squads[i].state.encounter=false;
            planner.roster.squads[i].state.engaged=false;
        }
        let mut nested=0;
        for &e in events.get(&f).into_iter().flatten(){
            if e["id"].as_u64().unwrap()<nested{continue}
            let Some(i)=planner.roster.squads.iter().position(|s|e["s"]==s.id)else{continue};
            let objects=|k:&str|from_value::<Vec<Ptr>>(e[k].clone()).unwrap().iter().map(|p|snap.index[p]).collect::<Vec<_>>();
            let mut s=&mut planner.roster.squads[i];
            match e["name"].as_str().unwrap(){
                "tank_contact"=>{
                    if !e["outcome"].is_null(){s.state.encounter=true;s.state.engaged=e["outcome"][2]==true;}
                }
                "avoid_contact"=>avoid(&v,&mut s,&objects("targets"),from_value(e["origin"].clone()).unwrap(),e["limit"].as_u64().unwrap()as usize),
                "turn" if e["reason"]!="route blocked"=>{
                    let ok=planner.turn(&v,i,&objects("team"),e["reason"].as_str().unwrap(),&objects("targets"),false).unwrap();
                    if e["outcome"]!=ok{failures.push(format!("{f} turn {ok}"))}
                    nested=e["last"].as_u64().unwrap();tally[4]+=1;
                }
                _=>{}
            }
        }
        compare(&planner.roster,&r,"prior",&mut failures);
        let fronts=planner.prepare(&v,&tanks,&owners,&priority);
        if fronts!=r["fronts"]{failures.push(format!("{f} enabled {fronts}"))}
        let offers=json!(planner.options.iter().map(|o|(o.gate,o.target,o.defense)).collect::<Vec<_>>());
        if offers!=r["opts"]{failures.push(format!("{f} opts {offers} vs {}",r["opts"]))}
        compare(&planner.roster,&r,"retained",&mut failures);
        let all:Members=tanks.iter().map(|&o|(o.pointer_self,member(&v,o,&planner.env.reach))).collect();
        let mut used=claimed.clone();used.extend(out.keys().copied());used.extend(priority.iter().copied());
        if fronts{planner.surplus(&v,&all,&used);}
        let retry=fronts&&planner.assign(&v,&tanks,&all,&owners,&used,&[],&mut out);
        if retry{tally[1]+=1;}
        if retry!=r["events"].as_array().unwrap().iter().any(|e|e["name"]=="allocate"){failures.push(format!("{f} retry {retry}"))}
        for i in 0..planner.roster.squads.len(){
            let mut units=planner.members(&v,i,&priority,&mut out);
            units.retain(|o|!claimed.contains(&o.pointer_self)&&!out.contains_key(&o.pointer_self));
            if units.is_empty()||planner.roster.squads[i].state.encounter{continue}
            let team=planner.launch(&v,i,&all,units,&mut out,|_|true);
            if team.is_empty(){continue}
            if planner.advance(&v,i,&team,&mut out).unwrap()!=Advance::Handled{failures.push(format!("{f} no action {i}"))}
        }
        compare(&planner.roster,&r,"end",&mut failures);
        let mut expected=BTreeSet::new();
        for (key,o)in r["orders"].as_object().unwrap(){
            let id=key.parse::<u32>().unwrap();
            let reason=o[2].as_str().unwrap();
            let purpose=if reason=="reinforce squad"{tally[2]+=1;Purpose::Rally}
                else if reason.starts_with("T1TANK:advance "){tally[3]+=1;Purpose::Advance}
                else if reason=="T1TANK:assemble"{tally[5]+=1;Purpose::Assemble}
                else{continue};
            expected.insert(id);
            let Some(a)=out.get(&id)else{failures.push(format!("{f} missing {id} {o}"));continue};
            let ok=match a.step{
                Step::Move{goal,..}=>o[0]=="move"&&json!(goal)==o[1],Step::Hold=>o[0]=="hold",_=>false
            };
            if !ok||purpose!=a.purpose{failures.push(format!("{f} {id} {:?} vs {o}",a.step));}
        }
        for p in out.keys(){if !expected.contains(p){failures.push(format!("{f} unexpected {p} {:?}",out[p].step));}}
        tally[0]+=1;
    }
    println!("snapshots, allocations, reinforcement, march, turn inputs, assembly {tally:?} failures {}",failures.len());
    for line in failures.iter().take(30){println!("{line}")}
    assert_eq!(failures.len(),0);
    assert_eq!(tally,[554,62,1368,2589,7,54]);
}

fn decode<T:serde::de::DeserializeOwned>(v:&Value)->T{from_value(v.clone()).unwrap_or_else(|e|panic!("{e}: {v}"))}
fn label(grade:Option<i32>)->&'static str{grade.map_or("资料不足",|n|["明显劣势","小劣","接近","小优","明显优势"][(n+2)as usize])}
fn contact_state(r:&Value,ctx:&mut contact::Awareness)->(Roster,Option<contact::Encounter>){
    let mut roster=Roster::default();
    ctx.goals=decode::<Vec<(Ptr,Vector)>>(&r["order_goals"]).into_iter().map(|(k,(x,y))|(k,(x as i32,y as i32))).collect();
    ctx.commitments=decode::<Vec<_>>(&r["occupants"]).into_iter().collect();
    ctx.priority=decode(&r["priority"]);ctx.excluded=decode(&r["excluded"]);ctx.returning=decode(&r["returning"]);ctx.safety=decode(&r["safety"]);
    ctx.formations.clear();
    for item in r["formations"].as_array().unwrap(){
        let (k,tank_body,assembling,ready,keys,body,support,until):(i32,bool,bool,bool,_,_,_,_)=decode(item);
        ctx.formations.insert(k as u32,contact::Gathering{tank_body,assembling,ready,keys,body,support,until});
    }
    for row in r["squads"].as_array().unwrap(){
        let mut squad=Squad{id:decode(&row[0]),target:row[1].as_u64().unwrap_or(0)as u32,gate:from_value(row[2].clone()).unwrap_or_default(),members:decode(&row[3]),
            rear:decode(&row[4]),launched:decode(&row[5]),retreat:row[6]=="retreating",home:decode(&row[9]),..Default::default()};
        if r["s"]==squad.id{
            squad.state.route.goals=decode::<Vec<_>>(&r["goals"]).into_iter().collect();
            squad.state.route.done=decode(&r["done"]);squad.state.bypass=decode(&r["bypass"]);
            squad.state.avoid=decode::<Vec<(_,(_,_,_,_))>>(&r["avoid"]).into_iter().map(|(p,(uid,at,rad,t))|(p,uid,at,rad,t)).collect();
        }
        for c in r["committed"].as_array().unwrap(){
            if c[0]==squad.id{squad.state.commitment=Some(contact::Commitment{frame:decode(&c[1]),targets:decode(&c[2]),targets_uid:HashSet::new(),identity:decode(&c[3])});}
        }
        roster.squads.push(squad);
    }
    let p=&r["previous_info"];
    let prev=(!p.is_null()).then(||{
        let targets:Vec<(Ptr,u32)>=decode(&r["previous"]);
        contact::Encounter::prior(targets,decode(&p[0]),(-2..=2).find(|&n|p[1]==label(Some(n))),decode(&p[2]),decode(&p[3]),decode(&p[4]))
    });
    (roster,prev)
}
#[test]
fn heck_contacts(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"director");let data=march_data(&dir,"encounters");
    let file=std::fs::File::open(dir.join("combat_groups.json.gz")).unwrap();
    let groups:Value=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    let mut ctx=contact::Awareness::default();
    let mut count=[0usize;7];let mut diffs=vec![];
    let mut events=HashMap::<u32,Vec<&Value>>::new();
    for r in &data{events.entry(decode(&r["f"])).or_default().push(r);}
    for row in rows{
        let f:u32=decode(&row["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        ctx.owners=vec![h.self_];
        if let Some(g)=groups.get(f.to_string()){
            let actual=json!(snap.troops.list.iter().map(|t|(t.id,t.owner,t.domain,&t.members)).collect::<Vec<_>>());
            if &actual!=g{diffs.push(format!("{f} native group input"))}
            count[6]+=1;
        }
        for &r in events.get(&f).into_iter().flatten(){
            let (roster,prev)=contact_state(r,&mut ctx);
            let s=roster.squads.iter().find(|s|s.id==r["s"].as_u64().unwrap_or(0)as u32);
            let team:Vec<_>=decode::<Vec<Ptr>>(&r["members"]).iter().map(|p|snap.index[p]).collect();
            let mut proof=contact::Evidence::default();
            let event=contact::encounter(&v,&roster,&ctx,&team,prev,s,r["target"].as_u64().unwrap_or(0)as u32,&decode(&r["rear"]),Some(&mut proof)).unwrap();
            let mut check=|key:&str,actual:Value,expected:&Value|if &actual!=expected{diffs.push(format!("{f} {key} {actual} vs {expected}"));};
            check("neighbors",json!(proof.neighbor),&r["neighbors"][0]);
            if (proof.radius-r["neighbors"][1].as_f64().unwrap()).abs()>1e-10{check("radius",json!(proof.radius),&r["neighbors"][1]);}
            check("near",json!(event.near.iter().map(|u|u.pointer_self).collect::<Vec<_>>()),&r["near"]);
            check("engagement",json!(event.encounter.is_some()),&json!(!r["out"].is_null()));
            count[0]+=1;
            if !proof.neighbor.is_empty(){count[1]+=1;}
            let Some(e)=event.encounter else{continue};
            count[2]+=1;
            check("life",json!([e.fight,label(e.grade),e.engaged,e.checked]),&json!(&r["out"].as_array().unwrap()[..4]));
            let Some(a)=r.get("nearby")else{count[4]+=1;continue};
            check("target",json!(if proof.target==0{None}else{Some(proof.target)}),&a["target"]);
            check("local",json!(proof.local),&json!([a["mine"],a["theirs"]]));
            check("advance",json!(proof.plan.advance),&a["advance"]);
            check("objectives",json!(proof.plan.objectives),&a["objectives"]);
            check("omitted",json!([proof.excluded,proof.required]),&json!([a["excluded"],a["required"]]));
            let p=&r["prediction"];let result=&r["out"][4];
            check("prediction",json!([e.ours,e.theirs,proof.approach]),&json!([p["mine"],p["theirs"],p["approach"]]));
            check("ready",json!(e.ready),&json!([result["ready_ours"],result["ready_enemies"]]));
            if let Some(score)=e.score{
                let rounded=score.map(|x|format!("{x:.4}").parse::<f64>().unwrap());
                check("score",json!(rounded),&result["score"]);
            }else{check("score",Value::Null,&result["score"]);}
            println!("{f} {:?} vs {:?} {:?} {} {:?}",e.ours,e.theirs,e.ready,label(e.grade),e.score);
            count[3]+=1;count[5]+=e.ours.len()*e.theirs.len();
        }
        ctx.observe(&v);
    }
    println!("calls, warnings, encounters, forecasts, gathering, pairs, group snapshots {count:?} differences {}",diffs.len());
    for d in diffs.iter().take(24){println!("{d}")}
    assert_eq!(diffs.len(),0);assert_eq!(count[..5],[1787,17,12,11,1]);
}

fn describe(p:Ptr,a:&Action)->Value{
    let (k,goal,stop,max,alt,exact)=match &a.step{
        Step::Move{goal,stop,max,alternatives,exact}=>("move",json!(goal),*stop,*max,json!(alternatives),*exact),
        Step::Hold=>("hold",Value::Null,0.,0.,json!([]),false),
        Step::Attack=>("attack",Value::Null,0.,0.,json!([]),false),
        _=>("other",Value::Null,0.,0.,json!([]),false),
    };
    let k=if a.limits.sentry{"sentry"}else if a.limits.pressure{"pressure_move"}else if a.limits.crush{"crush"}else if a.limits.attack_move{"attack_move"}else if a.purpose==Purpose::Tree{"tree"}else{k};
    json!([p,k,a.reason,goal,a.target,stop,max,a.safety,a.stationary,alt,a.threats,exact])
}
fn equivalent(a:&Value,b:&Value)->bool{
    if let (Some(a),Some(b))=(a.as_array(),b.as_array()){
        a.len()==b.len()&&a.iter().zip(b).all(|(x,y)|equivalent(x,y))
    }else if let(Some(a),Some(b))=(a.as_f64(),b.as_f64()){a==b}else{a==b}
}
#[test]
fn heck_priority(){
    let Some((world,dir))=replay_setup()else{return};
    let data=march_data(&dir,"contact_orders");
    let mut planner=Director::default();let mut count=[0;6];let mut diffs=vec![];
    for row in data{
        let f:u32=decode(&row["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let owners=[h.self_];let excluded=decode(&row["excluded"]);
        let units=interrupt::available(&v,&owners,&excluded);
        let mut roles:Vec<_>=units.iter().map(|&o|(o.pointer_self,match role(&v,o){"COUNTER_AA"=>"MEIQIU2",""=>"DUMMY",r=>r})).collect();
        roles.sort_unstable();
        if json!(roles)!=row["roles"]{diffs.push(format!("{f} roles {roles:?} {:?}",row["roles"].as_array().unwrap().len()));}
        if json!(units.iter().map(|o|o.pointer_self).collect::<Vec<_>>())!=row["available"]{diffs.push(format!("{f} available roster"));}
        planner.awareness=contact::Awareness{owners:owners.into(),excluded,..Default::default()};
        planner.roster.squads=row["squads"].as_array().unwrap().iter().map(|s|Squad{id:decode(&s[0]),members:decode(&s[3]),rear:decode(&s[4]),retreat:s[6]=="retreating",..Default::default()}).collect();
        let mut out=Actions::new();planner.interrupt(&v,&units,&decode(&row["busy"]),&mut out);
        let expected=row["interrupt"].as_array().unwrap();
        if out.len()!=expected.len(){diffs.push(format!("{f} size {} vs {}",out.len(),expected.len()));}
        for e in expected{
            let ptr:Ptr=decode(&e[0]);
            let Some(a)=out.get(&ptr)else{diffs.push(format!("{f} missing {ptr}"));continue};
            let got=describe(ptr,a);
            if !equivalent(&got,e){diffs.push(format!("{f} {got} vs {e}"));}
            count[1]+=1;count[2]+=e[9].as_array().unwrap().len();
            if a.stationary{count[3]+=1;}
            if f==12552{count[4]+=1;}
        }
        let legs:HashMap<_,_>=decode::<Vec<_>>(&row["escape"]).into_iter().collect();
        if planner.interrupts.legs!=legs{diffs.push(format!("{f} escape memory"));}
        if matches!(f,12552|12553|12554){println!("{f} priority {:?}",out.iter().map(|(p,a)|(v.snap.index[p].unique_id,&a.reason,&a.step)).collect::<Vec<_>>());}
        if f==12553||f==12554{count[5]+=out.len();}
        count[0]+=1;
    }
    println!("snapshots, priority orders, alternatives, stationary fire, 12552, 12553-54 {count:?} differences {}",diffs.len());
    for d in diffs.iter().take(12){println!("{d}")}
    assert_eq!(diffs.len(),0);assert_eq!(count[0],554);assert_eq!(count[1],91);assert_eq!(count[5],0);
}

fn precise_description(p:Ptr,a:&Action)->Value{
    let mut result=describe(p,a);
    if let Some((goal,alt))=&a.precise{
        if !matches!(a.step,Step::Hold)||!a.escaping{result[3]=json!(goal);}
        result[9]=json!(alt);
    }
    result
}
fn same_order(a:&Value,b:&Value)->bool{
    if let(Some(x),Some(y))=(a.as_array(),b.as_array()){
        x.len()==y.len()&&x.iter().zip(y).all(|(a,b)|same_order(a,b))
    }else if let(Some(x),Some(y))=(a.as_f64(),b.as_f64()){
        // A projected trigonometric coordinate must select the exact same native lepton.
        x.trunc()==y.trunc()&&(x-y).abs()<=1e-8
    }else{a==b}
}
#[test]
fn heck_withdrawals(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"withdraw");let mut fallback=withdraw::Fallback::default();
    let mut s=Squad::default();let mut tally=[0;6];let mut diffs=vec![];
    for (ix,row)in rows.iter().enumerate(){
        let f:u32=decode(&row["f"]);
        let file=format!("{f}.pb");
        let state=GameState::decode(&*std::fs::read(dir.join(&file)).or_else(|_|std::fs::read(dir.join("withdraw_exact").join(file))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|a|a.array_index==1).unwrap();let v=View::build(&snap,h);
        let objects=|k:&str|decode::<Vec<Ptr>>(&row[k]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let team=objects("team");let foes=objects("foes");
        if ix%4==0{s=Squad{id:1,target:foes[0].pointer_self,members:decode(&row["team"]),..Default::default()};}
        let mut out=Actions::new();
        fallback.group(&v,&mut s,&team,&foes,row["reason"].as_str().unwrap(),decode(&row["committed"]),decode(&row["distance"]),decode(&row["origin"]),&mut out);
        if let Some(leg)=&s.state.exit.path{
            if !same_order(&json!(leg.anchor),&row["anchor"])||leg.exposed!=row["flags"]["tower_fallback"]||leg.routed!=row["flags"]["routed"]{
                diffs.push(format!("{ix} {f} anchor {:?} routed {} expected {} {}",leg.anchor,leg.routed,row["anchor"],row["flags"]));
            }
            tally[if leg.routed{2}else{1}]+=1;
        }else{tally[3]+=1;if !row["anchor"].is_null(){diffs.push(format!("{ix} {f} no path"))}}
        for e in row["order"].as_array().unwrap(){
            let p=decode(&e[0]);let got=precise_description(p,&out[&p]);
            if !same_order(&got,e){diffs.push(format!("{ix} {f} {p} {got} vs {e}"))}
            tally[if e[1]=="move"{4}else{5}]+=1;
        }
        tally[0]+=1;
    }
    println!("cases, common, routed, no plan, moves, holds {tally:?} differences {}",diffs.len());
    for d in diffs.iter().take(9){println!("{d}")}
    assert_eq!(diffs.len(),0);assert_eq!(tally,[216,118,92,6,452,104]);
}

#[test]
fn heck_joint(){
    let Some((world,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let stages=march_data(&dir,"director");let commands=march_data(&dir,"contact_orders");let escorts=march_data(&dir,"escorts");let mut screens=0;
    let mut planner=Director::default();let mut exits=crate::brain::clearance::Exits::default();
    let mut paths=Paths::default();let mut diffs=vec![];let mut counts=[0usize;10];
    let mut failures=BTreeMap::<String,usize>::new();
    for (r,c) in stages.iter().zip(&commands){
        let f:u32=decode(&r["f"]);assert_eq!(c["f"],f);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        paths.bind(&snap);v.paths.replace(paths);
        let owners=[h.self_];
        let available=interrupt::available(&v,&owners,&HashSet::new());
        let tanks:Vec<_>=available.iter().copied().filter(|u|matches!(role(&v,u),"T1TANK"|"YURITANK")).collect();
        planner.begin(&v,&tanks);
        planner.awareness.owners=owners.into();planner.awareness.priority.clear();
        let mut out=Actions::new();planner.refresh(&out);
        let mut del=Plan::default();exits.inspect(&v,&mut del,&HashMap::new(),&Default::default());
        let busy:HashSet<_>=del.legs.iter().filter_map(|a|a.probes.first().map(|p|p.unit)).collect();
        let mut fault=|tag:&str,info:String|{
            *failures.entry(tag.to_owned()).or_default()+=1;
            if failures[tag]<=3{diffs.push(format!("{f} {tag} {info}"))}
        };
        if busy!=decode(&c["busy"]){fault("door",format!("{busy:?} vs {}",c["busy"]));}
        for leg in &del.legs{
            if let Some(p)=leg.probes.first().map(|q|q.unit){
                let points:Vec<_>=leg.probes.iter().filter_map(|q|q.goal.map(|p|(p.x,p.y))).collect();
                if let Some(e)=c["after"].as_array().unwrap().iter().find(|a|a[0]==p&&a[2]=="T1TANK:clear warfactory"){
                    if !equivalent(&json!(points[0]),&e[3])||!equivalent(&json!(&points[1..]),&e[9]){fault("egress",format!("{points:?} vs {e}"));}
                    counts[8]+=1;
                }
            }
        }
        planner.escorts.assign(&v,&available,&HashMap::new());planner.first_escape(&v,&available,&mut out).unwrap();
        let published=available.iter().map(|u|(u.pointer_self,planner.escorts.task(&v,u).to_string())).collect::<BTreeMap<_,_>>();
        if json!(published.into_iter().collect::<Vec<_>>())!=c["roles"]{fault("roles",format!("{}",c["roles"]));}
        planner.interrupt(&v,&available,&busy,&mut out);
        if planner.awareness.priority!=decode(&r["priority"]){fault("priority",format!("{:?} vs {}",planner.awareness.priority,r["priority"]));}
        counts[1]+=out.len();
        let all:Members=tanks.iter().map(|&o|(o.pointer_self,member(&v,o,&planner.env.reach))).collect();
        planner.defend(&v,&tanks,&mut out).unwrap();
        planner.contacts(&v,&all,&mut out).unwrap();
        planner.protect_orders(&v,&available,true,&mut out).unwrap();
        for a in c["protect"].as_array().unwrap(){
            if a[2]=="T1TANK:clear warfactory"{continue}
            let p=decode(&a[0]);let got=out.get(&p).map(|order|precise_description(p,order)).unwrap_or_default();
            if !same_order(&got,a){fault("protect",format!("{got} vs {a}"));}
            counts[2]+=1;
        }
        let mut issues=vec![];compare(&planner.roster,r,"prior",&mut issues);
        let priority=planner.awareness.priority.clone();
        let fronts=planner.prepare(&v,&tanks,&owners,&priority);
        if fronts!=r["fronts"]{fault("directions",format!("{fronts} vs {}",r["fronts"]));}
        compare(&planner.roster,r,"retained",&mut issues);
        if !fronts{assert!(!planner.pressure(&v,&tanks,&all,&mut out).unwrap());}
        if planner.allocate(&v,&tanks,&all,fronts,&mut out).unwrap(){counts[3]+=1;}
        for i in 0..planner.roster.squads.len(){
            let status=planner.command(&v,i,&all,&mut out).unwrap();
            if status!=Advance::Handled{fault("advance",format!("{i} {status:?}"));}
        }
        compare(&planner.roster,r,"end",&mut issues);
        for d in issues{fault("roster",d);}
        let mut expected=HashSet::new();
        for a in c["plan"].as_array().unwrap(){
            let p:Ptr=decode(&a[0]);let why=a[2].as_str().unwrap();
            expected.insert(p);
            let got=out.get(&p).map(|order|precise_description(p,order)).unwrap_or_default();
            if !same_order(&got,a){fault(why,format!("{got} vs {a}"));}
            counts[4]+=1;
            if why.starts_with("T1TANK:advance"){counts[5]+=1;}
            if why=="reinforce squad"{counts[6]+=1;}
            if why=="T1TANK:assemble"{counts[7]+=1;}
            if a[1]=="attack"{counts[9]+=1;}
        }
        for (&p,order)in &out{
            if all.contains_key(&p)&&!expected.contains(&p){fault("extra",format!("{p} {:?}",order.step));}
        }
        if matches!(f,9180|9240|9540|9600|12552|12553|12554|14186){
            let report=out.iter().filter(|(p,_)|all.contains_key(p)).map(|(p,o)|(snap.index[p].unique_id,&o.reason,
                if let Step::Move{goal,..}=o.step{Some(goal)}else{None})).collect::<Vec<_>>();
            println!("frame {f} {report:?}");
        }
        planner.refresh_guards(&v,&mut out);planner.escorts(&v,&available,&mut out);
        let others=&escorts[counts[0]];
        let check=others["plans"].as_array().unwrap();
        for a in check{
            let p=decode(&a[0]);if all.contains_key(&p){continue}
            let got=out.get(&p).map(|order|precise_description(p,order)).unwrap_or_default();
            if !same_order(&got,a){fault(a[2].as_str().unwrap(),format!("{got} vs {a}"));}
            screens+=1;
        }
        let carried=planner.followers.iter().map(|(&p,&id)|(p,i64::from(id))).chain(planner.escorts.reserve.iter().map(|(&p,&id)|(p,id))).collect::<BTreeMap<_,_>>().into_iter().collect::<Vec<_>>();
        if json!(carried)!=others["followers"]{fault("escort id",format!("{carried:?} vs {}",others["followers"]));}
        if out.len()!=check.len(){fault("wing size",format!("{} vs {}",out.len(),check.len()));}
        planner.compact(&v,&mut out).unwrap();
        for a in c["compact"].as_array().unwrap(){
            let p=decode(&a[0]);if !expected.contains(&p){continue}
            let got=out.get(&p).map(|order|precise_description(p,order)).unwrap_or_default();
            if !same_order(&got,a){fault("post formation",format!("{got} vs {a}"));}
        }
        counts[0]+=1;
        planner.awareness.observe(&v);paths=v.paths.into_inner();paths.retain();
    }
    println!("snapshots, early, protected, allocations, orders, advances, reinforcements, rallies, exits, attacks {counts:?}");
    println!("non tank commands {screens}");assert_eq!(counts[4],4401);assert_eq!(screens,5963);
    println!("failures {failures:?}");for d in diffs.iter().take(26){println!("{d}")}
    assert!(failures.is_empty());assert_eq!(counts[0],554);assert_eq!(counts[3],62);assert_eq!(counts[5..8],[2589,1368,54]);
}

#[test]
fn heck_guard_posts(){
    let Some((world,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let frames=march_data(&dir,"director");let calls=march_data(&dir,"guard_orders");
    let rings:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume25/heckposts1.json")).unwrap()).unwrap();
    let expected=decode::<Vec<Vec<Pos>>>(&rings["geo"]);
    let sample=decode::<Vec<(u32,Ptr,u32,i32,usize)>>(&rings["rows"]);
    let mut cells=0;
    let mut events=HashMap::<u32,Vec<&Value>>::new();
    for e in &calls{events.entry(decode(&e["f"])).or_default().push(e);}
    let mut planner=Director::default();let mut paths=Paths::default();
    let mut failures=BTreeMap::<String,usize>::new();let mut seen=0;
    for frame in frames{
        let f=decode::<u32>(&frame["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        paths.bind(&snap);v.paths.replace(paths);
        planner.awareness.owners=vec![h.self_];
        planner.watch.update(&v,&planner.awareness);
        for &r in events.get(&f).into_iter().flatten(){
            let id=decode::<u32>(&r["ptr"]);let u=v.snap.index[&id];
            let a=planner.watch.post(&v,u,r["reason"].as_str().unwrap(),decode(&r["returning"]));
            let (frame,ptr,uid,domain,k)=sample[seen];
            assert_eq!((frame,ptr,uid,domain),(f,id,u.unique_id,march::domain(&v,u)));
            let (_,points,_)=planner.watch.positions(&v,domain);
            assert!(points==expected[k], "Heck candidate sequence at {f} for {uid}");
            cells+=points.len();
            let got=precise_description(id,&a);seen+=1;
            if !same_order(&got,&r["order"]){
                let k=r["role"].to_string();let n=failures.entry(k).or_default();*n+=1;
                if *n<=4{println!("f={f} {} {got} vs {}, candidates {} dirs {}",v.w.name(u),r["order"],r["points"],r["directions"]);}
            }
        }
        paths=v.paths.into_inner();paths.retain();
    }
    println!("{seen} post calls, failures {failures:?}");
    assert_eq!(seen,906);assert!(failures.is_empty());
    assert_eq!(cells,118061);assert_eq!(sample.len(),seen);
}

#[test]
fn heck_clouds(){
    let Some((mut world,dir))=replay_setup()else{return};
    let scenarios=march_data(&dir,"clouds");
    let mut count=[0;4];let mut failed=vec![];
    let mut env=Theater::default();
    for row in &scenarios{
        let f=decode::<u32>(&row["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        world.rad_frame=f;world.radiation=decode::<Vec<(i32,i32,f64,i32,i32)>>(&row["zones"]).into_iter().map(|(x,y,radius,level,frames_left)|
            ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut planner=Director::default();planner.env=env;
        let team=|k:&str|decode::<Vec<u32>>(&row[k]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let body=team("body");let tanks=team("tanks");
        planner.prepare(&v,&tanks,&[h.self_],&HashSet::new());
        if planner.closed!=decode(&row["closed"]){failed.push(format!("{f} {} closed {:?} vs {}",count[0],planner.closed,row["closed"]));}
        let options=json!(planner.options.iter().map(|o|{
            let gate=planner.env.land.fronts.iter().chain(planner.flank.added.iter()).find(|gate|gate.gate==o.gate).unwrap();
            (o.gate,o.target,o.value,o.defense,&gate.line,gate.arrival)
        }).collect::<Vec<_>>());
        if !same_order(&options,&row["options"]){failed.push(format!("{f} {} options {options} vs {}",count[0],row["options"]));}
        count[1]+=planner.flank.added.is_some()as usize;
        let gate=planner.env.land.fronts.iter().find(|front|front.gate==decode(&row["gate"])).unwrap();
        let mut out=Actions::new();
        let staged=breakout::stage(&v,&body,gate,&mut out);
        if staged!=row["staged"]||out.len()!=row["orders"].as_array().unwrap().len(){failed.push(format!("{f} stage {staged}"))}
        for entry in row["orders"].as_array().unwrap(){
            let p=decode(&entry[0]);let got=out.get(&p).map(|a|precise_description(p,a)).unwrap_or_default();
            if !same_order(&got,entry){failed.push(format!("{f} {} {got} vs {entry}",count[0]));}
            count[if entry[1]=="move"{2}else{3}]+=1;
        }
        count[0]+=1;env=planner.env;
    }
    println!("cloud cases, new gates, flank, wait {count:?} failures {}",failed.len());
    for x in failed.iter().take(5){println!("{x}")}
    assert!(failed.is_empty());assert_eq!(count,[84,17,225,99]);
}

#[test]
fn heck_circles(){
    let Some((mut world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"circles");
    let mut failures=BTreeMap::<String,u32>::new();let mut counts=[0;5];
    for r in &rows{
        let f:u32=decode(&r["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        world.rad_frame=f;world.radiation=decode::<Vec<(i32,i32,f64,i32,i32)>>(&r["zones"]).into_iter().map(|(x,y,radius,level,frames_left)|
            ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
        let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut planner=Director::default();planner.awareness.owners=vec![h.self_];
        let p=decode::<Ptr>(&r["ptr"]);let u=snap.index[&p];let inside=decode(&r["inside"]);let dest=decode(&r["dest"]);
        let q=&mut planner.protection;
        q.reserved=decode(&r["reserved"]);
        q.failed.insert((p,u.unique_id,u.pointer_house),decode::<Vec<Pos>>(&r["failed"]).iter().map(|&q|(q,f)).collect());
        let cost=circles::Cost::new(&v,u,&[],q);
        let mut test=|k:&str,obs:Value|{
            if !same_order(&r[k],&obs){
                let hit=failures.entry(k.to_owned()).or_default();*hit+=1;
                if *hit<=3{
                    let index=obs.as_array().and_then(|a|a.iter().enumerate().find(|(i,x)|!same_order(x,&r[k][i])).map(|x|x.0));
                    if let Some(i)=index{println!("{f} {p} {} {} {k} index {i} {} vs {}",r["case"],r["repeat"],obs[i],r[k][i]);}
                    else{println!("{f} {p} {} {} {k} {obs} vs {}",r["case"],r["repeat"],r[k]);}
                }
            }
        };
        test("segment",json!(cost.segment(withdraw::vector(raw(u)),dest)));
        test("budget",json!(cost.budget(dest,90.)));
        for (k,l,escape,partial)in [("path","goal",inside,inside),("alternate","part",false,true)]{
            let path=cost.route(&v,u,dest,None,escape,partial,false,&q.reserved);
            let goal=path.as_ref().and_then(|path|cost.leg(&v,u,path,f64::INFINITY,|_|true));
            test(k,json!(path));test(l,json!(goal));counts[1]+=1;
        }
        if let Some(dest)=decode::<Option<Pos>>(&r["escape"]){planner.flank.escapes.insert(p,dest);}
        planner.protection.reset(&v,&planner.awareness);planner.protection.reserved=decode(&r["reserved"]);
        let mut out=Actions::new();out.insert(p,escort::moving(u,dest,0,"test"));
        planner.radiation(&v,&[u],false,&mut out);
        let a=&out[&p];
        test("order",json!([precise_description(p,a),a.limits.escape,a.limits.rerouted,a.limits.radiation,a.tower_safe,a.limits.cost.is_some(),a.limits.cost.unwrap_or(0.)]));
        counts[0]+=1;counts[2]+=usize::from(r["repeat"]==1);
        counts[if inside{3}else{4}]+=1;
    }
    println!("cases, routes, refusals, inside, outside {counts:?} failures {failures:?}");
    assert!(failures.is_empty());assert_eq!(counts,[330,660,165,202,128]);
}

fn tower_order(p:Ptr,a:&Action)->Value{
    json!([[precise_description(p,a),a.limits.escape,a.limits.rerouted,a.limits.radiation,a.tower_safe,a.limits.cost.is_some(),a.limits.cost.unwrap_or(0.)],a.escaping,&a.limits.permit])
}
#[test]
fn heck_towers(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"towers");let mut counts=[0;6];let mut failures=BTreeMap::<String,u32>::new();
    for row in &rows{
        let part=row["part"].as_str().unwrap();let file=dir.join("tower_cases").join(part);
        let state=GameState::decode(&*std::fs::read(file).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut planner=Director::default();planner.awareness.owners=vec![h.self_];
        let target:Ptr=decode(&row["tower"]);let tower=snap.index[&target];let mode=row["mode"].as_str().unwrap();let q:Vector=decode(&row["goal"]);
        let ids=decode::<Vec<Ptr>>(&row["ids"]);let units:Vec<_>=ids.iter().map(|p|snap.index[p]).collect();
        let mut out=Actions::new();let t=(target,tower.unique_id);
        let mut fault=|label:&str,got:&Value,expected:&Value|{
            if !same_order(got,expected){
                let k=failures.entry(label.to_string()).or_default();*k+=1;
                if *k<6{println!("{part} {mode} {label}: {got} vs {expected}");}
            }
        };
        for &u in &units{
            let p=u.pointer_self;
            let mut a=match mode{
                "attack"|"miss"=>Action::direct(Purpose::Fire,Step::Attack,target,mode),
                "hold"=>Action::direct(Purpose::Guard,Step::Hold,0,mode),
                "short"=>{
                    let stop=(d(q,raw(u))-0.8).max(0.7);
                    if d(q,raw(u))<=stop{Action::direct(Purpose::Guard,Step::Hold,0,mode)}else{
                        let mut a=escort::moving(u,q,target,mode);a.move_leg(u,q,stop,0.,vec![]);a
                    }
                }
                _=>escort::moving(u,q,target,mode)
            };
            a.safety=mode=="emergency";
            if mode=="miss"{planner.protection.miss(v.f,u,t);}
            if mode=="refused"{if let Some(g)=a.goal(){planner.protection.rejection(v.f,u,t,g);}}
            out.insert(p,a);
        }
        planner.preview_towers(&v,&mut out);
        for (j,&p)in ids.iter().enumerate(){fault("input",&tower_order(p,&out[&p]),&row["before"][j]);}
        planner.roster.squads.push(Squad{id:1,target,launched:true,members:ids.iter().copied().collect(),..Default::default()});
        planner.towers(&v,false,&mut out).unwrap();
        let checks=planner.checks.iter().map(|c|{
            let grade=c.grade.map(|g|["明显劣势","小劣","接近","小优","明显优势"][(g+2)as usize]);
            json!({"unit":c.unit,"allowed":c.grade.is_some_and(|g|g>0),"grade":grade,"ours":&c.ours,"enemies":&c.enemy})
        }).collect::<Vec<_>>();
        fault("forecast",&json!(checks),&row["decisions"]);
        counts[1]+=checks.len();
        for (j,&p)in ids.iter().enumerate(){
            let a=&out[&p];
            fault("action",&tower_order(p,a),&row["after"][j]);
            counts[2]+=1;counts[3]+=a.reason.ends_with(":tower blocked")as usize;counts[4]+=a.reason.ends_with(":tower escape")as usize;
        }
        let veto=tower::blocked(&v,&mut planner.roster.squads[0],target,&units);
        fault("rejected",&json!(veto),&row["blocked"]);counts[5]+=veto as usize;counts[0]+=1;
    }
    println!("cases, checks, orders, vetoed, escaped, banned {counts:?} failures {failures:?}");
    assert!(failures.is_empty());assert_eq!(counts,[189,491,756,20,72,4]);
}

fn dispatch_profile(planner:&Director)->Value{
    json!(planner.roster.squads.iter().map(|s|json!([s.id,format!("{:?}",s.state.task).to_ascii_lowercase(),s.target,s.members,s.rear,
        s.state.assigned,s.launched,s.state.assembly.waiting,s.state.bypass,s.state.assembly.anchor,s.state.assembly.goal,s.state.front.as_ref().map(|f|f.gate)])).collect::<Vec<_>>())
}
fn initial(row:&Value)->Roster{
    let mut roster=Roster{next:1,..Default::default()};
    for input in row.as_array().unwrap(){
        let mut s=Squad{id:decode(&input[0]),target:decode(&input[2]),members:decode(&input[3]),rear:decode(&input[4]),launched:decode(&input[6]),..Default::default()};
        s.state.task=match input[1].as_str().unwrap(){"near"=>Assignment::Near,"far"=>Assignment::Far,"field"=>Assignment::Field,"direction"=>Assignment::Direction,_=>panic!()};
        s.state.assigned=decode(&input[5]);s.state.assembly.waiting=decode(&input[7]);roster.next=s.id+1;
        roster.squads.push(s);
    }
    roster
}
#[test]
fn current_field_allocations(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"allocations");
    let mut joined=0;
    let mut switched=0;
    for row in &rows{
        let name=row["part"].as_str().unwrap();
        let state=GameState::decode(&*std::fs::read(dir.join("field_cases").join(name)).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut director=Director::default();director.awareness.owners=vec![h.self_];
        let tanks=decode::<Vec<Ptr>>(&row["ids"]).iter().map(|k|snap.index[k]).collect::<Vec<_>>();
        director.begin(&v,&tanks);director.roster=initial(&row["prior"]);director.watch.update(&v,&director.awareness);
        director.watch.field_units(&v,&tanks,&director.roster.squads);
        if row["fronts"]!=true{director.env.prepare(&v,&[h.self_]);director.env.land.fronts.truncate(1);}
        let fronts=director.prepare(&v,&tanks,&[h.self_],&HashSet::new());
        assert_eq!(json!(fronts),row["fronts"]);
        let all:Members=tanks.iter().map(|&o|(o.pointer_self,member(&v,o,&director.env.reach))).collect();
        let mut out=Actions::new();
        director.allocate(&v,&tanks,&all,fronts,&mut out).unwrap();
        let mut seen=HashSet::new();
        for s in &director.roster.squads{
            assert!(s.rear.is_subset(&s.members));
            for &p in &s.members{assert!(seen.insert(p),"double assignment in {name}: {p}");}
        }
        for (&p,a) in &out{
            if a.purpose==Purpose::Tree{assert!(contact::home(&v,h.self_,raw(snap.index[&p])));}
            if a.reason=="reinforce squad"{assert!(seen.contains(&p));joined+=1;}
        }
        if fronts&&matches!(name,"rear_5_1_0.pb"|"rear_5_4_0.pb"){
            let p=464144816;
            assert_eq!(row["orders"][0][2],"await minimum:frontier");
            assert_eq!(out[&p].reason,"reinforce squad");
            assert!(director.roster.squads.iter().any(|s|s.launched&&!s.retreat&&s.rear.contains(&p)));
            assert_eq!(out[&p].goal(),Some((23936.,29312.)));
            switched+=1;
        }
    }
    eprintln!("{} current allocation inputs, {joined} reinforcements, {switched} checked departures",rows.len());
    assert_eq!((rows.len(),switched),(152,2));
}

#[test]
fn heck_allocations(){
    let Some((world,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let rows=march_data(&dir,"allocations");let mut tally=[0;9];let mut diffs=BTreeMap::<String,usize>::new();
    for row in &rows{
        let name=row["part"].as_str().unwrap();
        let state=GameState::decode(&*std::fs::read(dir.join("field_cases").join(name)).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut director=Director::default();director.awareness.owners=vec![h.self_];
        let tanks=decode::<Vec<u32>>(&row["ids"]).iter().map(|k|snap.index[k]).collect::<Vec<_>>();
        director.begin(&v,&tanks);director.roster=initial(&row["prior"]);director.watch.update(&v,&director.awareness);
        let mut out=Actions::new();let multi=row["fronts"]==true;
        if !multi{director.env.prepare(&v,&[h.self_]);director.env.land.fronts.truncate(1);}
        let fronts=director.prepare(&v,&tanks,&[h.self_],&HashSet::new());
        let mut issue=|tag:&str,a:&Value,b:&Value|{
            if !same_order(a,b){
                let count=diffs.entry(tag.to_string()).or_default();*count+=1;
                if *count<=6{println!("{name} multi {multi} {tag}: {a} vs {b}")}
            }
        };
        issue("fronts",&json!(fronts),&row["fronts"]);
        let all:Members=tanks.iter().map(|&o|(o.pointer_self,member(&v,o,&director.env.reach))).collect();
        let groups=director.routes.targets(&v,fronts);
        issue("groups",&json!(groups),&row["groups"]);
        director.allocate(&v,&tanks,&all,fronts,&mut out).unwrap();
        issue("squads",&dispatch_profile(&director),&row["after"]);
        issue("unmatched",&json!(director.allocation.unmatched),&row["unmatched"]);
        issue("pending",&json!(director.allocation.pending),&row["pending"]);
        let received=json!(out.iter().map(|(&p,a)|precise_description(p,a)).collect::<Vec<_>>());
        issue("orders",&received,&row["orders"]);
        tally[0]+=1;tally[1]+=groups.len();tally[2]+=out.len();
        for s in &director.roster.squads{
            tally[match s.state.task{Assignment::Direction=>3,Assignment::Field=>4,Assignment::Near=>5,Assignment::Far=>6,_=>unreachable!()}]+=1;
            tally[7]+=usize::from(s.state.bypass);
        }
        tally[8]+=usize::from(row["mode"]=="rear"&&director.roster.squads[0].rear.is_empty());
    }
    println!("cases, groups, orders, direction, field, near, far, bypass, donated {tally:?}");assert!(diffs.is_empty(),"{diffs:?}");
}

#[test]
fn heck_approaches(){
    let Some((world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,"approaches");let mut tally=[0;8];let mut diffs=BTreeMap::<String,usize>::new();
    for (n,row)in rows.iter().enumerate(){
        let file=if let Some(p)=row["part"].as_str(){dir.join("field_cases").join(p)}else{dir.join(format!("{}.pb",row["f"]))};
        let state=GameState::decode(&*std::fs::read(file).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut planner=Director::default();planner.awareness.owners=vec![h.self_];
        let team=decode::<Vec<u32>>(&row["ids"]).iter().map(|k|snap.index[k]).collect::<Vec<_>>();
        let from=origin(&team);let lead=*team.iter().min_by_key(|u|d(from,raw(u)).to_bits()).unwrap();
        let mode=row["mode"].as_str().unwrap();
        let far=mode.starts_with("far");
        let mut s=Squad{id:1,target:decode(&row["goal"]),launched:true,members:decode(&row["ids"]),..Default::default()};
        s.state.task=if far{Assignment::Far}else{Assignment::Near};s.state.avoid=decode(&row["avoid"]);
        if mode.starts_with("regroup"){
            let count=if mode=="regroup_recruit"{3}else{20};
            s.state.commitment=Some(contact::Commitment{frame:v.f-if mode=="regroup_old"{601}else{600},
                identity:team.iter().take(count).map(|o|(o.pointer_self,o.unique_id)).collect(),..Default::default()});
        }
        planner.roster.squads.push(s);
        for (i,r)in row["sequence"].as_array().unwrap().iter().enumerate(){
            if i>0{
                let s=&mut planner.roster.squads[0];
                s.state.path.delay(far,v.f,decode(&r["dt"]),raw(lead),if i==2{1023}else{1024});
                if far{s.state.route.path=None;}
            }
            let mut out=Actions::new();planner.approach(&v,0,&team,&mut out).unwrap();
            let s=&planner.roster.squads[0];
            let mut issue=|tag:&str,a:Value,b:&Value|{
                if !same_order(&a,b){
                    let count=diffs.entry(tag.to_string()).or_default();*count+=1;
                    if *count<=4{
                        let short=|j:&Value|j.to_string().chars().take(350).collect::<String>();
                        println!("{n}/{i} {mode} {tag} {} vs {}",short(&a),short(b))
                    }
                }
            };
            let(status,detour)=s.state.path.snapshot();
            let mask:BTreeSet<_>=s.state.route.forbidden.iter().copied().collect();
            issue("target",json!(s.target),&r["target"]);issue("rear",json!(s.rear),&r["rear"]);
            issue("status",json!(status),&r["status"]);issue("forbidden",json!(mask),&r["forbidden"]);
            issue("far",json!(&s.state.route.path),&r["route"]);issue("detour",json!(detour),&r["detour"]);
            issue("objectives",json!(out.values().map(|a|a.limits.objective).collect::<Vec<_>>()),&r["objectives"]);
            issue("orders",json!(out.iter().map(|(&p,a)|precise_description(p,a)).collect::<Vec<_>>()),&r["commands"]);
            tally[0]+=1;tally[1]+=out.len();tally[2]+=s.state.route.path.as_ref().map_or(0,Vec::len);
            tally[3]+=s.state.route.forbidden.len();tally[4]+=usize::from(mode=="blocked"&&i==2&&row["goal"]!=s.target);
            tally[5]+=usize::from(mode=="far_retry"&&i==3&&status!="search budget");
            tally[6]+=out.values().filter(|a|a.reason=="T1TANK:advance gathered body").count();
            tally[7]+=out.values().filter_map(|a|if let Step::Move{alternatives,..}=&a.step{Some(alternatives.len())}else{None}).sum::<usize>();
        }
    }
    println!("cases {}, steps, orders, far path, perimeter, replacements, retries, parallel, alternatives {tally:?}",rows.len());
    assert!(diffs.is_empty(),"{diffs:?}");
}

fn pressure_snapshot(s:&Squad)->Value{
    let m=&s.state.pressure;
    json!({"id":s.id,"task":format!("{:?}",s.state.task).to_ascii_lowercase(),"target":s.target,"members":s.members,"rear":s.rear,"launched":s.launched,
        "returning":m.returning,"layout":m.layout.as_ref().map(|a|a.1.iter().collect::<Vec<_>>()),"march":m.rolling.as_ref().map(|a|a.2.iter().collect::<Vec<_>>()),
        "wait":m.wait.as_ref().map(|a|a.2.iter().collect::<Vec<_>>()),"grade":s.state.battle.as_ref().map(|e|e.label())})
}
fn pressure_roster(prior:&Value)->Roster{
    let mut r=Roster{next:1,..Default::default()};
    for a in prior.as_array().unwrap(){
        let mut s=Squad{id:decode(&a["id"]),target:decode(&a["target"]),members:decode(&a["members"]),rear:decode(&a["rear"]),launched:decode(&a["launched"]),..Default::default()};
        s.state.task=match a["task"].as_str().unwrap(){"pressure"=>Assignment::Pressure,"near"=>Assignment::Near,"far"=>Assignment::Far,_=>unreachable!()};
        s.state.pressure.returning=decode(&a["returning"]);r.next=s.id+1;r.squads.push(s);
    }
    r
}
fn pressure_cases(file:&str){
    let Some((mut world,dir))=replay_setup()else{return};
    let rows=march_data(&dir,file);let mut tally=[0;8];let mut diffs=BTreeMap::<String,usize>::new();
    for row in &rows{
        let name=row["part"].as_str().unwrap();
        let mut state=GameState::decode(&*std::fs::read(dir.join("pressure_cases").join(name)).unwrap()).unwrap();
        let mut planner=Director::default();let mut paths=Paths::default();
        let intel=crate::special::Intel::default();let frame=state.current_frame;
        for (ix,r)in row["sequence"].as_array().unwrap().iter().enumerate(){
            state.current_frame=frame+decode::<u32>(&r["dt"]);
            world.rad_frame=state.current_frame;world.radiation=decode::<Vec<(i32,i32,f64,i32,i32)>>(&row["rad"]).into_iter().map(|(x,y,radius,level,frames_left)|
                ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
            let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
            let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);paths.bind(&snap);v.paths.replace(paths);
            let team=decode::<Vec<u32>>(&row["ids"]).iter().map(|k|snap.index[k]).collect::<Vec<_>>();
            planner.begin(&v,&team);planner.awareness.owners=vec![h.self_];
            if ix==0{planner.roster=pressure_roster(&row["prior"]);}
            planner.watch.update(&v,&planner.awareness);let mut out=Actions::new();
            let all:Members=team.iter().map(|&o|(o.pointer_self,member(&v,o,&planner.env.reach))).collect();
            let handled=planner.pressure(&v,&team,&all,&mut out).unwrap();
            let mut issue=|tag:&str,a:Value,b:&Value|{
                if !same_order(&a,b){
                    let n=diffs.entry(tag.to_string()).or_default();*n+=1;
                    if *n<=4{
                        let pair=if let(Some(x),Some(y))=(a.as_array(),b.as_array()){
                            x.iter().zip(y).find(|(a,b)|!same_order(a,b))
                        }else{None};
                        let (x,y)=pair.unwrap_or((&a,b));let show=|v:&Value|v.to_string().chars().take(420).collect::<String>();
                        println!("{name} {ix} {tag} {} vs {}",show(x),show(y));
                    }
                }
            };
            issue("ok",json!(handled),&r["ok"]);let verdict=&planner.push.verdict;
            let mode=if verdict.target==0{"split"}else if verdict.advance{"advance"}else{"guard"};
            let names=|units:&[Ptr]|{
                let mut amounts=BTreeMap::new();
                for p in units{*amounts.entry(world.name(snap.index[p])).or_insert(0)+=1;}
                json!(amounts)
            };
            let grade=if verdict.empty{Some("empty enemy base")}else{verdict.grade.map(|n|["明显劣势","小劣","接近","小优","明显优势"][(n+2)as usize])};
            issue("grade",json!(grade),&r["grade"]);issue("mode",json!(mode),&r["mode"]);issue("target",json!(verdict.target),&r["target"]);
            issue("ours",names(&verdict.ours),&r["ours"]);issue("theirs",names(&verdict.theirs),&r["theirs"]);
            issue("routes",json!(planner.push.routes.iter().collect::<Vec<_>>()),&r["routes"]);
            let list=planner.roster.squads.iter().map(pressure_snapshot).collect::<Vec<_>>();
            issue("count",json!(list.len()),&json!(r["after"].as_array().unwrap().len()));
            for (s,target)in list.iter().zip(r["after"].as_array().unwrap()){
                for (k,v)in s.as_object().unwrap(){issue(k,v.clone(),&target[k]);}
            }
            issue("orders",json!(out.iter().map(|(&p,a)|precise_description(p,a)).collect::<Vec<_>>()),&r["orders"]);
            issue("flags",json!(out.values().map(|a|(a.limits.cost.is_some(),a.limits.cost.or(a.limits.protected_cost).unwrap_or(0.),a.tower_safe,a.limits.radiation,a.limits.rerouted)).collect::<Vec<_>>()),&r["bits"]);
            tally[0]+=1;tally[1]+=out.len();tally[2]+=usize::from(mode=="advance");tally[3]+=usize::from(mode=="guard");
            for a in out.values(){
                tally[4]+=usize::from(a.reason.contains("return home"));tally[5]+=usize::from(a.reason.contains("support nearby"));
                tally[6]+=usize::from(a.reason.contains("pressure wait"));tally[7]+=usize::from(a.reason.contains("pressure contact"));
            }
            paths=v.paths.take();paths.retain();
        }
    }
    println!("{} series {} steps, orders, advance, guard, return, support, wait, contact {tally:?}",file,rows.len());
    assert!(diffs.is_empty(),"{diffs:?}");
}
#[test]
fn heck_pressure(){pressure_cases("pressure")}

#[test]
fn heck_pressure_field(){pressure_cases("pressure-extra")}

fn delivery_detail(p:Ptr,a:&Action)->Value{
    json!([precise_description(p,a),a.tower_safe,a.limits.radiation,a.limits.escape,a.limits.rerouted,a.limits.cost.is_some(),
        a.limits.cost.or(a.limits.protected_cost).unwrap_or_default(),a.escaping,a.limits.egress,a.limits.contact,
        a.budget.map(|r|r.0),a.budget.map_or(0.,|r|r.1),a.limits.objective])
}
#[test]
fn heck_final_orders(){
    let Some((world,dir))=crate::brain::directions::tests::recorded_setup()else{return};
    let rows=march_data(&dir,"final_steps");
    let mut planner=Director::default();let mut exits=crate::brain::clearance::Exits::default();
    let mut diffs=BTreeMap::<String,usize>::new();let mut tally=[0;6];
    for r in &rows{
        let f:u32=decode(&r["f"]);
        let state=GameState::decode(&*std::fs::read(dir.join(format!("{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);snap.troops=crate::brain::units::Groups::upper_bound(&state);
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut del=Plan::default();exits.inspect(&v,&mut del,&HashMap::new(),&Default::default());
        let a=planner.plan(&v,&[h.self_],&HashSet::new(),&HashMap::new(),&exits,&del.legs).unwrap();
        let mut issue=|tag:&str,details:String|{
            let count=diffs.entry(tag.to_string()).or_default();*count+=1;
            if *count<=4{println!("{f} {tag} {details}");}
        };
        let early=r["early"].as_array().unwrap();
        if a.early.len()!=early.len(){issue("batches",format!("{} vs {}",a.early.len(),early.len()));}
        tally[0]+=1;tally[1]+=a.early.len();tally[2]+=a.early.iter().map(|o|o.len()).sum::<usize>();tally[3]+=a.orders.len();
        for (j,(step,record))in a.early.iter().zip(early).chain(std::iter::once((&a.orders,&r["final"]))).enumerate(){
            let check=record.as_array().unwrap();
            let expected:Vec<Ptr>=check.iter().map(|x|decode(&x[0][0])).collect();
            let keys:Vec<_>=step.keys().copied().collect();
            if keys!=expected{issue("sequence",format!("{j} {keys:?} vs {expected:?}"));}
            for item in check{
                let p:Ptr=decode(&item[0][0]);let reason=item[0][2].as_str().unwrap();
                let Some(order)=step.get(&p)else{issue("missing",reason.into());continue};
                let got=delivery_detail(p,order);
                if !same_order(&got,item){issue(reason,format!("{got} vs {item}"));}
                tally[4]+=usize::from(order.limits.egress);tally[5]+=usize::from(order.stationary);
            }
        }
    }
    println!("frames, batches, early, final, exits, stationary {tally:?}");assert!(diffs.is_empty(),"{diffs:?}");
}

#[test]
fn recorded_heck_front(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=std::path::PathBuf::from(root).join("rooms/heck-points-grid");
    let types=GameState::decode(&*std::fs::read(dir.join("initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(dir.join("map.pb")).unwrap()).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    crate::brain::directions::tests::recorded_maneuver(&mut world);
    world.init_terrain(&MapData::decode(&*std::fs::read(dir.join("terrain.pb")).unwrap()).unwrap());
    let data=std::fs::read(dir.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(data.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&types);
    let hazard=std::fs::read(dir.join("hazards.bin")).unwrap();
    let mut bytes=hazard.as_slice();let header=|b:&[u8]|u32::from_le_bytes(b[..4].try_into().unwrap());
    let rows=march_data(&dir,"native_orders");
    let mut planner=Director::default();let mut exits=crate::brain::clearance::Exits::default();
    let mut diffs=BTreeMap::<String,usize>::new();let mut tally=[0;5];
    for r in &rows{
        let f:u32=decode(&r["f"]);
        while !bytes.is_empty()&&header(bytes)<=f{
            let n=header(&bytes[8..]) as usize;
            world.radiation(header(bytes),ManeuverQuery::decode(&bytes[12..12+n]).unwrap(),header(&bytes[4..])!=0);
            bytes=&bytes[12+n..];
        }
        let state=GameState::decode(&*std::fs::read(dir.join(format!("frames/{f}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        snap.troops.frame=Some(f);
        for (id,owner,domain,members) in decode::<Vec<(u32,u32,i32,Vec<u32>)>>(&r["groups"]){
            for p in &members{snap.troops.index.insert(*p,snap.troops.list.len());}
            snap.troops.list.push(crate::brain::units::Troop{id,owner,domain,members});
        }
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(&snap,h);
        let mut del=Plan::default();exits.inspect(&v,&mut del,&HashMap::new(),&Default::default());
        let a=planner.plan(&v,&[h.self_],&decode(&r["locked"]),&HashMap::new(),&exits,&del.legs).unwrap();
        let mut issue=|tag:&str,details:String|{
            let n=diffs.entry(tag.into()).or_default();*n+=1;
            if *n<=3{println!("f{f} {tag} {details}");}
        };
        let squads=json!(planner.roster.squads.iter().map(|s|{
            let members=&s.members;(format!("{:?}",s.state.task).to_lowercase(),members,s.target)
        }).collect::<Vec<_>>());
        if squads!=r["main"]{issue("team",format!("{squads} vs {}",r["main"]));}
        tally[0]+=1;tally[1]+=planner.roster.squads.len();
        let mut expected=decode::<HashMap<Ptr,(String,Option<Vector>,u32)>>(&r["intended"]);
        for (&p,o) in &a.orders{
            let u=snap.index[&p];if world.name(u)!="HTNK"{continue}
            let Some((reason,q,id))=expected.remove(&p)else{issue("extra",p.to_string());continue};
            let goal=o.goal();tally[2]+=1;tally[3]+=usize::from(reason.contains(":crush"));tally[4]+=usize::from(o.limits.crush);
            if o.reason!=reason||u.unique_id!=id{issue(&format!("{} vs {reason}",o.reason),format!("{id} {goal:?} vs {q:?}"));}
            else if !match (goal,q){(None,None)=>true,(Some(a),Some(b))=>withdraw::length(a,b)<1e-7,_=>false}{
                issue(&format!("goal {reason}"),format!("{id} {goal:?} vs {q:?}"));
            }
        }
        for (p,e) in expected{issue("missing",format!("{p}:{e:?}"));}
        world.contacts(&state);
    }
    println!("frames, squads, orders, expected charges, actual charges {tally:?}");assert!(diffs.is_empty(),"{diffs:?}");
}

#[test]
fn formation_unassigned(){
    use super::super::tests::{march_data,replay_setup};
    use crate::brain::units::Troop;
    use prost::Message;
    use serde_json::{Value,from_value};
    fn dec<T:serde::de::DeserializeOwned>(v:&Value)->T{from_value(v.clone()).unwrap()}
    let Some((world,dir))=replay_setup()else{return};
    let cases=march_data(&dir,"ranks");
    let mut pl=Director::default();
    let mut errors=BTreeMap::<String,u32>::new();let mut tally=[0;3];
    for r in &cases{
        let name=r["name"].as_str().unwrap();
        if r["step"]==0{pl=Director::default();}
        let state=GameState::decode(&*std::fs::read(dir.join(format!("ranks/{name}.pb"))).unwrap()).unwrap();
        let h=state.houses.iter().find(|h|h.array_index==1).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        for members in dec::<Vec<Vec<Ptr>>>(&r["groups"]){
            let id=*members.iter().min().unwrap();let owner=h.self_;
            snap.troops.list.push(Troop{id,owner,domain:1,members});
        }
        let v=View::build(&snap,h);
        pl.awareness.owners=vec![h.self_];
        for p in dec::<Vec<Ptr>>(&r["dogs"]){pl.escorts.reserve.insert(p,-101);}
        let mut out=Actions::new();
        for a in r["before"].as_array().unwrap(){
            let mut ac=Action::direct(Purpose::Advance,if a[2]=="attack"{Step::Attack}else{
                Step::Move{goal:dec(&a[3]),stop:0.,max:0.,alternatives:vec![],exact:false}
            },dec(&a[4]),a[1].as_str().unwrap());
            ac.safety=a[5]==true;
            out.insert(dec(&a[0]),ac);
        }
        pl.compact(&v,&mut out).unwrap();
        let observed=pl.ranks.snapshot().into_iter().map(|(p,s,t,u)|(p,s.to_owned(),t,u)).collect::<Vec<_>>();
        assert_eq!(observed,dec::<Vec<(Ptr,String,f64,f64)>>(&r["states"]),"{name}");
        for a in r["after"].as_array().unwrap(){
            let p=dec::<Ptr>(&a[0]);
            let action=&out[&p];
            let reason=a[1].as_str().unwrap();
            let (kind,goal,limit)=match &action.step{
                Step::Move{goal,max,..}=>("move",Some(action.precise.as_ref().map(|p|p.0).unwrap_or(withdraw::vector(*goal))),*max),
                Step::Hold=>("hold",None,0.),
                Step::Attack=>("attack",None,0.),
                _=>unreachable!()
            };
            let pt=dec::<Option<Vector>>(&a[3]);
            let same=match (pt,goal){(None,None)=>true,(Some(x),Some(y))=>withdraw::length(x,y)<1e-9,_=>false};
            tally[if reason.ends_with("formation march"){2}else if reason.ends_with("formation assemble"){1}else{0}]+=1;
            if action.reason!=reason||a[2]!=kind||!same||a[4]!=action.target||a[5]!=action.safety||kind=="move"&&limit!=dec::<f64>(&a[6]){
                let n=errors.entry(reason.to_string()).or_default();*n+=1;
                if *n<=2{println!("{name} {p} {} {:?} {:?} vs {a}",action.reason,action.step,goal);}
            }
        }
    }
    println!("{} unassigned formation frames {tally:?} differences {errors:?}",cases.len());
    assert!(errors.is_empty());
    assert_eq!(tally,[3879,909,60]);
}

#[cfg(test)]
impl Director{
    pub(in crate::brain) fn verify_door_actions(&self,v:&View,u:&Object,
        exits:&crate::brain::clearance::Exits,legs:&[crate::brain::clearance::Leg],
        protected:bool,reroute:bool){
        let actor=u.pointer_self;
        for (purpose,step) in [(Purpose::Fire,Step::Attack),(Purpose::Guard,Step::Hold)]{
            let mut intents=Actions::new();
            let stale=Action::direct(purpose,step,75,"ordinary contact");
            intents.insert(actor,stale.clone());
            self.exits(v,exits,legs,&mut intents);
            if reroute{
                let a=&intents[&actor];
                assert!(a.limits.egress&&a.target==0&&matches!(a.step,Step::Move{..}));
                assert_eq!(a.limits.pressure,u.object_type==15);
            }else if protected{assert!(!intents.contains_key(&actor));}
            else{assert_eq!(intents[&actor],stale);}
        }
    }
}

#[test]
fn front23_commit_return_and_surplus() {
    let Some((mut world,dir))=replay_setup() else {return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-decisions.json.gz")).unwrap();
    let (base,cases):(Value,Vec<Value>)=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    assert_eq!(cases.len(),918);
    coordination::tests::map(&mut world,false);
    let s=coordination::tests::state(&mut world,&base);
    let intel=Default::default();
    let snap=Snap::new(&intel,&world,&s,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&s.houses[0]);
    let fronts=decode::<Vec<Pos>>(&base["gates"]).into_iter().zip(decode::<Vec<Ptr>>(&base["targets"])).map(|(gate,primary)|{
        Front{gate,primary,sites:vec![primary],samples:vec![gate],line:vec![gate],arrival:12.}
    }).collect::<Vec<_>>();
    let mut planner=Director::default();
    planner.env.prepare(&v,&[1]);
    planner.env.land.fronts=fronts.clone();
    let mut errors=BTreeMap::new();
    let mut shown=HashSet::new();
    let mut splits=0;
    for c in &cases {
        planner.roster.squads.clear();
        planner.closed=decode(&c["closed"]);
        planner.env.land.inner=decode(&c["inner"]);
        planner.options=decode::<Vec<(usize,Ptr,i64,i64)>>(&c["options"]).into_iter().map(|(i,target,value,defense)|
            Objective{gate:fronts[i].gate,target,value,defense,guards:None,hover:false}).collect();
        for row in c["roster"].as_array().unwrap() {
            let mut s=Squad{id:decode(&row["id"]),target:decode(&row["target"]),members:decode(&row["body"]),
                rear:decode(&row["rear"]),home:decode(&row["home"]),launched:decode(&row["launched"]),retreat:row["phase"]=="retreating",..Default::default()};
            if let Some(i)=row["front"].as_u64() {
                s.state.front=Some(fronts[i as usize].clone());s.gate=fronts[i as usize].gate;
            }
            s.state.task=match row["task"].as_str().unwrap(){
                "direction"=>Assignment::Direction,"pressure"=>Assignment::Pressure,"near"=>Assignment::Near,
                "far"=>Assignment::Far,"field"=>Assignment::Field,_=>unreachable!()
            };
            s.state.identity=Some(decode(&row["identity"]));
            s.state.pressure.returning=row["phase"]=="pressure_return";
            s.state.released=row["phase"]=="released";
            s.state.encounter=decode(&row["encounter"]);s.state.engaged=decode(&row["engaged"]);
            s.state.reason=decode(&row["reason"]);s.state.left=decode(&row["left"]);s.state.turned=decode(&row["turn"]);
            planner.roster.squads.push(s);
        }
        let busy:HashSet<Ptr>=decode(&c["busy"]);
        if c["kind"]=="surplus" {
            let all:Members=s.objects.iter().filter(|u|u.object_type==1).map(|o|{
                let mut m=member(&v,o,&planner.env.reach);m.min=Minimum::Count(decode(&c["minimum"]));(o.pointer_self,m)
            }).collect();
            let n=planner.roster.squads[0].members.len();
            planner.surplus(&v,&all,&busy);
            if planner.roster.squads[0].members.len()<n{splits+=1;}
        } else {planner.retain(&v,&busy);}
        let actual=Value::Array(planner.roster.squads.iter().map(|s|{
            let gate=s.state.front.as_ref().and_then(|f|fronts.iter().position(|o|o==f));
            let st=&s.state;
            json!([s.id,format!("{:?}",st.task).to_lowercase(),gate,s.target,st.identity,&s.members,&s.rear,
                s.launched,st.encounter,st.engaged,st.turned,st.reason,st.left])
        }).collect());
        if actual!=c["after"] {
            let tag=format!("{} {}",c["kind"],c["name"]);
            if shown.insert(tag.clone()){eprintln!("first {tag} case {} expected {} actual {}",c["index"],c["after"],actual);}
            *errors.entry(tag).or_insert(0usize)+=1;
        }
    }
    eprintln!("retain 432 surplus 486 split {splits} differences {errors:?}");
    assert!(errors.is_empty());
    assert_eq!(splits,44);
}

#[test]
fn front23_arctic_approach() {
    use std::io::Read;
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let mut failures=vec![];
    let mut rescued=BTreeMap::new();
    let mut recruits=BTreeMap::new();
    for room in ["direction23b-frontmixed2","direction23b-frontwater","direction23c-frontmixed","direction23c-frontwater","direction23d-frontmixed","direction23d-frontwater"] {
    let dir=std::path::PathBuf::from(&root).join("rooms").join(room);
    let types=GameState::decode(&*std::fs::read(dir.join("initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(dir.join("map.pb")).unwrap()).unwrap();
    let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    crate::brain::directions::tests::recorded_maneuver(&mut world);
    world.init_terrain(&MapData::decode(&*std::fs::read(dir.join("terrain.pb")).unwrap()).unwrap());
    let data=std::fs::read(dir.join("nx_building_specs.txt")).unwrap();
    let pid=std::str::from_utf8(data.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    world.refresh_specs(&dir,pid,&types);
    let hazard=std::fs::read(dir.join("hazards.bin")).unwrap();
    let mut bytes=hazard.as_slice();let header=|b:&[u8]|u32::from_le_bytes(b[..4].try_into().unwrap());
    let rows=march_data(&dir,"front23-play-4600");
    let mut fp=std::io::BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let mut env=Theater::default();
    use std::io::BufRead;
    let absent=std::io::BufReader::new(std::fs::File::open(dir.join("groups.jsonl")).unwrap()).lines()
        .map(|line|{let row:Value=serde_json::from_str(&line.unwrap()).unwrap();
            (decode::<u32>(&row["f"]),decode::<Vec<Ptr>>(&row["unavailable"]))}).collect::<BTreeMap<_,_>>();
    let mut masks=HashMap::<u32,HashSet<Pos>>::new();
    let mut planner=Director::default();let mut exits=crate::brain::clearance::Exits::default();
    let mut diffs=BTreeMap::<String,usize>::new();let mut tally=[0;5];
    for r in &rows{
        let f:u32=decode(&r["f"]);
        while !bytes.is_empty()&&header(bytes)<=f{
            let n=header(&bytes[8..]) as usize;
            world.radiation(header(bytes),ManeuverQuery::decode(&bytes[12..12+n]).unwrap(),header(&bytes[4..])!=0);
            bytes=&bytes[12+n..];
        }
        let state=loop {
            let mut head=[0;4];fp.read_exact(&mut head).unwrap();
            let mut data=vec![0;header(&head)as usize];fp.read_exact(&mut data).unwrap();
            let t=GameState::decode(data.as_slice()).unwrap();
            assert!(t.current_frame<=f);
            if t.current_frame==f{break t}
        };
        world.refresh_fields(&state);
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
        snap.troops.frame=Some(f);
        for (id,owner,domain,members) in decode::<Vec<(u32,u32,i32,Vec<u32>)>>(&r["groups"]){
            for p in &members{snap.troops.index.insert(*p,snap.troops.list.len());}
            snap.troops.list.push(crate::brain::units::Troop{id,owner,domain,members});
        }
        snap.troops.unavailable=absent[&f].clone();
        let filtered=snap.combat_objects();
        let focused=filtered.as_ref().map(|s|snap.combat_snapshot(s));
        let scene=focused.as_ref().unwrap_or(&snap);
        let h=scene.s.houses.iter().find(|h|h.array_index==1).unwrap();let v=View::build(scene,h);
        let mut del=Plan::default();exits.inspect(&v,&mut del,&HashMap::new(),&Default::default());
        let a=planner.plan(&v,&[h.self_],&decode(&r["locked"]),&HashMap::new(),&exits,&del.legs).unwrap();

        let mut issue=|tag:&str,details:String|{
            let n=diffs.entry(tag.into()).or_default();*n+=1;
            if *n<=2{println!("{room} {f} {tag} {details}");}
        };
        let expected=&r["teams"];
        if let Ok(window)=std::env::var("NX_ARCTIC_TRACE"){
            let bounds:Vec<u32>=window.split(',').map(|x|x.parse().unwrap()).collect();
            if (bounds[0]..=bounds[1]).contains(&f) {
                for s in &planner.roster.squads{
                    let e=&s.state;
                    if e.escape{println!("escape {f} {} {:?}",s.id,e.exit.path);}
                    println!("trace {room} {f} {} {:?} -> {} {} since {} released {} arrive {} mask {} battle {:?} gather {:?}",s.id,s.gate,s.target,e.reason,e.route.since,e.released,e.route.done.len(),e.route.forbidden.len(),e.battle.as_ref().map(|e|(&e.order,e.grade,e.engaged,e.last)),planner.awareness.formations.get(&s.id).map(|g|(g.assembling,g.ready,&g.keys)));
                }
            }
        }
        let actual=json!(planner.roster.squads.iter().map(|s|{
            (s.id,format!("{:?}",s.state.task).to_lowercase(),s.gate,s.target,&s.members,&s.rear,s.home,s.retreat,s.launched)
        }).collect::<Vec<_>>());
        if actual!=*expected{
            let i=expected.as_array().unwrap().iter().enumerate().find(|(i,x)|actual[*i]!=**x).map(|(i,_)|i).unwrap_or_else(||expected.as_array().unwrap().len());
            issue("team",format!("{} vs {}",actual[i],expected[i]));
        }
        let mut got=BTreeMap::new();
        for (&p,o) in &a.orders {
            if matches!(world.name(snap.index[&p]),"MTNK"|"ROBO"|"MGTK"|"HTNK"){got.insert(p,(o.reason.as_str(),o.goal(),o.target));}
        }
        for name in ["main","observed"]{
            let orders=r[name].as_array().unwrap();
            for (&p,a) in &got{
                if !orders.iter().any(|x|x[0]==p){issue(name,format!("extra {p}: {a:?}"));}
            }
            for order in orders{
                let p:Ptr=decode(&order[0]);
                let Some(&(why,goal,t))=got.get(&p)else{issue(name,format!("missing {p}"));continue};
                let q:Option<Vector>=decode(&order[4]);
                if order[3]!=why||order[5]!=t||!match (goal,q){(None,None)=>true,(Some(a),Some(b))=>withdraw::length(a,b)<1e-7,_=>false}{
                    issue(name,format!("{p} {} {why} {goal:?} {t} vs {} {q:?} {}",world.name(snap.index[&p]),order[3],order[5]));
                }
                if name=="main"{tally[1]+=1}
            }
        }
        // Keep the primary planner comparison independent from recovery.
        // Exercise dispatch with actual idle snapshots and the same wings.
        if room.starts_with("direction23d-"){
            let mut cmd=Commands{early:a.early.clone(),orders:a.orders.clone(),owned:a.owned.clone()};
            let mut safety=Director::default();safety.awareness.owners=vec![h.self_];
            std::mem::swap(&mut planner.roster,&mut safety.roster);
            let locked=decode(&r["locked"]);
            let earlier=cmd.owned.clone();safety.stranded_recruits(&v,&mut cmd,&locked,&earlier);
            assert_eq!(cmd.orders,a.orders);
            safety.stranded_recruits(&v,&mut cmd,&locked,&HashSet::new());
            for (&p,exit)in &cmd.orders{
                if let Some(prior)=a.orders.get(&p){assert_eq!(prior,exit);continue}
                let u=scene.index[&p];
                assert!(exit.limits.egress&&exit.reason=="FRMOV:leave bank");
                assert!(cmd.owned.contains(&p)&&!locked.contains(&p)&&!march::allowed(&v,point(u),4));
                let q=road::cell(withdraw::coordinates(exit.goal().unwrap()));
                assert!(march::allowed(&v,q,4)&&!v.w.trees.contains(&q));
                recruits.entry((room,u.unique_id)).or_insert((f,q));
            }
            std::mem::swap(&mut planner.roster,&mut safety.roster);
        }
        if room.starts_with("direction23c-") {
            let mut safety=Director::default();
            std::mem::swap(&mut planner.roster,&mut safety.roster);
            let mut with_exits=a.orders.clone();
            Dispatch::leave_stalled_bank(&v,&mut safety,&mut with_exits,&decode(&r["locked"]));
            for (&p,exit)in &with_exits{
                if exit==&a.orders[&p]{continue}
                let u=scene.index[&p];
                assert!(matches!(a.orders[&p].step,Step::Hold)&&!a.orders[&p].safety&&a.orders[&p].target==0);
                assert!(exit.limits.egress&&exit.reason=="FRMOV:leave bank");
                let q=road::cell(withdraw::coordinates(exit.goal().unwrap()));
                assert!(!march::allowed(&v,point(u),4)&&march::allowed(&v,q,4)&&!v.w.trees.contains(&q));
                let order=a.orders[&p].clone();let mut locked=Actions::from([(p,order.clone())]);
                Dispatch::leave_stalled_bank(&v,&mut safety,&mut locked,&HashSet::from([p]));
                assert_eq!(locked[&p],order);
                let mut urgent=order.clone();urgent.safety=true;locked.insert(p,urgent.clone());
                Dispatch::leave_stalled_bank(&v,&mut safety,&mut locked,&HashSet::new());
                assert_eq!(locked[&p],urgent);
                let mut fire=order;fire.step=Step::Attack;fire.target=u.pointer_self;locked.insert(p,fire.clone());
                Dispatch::leave_stalled_bank(&v,&mut safety,&mut locked,&HashSet::new());
                assert_eq!(locked[&p],fire);
                rescued.entry((room,u.unique_id)).or_insert_with(Vec::new).push((f,q));
            }
            std::mem::swap(&mut planner.roster,&mut safety.roster);
        }
        tally[0]+=1;
        env.prepare(&v,&[h.self_]);
        env.water(&v,&[h.self_]);
        for q in r["paths"].as_array().unwrap(){
            let id:u32=decode(&q["s"]);
            let gate:Pos=decode(&q["gate"]);
            let path:Option<Vec<Pos>>=decode(&q["path"]);
            let team:Vec<_>=decode::<Vec<Ptr>>(&q["team"]).iter().map(|p|snap.index[p]).collect();
            if q["cache"]==false{
                let mut new=march::Route::default();
                let opts=q["opts"].as_array().unwrap().iter().map(|o|Objective{gate:decode(&o[0]),target:decode(&o[1]),value:o[2].as_f64().unwrap() as i64,defense:o[3].as_f64().unwrap()as i64,guards:decode(&o[4]),hover:false}).collect::<Vec<_>>();
                new.find(&v,&env,&opts,&team,gate,decode(&q["arrival"]),&decode::<Vec<(Pos,f64)>>(&q["danger"]),&[],decode(&q["turn"]));
                let mask:HashSet<Pos>=decode(&q["blocked"]);
                if new.forbidden!=mask{issue("mask",format!("s{id} {gate:?} hover {} {} vs {} diff {}",q["hover"],new.forbidden.len(),mask.len(),new.forbidden.symmetric_difference(&mask).count()));}
                masks.insert(id,mask);
                if new.path!=path{
                    let a=new.path.as_deref().unwrap_or(&[]);let b=path.as_deref().unwrap_or(&[]);
                    issue("path",format!("s{id} {gate:?} hover {} {} vs {} first {:?}",q["hover"],a.len(),b.len(),a.iter().zip(b).find(|(x,y)|x!=y)));
                }
                tally[3]+=1;
            }
            if let Some(s)=planner.roster.squads.iter().find(|s|s.id==id&&s.gate==gate){
                let rt=&s.state.route;
                if rt.path!=path||q["selected"]!=rt.since{
                    let a=rt.path.as_deref().unwrap_or(&[]);let b=path.as_deref().unwrap_or(&[]);
                    issue("cache",format!("s{id} {gate:?} {} vs {} len {} vs {} first {:?}",rt.since,q["selected"],a.len(),b.len(),a.iter().zip(b).find(|(x,y)|x!=y)));
                }
            }
            tally[2]+=1;
            if q["steps"].is_null(){continue}
            let mut route=march::Route{path,forbidden:masks[&id].clone(),goals:decode::<Vec<(Ptr,Pos)>>(&q["goals"]).into_iter().collect(),done:decode(&q["done"]),..Default::default()};
            let after=decode::<Vec<(Ptr,Pos)>>(&q["goalsafter"]).into_iter().collect::<BTreeMap<_,_>>();
            let done=decode::<BTreeSet<Ptr>>(&q["doneafter"]);
            for u in team{
                let t=crate::brain::fire::Exposure::new(&v,u);
                let p=u.pointer_self;
                let step=route.follow(&v,u,&t,true);
                let x=q["steps"].as_array().unwrap().iter().find(|x|x[0]==p).unwrap();
                let ok=match &step{
                    Step::Move{goal,exact,stop,max,alternatives}=>x[1]=="move"&&json!(goal)==x[2]&&x[3].as_f64()==Some(*stop)&&x[4]==*exact&&json!(alternatives)==x[5]&&(x[6].as_f64().unwrap()-max).abs()<1e-10,
                    Step::Hold|Step::Unreachable=>x[1]=="hold"||x[7]=="T1TANK:join flank fire"||done.contains(&p),
                    Step::Attack=>done.contains(&p),
                    _=>false
                };
                if !ok||after.get(&p)!=route.goals.get(&p){issue("step",format!("s{id} {p} {} {step:?} vs {x}",world.name(u)));}
                tally[4]+=1;
            }
        }
        world.contacts(&state);
    }
    println!("{room} ticks, orders, calls, paths, steps {tally:?} differences {diffs:?}");
    // The recorded executable had shore bugs. Preserve its mismatches
    // above for diagnosis, and require all main-planner comparisons to pass.
    diffs.remove("observed");
    failures.push(diffs);
    }
    eprintln!("idle bank recovery {} identities, recruits {recruits:?}",rescued.len());
    for (room,uid,start)in [("direction23d-frontmixed",1092092,395),("direction23d-frontwater",1092089,482)]{
        assert!(recruits.get(&(room,uid)).is_some_and(|(f,_)|*f<=start+40),"missing early exit {room} {uid}");
    }
    for room in ["direction23c-frontmixed","direction23c-frontwater"]{
        let trace=std::path::PathBuf::from(&root).join("rooms").join(room).join("front23-dwell.json");
        let events:Value=serde_json::from_reader(std::fs::File::open(trace).unwrap()).unwrap();
        let stalls=events["over90"].as_array().unwrap();
        assert_eq!(stalls.len(),if room.ends_with("mixed"){4}else{8});
        for x in stalls{
            let uid=decode::<u32>(&x["uid"]);
            let Some(&(f,q))=rescued.get(&(room,uid)).and_then(|events|events.iter().find(|(f,_)|
                *f>=decode::<u32>(&x["start"])&&*f<=decode::<u32>(&x["finish"])))else{panic!("missing exit {room} {uid}")};
            eprintln!("{room} {uid} stalled {} checked exit {f} {q:?}",x["start"]);
        }
    }
    assert!(failures.iter().all(BTreeMap::is_empty));
}

#[test]
fn front23_direction_original_orders() {
    let Some((mut w,dir))=replay_setup()else{return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-original.json.gz")).unwrap();
    let sequences:Vec<Vec<Value>>=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    let mut checks=[0;4];
    let mut diffs=BTreeMap::<String,usize>::new();
    coordination::tests::map(&mut w,false);
    for rows in &sequences{
        let mut plan=Director::default();
        for row in rows{
            let f:u32=decode(&row["frame"]);
            let case=row["case"].as_str().unwrap();
            w.cfg.tactical.get_mut("Maneuver").unwrap().insert("UseDirections".into(),if row["disabled"]==true{"no".into()}else{"yes".into()});
            let mut state=coordination::tests::state(&mut w,row);
            let immune=decode::<HashSet<Ptr>>(&row["immune"]);
            for u in &mut state.objects{u.immune_radiation=immune.contains(&u.pointer_self);}
            w.tree_objects=decode::<Vec<(i32,i32,u32,u32)>>(&row["trees"]).into_iter().map(|(x,y,pointer,unique_id)|ManeuverTree{x,y,pointer,unique_id,..Default::default()}).collect();
            w.trees=w.tree_objects.iter().map(|t|(t.x/256,t.y/256)).collect();
            let intel=Default::default();
            let mut snap=desolator::tests::fixture(&intel,&w,&state);
            snap.troops.list=decode::<Vec<Vec<Ptr>>>(&row["groups"]).into_iter().map(|members|{
                let o=snap.index[&members[0]];
                crate::brain::units::Troop{id:members[0],owner:o.pointer_house,domain:o.movement_domain,members}
            }).collect();
            snap.troops.index=snap.troops.list.iter().enumerate().flat_map(|(i,g)|g.members.iter().map(move |&p|(p,i))).collect();
            let v=View::build(&snap,&state.houses[0]);
            plan.session=Some((state.economy_session_id,1));if plan.roster.next==0{plan.roster.next=1}
            let z=plan.plan(&v,&[1],&decode(&row["excluded"]),&Default::default(),&Default::default(),&[]).unwrap();
            let mut fail=|name:&str,detail:String|{
                let n=diffs.entry(format!("{case} {name}")).or_default();
                if *n==0{eprintln!("{case} f{f} {name} {detail}");}
                *n+=1;
            };
            let teams=json!(plan.roster.squads.iter().map(|s|(s.id,format!("{:?}",s.state.task).to_lowercase(),&s.members,&s.rear,s.target,s.gate,s.launched)).collect::<Vec<_>>());
            let need=json!(row["teams"].as_array().unwrap().iter().map(|s|&s.as_array().unwrap()[..7]).collect::<Vec<_>>());
            if teams!=need{fail("teams",format!("{teams} vs {need}"))}
            checks[0]+=1;checks[1]+=plan.roster.squads.len();
            // Main yields an empty maintenance batch even without orders.
            // Compare every nonempty dispatch, in original order, then final.
            let expected=row["early"].as_array().unwrap().iter().filter(|b|!b.as_array().unwrap().is_empty()).collect::<Vec<_>>();
            if z.early.len()!=expected.len(){fail("batches",format!("{} vs {}",z.early.len(),expected.len()))}
            for (n,(batch,want))in z.early.iter().zip(expected.iter().copied()).chain(std::iter::once((&z.orders,&row["final"]))).enumerate(){
                let want=want.as_array().unwrap();
                let ids=want.iter().map(|x|decode::<Ptr>(&x[0])).collect::<Vec<_>>();
                let got=batch.keys().copied().collect::<Vec<_>>();
                if ids!=got{fail("sequence",format!("{n} {got:?} vs {ids:?}"))}
                for item in want{
                    let p=decode::<Ptr>(&item[0]);
                    checks[2]+=1;checks[3]+=usize::from(n<expected.len());
                    let Some(a)=batch.get(&p)else{fail("missing",format!("{p}"));continue};
                    let mut data=desolator::tests::record(a);
                    let desc=precise_description(p,a);
                    data.as_array_mut().unwrap().extend([desc[6].clone(),desc[9].clone(),desc[11].clone(),json!(a.limits.escape)]);
                    if !desolator::tests::equal(&data,&item[1]){
                        let field=(0..13).find(|&k|!desolator::tests::equal(&data[k],&item[1][k])).unwrap();
                        fail(&format!("action[{field}]"),format!("step {n} {p} {data} vs {}",item[1]));
                    }
                }
            }
        }
    }
    eprintln!("directions frames, squads, actions, early {checks:?} errors {diffs:?}");
    assert_eq!(checks[0],52);
    assert!(diffs.is_empty());
}

#[test]
fn front23_screen_and_interception() {
    let Some((mut w,dir))=replay_setup()else{return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-screen.json.gz")).unwrap();
    let (tests,cases):(Vec<Value>,Vec<Value>)=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    coordination::tests::map(&mut w,false);
    let intel=Default::default();
    let mut counts=[0;3];let mut issues=BTreeMap::<String,usize>::new();
    for r in &cases{
        let tag=r["label"].as_str().unwrap();
        w.cfg.tactical.get_mut("Maneuver").unwrap().insert("UseDirections".into(),if r["on"]==true{"yes".into()}else{"no".into()});
        let mut state=coordination::tests::state(&mut w,r);
        let air=decode::<HashSet<Ptr>>(&r["air"]);
        for u in &mut state.objects{u.airborne=air.contains(&u.pointer_self);}
        let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);
        let mut ctx=contact::Awareness::default();
        ctx.owners=vec![1];ctx.excluded=decode(&r["excluded"]);
        let mut s=Squad{id:7,members:decode(&r["body"]),rear:decode(&r["rear"]),home:decode(&r["home"]),
            launched:decode(&r["launched"]),retreat:decode(&r["retreat"]),..Default::default()};
        s.state.task=Assignment::Direction;
        let gate=road::cell(decode(&r["front"]));
        s.gate=gate;s.state.front=Some(Front{gate,primary:0,sites:vec![],samples:vec![gate],line:vec![gate],arrival:12.});
        s.state.route.goals=decode::<Vec<(Ptr,Pos)>>(&r["goals"]).into_iter().collect();
        let team=decode::<Vec<Ptr>>(&r["body"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let foes=contact::armor(&v,&ctx,&s,&team);
        let ids=foes.iter().map(|u|u.pointer_self).collect::<Vec<_>>();
        let all=v.enemy.iter().copied().filter(|o|w.name(o)=="HTNK").collect::<Vec<_>>();
        let got=json!([ids,contact::intercepted(&v,&team,&foes),contact::intercepted(&v,&team,&all)]);
        let expected=json!([r["foes"],r["intercept"],r["all_intercept"]]);
        counts[0]+=1;counts[1]+=usize::from(!foes.is_empty());counts[2]+=usize::from(got[1]==true);
        for i in 0..3{
            if got[i]!=expected[i]{
                let key=format!("{} {i}",tag.split('-').next().unwrap());let n=issues.entry(key).or_default();
                if *n<2{eprintln!("screen {tag} {got} expected {expected}");}
                *n+=1;
            }
        }
    }
    eprintln!("screen prior {} checks, threats, live {counts:?} mismatch {issues:?}",tests.len());
    assert_eq!(counts[0],1820);assert!(issues.is_empty());
}

#[test]
fn front23_turn_contact_and_left_flank() {
    let Some((mut w,dir))=replay_setup()else{return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-turns.json.gz")).unwrap();
    let (r,cases):(Value,Vec<Value>)=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    coordination::tests::map(&mut w,false);
    let state=coordination::tests::state(&mut w,&r);
    let intel=Default::default();
    let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
    let v=View::build(&snap,&state.houses[0]);
    let fronts=decode::<Vec<Pos>>(&r["gates"]).into_iter().zip(decode::<Vec<Ptr>>(&r["targets"])).map(|(gate,primary)|{
        Front{gate,primary,sites:vec![primary],samples:vec![gate],line:vec![gate],arrival:12.}
    }).collect::<Vec<_>>();
    let mut planner=Director::default();
    planner.awareness.owners=vec![1];
    planner.env.prepare(&v,&[1]);planner.env.land.fronts=fronts.clone();
    let mut errors=BTreeMap::new();let mut moved=[0;2];
    let team=decode::<Vec<Ptr>>(&r["body"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
    for row in &cases{
        let french=row["french"]==true;
        let mut s=Squad{id:1,target:fronts[1].primary,gate:fronts[1].gate,members:decode(&r["body"]),launched:true,..Default::default()};
        s.state.task=Assignment::Direction;s.state.french=french;
        s.state.front=Some(fronts[1].clone());s.state.left=Some(fronts[2].gate);s.state.reason="original".into();
        s.state.turned=Some(800-decode::<u32>(&row["age"]));s.state.foes=decode(&row["foes"]);s.state.avoid=decode(&row["avoid"]);
        s.state.route.done.insert(team[0].pointer_self);
        planner.roster.squads=vec![s];planner.awareness.formations.insert(1,Default::default());
        for (n,phase)in decode::<Vec<(usize,String)>>(&row["booked"]){
            let mut b=Squad{id:2+n as u32,gate:fronts[n].gate,target:fronts[n].primary,retreat:phase=="retreating",launched:true,..Default::default()};
            b.state.task=Assignment::Direction;b.state.released=phase=="released";
            planner.roster.squads.push(b);
        }
        planner.options=decode::<Vec<(usize,Ptr,i64,i64)>>(&row["rows"]).into_iter().map(|(i,target,value,defense)|
            Objective{gate:fronts[i].gate,target,value,defense,guards:None,hover:i==0}).collect();
        let foes=decode::<Vec<Ptr>>(&row["enemy"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let changed=planner.turn(&v,0,&team,row["reason"].as_str().unwrap(),&foes,row["prior"]==5).unwrap();
        let s=&planner.roster.squads[0];let st=&s.state;
        let got=json!([changed,s.gate,s.target,st.left,st.reason,st.turned,st.foes,st.route.done,planner.awareness.formations.contains_key(&1),st.avoid]);
        if s.gate!=fronts[1].gate{moved[french as usize]+=1}
        for i in 0..10{
            let want=&row["result"][i];
            if !desolator::tests::equal(&got[i],want){
                let n=errors.entry((french,i)).or_insert(0);*n+=1;
                if *n<2{eprintln!("turn french {french} mask {} prior {} age {} field {i} {} vs {want}",row["mask"],row["prior"],row["age"],got[i]);}
            }
        }
    }
    eprintln!("front23 turn {} moved {moved:?} differences {errors:?}",cases.len());
    assert_eq!(cases.len(),2112);assert!(errors.is_empty());
}

#[test]
fn front23_urgent_turn_and_escape() {
    let Some((mut w,dir))=replay_setup()else{return};
    let p=std::fs::File::open(dir.parent().unwrap().join("front23-urgent.json.gz")).unwrap();
    let mut rows:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(p)).unwrap();
    rows.sort_by_key(|r|decode::<u32>(&r["extra"]));
    let mut counts=[0;5];let mut errors=BTreeMap::<String,usize>::new();
    let intel=Default::default();
    let mut prior=None;
    for r in &rows{
        let mode=decode::<i32>(&r["mode"]);let k=decode::<i32>(&r["setting"]);let map=decode::<i32>(&r["extra"]);
        if prior!=Some(map){
            let holes=decode::<HashSet<Pos>>(&r["holes"]);
            let q=NavalMapQuery{cells:(0..75).flat_map(|x|(0..60).map(move|y|(x,y))).map(|(x,y)|{
                let hole=holes.contains(&(x,y));
                NavalTerrainCell{x,y,land:y<45&&!hole,water:y>=45,land_edges:if hole{0}else{255},transport_edges:255,..Default::default()}
            }).collect(),..Default::default()};
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&q).unwrap();
            w.ground=ground::Ground::new(&q,&w.nav);w.seas=sea::Seas::new(&q);prior=Some(map);
        }
        w.cfg.tactical.get_mut("Maneuver").unwrap().insert("UseDirections".into(),if k==7{"no".into()}else{"yes".into()});
        let state=coordination::tests::state(&mut w,r);
        w.rad_frame=state.current_frame;
        w.radiation=decode::<Vec<(i32,i32,f64,i32,i32)>>(&r["zones"]).into_iter().map(|(x,y,radius,level,frames_left)|
            ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
        let snap=desolator::tests::fixture(&intel,&w,&state);
        let v=View::build(&snap,&state.houses[0]);
        let fronts=decode::<Vec<Pos>>(&r["gates"]).into_iter().zip(decode::<Vec<Ptr>>(&r["targets"])).map(|(gate,primary)|{
            Front{gate,primary,sites:vec![primary],samples:vec![gate],line:vec![gate],arrival:12.}
        }).collect::<Vec<_>>();
        let mut d=Director::default();d.awareness.owners=vec![1];
        d.env.land.fronts=fronts.clone();
        d.options=fronts.iter().enumerate().map(|(i,f)|Objective{gate:f.gate,target:f.primary,value:3000-i as i64*600,
            defense:if k==6{2800}else{500},guards:None,hover:false}).collect();
        let mut s=Squad{id:1,target:fronts[1].primary,gate:fronts[1].gate,members:decode(&r["body"]),launched:true,home:k==1,retreat:k==5,..Default::default()};
        s.state.task=Assignment::Direction;s.state.french=k==2;s.state.radiation=k==4;s.state.front=Some(fronts[1].clone());
        if k==3{s.rear=s.members.clone();}
        let units=s.members.iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        d.roster.squads.push(s);
        d.escorts.assign(&v,&units,&HashMap::new());
        let mut orders=Actions::new();
        d.first_escape(&v,&units,&mut orders).unwrap();
        let mut fail=|tag:&str,detail:String|{
            let n=errors.entry(tag.to_string()).or_default();*n+=1;
            if *n<3{eprintln!("urgent {mode} {k} {map} {tag} {detail}");}
        };
        let mut legs=d.flank.escapes.iter().collect::<Vec<_>>();legs.sort();
        let s=&d.roster.squads[0];
        let got=json!((s.gate,s.state.radiation,legs));
        if got!=r["expected"]{fail("turn",format!("{got} vs {}",r["expected"]));}
        counts[0]+=1;counts[1]+=usize::from(s.gate!=fronts[1].gate);
        for mask in r["clearance"].as_array().unwrap(){
            let mut actual=HashSet::new();
            march::exclusion(&v,&decode::<Vec<(Vector,f64)>>(&mask[1]),decode(&mask[0]),&mut actual);
            let need=decode::<HashSet<Pos>>(&mask[2]);
            if actual!=need{fail("clearance",format!("{} vs {} {:?}",actual.len(),need.len(),actual.symmetric_difference(&need).take(5).collect::<Vec<_>>()));}
            counts[2]+=1;counts[3]+=need.len();
        }
        if orders.len()!=r["orders"].as_array().unwrap().len(){fail("batch",format!("{} vs {}",orders.len(),r["orders"]));}
        for item in r["orders"].as_array().unwrap(){
            let p=decode::<Ptr>(&item[0]);
            let Some(a)=orders.get(&p)else{fail("missing",format!("{p}"));continue};
            let mut data=desolator::tests::record(a);let desc=precise_description(p,a);
            data.as_array_mut().unwrap().extend([desc[6].clone(),desc[9].clone(),desc[11].clone(),json!(a.limits.escape)]);
            if !desolator::tests::equal(&data,&item[1]){fail("order",format!("{p} {data} vs {}",item[1]));}
            counts[4]+=1;
        }
    }
    eprintln!("turn, rerouted, area rows, cells, orders {counts:?} differences {errors:?}");
    assert!(errors.is_empty());assert_eq!(counts[0],192);assert_eq!(counts[4],384);
}

#[test]
fn route24_masks_turns_and_cache(){
    let Some((mut w,dir))=replay_setup()else{return};
    let fp=std::fs::File::open(dir.parent().unwrap().join("resume24/route24.json.gz")).unwrap();
    let cases:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(fp)).unwrap();
    coordination::tests::map(&mut w,false);
    let mut checks=[0usize;4];let mut errors=BTreeMap::new();
    for row in cases{
        let r=&row["data"];
        let mut state=coordination::tests::state(&mut w,r);
        let mut planner=Director::default();planner.awareness.owners=vec![1];
        w.trees=decode(&row["trees"]);planner.env.land.inner=decode(&row["inner"]);
        let target=decode::<Ptr>(&r["post"]);let gate=decode::<Pos>(&row["gate"]);
        let front=Front{gate,primary:target,sites:vec![target],samples:vec![gate],line:vec![gate],arrival:decode(&row["arrival"])};
        let mut squad=Squad{id:1,gate,target,launched:true,members:decode(&r["body"]),..Default::default()};
        squad.state.front=Some(front);squad.state.radiation=decode(&row["turn"]);
        for (p,(id,b,radius,expire))in decode::<Vec<(Ptr,(u32,Pos,f64,u32))>>(&row["avoid"]){
            squad.state.avoid.push((p,id,b,radius,expire));
        }
        planner.options=vec![Objective{target,gate,value:3000,defense:0,guards:None,hover:false},
            Objective{target,gate:(57,29),value:1300,defense:decode(&row["defense"]),guards:decode(&row["center"]),hover:false}];
        planner.roster.squads.push(squad);
        let mut path=None;let mut mask=HashSet::new();
        for z in row["cycles"].as_array().unwrap(){
            state.current_frame=decode(&z[0]);planner.env.revision=decode(&z[1]);
            let route=&mut planner.roster.squads[0].state.route;
            route.stalled=decode(&z[2]);route.goals.insert(999,(23,42));
            let intel=Default::default();
            let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&state.houses[0]);
            let body=decode::<Vec<Ptr>>(&r["body"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
            let radio=decode::<Vec<(Vector,f64)>>(&z[3]);
            let ok=planner.route(&v,0,&body,&radio);
            let next=&planner.roster.squads[0].state;let found=&next.route;
            let fresh=z[5]==z[0];checks[(ok as usize)*2+fresh as usize]+=1;
            if fresh{path=decode::<Option<Vec<Pos>>>(&z[7]);mask=decode::<HashSet<Pos>>(&z[8]);}
            let avoid=next.avoid.iter().map(|&(p,id,b,r,until)|(p,(id,b,r,until))).collect::<Vec<_>>();
            let diff=[ok!=z[4].as_bool().unwrap(),found.since!=decode::<u32>(&z[5]),
                found.goals.contains_key(&999)==fresh,found.path!=path,found.forbidden!=mask,
                avoid!=decode::<Vec<(Ptr,(u32,Pos,f64,u32))>>(&z[6]),fresh&&found.stalled.is_some()];
            if diff.iter().any(|v|*v){
                let count=errors.entry(row["case"].as_str().unwrap().to_owned()).or_insert(0);*count+=1;
                if *count<=1{eprintln!("{} n={} f={} diff {diff:?}, mask diff {}, lengths {:?} vs {:?}",row["case"],body.len(),v.f,
                    found.forbidden.symmetric_difference(&mask).count(),found.path.as_ref().map(Vec::len),path.as_ref().map(Vec::len));}
            }
        }
    }
    eprintln!("route24 [no path cached, no path new, cached, new] {checks:?} errors {errors:?}");
    assert!(errors.is_empty());assert_eq!(checks,[30,60,180,360]);
}

#[test]
fn advance24_decisions_and_flanks(){
    let Some((mut w,dir))=replay_setup()else{return};
    let fp=std::fs::File::open(dir.parent().unwrap().join("resume24/advance24-d.json.gz")).unwrap();
    let rows:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(fp)).unwrap();
    coordination::tests::map(&mut w,false);
    let mut errors=BTreeMap::new();let mut counts=BTreeMap::new();let mut commands=0;
    for row in &rows{
        let r=&row["base"];let name=row["name"].as_str().unwrap();
        let state=coordination::tests::state(&mut w,r);
        w.rad_frame=state.current_frame;w.trees=decode(&row["trees"]);
        w.radiation=decode::<Vec<(i32,i32,f64,i32,i32)>>(&row["zones"]).into_iter().map(|(x,y,radius,level,frames_left)|
            ManeuverRadiationSite{x,y,radius,level,frames_left,..Default::default()}).collect();
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
        let mut v=View::build(&snap,&state.houses[0]);
        let team=decode::<Vec<Ptr>>(&r["body"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let fronts=decode::<Vec<Pos>>(&r["gates"]).into_iter().zip(decode::<Vec<Ptr>>(&r["sites"])).map(|(gate,primary)|
            Front{gate,primary,sites:vec![primary],samples:vec![gate],line:vec![gate],arrival:51.}).collect::<Vec<_>>();
        let mut d=Director::default();d.awareness.owners=vec![1];d.env.prepare(&v,&[1]);
        d.env.land.fronts=fronts.clone();d.env.land.inner.clear();d.closed=decode(&row["closed"]);
        d.options=decode::<Vec<(Ptr,i64)>>(&row["opts"]).into_iter().enumerate().map(|(j,(target,defense))|
            Objective{gate:fronts[j].gate,target,value:1400-j as i64*100,defense,guards:None,hover:false}).collect();
        let mut s=Squad{id:1,target:decode(&row["target"]),gate:fronts[0].gate,members:decode(&r["body"]),launched:true,..Default::default()};
        s.state.task=if row["task"]=="direction"{Assignment::Direction}else{Assignment::Field};
        s.state.front=Some(fronts[0].clone());s.state.radiation=decode(&row["turn"]);
        s.state.reason="original".into();s.state.turned=decode(&row["tf"]);d.roster.squads.push(s);
        if row["tower"]==true{
            v.f=if name=="tower-expire"{710}else{711};
            tower::remember_test_veto(&mut d,&v,&team);
            v.f=800;
        }
        if row["primed"]==true{
            assert!(d.route(&v,0,&team,&[]));
            let route=&mut d.roster.squads[0].state.route;route.stalled=decode(&row["stall"]);
            if name.starts_with("hold"){route.forbidden.extend((10..17).flat_map(|x|(17..27).map(move|y|(x,y))));}
        }
        let mut out=Actions::new();
        let status=d.advance(&v,0,&team,&mut out).unwrap();
        let handled=match status{Advance::Stage=>d.stage(&v,0,&team,&mut out),Advance::None=>false,_=>true};
        let s=&d.roster.squads[0];let a=&s.state;
        let acts=team.iter().filter_map(|u|out.get(&u.pointer_self).map(|x|(u.pointer_self,desolator::tests::record(x)))).collect::<Vec<_>>();
        let done=a.route.done.iter().copied().collect::<BTreeSet<_>>();
        let got=json!([format!("{status:?}"),handled,s.gate,s.target,a.reason,a.route.stalled,done,acts]);
        commands+=acts.len();*counts.entry((format!("{status:?}"),handled,a.reason.clone())).or_insert(0)+=1;
        for i in 0..8{
            if !desolator::tests::equal(&got[i],&row["want"][i]){
                let n=errors.entry((name,i)).or_insert(0);*n+=1;
                if *n==1{eprintln!("{name} team {} field {i} got {} vs {}",team.len(),got[i],row["want"][i]);}
            }
        }
    }
    eprintln!("advance24 {} comparisons {commands} commands, {counts:?}, differences {errors:?}",rows.len());
    assert_eq!(rows.len(),78);assert!(commands>100);assert!(errors.is_empty());
}

#[test]
fn economic_combat_commitment(){
    use crate::brain::{Nav,NavalTerrainCell,NavalMapQuery,units::{Troop,Groups},battle::forecast::reports};
    let Some((mut w,dir))=replay_setup()else{return};
    let root=dir.parent().unwrap();
    let data:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("resume24/part24b/data.json")).unwrap()).unwrap();
    let mut prev=None;
    let mut last=None;let mut estimator=reports::Estimator::default();
    let mut answers=vec![];let mut errors=vec![];
    let n=|v:&Value|v.as_i64().unwrap()as i32;
    let id=|v:&Value|v.as_u64().unwrap()as u32;
    let intel=crate::special::Intel::default();
    for (i,r)in data.iter().enumerate(){
        if prev!=Some(&r["test"]){estimator=reports::Estimator::default();prev=Some(&r["test"]);}
        if last!=Some(&r["changes"]){
            let mut grid=NavalMapQuery{width:75,height:60,..Default::default()};
            grid.cells=(0..75).flat_map(|x|(0..60).map(move|y|NavalTerrainCell{x,y,land:y<45,water:y>=45,land_edges:255,transport_edges:255,..Default::default()})).collect();
            for x in r["changes"].as_array().unwrap(){
                let c=&mut grid.cells[(60*n(&x[0])+n(&x[1]))as usize];
                c.level=n(&x[2]);c.land_edges=id(&x[3]);c.transport_edges=id(&x[4]);
            }
            w.nav=Nav::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&grid).unwrap();
            w.ground=crate::brain::ground::Ground::new(&grid,&w.nav);
            w.seas=crate::brain::sea::Seas::new(&grid);
            last=Some(&r["changes"]);
        }
        let mut s=GameState{current_frame:id(&r["f"]),economy_session_id:1,..Default::default()};
        for a in r["h"].as_array().unwrap(){
            s.houses.push(House{self_:id(&a[0]),array_index:n(&a[1]),allies_mask:id(&a[2]),defeated:a[3]==true,
                faction:a[4].as_str().unwrap().to_owned(),type_array_index:6,..Default::default()});
        }
        for u in r["us"].as_array().unwrap(){
            let key=w.ids[u[1].as_str().unwrap()];
            assert_eq!((w.types[&key].strength,w.types[&key].cost),(n(&u[7]),n(&u[8])));
            s.objects.push(Object{pointer_self:id(&u[0]),unique_id:id(&u[0]),object_type:n(&u[2]),pointer_house:id(&u[3]),
                pointer_technotypeclass:key,coordinates:Some(crate::brain::ground::xy((n(&u[4]),n(&u[5])))),health:n(&u[6]),
                current_mission:n(&u[9]),deployed:u[10]==true,movement_domain:n(&u[11]),airborne:u[12]==true,
                on_bridge:u[13]==true,opportunity_fire:u[14]==true,target_object:id(&u[15]),in_limbo:u[16]==true,
                on_map:u[17]==true,transporter:id(&u[18]),recognition_telemetry_version:id(&u[19]),cloak_state:id(&u[20]),
                detected_houses:id(&u[21]),is_harvester:u[22]==true,combat_telemetry_version:1,maneuver_telemetry_version:1,
                firepower_multiplier:1.,armor_multiplier:1.,..Default::default()});
        }
        let mut snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let mut groups=Groups{frame:Some(s.current_frame),terrain:s.current_frame,..Default::default()};
        for t in r["g"].as_array().unwrap(){
            let g=Troop{id:id(&t[0]),owner:id(&t[1]),domain:n(&t[2]),members:from_value(t[3].clone()).unwrap()};
            for &k in &g.members{groups.index.insert(k,groups.list.len());}groups.list.push(g);
        }
        snap.troops=groups;
        let v=View::build(&snap,&s.houses[0]);
        let args=&r["inputs"];
        let unit=|key:&Value|snap.index[&id(key)];
        let list=|col:usize|args[col].as_array().unwrap().iter().map(unit).collect::<Vec<_>>();
        let mode=r["mode"].as_str().unwrap();
        let out=match mode{
            "prediction_participant"=>{
                let u=unit(&args[0]);
                if r["extra"].is_boolean(){
                    let t=snap.index[&u.target_object];
                    assert_eq!(reports::economic_shot(&w,u,t),r["extra"],"estimate range {i}");
                    assert_eq!(w.in_range(u,t),r["extra"],"direct range {i}");
                }
                json!(snap.participant(u))
            }
            "best_target"=>json!(contact::best(&v,unit(&args[0]),&list(1),"",f64::INFINITY,true,false,None).map(|t|t.pointer_self)),
            "profile"=>json!(w.profile(unit(&args[0])).unwrap().weapons.iter().map(|x|x.name.as_str()).collect::<Vec<_>>()),
            "assess"=>estimator.assess(&snap,1).value()["pairs"].clone(),
            "nearby_armies"=>{
                let mut visible=v.enemy.iter().map(|u|u.pointer_self).collect::<Vec<_>>();visible.sort();
                assert_eq!(json!(visible),r["extra"],"visibility {i}");
                let ab=contact::nearby(&v,&contact::Reserve::new(&v),&Default::default(),&list(0),&list(1),12.,
                    &Default::default(),0,&HashSet::new(),&HashSet::new());
                json!(ab.map(|team|team.iter().map(|u|u.pointer_self).collect::<Vec<_>>()))
            }
            "predict"=>{
                let mut sides=[list(0),list(1)];
                let ctx=contact::Awareness::default();
                let prediction=contact::predict(&v,&ctx,&sides,false,None,&Default::default()).unwrap().unwrap();
                contact::participants(&v,&mut sides,&ctx);
                let detailed=reports::economic_report(&snap,[&sides[0],&sides[1]]);
                assert_eq!(detailed["status"],prediction.status,"direct {i}");
                for (j,score)in [prediction.lo,prediction.hi].into_iter().enumerate(){
                    assert_eq!(detailed["score"][j],format!("{score:.4}").parse::<f64>().unwrap());
                }
                detailed
            }
            _=>panic!(),
        };
        if out!=r["out"]{
            eprintln!("participation {i} {mode} got {out} vs {}",r["out"]);errors.push(i);
        }
        answers.push(out);
    }
    if let Some(path)=std::env::var_os("NX_PARTICIPATION_RESULTS"){
        std::fs::write(path,serde_json::to_vec(&answers).unwrap()).unwrap();
    }
    eprintln!("participation {} checks, differing {errors:?}",answers.len());
    assert_eq!(answers.len(),81);assert!(errors.is_empty());
}

#[test]
fn allied25_repair_decision_replay(){
    use std::io::{Read,BufRead,BufReader};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let base=std::path::PathBuf::from(root);
    let data:Value=serde_json::from_slice(&std::fs::read(base.join("resume25/ally-repair1.json")).unwrap()).unwrap();
    // The first capture located the four suspect inputs. Its empty type map
    // reduced both copies of the Allied Battle Lab to a one-cell obstacle.
    let registered:Value=serde_json::from_slice(&std::fs::read(base.join("resume25/ally-repair2.json")).unwrap()).unwrap();
    assert_eq!(registered["tag"],data["tag"]);
    let sequential:Value=serde_json::from_slice(&std::fs::read(base.join("resume25/ally-repair3.json")).unwrap()).unwrap();
    assert_eq!(sequential["tag"],data["tag"]);
    let dir=base.join("rooms").join(data["tag"].as_str().unwrap());
    let load=|k:&str|std::fs::read(dir.join(k)).unwrap();
    let types=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&types,&map).unwrap();
    w.init_terrain(&MapData::decode(&*load("terrain.pb")).unwrap());
    let specs=load("nx_building_specs.txt");
    let pid=std::str::from_utf8(specs.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&dir,pid,&types);
    let hazard=load("hazards.bin");let mut bytes=hazard.as_slice();
    let header=|b:&[u8]|u32::from_le_bytes(b[..4].try_into().unwrap());
    let mut fp=BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let lines=|name|BufReader::new(std::fs::File::open(dir.join(name)).unwrap()).lines();
    let absent=lines("groups.jsonl").map(|line|{let row:Value=serde_json::from_str(&line.unwrap()).unwrap();
        (decode::<u32>(&row["f"]),decode::<Vec<Ptr>>(&row["unavailable"]))}).collect::<BTreeMap<_,_>>();
    let mut locked=HashMap::new();
    for line in lines("commands.jsonl"){
        let line=line.unwrap();if !line.contains("repair IFV:escort"){continue}
        let r:Value=serde_json::from_str(&line).unwrap();
        if r[3]["actions"].is_array(){locked.insert((decode::<u32>(&r[0]),decode::<i32>(&r[1])),decode::<HashSet<Ptr>>(&r[3]["locked"]));}
    }
    let mut out=vec![];
    for row in data["errors"].as_array().unwrap(){
        let f=decode::<u32>(&row[0]);let house=decode::<i32>(&row[1]);let uid=decode::<u32>(&row[2]);
        let checked=registered["rows"].as_array().unwrap().iter().find(|q|q[0]==f&&q[1]==house&&q[2]==uid).unwrap();
        assert_eq!(&row.as_array().unwrap()[..7],&checked.as_array().unwrap()[..7]);
        while !bytes.is_empty()&&header(bytes)<=f{
            let n=header(&bytes[8..]) as usize;
            w.radiation(header(bytes),ManeuverQuery::decode(&bytes[12..12+n]).unwrap(),header(&bytes[4..])!=0);
            bytes=&bytes[12+n..];
        }
        let s=loop{
            let mut head=[0;4];fp.read_exact(&mut head).unwrap();
            let mut bytes=vec![0;header(&head)as usize];fp.read_exact(&mut bytes).unwrap();
            let s=GameState::decode(bytes.as_slice()).unwrap();assert!(s.current_frame<=f);
            if s.current_frame==f{break s}
        };
        w.refresh_fields(&s);
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.troops.frame=Some(f);snap.troops.unavailable=absent[&f].clone();
        let filtered=snap.combat_objects();let focused=filtered.as_ref().map(|s|snap.combat_snapshot(s));
        let scene=focused.as_ref().unwrap_or(&snap);
        let h=scene.s.houses.iter().find(|h|h.array_index==house).unwrap();let v=View::build(scene,h);
        let mut ctx=Director::default();ctx.awareness.owners=vec![h.self_];
        let avail=v.own.iter().copied().filter(|o|!locked[&(f,house)].contains(&o.pointer_self)&&!o.immobilized&&
            !super::super::super::fire::lifted(o)&&!o.is_harvester&&!yes(w.catalog.get(w.name(o),"Spawned"))).collect::<Vec<_>>();
        let u=avail.iter().copied().find(|o|o.unique_id==uid).unwrap();let ptr=u.pointer_self;
        let mut orders=Actions::new();ctx.allied_orders(&v,&avail,&mut orders);
        let goal=orders[&ptr].goal();let end=orders[&ptr].end(&v,u,&[h.self_]);
        let at=raw(u);let exposure=Exposure::new(&v,u);
        let n=d(end,at);
        let max=(n.max(4.)*number_setting(&v,"DetourRatio",2.)).min(n+number_setting(&v,"DetourExtra",40.));
        let path=march::vector_detour(&v,u,end,0.,&HashSet::new(),&[],None,12000,max,|a,b|exposure.segment(a,b));
        let detail=path.map(|p|p.into_iter().map(|q|(q,exposure.segment(at,q),march::direct_to(&v,u,withdraw::vector(q),None))).collect::<Vec<_>>());
        let mut edges=BTreeMap::new();
        let kind=march::domain(&v,u);
        let origin=point(u);
        let mut todo=vec![origin];
        let cost=circles::Cost::new(&v,u,&[],&ctx.protection);
        let circle=cost.route(&v,u,end,None,false,false,false,&ctx.protection.reserved);
        let leg=circle.as_ref().and_then(|path|cost.leg(&v,u,path,f64::INFINITY,|_|true));
        while let Some(p)=todo.pop(){
            let key=format!("{},{}",p.0,p.1);
            if edges.contains_key(&key)||origin.0.abs_diff(p.0)>6||origin.1.abs_diff(p.1)>6{continue}
            let mut cells=vec![];
            for &(j,c)in march::neighbors(&w,w.nav.idx[&p] as usize,kind,false){
                let q=w.nav.cells[j];
                let open=!v.snap.footprint().contains(&q);
                let ok=exposure.segment(if p==origin{at}else{mid(p)},mid(q));
                cells.push((q,c,open,ok));todo.push(q);
            }
            edges.insert(key,cells);
        }
        ctx.towers(&v,false,&mut orders).unwrap();
        let tower=orders[&ptr].goal();
        ctx.radiation(&v,&avail,false,&mut orders);
        let final_goal=orders[&ptr].goal();
        let mut with_history=Director::default();
        with_history.awareness.owners=vec![h.self_];
        let mut history=vec![];
        for denial in sequential["feedback"].as_array().unwrap(){
            let frame=decode::<u32>(&denial[0]);
            if denial[1]!=house||denial[2]!=uid||frame>=f||f-frame>=180{continue}
            let q=decode::<(f64,f64)>(&denial[3]);
            with_history.protection.reject_circle(frame,u,q);
            history.push((frame,q));
        }
        let mut retry=Actions::new();
        with_history.allied_orders(&v,&avail,&mut retry);
        with_history.protect_orders(&v,&avail,false,&mut retry).unwrap();
        let revised=retry[&ptr].goal();
        let played=sequential["rows"].as_array().unwrap().iter().find(|q|q[0]==f&&q[1]==house&&q[2]==uid).unwrap();
        let trace=json!({"f":f,"raw":goal,"end":end,"direct":march::direct_to(&v,u,end,None),"clear":exposure.clear(end),
            "safe":exposure.to_point(at,end),"path":detail,"tower":tower,"final":final_goal,"expected":checked[7][1],"original_run":row[5][1],
            "expected_raw":checked[6][1],
            "feedback":history,"revised":revised,"expected_history":played[7][1],
            "edges":edges,"circle":circle,"leg":leg,"origin":origin});
        eprintln!("{f} raw {goal:?} tower {tower:?} end {end:?} last {final_goal:?} want {} live {}",checked[7][1],row[5][1]);
        out.push(trace);
    }
    if let Some(path)=std::env::var_os("NX_REPAIR25_RESULTS"){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&out).unwrap();
    }
    assert_eq!(out.len(),4);
    for r in out{
        assert_eq!(decode::<(f64,f64)>(&r["raw"]),decode::<(f64,f64)>(&r["expected_raw"]),"frame {}",r["f"]);
        assert_eq!(decode::<(f64,f64)>(&r["final"]),decode::<(f64,f64)>(&r["expected"]),"frame {}",r["f"]);
        assert_eq!(decode::<(f64,f64)>(&r["revised"]),decode::<(f64,f64)>(&r["expected_history"]),"frame {}",r["f"]);
        assert_eq!(decode::<(f64,f64)>(&r["revised"]),decode::<(f64,f64)>(&r["original_run"]),"frame {}",r["f"]);
    }
}

#[test]
fn guard25_reassess_before_publication(){
    use std::io::Write;
    let Some((mut w,_))=replay_setup()else{return};
    let root=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("resume25");
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(root.join("ggates1.json")).unwrap()).unwrap();
    let mut rows=vec![];let mut errors=vec![];
    let mut prev=None;
    for (i,r) in cases.iter().enumerate(){
        let hole=r["hole"]==true;
        if prev!=Some(hole){coordination::tests::terrain(&mut w,false,hole);prev=Some(hole);}
        let state=coordination::tests::state(&mut w,r);
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,&state,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);
        let fronts=decode::<Vec<Pos>>(&r["gates"]).into_iter().zip(decode::<Vec<Ptr>>(&r["targets"])).map(|(gate,primary)|{
            Front{gate,primary,sites:vec![primary],samples:vec![gate],line:vec![gate],arrival:12.}
        }).collect::<Vec<_>>();
        let team=decode::<Vec<Ptr>>(&r["body"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let foes=decode::<Vec<Ptr>>(&r["enemy"]).iter().map(|p|snap.index[p]).collect::<Vec<_>>();
        let old=decode::<Vec<(usize,Ptr,i64,i64)>>(&r["old"]);
        for (j,q) in r["trials"].as_array().unwrap().iter().enumerate(){
            let mut plan=Director::default();
            plan.awareness.owners=vec![1];
            let hover=q["hover"]==true;
            plan.env.land.fronts=fronts[..if hover{2}else{3}].to_vec();
            if hover{plan.env.hover=Some(Default::default());plan.env.hover.as_mut().unwrap().fronts.push(fronts[2].clone());}
            plan.options_at=Some((30,hover));
            plan.options=old.iter().map(|&(n,target,value,defense)|Objective{
                gate:fronts[n].gate,target,value,defense,guards:None,hover:hover&&n==2
            }).collect();
            let mut s=Squad{id:1,target:fronts[1].primary,gate:fronts[1].gate,members:decode(&r["body"]),launched:true,..Default::default()};
            s.state.task=Assignment::Direction;s.state.front=Some(fronts[1].clone());s.state.reason="original".into();
            s.state.route.done.insert(team[0].pointer_self);
            plan.roster.squads=vec![s];plan.awareness.formations.insert(1,Default::default());
            if q["booked"]==true{
                let mut b=Squad{id:2,gate:fronts[2].gate,target:fronts[2].primary,launched:true,..Default::default()};
                b.state.task=Assignment::Direction;plan.roster.squads.push(b);
            }
            let changed=plan.turn(&v,0,&team,"contact",&foes,q["urgent"]==true).unwrap();
            let s=&plan.roster.squads[0];let st=&s.state;
            let got=json!([changed,s.gate,s.target,st.left,st.reason,st.turned,st.foes,st.route.done,plan.awareness.formations.contains_key(&1),st.avoid]);
            let raw=if hover{plan.env.water_scores(&v)}else{plan.env.scores(&v,&fronts,number_setting(&v,"BaseRadius",6.))};
            let scored=json!(raw.iter().map(|o|(o.gate,o.target,o.value,o.defense)).collect::<Vec<_>>());
            if scored!=r["current"]{errors.push((i,j,10));}
            for k in 0..10{if !desolator::tests::equal(&got[k],&q["result"][k]){errors.push((i,j,k));}}
            assert!(plan.options.iter().zip(&old).all(|(a,b)|(a.gate,a.target,a.value,a.defense)==(fronts[b.0].gate,b.1,b.2,b.3)));
            rows.push(json!({"world":i,"trial":j,"result":got,"current":scored}));
        }
    }
    if let Some(path)=std::env::var_os("NX_GGATES25_RESULTS"){
        std::fs::File::create_new(path).unwrap().write_all(json!({"rows":rows,"errors":errors}).to_string().as_bytes()).unwrap();
    }
    assert_eq!(rows.len(),160);assert!(errors.is_empty(),"{errors:?}");
}

#[test]
fn readiness26_tanks_and_unopposed(){
    check_readiness26(true);
}
#[test]
fn current_tank_readiness(){
    check_readiness26(false);
}
fn check_readiness26(recorded:bool){
    use crate::brain::{clearance::Exits,profiles::Catalog,units::{Groups,Troop}};
    let Some((mut world,_))=replay_setup()else{return};
    if recorded{crate::brain::directions::tests::recorded_maneuver(&mut world);}
    let path=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("readiness26_inputs_b.json");
    let input:Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    fixtures::map(&mut world,false);
    let normal=world.catalog.clone();
    let table=world.cfg.tactical.entry("Arabs".into()).or_default();
    table.insert("HTNK".into(),"T1TANK,5".into());
    table.insert("APOC".into(),"T1TANK,3".into());
    world.cfg.tactical.entry("Maneuver".into()).or_default().insert("TankPressureDistance".into(),"1".into());
    let mut observed=vec![];let mut bad=vec![];let mut checks=0;
    for n in 52..=68{
        let request=&input[n.to_string()];
        checks+=request["assertions"].as_array().unwrap().len();
        let mut director=Director::default();
        for (j,c) in request["cases"].as_array().unwrap().iter().enumerate(){
            world.catalog=normal.clone();
            if n>=66{
                let key=if n==67{["primary","eLiTeSeCoNdArY","wEaPoN2","eLiTeWeApOn3"][j]}else{"Primary"};
                let mut source=vec![(String::from(if n==68{"HTK"}else{"NACNST"}),key.to_string(),"UnknownGroundGun".to_string())];
                if n==68&&j==1{
                    for (k,val) in [("Damage","50"),("Projectile","UnknownProjectile"),("Warhead","UnknownWarhead")]{
                        source.push(("UnknownGroundGun".into(),k.into(),val.into()));
                    }
                }
                world.catalog=std::sync::Arc::new(Catalog::estimate_fixture(&game,source,normal.settings.max_frames));
            }
            if j==0||!matches!(n,53|61){director=Director::default();}
            let r=c;
            if n==65{world.rad_frame=30;world.radiation=vec![ManeuverRadiationSite{x:7808,y:5248,radius:3.,level:500,frames_left:200,..Default::default()}];}
            else{world.radiation.clear();}
            let state=fixtures::state(&mut world,&r);
            let intel=crate::special::Intel::default();
            let mut snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
            let mut groups=Groups::default();groups.frame=Some(state.current_frame);
            for g in c["groups"].as_array().unwrap(){
                let members:Vec<Ptr>=decode(&g[3]);
                for p in &members{groups.index.insert(*p,groups.list.len());}
                groups.list.push(Troop{id:decode(&g[0]),owner:decode(&g[1]),domain:decode(&g[2]),members});
            }
            snap.troops=groups;
            let v=View::build(&snap,&state.houses[0]);
            let prior=&c["squads"][0];
            let ids:BTreeSet<Ptr>=decode(&prior["members"]);
            let tanks=ids.iter().map(|p|snap.index[p]).collect::<Vec<_>>();
            if j==0||!matches!(n,53|61){
                director.begin(&v,&tanks);director.roster.next=2;
                let mut unit=Squad{id:1,target:101,members:ids.clone(),rear:decode(&prior["reinforce"]),launched:prior["phase"]=="marching",..Default::default()};
                unit.state.task=if prior["task"]=="pressure"{Assignment::Pressure}else{Assignment::Near};
                if n==57{unit.state.battle=Some(contact::Encounter::prior(vec![(117,1117)],true,Some(1),30,true,30));}
                if n==60{
                    let mut g=contact::Gathering{ready:true,tank_body:true,until:120,..Default::default()};
                    g.keys.insert((101,1101));
                    for o in &tanks{g.body.insert((o.pointer_self,o.unique_id));}
                    for o in &tanks[4..]{g.support.insert((o.pointer_self,o.unique_id));}
                    unit.state.layout.readiness26_support(&tanks[4..]);
                    director.awareness.formations.insert(1,g);
                }
                director.roster.squads.push(unit);
            }
            let mut actions=Actions::new();
            let mut core=vec![];
            let mut handled=false;
            if (56..=58).contains(&n){
                director.awareness.owners=vec![1];
                let busy:HashSet<Ptr>=decode(&c["busy"]);
                director.awareness.excluded=busy.clone();
                match n{
                    56=>handled=director.pressure_contact(&v,0,&tanks,&mut actions).unwrap(),
                    57=>director.pressure_home(&v,0,"base advantage missing",&mut actions),
                    _=>{core=director.members(&v,0,&busy,&mut actions).iter().map(|o|o.pointer_self).collect();}
                }
            }else{
                let goals=HashMap::from([((1,"HTK".to_string()),2)]);
                let results=match director.plan(&v,&[1],&HashSet::new(),&goals,&Exits::default(),&[]){Ok(z)=>z,Err(e)=>{observed.push(json!({"index":n,"case":j,"ok":false,"error":e.to_string()}));bad.push((n,j));continue}};
                for batch in results.early{actions.extend(batch);}
                actions.extend(results.orders);
            }
            let current=director.roster.squads.iter().find(|u|u.id==1);
            let enc=current.and_then(|s|s.state.battle.as_ref());
            let form=director.awareness.formations.contains_key(&1);
            let present=current.is_some_and(|s|s.target==101&&s.members==ids);
            let rows:Vec<_>=tanks.iter().map(|o|actions.get(&o.pointer_self)).collect();
            let every=|f:fn(&Action)->bool|rows.iter().all(|a|a.is_some_and(f));
            let avoid=|a:&Action|a.reason=="T1TANK:avoid untargetable contact";
            let firing=||actions.values().any(|a|a.safety||a.reason.contains("formation"));
            let advances=||every(|a|matches!(a.step,Step::Move{..}|Step::Attack)&&a.target==101&&!a.reason.contains("formation"));
            let grade=enc.map(|e|e.label());
            let positive=matches!(grade,Some("小优"|"明显优势"));
            // At a favorable contact the old oracle calls a formation order
            // "firing". With the new rules check the actual order per tank.
            let push=|target:Ptr,shot:bool|positive&&!form&&present&&rows.iter().enumerate().all(|(i,a)|a.is_some_and(|a|{
                a.target==target&&!a.safety&&!a.reason.contains("formation")&&
                    if shot&&i==0{matches!(a.step,Step::Attack)&&v.in_range(tanks[i],snap.index[&target])}
                    else{matches!(a.step,Step::Move{..})&&a.goal().is_some()}
            }));
            let good=match (n,j){
                (62,_) if !recorded=>push(101,false),
                (63,_) if !recorded=>push(114,false)&&tanks.iter().any(|u|!v.eligible(snap.index[&114],u).is_empty()),
                (66|67,_) if !recorded=>push(101,true)&&world.profile(snap.index[&101]).is_some_and(|p|p.weapons.is_empty()),
                (68,0) if !recorded=>push(114,true)&&enc.is_some_and(|e|e.targets.get(&114)==Some(&1114))&&
                    world.profile(snap.index[&114]).is_some_and(|p|!p.weapons.is_empty()&&p.weapons.iter().all(|a|a.aa&&!a.ag))&&
                    tanks.iter().all(|u|v.eligible(snap.index[&114],u).is_empty()),
                (52,_)=>positive&&present&&!form&&tanks.iter().all(|u|actions.get(&u.pointer_self).is_some_and(|a|
                    a.safety&&avoid(a)&&matches!(a.step,Step::Move{goal,..}if gap(goal,raw(snap.index[&117]))>gap(raw(u),raw(snap.index[&117]))))),
                (53,0)=>present,
                (53,_)=>present&&every(|a|a.reason!="T1TANK:avoid untargetable contact")&&rows.iter().flatten().any(|a|!a.safety&&matches!(a.step,Step::Move{..}|Step::Attack)),
                (54|55,_)=>every(|a|a.reason!="T1TANK:avoid untargetable contact")&&rows.iter().flatten().any(|a|a.target==if n==54{117}else{118}),
                (56,_)=>handled&&positive&&present&&every(avoid)&&current.is_some_and(|s|!s.state.released&&!s.state.pressure.returning),
                (57,_)=>present&&current.is_some_and(|s|s.launched&&!s.state.released&&!s.state.pressure.returning)&&enc.is_some_and(|e|e.targets.get(&117)==Some(&1117)&&e.fight&&e.label()=="小优"),
                (58,_)=>json!(core)==c["core"]&&current.is_some_and(|s|s.rear==decode(&prior["reinforce"])&&s.rear.iter().all(|p|actions.get(p).is_some_and(|a|a.reason=="reinforce squad"))),
                (59,_)=>advances()&&!form&&!contact::cohesive(&v,&tanks,true)&&rows[0].is_some_and(|a|matches!(a.step,Step::Attack)),
                (60,_)=>advances()&&!form,
                (61,0)|(64,_)=>advances(),
                (61,_)=>firing()&&director.roster.squads.iter().any(|s|s.state.battle.as_ref().is_some_and(|e|e.targets.contains_key(&114))),
                (62,_)=>firing(),
                (63,_)=>firing()&&tanks.iter().any(|u|!v.eligible(snap.index[&114],u).is_empty()),
                (65,_)=>every(|a|a.target==101&&!a.reason.contains("formation"))&&rows.iter().flatten().any(|a|a.limits.rerouted),
                (66|67,_)=>firing()&&world.profile(snap.index[&101]).is_some_and(|p|p.weapons.is_empty()),
                (68,_)=>firing()&&present&&json!(grade)==c["after"][0]["encounter"][0]&&json!(form)==c["formation"]&&
                    current.is_some_and(|s|s.retreat==(c["after"][0]["phase"]=="retreating"))&&
                    enc.is_some_and(|e|e.targets.get(&114)==Some(&1114)&&(j==0||e.score==Some([0.,0.])))&&
                    world.profile(snap.index[&114]).is_some_and(|p|!p.weapons.is_empty()&&p.weapons.iter().all(|a|a.aa&&!a.ag))&&tanks.iter().all(|u|v.eligible(snap.index[&114],u).is_empty()),
                _=>unreachable!()
            };
            let matched=json!(form)==c["formation"]&&actions.len()==c["actions"].as_array().unwrap().len()&&c["actions"].as_array().unwrap().iter().all(|row|{
                        let p:Ptr=decode(&row[0]);
                        actions.get(&p).is_some_and(|a|{
                            let d=precise_description(p,a);
                            d[1]==row[1]&&a.target==row[2].as_u64().unwrap()as u32&&a.reason==row[3]&&
                                a.safety==row[4].as_bool().unwrap()&&a.limits.rerouted==row[6].as_bool().unwrap()&&
                                (row[5].is_null()||same_order(&d[3],&row[5]))
                        })
                    });
            // Check every combat constraint in both modes. Only the historical
            // run should also reproduce the original coordinates and labels.
            let good=good&&(!recorded||matched);
            if !good{bad.push((n,j));}
            observed.push(json!({"index":n,"case":j,"ok":good,"enc":grade,"form":form,"present":present,"core":core,
                "actions":actions.iter().map(|(&p,a)|json!([precise_description(p,a),a.limits.rerouted])).collect::<Vec<_>>() }));
        }
    }
    if let Some(file)=std::env::var_os(if recorded{"NX_READY26_RESULTS"}else{"NX_CURRENT_READY_RESULTS"}){
        serde_json::to_writer(std::fs::File::create_new(file).unwrap(),&observed).unwrap();
    }
    eprintln!("readiness26 {} checks {checks} gaps {bad:?}",observed.len());
    assert_eq!((observed.len(),checks),(23,115));
    assert!(bad.is_empty());
}


#[test]
fn retry_allocation_when_the_crossing_reopens(){
    use crate::brain::{clearance::Exits,units::Troop};
    let Some((mut w,_))=replay_setup()else{return};
    w.cfg.tactical.entry("Arabs".into()).or_default().insert("HTNK".into(),"T1TANK,5".into());
    w.cfg.tactical.entry("Maneuver".into()).or_default().insert("TankPressureDistance".into(),"1".into());
    let intel=crate::special::Intel::default();
    for open in [false,true]{
        fixtures::terrain_barrier(&mut w,false,Some(25));
        let mut ctx=Director::default();
        for f in [270,299,300,359,360]{
            if f==300&&open{fixtures::map(&mut w,false);}
            let mut row=json!({"frame":f,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],"units":[
                [100,1100,1,"NACNST",1,896,5248,1000,3000,5,0,false,false],
                [101,1101,2,"NACNST",1,17536,5248,1000,3000,5,0,false,false]
            ]});
            for i in 0..5{
                row["units"].as_array_mut().unwrap().push(json!([102+i,1102+i,1,"HTNK",1,3968+i*256/10,5248,400,900,5,0,false,false]));
            }
            let state=fixtures::state(&mut w,&row);
            let mut snap=Snap::new(&intel,&w,&state,&[],[!0;4],0,vec![]);
            snap.troops.frame=Some(f);
            let members:Vec<_>=(102..107).collect();
            for p in &members{snap.troops.index.insert(*p,0);}
            snap.troops.list.push(Troop{id:102,owner:1,domain:1,members});
            let v=View::build(&snap,&state.houses[0]);
            let plan=ctx.plan(&v,&[1],&HashSet::new(),&HashMap::new(),&Exits::default(),&[]).unwrap();
            if open&&f>=300{
                assert_eq!(ctx.attempt,300);
                assert_eq!(ctx.roster.squads.len(),1);
                let team=&ctx.roster.squads[0];
                assert!(team.launched&&team.rear.is_empty());
                assert_eq!(team.members,(102..107).collect());
                assert!((102..107).all(|p|plan.orders.get(&p).is_some_and(|a|a.reason.contains("advance"))));
            }else{
                assert!(ctx.roster.squads.is_empty());
                assert_eq!(ctx.attempt,if f<360{270}else{360});
            }
        }
    }
}

#[test]
fn desolator_motion_uses_last_completed_plan_for_all_batches(){
    let Some((mut w,_))=replay_setup()else{return};
    coordination::tests::map(&mut w,false);
    w.cfg.tactical.get_mut("Maneuver").unwrap().insert("TankPressureDistance".into(),"1".into());
    w.cfg.tactical.entry("Arabs".into()).or_default().insert("HTNK".into(),"T1TANK,5".into());
    let intel=crate::special::Intel::default();
    for (gap,changed,session,project) in [
        (false,false,1,true),(true,false,1,false),(true,true,1,false),
        (false,true,1,true),(false,false,2,false)
    ]{
        let mut planner=Director::default();
        w.contacts.clear();
        for frame in [700,715,729,730]{
            if frame==715&&!gap{continue}
            let mut row=json!({"frame":frame,"houses":[[1,1,false,0],[2,2,false,0],[3,3,false,2]],"units":[
                [100,1100,1,"HTNK",1,4480,5248,400,900,5,0,false,false],
                [101,1101,2,"DESO",1,8320,5248,150,600,5,0,false,false]]});
            if frame==715{row["units"].as_array_mut().unwrap().pop();}
            if frame>=729{
                row["units"][1][5]=json!(7808);
                if changed{row["units"][1][1]=json!(2201);}
            }
            let mut s=coordination::tests::state(&mut w,&row);
            if frame>=729{s.economy_session_id=session;}
            s.objects[0].opportunity_fire=true;
            if frame==729{w.contacts(&s);continue}
            {
                let snap=desolator::tests::fixture(&intel,&w,&s);
                let view=View::build(&snap,&s.houses[0]);
                let mut cmd=planner.start(&view,&[1],&Default::default(),&Default::default(),&Default::default(),&[]).unwrap();
                let escape=frame==730&&project;
                if escape{
                    assert!(planner.waiting());
                    assert!(cmd.orders[&100].limits.escape);
                    assert_eq!(cmd.orders[&100].goal(),Some((3968.,5248.)));
                }
                while planner.waiting(){
                    let v=View::build(&snap,&s.houses[0]);
                    cmd=planner.resume(&v).unwrap();
                }
                assert_eq!(cmd.orders[&100].limits.escape,escape);
                let v=View::build(&snap,&s.houses[0]);
                planner.share_contacts(&v);
                let threats=Exposure::new(&v,snap.index[&100]).radiation;
                assert_eq!(threats.len(),if frame==715{0}else if escape{2}else{1});
                if escape{assert_eq!(threats[1],((7040.,5248.),10.75));}
            }
            w.contacts(&s);
        }
    }
}
