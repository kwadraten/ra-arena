//! Normal construction has its own draw. A missing prerequisite changes
//! what gets ordered, not how much the target building scores.
use super::*;

// Match the 53-bit draw used by random.choices. Each house owns a stream
// for the whole game. Task and battle draws stay on their own streams.
#[derive(Clone,Debug,Default,Eq,PartialEq)]
pub(in crate::brain) struct BuildingDraw {
    seed:u64,
    stream:Option<Box<task_draw::Draw>>,
}
impl BuildingDraw {
    pub(in crate::brain) fn new(session:u64,seat:i32)->Self {
        Self {seed:session.rotate_left(8) ^ (seat as u32 as u64),stream:None}
    }
    pub(in crate::brain) fn sample(&mut self)->f64 {
        self.stream.get_or_insert_with(||Box::new(task_draw::Draw::new(self.seed))).unit()
    }
}

pub(super) struct Candidate<'a>{
    pub id:&'a str,
    pub score:f64,
    pub eligible:bool,
}
fn visit<'a>(
    table:&'a Data, native:&'a [Vec<String>], country:&str, all:bool, registered:impl Fn(&str)->bool,
    facts:&Facts, sites:bool, mut can_build:impl FnMut(&str)->bool,
    mut nearby:impl FnMut(f64)->bool, mut pull:impl FnMut(&str)->f64,
    mut accept:impl FnMut(Candidate<'a>),
){
    let mut seen=HashSet::new();
    let mut sheet=|book:&'a [Vec<String>],home:bool|{
        for r in book{
            let id=cell(r,1);
            let base=cell(r,2);
            if id.is_empty()||matches!(base,""|"/")||!id.chars().any(char::is_uppercase)
                ||id.chars().any(char::is_lowercase)||!seen.insert(id){continue}
            let mobile=if home&&id=="YAREFN"&&country=="YuriCountry"{facts.count("SMIN")}else{0};
            let count=facts.count(id)+mobile;
            let capped=cell(r,3).parse::<f64>().is_ok_and(|n|count>=n as i32);
            let eligible=!capped
                && (id!="YAGRND"||country!="YuriCountry"||count==0||sites)
                && (!matches!(id,"NAYARD"|"GAYARD"|"YAYARD")||facts.var("HasConnectedSea")>0.)
                && (!all||can_build(id));
            let score=if eligible{facts.development_score(base,cell(r,4),number(cell(r,5)),count,&mut nearby)+pull(id)}else{0.};
            accept(Candidate{id,score,eligible});
        }
    };
    sheet(native,true);
    if all{
        // Sheet order matters at tied scores and for the first rule for an ID.
        for (key,rest) in table{
            if !std::ptr::eq(rest.as_slice(),native)&&registered(key){sheet(rest,false)}
        }
    }
}
impl Brain{
    pub(super) fn check_development_wait(&mut self,v:&View){
        let Some(id)=self.power.wait else{return};
        let Some(t)=v.w.types.get(&id)else{self.power.wait=None;return};
        let name=t.reg_id.as_str();
        let country=&v.h.faction;
        let book=&v.books.cfg.dev;
        let all=production::all_tech(v);
        let Some(original)=self.active_books.development(v.books,country)else{self.power.wait=None;return};
        let matches=|row:&&Vec<String>|cell(row,1)==name&&!matches!(cell(row,2),""|"/");
        let home=original.iter().find(matches);
        let active=home.or_else(||if !all{None}else{
            book.iter().filter(|(k,_)|v.w.catalog.countries.registered(k))
                .find_map(|(_,rows)|rows.iter().find(matches))
        });
        let count=v.facts.count(name)+if home.is_some()&&country=="YuriCountry"&&name=="YAREFN"{v.facts.count("SMIN")}else{0};
        if active.is_none_or(|r|cell(r,3).parse::<f64>().is_ok_and(|cap|count>=cap as i32))||
            home.is_some()&&matches!(name,"NAYARD"|"GAYARD"|"YAYARD")&&v.facts.var("HasConnectedSea")==0.{
            self.power.wait=None;
        }
    }
    pub(super) fn develop<'a>(&mut self,v:&View<'a>)->Option<&'a Type>{
        let w=v.w;
        let all=production::all_tech(v);
        let mut options=Vec::new();
        let native=self.active_books.development(v.books,&v.h.faction)?;
        visit(&v.books.cfg.dev,native,&v.h.faction,all,|k|w.catalog.countries.registered(k),
            &v.facts,!self.layout.grinders.is_empty(),
            |id|w.by(id).is_some_and(|t|v.legal(t)),
            |r|self.defenses.building_routes(v,r),
            |id|self.fighters.pull(id)+self.defenses.pull(id),
            |b|{
                if !b.eligible{return}
                if let Some(t)=w.by(b.id).filter(|t|t.r#type==7){options.push((b.score,t));}
            });
        self.weighted(options)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::brain::directions::tests::replay_setup;
    use serde_json::{Value,json};
    use std::io::Read;
    #[test]
    fn dev24_workbook_and_draws(){
        let Some((w,dir))=replay_setup()else{return};
        let path=dir.parent().unwrap().join("resume24/dev24");
        let mut bytes=vec![];
        flate2::read::GzDecoder::new(std::fs::File::open(path.join("dev24-ref1.json.gz")).unwrap())
            .read_to_end(&mut bytes).unwrap();
        let data:Value=serde_json::from_slice(&bytes).unwrap();
        let keys=["CashAfterT","HasRadar","HasBattleLab","HasCloningVats","HighestConnectedSeaScore",
            "EnemyNavalValue","MyNavalValue","HasConnectedSea","NoEnemyLandConnection","EnemyTerrorDrone",
            "WantMCV","YuriEnemies","YuriEnemyRatio"];
        assert_eq!(json!(keys),data["keys"]);
        let mut mismatches=0;let mut count=0;let mut scored=0;
        for group in data["tables"].as_array().unwrap(){
            let file=group[0].as_str().unwrap();
            let book;
            let table=if file.is_empty(){&w.cfg.dev}else{
                book=read_sheets(&path.join(file),|_|true).unwrap();&book
            };
            let country=group[1].as_str().unwrap();let all=group[2].as_bool().unwrap();
            let ids=group[3].as_array().unwrap();
            for (i,refrow) in group[4].as_array().unwrap().iter().enumerate(){
                let ctx=&data["cases"][i];
                let mut facts=Facts::default();
                facts.vars.extend(keys.iter().copied().zip(ctx[0].as_array().unwrap().iter().map(|x|x.as_f64().unwrap())));
                facts.refinery_distances=vec![ctx[2].as_f64().unwrap()];
                for (idx,name)in ids.iter().enumerate(){
                    facts.own.insert(name.as_str().unwrap(),refrow[0][idx].as_i64().unwrap() as i32);
                }
                facts.own.insert("SMIN",ctx[4].as_i64().unwrap()as i32);
                let fp=ctx[5].as_f64().unwrap();
                let extra=|name:&str|refrow[2].get(name).and_then(Value::as_f64).unwrap_or(0.)+if name=="GAAIRC"{fp}else{0.};
                let mut names=vec![];let mut options=vec![];
                visit(table,reload::policy_sheet(table,&w.catalog.countries,country).unwrap(),country,all,|k|w.catalog.countries.registered(k),&facts,ctx[3].as_bool().unwrap(),
                    |k|refrow[1].as_array().unwrap().iter().any(|x|x==k),
                    |radius|ctx[1].as_f64().unwrap()<=radius,extra,|b|{
                        names.push(b.id);
                        if b.eligible{
                            let expected=refrow[3][names.len()-1].as_f64().unwrap()+extra(b.id);
                            if expected!=b.score{
                                if mismatches<6{eprintln!("score {file} {country} {all} {i} {} {} want {expected}",b.id,b.score);}
                                mismatches+=1;
                            }
                            scored+=1;
                            if b.score>0.{options.push((b.id,b.score));}
                        }
                    });
                assert_eq!(json!(names),group[3],"{file} {country} {all}");
                options.sort_by(|a,b|b.1.total_cmp(&a.1));options.truncate(2);
                let top=refrow[4].as_array().unwrap().iter().map(|x|(x[0].as_str().unwrap(),x[1].as_f64().unwrap())).collect::<Vec<_>>();
                if options!=top{
                    if mismatches<6{eprintln!("top2 {file} {country} {all} {i} {options:?} expected {top:?}");}
                    mismatches+=1;
                }
                count+=1;
            }
        }
        eprintln!("dev24 runs {count} scores {scored} mismatches {mismatches}");
        assert_eq!((count,mismatches),(3488,0));
    }
}

#[test]
fn dev24_published_refinery_and_factory_boundaries(){
    use crate::brain::directions::tests::replay_setup;
    let Some((w,_))=replay_setup()else{return};
    let rule=|id:&str|rows(&w.cfg.dev,"Arabs").iter().find(|row|cell(row,1)==id).unwrap().clone();
    let mut f=Facts::default();
    let ore=rule("NAREFN");
    assert_eq!(cell(&ore,3),"8");
    assert_eq!(number(cell(&ore,5)),-10.);
    assert!(cell(&ore,4).contains("ServedFieldNoRefinery(5)"));
    for (cash,base) in [(-1.,90.),(999.,90.),(1000.,40.),(2999.,40.),(3000.,10.),(10000.,10.)]{
        f.vars.insert("CashAfterT",cash);
        for missing in [false,true]{
            f.refinery_distances=vec![if missing{5.01}else{5.}];
            for count in [0,1,7]{
                assert_eq!(f.score(cell(&ore,2),cell(&ore,4),number(cell(&ore,5)),count),
                    base+if missing{40.}else{0.}-10.*count as f64);
            }
        }
    }
    let wf=rule("NAWEAP");
    let only=Data::from([("Arabs".to_owned(),vec![wf.clone()])]);
    for count in [0,1,6,7]{
        f.vars.insert("CashAfterT",100000.);
        f.own.insert("NAWEAP",count);
        for no_land in [false,true]{
            f.vars.insert("NoEnemyLandConnection",no_land as u8 as f64);
            let mut valid=vec![];
            visit(&only,rows(&only,"Arabs"),"Arabs",false,|_|true,&f,true,|_|false,|_|false,|_|0.,|r|if r.eligible{valid.push(r.score)});
            let expected=if no_land{5.}else{1015.-5.*count as f64};
            assert_eq!(valid,if count<7{vec![expected]}else{vec![]});
        }
    }
    f.vars.insert("CashAfterT",0.);
    assert_eq!(f.score(cell(&wf,2),cell(&wf,4),number(cell(&wf,5)),6),5.);
}

#[test]
fn dev24_first_cash_and_configured_sequence(){
    use serde_json::Value;
    let Some(path)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(path.join("resume24/dev24/fixed1.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),1920);
    for r in cases{
        let policy=r[4].as_object().unwrap().iter().map(|(k,v)|format!("{}={}",k,v.as_str().unwrap())).collect::<Vec<_>>().join("\n");
        let mask=r[1].as_u64().unwrap();
        let owned=std::array::from_fn(|i|mask&(1<<i)!=0);
        let choice=fixed_order(&policy,r[2].as_i64().unwrap()as i32,owned);
        assert_eq!(choice.is_none(),r[5].as_bool().unwrap());
        assert_eq!(choice.map(|i|["power","barracks","refinery","war_factory"][i]),r[6].as_str());
    }
}
#[test]
fn independent_building_draws_match_python_choices(){
    use crate::brain::directions::tests::replay_setup;
    let Some((w,dir))=replay_setup()else{return};
    let file=dir.parent().unwrap().join("resume25/opening-rng1.json");
    let rows:Vec<(u64,i32,u64,Vec<(u64,usize)>)>=serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(rows.len(),96);
    let (a,b,c)=(w.by("GAWEAP").unwrap(),w.by("GAAIRC").unwrap(),w.by("GATECH").unwrap());
    let mut first=[0;2];
    for (session,h,seed,expected) in rows {
        let mut real=Brain::for_match(h,111,session);
        let mut repeat=Brain::for_match(h,222,session);
        assert_eq!(expected.len(),513);
        assert_eq!(real.rng.seed,seed);
        assert!(real.weighted(vec![(0.,a),(-1.,b)]).is_none());
        assert_eq!(real.rng,repeat.rng);
        for (i,(bits,pick)) in expected.into_iter().enumerate(){
            assert_eq!(repeat.random().to_bits(),bits);
            let choices=match i%5{
                0=>vec![(45.,b),(20.,c),(60.,a)],
                1=>vec![(1.,a)],
                2=>vec![(120.,a),(20.,b)],
                3=>vec![(8.,a),(8.,b),(8.,c)],
                _=>vec![(0.25,a),(0.0625,b)],
            };
            let got=real.weighted(choices).unwrap();
            assert_eq!(got.pointer_self,[a,b][pick].pointer_self);
            if h==5&&i==0{first[pick]+=1}
        }
        assert_eq!(real.rng,repeat.rng);
    }
    assert!(first.into_iter().all(|n|n>0));
    println!("49248 reference draws, seat five first picks {first:?}");
}

#[test]
fn dev24_two_positive_draws_and_ties(){
    use crate::brain::directions::tests::replay_setup;
    let Some((w,_))=replay_setup()else{return};
    let (a,b,c)=(w.by("NARADR").unwrap(),w.by("NADEPT").unwrap(),w.by("NAREFN").unwrap());
    let mut brain=Brain::new(1,1);
    let mut draws=Brain::new(1,1);
    for _ in 0..100{
        assert!(brain.weighted(vec![(-1.,a),(0.,c)]).is_none());
        assert_eq!(brain.rng,draws.rng);
        for choices in [vec![(8.,a)],vec![(8.,a),(8.,b),(8.,c)],vec![(1.,c),(4.,b),(8.,a)]]{
            let u=draws.random();
            let total=if choices.len()==1{8.}else if choices[0].0==8.{16.}else{12.};
            let answer=brain.weighted(choices).unwrap();
            assert_eq!(answer.pointer_self,if u*total>=8.{b.pointer_self}else{a.pointer_self});
            assert_eq!(brain.rng,draws.rng);
        }
    }
}

#[cfg(test)]
mod bridge_tests{
    use super::*;
    use crate::brain::directions::tests::replay_setup;
    use serde_json::Value;
    fn sample(w:&World,country:&str,sid:i32,owned:&Value)->GameState{
        let mut s=GameState{current_frame:21,tech_level:10,economy_session_id:1,
            houses:vec![House{self_:1,array_index:1,type_array_index:sid,faction:country.into(),
                power_output:35,power_drain:38,available_money:100,money:50,..Default::default()}],..Default::default()};
        for (i,name) in owned.as_array().unwrap().iter().enumerate(){
            s.objects.push(Object{
                pointer_house:1,object_type:6,on_map:true,health:600,pointer_self:50+i as u32,unique_id:200+i as u32,
                pointer_technotypeclass:w.ids[name.as_str().unwrap()],..Default::default()
            });
        }
        s
    }
    // Isolated PowerOrders and PolicyTests. Advance past the existing
    // production retry gate between decisions. No writes to the game tables.
    #[test]
    fn power24_orders_with_real_queue_feedback(){
        let Some((mut w,_))=replay_setup()else{return};
        let input=|country:&str,sid,base:&str| (country.to_owned(),sid,base.to_owned());
        let mut count=0;
        for (country,sid,base) in [input("Arabs",6,"NACNST"),input("French",2,"GACNST"),input("YuriCountry",9,"YACNST")]{
            let (plant,refinery,factory)=match sid{
                6=>("NAPOWR","NAREFN","NAWEAP"),2=>("GAPOWR","GAREFN","GAWEAP"),_=>("YAPOWR","YAREFN","YAWEAP")
            };
            for name in [plant,refinery,factory]{
                let ty=w.types.get_mut(&w.ids[name]).unwrap();
                ty.prerequisites.clear();ty.required_houses= -1;ty.forbidden_houses= -1;ty.tech_level=1;
            }
            w.cfg.rules.entry(refinery.into()).or_default().insert("Power".into(),"-50".into());
            w.cfg.dev.clear();
            w.cfg.dev.insert(country.clone(),vec![
                vec!["".into(),refinery.into(),"120".into(),"2".into()],
                vec!["".into(),factory.into(),"20".into(),"2".into()]]);
            let mut first=Brain::new(1,1);
            let seed=(1..20000).find(|&n|{first.rng=BuildingDraw::new(n,1);first.random()<120./140.&&first.random()>=120./140.}).unwrap();
            first.rng=BuildingDraw::new(seed,1);first.random();let once=first.rng.clone();first.random();let twice=first.rng;
            for case in 0..if sid==2{3}else{1}{
                let mut s=sample(&w,&country,sid,&serde_json::json!([base]));
                let mut b=Brain::for_match(1,1,seed);b.building_policy=BuildPolicy::Score;
                let mut orders=vec![];
                let info=crate::special::Intel::default();
                let steps:&[(i32,bool)]=match case{
                    0=>&[(50,false),(50,true),(45,false),(150,true),(150,false),(150,false)],
                    1=>&[(90,false),(90,false)],
                    _=>&[(0,false),(200,false),(200,false)],
                };
                for (i,&(net,busy))in steps.iter().enumerate(){
                    s.houses[0].power_output=500;s.houses[0].power_drain=500-net;
                    s.current_frame+=16;
                    if case==1{
                        s.factories.clear();s.objects.truncate(1);
                        if i==0{
                            s.objects.push(Object{unique_id:212,pointer_self:60,pointer_house:1,object_type:6,
                                pointer_technotypeclass:w.ids["YAPSYT"],health:500,in_limbo:true,..Default::default()});
                            s.factories.push(Factory{owner:1,object:60,..Default::default()});
                        }
                    }
                    if case==2&&i==1{w.types.get_mut(&w.ids[refinery]).unwrap().tech_level= -1;}
                    let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
                    let v=View::build(&snap,&s.houses[0]);
                    b.power.refresh(&v);b.check_development_wait(&v);
                    if busy{assert_eq!(b.power.wait,Some(w.ids[refinery]));assert_eq!(b.rng,once);continue}
                    let mut p=Plan::default();
                    b.construction(&v,&mut p);
                    if case==2&&i==1{
                        assert!(p.orders.is_empty());assert_eq!(b.power.wait,None);assert_eq!(b.rng,once);continue
                    }
                    assert_eq!(p.orders.len(),1,"{country} case {case}/{i}");
                    let q=p.orders[0];orders.push(q.target);
                    if i==0{assert_eq!(b.power.wait,Some(w.ids[refinery]));}
                    b.sent(q,v.f);
                    let accepted=case!=0||i!=4;
                    b.ack(v.f+1,&Receipt{order:q,frame:v.f,status:if accepted{1}else{2},code:if accepted{0}else{-2},age:0.},&w);
                    if !accepted{assert_eq!(b.power.wait,Some(w.ids[refinery]));}
                }
                let want=match case{
                    0=>vec![plant,plant,refinery,refinery],1=>vec![plant,refinery],_=>vec![plant,factory],
                };
                assert_eq!(orders,want.iter().map(|n|w.ids[*n]).collect::<Vec<_>>(),"{country} case {case}");
                assert_eq!(&b.rng,if case==2{&twice}else{&once});
                assert_eq!(b.power.wait,None);count+=1;
            }
        }
        assert_eq!(count,5);
    }
    #[test]
    fn power24_reactor_then_bridge_and_capacity(){
        let Some((mut w,_))=replay_setup()else{return};
        let mut s=sample(&w,"YuriCountry",9,&serde_json::json!(["YACNST","YAPOWR","YABRCK"]));
        let goal=w.ids["YATECH"];let pre=w.ids["NAPSIS"];
        let ix=w.types[&pre].array_index;
        w.types.get_mut(&pre).unwrap().prerequisites.clear();
        w.types.get_mut(&goal).unwrap().prerequisites=vec![ix];
        w.cfg.dev.clear();
        w.cfg.dev.insert("YuriCountry".into(),vec![vec!["".into(),"YATECH".into(),"120".into(),"2".into()]]);
        let mut b=Brain::new(1,1);b.building_policy=BuildPolicy::Score;
        s.current_frame=500;
        for (out,drain,expected) in [(100,60,true),(100,0,false),(100,50,false)]{
            s.houses[0].power_output=out;s.houses[0].power_drain=drain;
            let info=crate::special::Intel::default();
            let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            assert_eq!(power::shortage(&v,w.by("NAFLAK").unwrap(),false),expected);
        }
        let mut info=crate::special::Intel::default();info.frame=500;
        for (age,count,expected)in [(0,4,true),(0,5,false),(151,0,false),(150,0,true),(0,0,true)]{
            info.frame=500-age;info.reactors=vec![(51,201,1,count,5)];
            let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            assert_eq!(power::slot(&v),expected.then_some((51,201)));
        }
        s.houses[0].power_drain=150;
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        let mut p=Plan::default();b.power.refresh(&v);
        b.construction(&v,&mut p);
        assert!(b.power.requested&&p.orders.is_empty());assert_eq!(b.power.wait,Some(goal));
        b.tasks.request_power(&v,true,true);assert!(!b.tasks.tasks.contains_key("DefensePower"));
        let saved=b.rng.clone();
        s.houses[0].power_output=350;s.current_frame+=16;
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&s.houses[0]);
        b.power.refresh(&v);b.check_development_wait(&v);
        assert_eq!(b.construction(&v,&mut p),[Some(pre),Some(goal)]);
        assert_eq!(p.orders.len(),1);let q=p.orders[0];assert_eq!(q.target,pre);
        b.sent(q,v.f);b.ack(v.f+1,&Receipt{order:q,status:1,code:0,frame:v.f,age:0.},&w);
        assert_eq!(b.power.wait,None);assert_eq!(b.rng,saved);
        w.types.get_mut(&w.ids["INIT"]).unwrap().tech_level= -1;
        let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
        assert_eq!(power::slot(&View::build(&snap,&s.houses[0])),None);
    }
    #[test]
    fn dev24_bridge_with_native_prerequisites(){
        let Some((w,dir))=replay_setup()else{return};
        let source:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume24/dev24/bridge1.json")).unwrap()).unwrap();
        let info=crate::special::Intel::default();
        let physical:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume24/dev24/physical1.json")).unwrap()).unwrap();
        let mut diffs=BTreeMap::new();
        let mut total=0;
        let mut counts=[0usize;3];
        for (idx,row) in source["rows"].as_array().unwrap().iter().enumerate(){
            let name=row[0].as_str().unwrap();
            let mixed=row[2]==true;
            let s=sample(&w,name,row[1].as_i64().unwrap()as i32,&row[4]);
            let snap=Snap::new(&info,&w,&s,&[],[0,0,0,if mixed{2}else{0}],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let goal=w.by(row[5].as_str().unwrap()).unwrap();
            let mut chosen=None;
            Brain::visit_bridge(&v,goal,&mut HashSet::new(),&mut |t|{chosen=Some(t.reg_id.clone());true});
            let main=row[7].as_str();
            let physical=&physical["rows"][idx];
            let expected=physical[1].as_str();
            if physical[2]==false{
                assert!(goal.tech_level>s.tech_level);
                assert_eq!(expected,None);
                counts[0]+=1;
            }else if main!=expected{
                assert!(main.is_none() && expected.is_some() && !mixed);
                let extra=w.by(expected.unwrap()).unwrap();
                assert!(v.legal(extra)&&v.roles().contains(&extra.reg_id.as_str()));
                counts[1]+=1;
            }else{
                assert_eq!(row[6],physical[0]);
                counts[2]+=1;
            }
            if expected!=chosen.as_deref()||v.legal(goal)!=(physical[0]==true){
                let k=(name,mixed,goal.reg_id.as_str(),expected,chosen,v.legal(goal),physical[0]==true);
                *diffs.entry(k).or_insert(0usize)+=1;
            }
            total+=1;
        }
        eprintln!("bridge {total} case differences {} in {} kinds",diffs.values().sum::<usize>(),diffs.len());
        for (k,n) in diffs.iter().take(90){eprintln!("bridge {n} {k:?}");}
        assert_eq!(total,22784);
        assert_eq!(counts,[2560,1104,19120]);
        assert!(diffs.is_empty());
    }
    #[test]
    fn dev24_power_wait_and_table_recheck(){
        let Some((mut w,_))=replay_setup()else{return};
        let mut state=sample(&w,"YuriCountry",9,&serde_json::json!(["YACNST","YAPOWR","YABRCK","YAREFN","YAWEAP"]));
        state.houses[0].power_output=1000;
        let info=crate::special::Intel::default();
        for (name,owner,all,sea,cap,count,mobile,live,ok) in [
            ("YAREFN","YuriCountry",false,false,3,1,1,true,true),
            ("YAREFN","YuriCountry",false,false,3,1,2,true,false),
            ("YAYARD","YuriCountry",false,false,2,0,0,true,false),
            ("YAYARD","YuriCountry",false,true,2,0,0,true,true),
            ("GAWEAP","Americans",false,true,1,0,0,true,false),
            ("GAWEAP","Americans",true,true,1,0,0,true,true),
            ("GAWEAP","Americans",true,true,1,1,0,true,false),
            ("GAWEAP","Americans",false,true,1,1,0,true,false),
            ("YAWEAP","YuriCountry",false,true,3,0,0,false,false),
            ("YAWEAP","YuriCountry",true,true,3,0,0,false,false),
        ]{
            // All-tech appends foreign sheets only *after* a native sheet
            // was selected. An empty native sheet and no native sheet differ.
            for native in [false,true]{
                if owner=="YuriCountry"&&!native{continue}
                w.cfg.dev.clear();
                if native{w.cfg.dev.insert("YuriCountry".into(),vec![]);}
                w.cfg.dev.insert(owner.into(),vec![vec![String::new(),name.into(),if live{"1"}else{"/"}.into(),cap.to_string()]]);
                let mut b=Brain::new(1,1);
                let ptr=w.ids[name];
                let snap=Snap::new(&info,&w,&state,&[],[0,0,0,if all{2}else{0}],0,vec![]);
                let mut v=View::build(&snap,&state.houses[0]);
                v.facts.vars.insert("HasConnectedSea",if sea{1.}else{0.});
                v.facts.own.insert(name.into(),count);
                v.facts.own.insert("SMIN".into(),mobile);
                b.power.refresh(&v);
                b.power.wait=Some(ptr);
                let rng=b.rng.clone();
                b.check_development_wait(&v);
                assert_eq!(b.power.wait,(native&&ok).then_some(ptr),"{name} native={native} all={all} count={count}");
                assert_eq!(rng,b.rng);
            }
        }
        w.cfg.dev.clear();
        w.cfg.dev.insert("YuriCountry".into(),vec![vec!["".into(),"YATECH".into(),"20".into()]]);
        let mut b=Brain::new(1,1);
        b.building_policy=BuildPolicy::Score;
        let original=w.ids["YATECH"];let pre=w.ids["NAPSIS"];
        let snap=Snap::new(&info,&w,&state,&[],[0;4],0,vec![]);
        let v=View::build(&snap,&state.houses[0]);
        b.power.refresh(&v);
        b.power.wait=Some(original);
        b.timers.insert((1,pre),v.f+1);
        let mut p=Plan::default();let seed=b.rng.clone();
        assert_eq!(b.construction(&v,&mut p),[Some(pre),Some(original)]);
        assert!(p.orders.is_empty());assert_eq!(b.power.wait,Some(original));
        b.timers.clear();
        b.construction(&v,&mut p);
        assert_eq!(p.orders[0].target,pre);assert_eq!(seed,b.rng);
        b.power.ack(pre,false);assert_eq!(b.power.wait,Some(original));
        p.orders.clear();b.construction(&v,&mut p);
        b.power.ack(pre,true);assert_eq!(b.power.wait,None);
        b.power.wait=Some(pre);
        let next=Snap::new(&info,&w,&state,&[],[0,0,0,2],0,vec![]);
        b.power.refresh(&View::build(&next,&state.houses[0]));
        assert_eq!(b.power.wait,None);
    }
    #[test]
    fn dev24_foreign_factory_and_construction_power(){
        let Some((w,dir))=replay_setup()else{return};
        let source:Value=serde_json::from_slice(&std::fs::read(dir.parent().unwrap().join("resume24/dev24/bridge1.json")).unwrap()).unwrap();
        let info=crate::special::Intel::default();
        let mut wrong=0;
        for row in source["economy"].as_array().unwrap(){
            let s=sample(&w,row[0].as_str().unwrap(),row[1].as_i64().unwrap()as i32,&row[2]);
            let snap=Snap::new(&info,&w,&s,&[],[0;4],0,vec![]);
            let v=View::build(&snap,&s.houses[0]);
            let keys=v.roles();
            let actual=[v.construction_surplus(),v.facts.count(keys[0]),v.opened()as i32,v.facts.count(keys[1]),v.facts.count(keys[2]),v.facts.count(keys[6])+if keys[2]=="YAREFN"{v.facts.count(keys[2])}else{0}];
            let expected:[i32;6]=std::array::from_fn(|i|row[3+i].as_i64().unwrap() as i32);
            if actual!=expected{
                if wrong<4{eprintln!("facts {row} got {actual:?}");}
                wrong+=1;
            }
        }
        assert_eq!(wrong,0);
    }
}

#[test]
fn dev24_configured_score_clause_edges(){
    use serde_json::Value;
    let Some(path)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let cases:Vec<Value>=serde_json::from_slice(&std::fs::read(path.join("resume24/dev24/dsl1.json")).unwrap()).unwrap();
    assert_eq!(cases.len(),441);
    let mut misses=BTreeMap::new();
    for row in &cases{
        let mut f=Facts::default();
        f.refinery_distances=vec![5.];
        f.vars.extend([("CashAfterT",row[0].as_f64().unwrap()),("HasRadar",row[1].as_f64().unwrap())]);
        let actual=f.development_score(row[2].as_str().unwrap(),row[3].as_str().unwrap(),-1.5,row[1].as_i64().unwrap()as i32,|r|r>=50.);
        if actual!=row[4].as_f64().unwrap(){
            *misses.entry(row[3].as_str().unwrap()).or_insert(0)+=1;
        }
    }
    assert!(misses.is_empty(),"{misses:?}");
}

#[test]
fn dev24_every_cap_mutation(){
    use crate::brain::directions::tests::replay_setup;
    let Some((w,dir))=replay_setup()else{return};
    let path=dir.parent().unwrap().join("resume24/dev24");
    let raw:serde_json::Value=serde_json::from_slice(&std::fs::read(path.join("caps1.json")).unwrap()).unwrap();
    let mut variants=HashMap::new();
    let mut counts=[0usize;2];
    for row in raw.as_array().unwrap(){
        let key=|i:usize|row[i].as_str().unwrap();
        let table=if key(1).is_empty(){&w.cfg.dev}else{
            variants.entry(key(1)).or_insert_with(||read_sheets(&path.join(key(1)),|_|true).unwrap())
        };
        let mut facts=Facts::default();
        facts.own.insert(key(2).into(),row[3].as_i64().unwrap()as i32);
        facts.own.insert("SMIN".into(),row[4].as_i64().unwrap()as i32);
        facts.vars.insert("HasConnectedSea",1.);
        facts.vars.insert("HighestConnectedSeaScore",1.);
        let mut match_count=0;
        visit(table,reload::policy_sheet(table,&w.catalog.countries,key(0)).unwrap(),key(0),false,|_|false,&facts,true,|_|true,|_|false,|_|100000.,|b|{
            if b.id==key(2){
                let got=b.eligible&&b.score>0.;
                assert_eq!(got,row[5]==true,"{row}");
                counts[got as usize]+=1;match_count+=1;
            }
        });
        assert_eq!(match_count,1);
    }
    assert_eq!(variants.len(),13);
    assert_eq!(counts,[360,80]);
}
