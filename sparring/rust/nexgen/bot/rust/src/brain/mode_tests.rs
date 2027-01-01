use super::*;
use serde_json::{json,Value};
use crate::config::read_sheets;
use std::path::PathBuf;

fn mode_selection(country:&str,table:&[Vec<String>],keys:&[&'static str],inputs:&[Vec<f64>],run:&Value)->usize{
    let options=table.iter().filter(|r|cell(r,1).parse::<i32>().is_ok()).collect::<Vec<_>>();
    let want=run["modes"].as_array().unwrap();
    let file=&run["file"];
    assert_eq!(options.len(),want.len(),"{country} {file}");
    for (r,m)in options.iter().zip(want){
        let policy=cell(r,3);
        let fields=policy.lines().skip(1).filter_map(|l|l.split_once('=')).map(|(key,val)|(key.trim(),val.trim())).collect::<BTreeMap<_,_>>();
        let decoded=json!([cell(r,0),cell(r,1).parse::<i32>().unwrap(),cell(r,2),policy.lines().next().unwrap().trim(),fields]);
        assert_eq!(&decoded,m,"{country} {file} mode definition");
    }
    let answers=run["answers"].as_array().unwrap();
    assert_eq!(answers.len(),inputs.len());
    for (i,(data,index))in inputs.iter().zip(answers).enumerate(){
        let mut facts=Facts::default();
        assert_eq!(keys.len(),data.len());
        facts.vars.extend(keys.iter().copied().zip(data.iter().copied()));
        let policy=select(table,&facts);
        let idx=index.as_u64().unwrap()as usize;
        let expected=cell(options[idx],3);
        assert!(std::ptr::eq(policy,expected),"{country} {file} case {i} {data:?} got {policy:?} expected {expected:?}");
    }
    answers.len()
}
#[test]
fn workbook24_mode_choices_and_edits(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=PathBuf::from(root);let dst=root.join("resume24/modes");
    let fp=std::fs::File::open(dst.join("oracle1.json.gz")).unwrap();
    let records:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(fp)).unwrap();
    let keys=["OpeningDone","NotOpeningDone","NotSettled","Miners","OilDerricks","WarFactories","Refineries","MinerCost","RefineryCost","GrinderCost","TankValue","HasIncome","MCV","ConstructionYards","HasConstructionYard","ArmyRatio","TwoThirds","Grinders","ServiceDepots","Cash","MinerParasited","EatenFieldsValue","ExpansionFieldExists"];
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let nations=profiles::Catalog::base(&game).unwrap().countries;
    let mut changed=BTreeSet::new();let mut count=0;
    for r in &records{
        assert_eq!(r["keys"],json!(keys));
        let country=r["country"].as_str().unwrap();
        let inputs:Vec<Vec<f64>>=serde_json::from_value(r["inputs"].clone()).unwrap();
        for run in r["runs"].as_array().unwrap(){
            let file=run["file"].as_str().unwrap();
            let path=if file.is_empty(){game.join("ModeSelect.xlsx")}else{changed.insert(file);dst.join(file)};
            let book=read_sheets(&path,|_|true).unwrap();
            let options=reload::policy_sheet(&book,&nations,country).unwrap();
            assert!(std::ptr::eq(options,book[r["sheet"].as_str().unwrap()].as_slice()));
            count+=mode_selection(country,options,&keys,&inputs,run);
        }
    }
    eprintln!("mode24 {} countries {} single-cell substitutions, {count} policy comparisons",records.len(),changed.len());
    assert_eq!((records.len(),changed.len(),count),(10,43,35910));
    let book=read_sheets(&game.join("ModeSelect.xlsx"),|_|true).unwrap();
    let fr=rows(&book,"French").iter().filter(|r|cell(r,0).contains("Recovery")).cloned().collect::<Vec<_>>();
    let choose=|cash:f64,army:f64,depots:f64,miners:f64|{
        let mut f=Facts::default();
        f.vars.extend([("OpeningDone",1.),("Miners",miners),("OilDerricks",0.),("WarFactories",1.),("Refineries",1.),("ServiceDepots",depots),
            ("MinerCost",1400.),("RefineryCost",2000.),("HasIncome",miners),("MCV",0.),("ConstructionYards",1.-miners),
            ("ArmyRatio",army),("TwoThirds",2./3.),("Cash",cash)]);
        select(&fr,&f).lines().next().unwrap_or("").trim().to_owned()
    };
    for (cash,action)in [(1399.,"SellThenBuildMiner"),(1400.,"OnlyBuildMiners"),(3399.,"OnlyBuildMiners"),(3400.,"")]{
        assert_eq!(choose(cash,1.,1.,0.),action);
    }
    assert_eq!(choose(5001.,2./3.,1.,1.),"BuildMCV");
    for (cash,ratio,depots)in [(5001.,0.666,1.),(5000.,2./3.,1.),(5001.,2./3.,0.)]{
        assert_eq!(choose(cash,ratio,depots,1.),"");
    }
}

use std::io::Read;
use prost::Message;
fn snapshot(root:&std::path::Path,room:&str,frame:u32)->(World,GameState,u32){
    let dir=root.join("rooms").join(room);
    let bytes=|name:&str|std::fs::read(dir.join(name)).unwrap();
    let start=GameState::decode(&*bytes("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*bytes("map.pb")).unwrap();
    let mut w=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&start,&map).unwrap();
    w.init_terrain(&MapData::decode(&*bytes("terrain.pb")).unwrap());
    let mut fp=std::io::BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
    let s=loop{
        let mut h=[0u8;4];fp.read_exact(&mut h).unwrap();
        let mut data=vec![0;u32::from_le_bytes(h)as usize];fp.read_exact(&mut data).unwrap();
        let state=GameState::decode(data.as_slice()).unwrap();
        if state.current_frame>=frame{break state}
    };
    let me=s.houses.iter().find(|h|h.array_index==1).unwrap().self_;
    w.refresh_fields(&s);
    (w,s,me)
}
fn view<T>(w:&World,s:&GameState,h:u32,g:impl FnOnce(&View)->T)->T{
    let intel=crate::special::Intel::default();
    let snap=Snap::new(&intel,w,s,&[],[!0;4],0,vec![]);
    let mut v=View::build(&snap,s.houses.iter().find(|o|o.self_==h).unwrap());
    v.populate(&w.nav.route(v.home,&[]));g(&v)
}
#[test]
fn workbook24_sales_and_last_factory(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=PathBuf::from(root);
    let (mut w,mut s,me)=snapshot(&root,"recover24-control700",0);
    let build=s.objects.iter().find(|o|o.pointer_house==me&&w.name(o)=="YAWEAP").unwrap().clone();
    let shape=|n:&str|{
        let file=root.join("resume24/modes").join(n);
        let book=read_sheets(&file,|_|true).unwrap();
        let sheet=rows(&book,"YuriCountry");
        let name=if n=="own.xlsx"{"BuildGrinderThenRecover"}else{"SellThenBuildMiner"};
        cell(sheet.iter().find(|r|cell(r,3).starts_with(name)).unwrap(),3).to_owned()
    };
    let new_order=shape("sale.xlsx");let high=shape("own.xlsx");
    let original=cell(rows(&w.cfg.mode,"YuriCountry").iter().find(|r|cell(r,3).starts_with("BuildGrinderThenRecover")).unwrap(),3).to_owned();
    let choose=|w:&World,s:&GameState,policy:&str|view(w,s,me,|v|Brain::recovery_sale(v,policy).map(|o|(o.pointer_self,w.name(o).to_owned())));
    assert_eq!(choose(&w,&s,&original).unwrap().1,"NAPSIS");
    assert_eq!(choose(&w,&s,&new_order).unwrap().1,"YACNST");
    view(&w,&s,me,|v|{
        assert!(self_funded_grinder(&w,&v.own,&original));
        assert!(!self_funded_grinder(&w,&v.own,&high));
    });
    let fresh=|id:u32,name:&str,x:i32|{
        let mut o=build.clone();
        o.pointer_self=id;o.unique_id=id+4000;o.pointer_technotypeclass=w.by(name).unwrap().pointer_self;
        o.coordinates=Some(Coordinates{x:x*256,y:0,z:0});o
    };
    let mut stack=s.clone();stack.objects.retain(|u|u.pointer_house!=me);
    for (k,n)in ["YAPOWR","YACNST","YATECH","NAPSIS","YAGNTC","YAPPET","YAGRND","YAWEAP","YAWEAP"].iter().enumerate(){
        stack.objects.push(fresh(20+k as u32,n,k as i32+5));
    }
    for expected in ["YAWEAP","YAGRND","YAPPET","YAGNTC","NAPSIS","YATECH","YACNST","YAPOWR"]{
        let (ptr,name)=choose(&w,&stack,&original).unwrap();assert_eq!(name,expected);
        stack.objects.retain(|o|o.pointer_self!=ptr);
    }
    assert!(choose(&w,&stack,&original).is_none());
    assert!(choose(&w,&stack,"SellThenBuildMiner\nSellOrder=YAWEAP").is_none());
    let only=stack.objects.iter().find(|o|o.pointer_house==me).unwrap();
    let mut b=Brain::new(1,me);b.sale=Some((only.pointer_self,only.unique_id,10));
    stack.current_frame=210;
    view(&w,&stack,me,|v|{
        let mut p=Plan::default();b.recovery(v,&mut p,&original,w.by("SMIN").unwrap(),100,false);
        assert!(p.orders.is_empty()&&b.sale.is_none());
    });
    let mut refs=s.clone();refs.objects.retain(|u|u.pointer_house!=me);
    refs.objects.extend([fresh(11,"NAREFN",4),fresh(12,"NAREFN",5),fresh(13,"NAWEAP",6)]);
    let mut far=refs.clone();far.objects.iter_mut().find(|o|o.pointer_self==11).unwrap().coordinates.as_mut().unwrap().x=20*256;
    let policy="SellThenBuildMiner\nSellOrder=ExcessRefineries,NAWEAP:keep1";
    w.deposits.clear();
    assert_eq!(choose(&w,&refs,policy).unwrap().0,12);
    w.deposits.insert((0,0),300);
    assert_eq!(choose(&w,&refs,policy).unwrap().0,12);
    assert_eq!(choose(&w,&far,policy).unwrap().0,11);
    let mut one=refs.clone();one.objects.retain(|o|o.pointer_self!=12);
    assert!(choose(&w,&one,policy).is_none());
    refs.objects.iter_mut().find(|o|o.pointer_self==12).unwrap().current_mission=19;
    assert!(choose(&w,&refs,policy).is_none());
    let mut b=Brain::new(1,me);
    let mut attempt=|s:&mut GameState,f,cash|{
        s.current_frame=f;
        view(&w,s,me,|v|{
            let mut p=Plan::default();b.recovery(v,&mut p,&original,w.by("SMIN").unwrap(),cash,false);
            p.orders.iter().map(|q|(q.op,q.actor,q.x as u32)).collect::<Vec<_>>()
        })
    };
    let sale=attempt(&mut s,100,100);assert_eq!(sale.len(),1);assert_eq!(sale[0].0,5);
    assert!(attempt(&mut s,100,100).is_empty());
    assert!(attempt(&mut s,279,100).is_empty());
    assert_eq!(attempt(&mut s,280,100),sale);
    let target=s.objects.iter_mut().find(|o|o.pointer_self==sale[0].1).unwrap();
    target.current_mission=19;
    assert!(attempt(&mut s,460,100).is_empty());
    let target=s.objects.iter_mut().find(|o|o.pointer_self==sale[0].1).unwrap();
    target.unique_id+=1;target.current_mission=5;target.pointer_technotypeclass=w.by("YABRCK").unwrap().pointer_self;
    let next=attempt(&mut s,461,100);assert_eq!(next.len(),1);assert_ne!(next[0].1,sale[0].1);
    assert!(attempt(&mut s,650,1750).is_empty());
}

#[test]
fn workbook24_unpaid_balances_and_cancel_wait(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let (w,mut s,me)=snapshot(&PathBuf::from(root),"recover24-control700",350);
    let miner=w.by("SMIN").unwrap();
    let mut b=Brain::new(1,me);b.settled=true;b.opened=true;
    let step=|b:&mut Brain,s:&GameState,repair:bool|{
        view(&w,s,me,|v|{
            let mut plan=Plan::default();b.rescue.waiting=false;b.rescue.active.clear();
            let wait=b.clear_spending(v,&mut plan,repair,&[miner.pointer_self]);
            (wait,plan.orders)
        })
    };
    let (wait,orders)=step(&mut b,&s,false);
    assert!(wait&&orders.len()==1);let q=orders[0];assert_ne!(q.target,miner.pointer_self);
    b.rescue.sent(q,s.current_frame);
    let (wait,orders)=step(&mut b,&s,false);assert!(wait&&orders.is_empty());
    let me_h=s.houses.iter_mut().find(|h|h.self_==me).unwrap();me_h.current_player=true;
    assert!(!step(&mut b,&s,true).0);
    s.houses.iter_mut().find(|h|h.self_==me).unwrap().current_player=false;
    s.factories.retain(|f|f.object!=q.actor);
    assert!(!step(&mut b,&s,false).0);
    let f=s.factories.iter_mut().find(|f|f.owner==me).unwrap();
    f.completed=false;f.balance=1200;f.original_balance=1400;
    let mut p=Plan::default();
    view(&w,&s,me,|v|{
        assert_eq!(v.factories.len(),1);
        b.recovery(v,&mut p,"SellThenBuildMiner\nSellOrder=NAPSIS",miner,1250,false);
        assert!(p.orders.is_empty());
    });
}

#[test]
fn repair24_prerequisite_and_miners_in_other_modes(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=PathBuf::from(root);
    let (w,mut s,me)=snapshot(&root,"recover24c-repair",17);
    assert_eq!(s.current_frame,17);
    let run=|s:&GameState,busy:bool|{
        let mut brain=Brain::new(1,me);
        brain.opened=true;brain.settled=true;
        let mut plan=Plan::default();
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,s,&[],[!0,!0,!0,0],0,vec![]);
        let mut v=View::build(&snap,s.houses.iter().find(|h|h.self_==me).unwrap());
        v.populate(&w.nav.route(v.home,&[]));
        let action=brain.apply_mode(&mut v,&mut plan,&[busy;6],1);
        assert!(matches!(action,production::Intent::Stop));
        let mut entries=plan.orders.iter().map(|q|(q.op,w.types[&q.target].reg_id.as_str())).collect::<Vec<_>>();
        entries.sort();
        entries
    };
    assert_eq!(run(&s,true),[(8,"E2"),(8,"NALASR")]);
    s.factories.retain(|f|f.owner!=me);
    assert_eq!(run(&s,false),[(1,"NAWEAP")]);
    let movement=|w:&World,s:&GameState,b:&mut Brain|{
        view(w,s,b.ptr,|v|{
            let mut plan=Plan::default();
            b.reaction.plan(v,&b.operations,&mut b.drain,&mut plan);
            b.reaction.repair_miners(v,&b.last,&mut plan);
            plan.orders
        })
    };
    let mut brain=Brain::new(1,me);
    let q=movement(&w,&s,&mut brain);assert_eq!(q.len(),1);
    let cy=s.objects.iter().find(|o|o.pointer_house==me&&w.name(o)=="NACNST").unwrap();
    assert_eq!((q[0].kind,(q[0].x,q[0].y)),(2,ground::raw(cy)));
    let (w,mut s,h)=snapshot(&root,"recover24c-normal",533);
    let me=h;
    let find=|name:&str|s.objects.iter().find(|o|o.pointer_house==me&&w.name(o)==name&&live(o)).unwrap().clone();
    let mut truck=find("HARV");let depot=find("NADEPT");let refinery=find("NAREFN");
    let u=s.objects.iter_mut().find(|o|o.pointer_self==truck.pointer_self).unwrap();
    u.current_mission=7;u.first_radio_link=refinery.pointer_self;
    let mut b=Brain::new(1,me);
    for mission in [-1,18,19]{
        s.objects.iter_mut().find(|o|o.pointer_self==depot.pointer_self).unwrap().current_mission=mission;
        let orders=movement(&w,&s,&mut b);
        assert_eq!(orders.len(),1);assert_eq!(orders[0].kind,2);
        b.sent(orders[0],s.current_frame);
        s.current_frame+=1;
    }
    s.objects.iter_mut().find(|o|o.pointer_self==depot.pointer_self).unwrap().current_mission=5;
    let mut far=depot.clone();far.current_mission=5;far.pointer_self=277;far.unique_id=887;
    far.coordinates.as_mut().unwrap().x+=80*256;s.objects.insert(0,far);
    let q=movement(&w,&s,&mut b);assert_eq!(q.len(),1);
    let q=q[0];assert_eq!((q.kind,q.target,q.flag),(7,depot.pointer_self,depot.unique_id));
    s.current_frame+=1;assert_eq!(movement(&w,&s,&mut b).len(),1);
    b.sent(q,s.current_frame);
    s.current_frame+=89;assert!(movement(&w,&s,&mut b).is_empty());
    s.current_frame+=1;assert_eq!(movement(&w,&s,&mut b).len(),1);
    b.sent(q,s.current_frame);
    let u=s.objects.iter_mut().find(|o|o.pointer_self==truck.pointer_self).unwrap();
    u.unique_id+=1;
    truck.pointer_self=278;truck.unique_id=888;s.objects.push(truck);
    s.current_frame+=1;let orders=movement(&w,&s,&mut b);
    assert_eq!(orders.len(),2);assert!(orders.iter().all(|q|q.target==depot.pointer_self));
}

#[test]
fn repair24_empty_invalid_and_equal_priority_mode_rows(){
    let table=[("100","1/0","zero"),("99","1 >","bad"),("1","Cash > 0","first"),
        ("1","Cash > 0","next"),("0","Else","default"),("20","Else","fallback")]
        .map(|(p,c,a)|vec![a.into(),p.into(),c.into(),a.into()]);
    let mut f=Facts::default();f.vars.insert("Cash",1.);
    assert_eq!(select(&[],&f),"");
    assert_eq!(select(&table,&f),"first");
    f.vars.insert("Cash",0.);
    assert_eq!(select(&table,&f),"fallback");
    assert_eq!(select(&table[..4],&f),"");
}

#[test]
fn repair24_stage_only_for_own_constructing_depot(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=PathBuf::from(root);
    let (w,mut s,me)=snapshot(&root,"dev24b-yards58",740);
    let idx=s.objects.iter().position(|o|o.pointer_house==me&&w.name(o)=="NADEPT").unwrap();
    let mine=s.objects.iter().find(|o|o.pointer_house==me&&w.name(o)=="HARV"&&o.parasite_eating_me!=0).unwrap().clone();
    let site=s.objects[idx].clone();
    let size=w.size(site.pointer_technotypeclass);
    let (x,y)=point(&site);
    let base=ground::raw(s.objects.iter().find(|o|o.pointer_house==me&&w.yard(w.name(o))).unwrap());
    let other=s.houses.iter().find(|h|h.self_!=me).unwrap().self_;
    for (status,owner,kind,staging) in [(-1,me,2,true),(18,me,2,true),(19,me,2,false),
                                        (5,me,7,false),(18,other,2,false),(5,other,2,false)]{
        s.objects[idx].current_mission=status;
        s.objects[idx].pointer_house=owner;
        view(&w,&s,me,|v|{
            let mut b=Brain::new(1,me);
            let mut p=Plan::default();
            b.reaction.repair_miners(v,&b.last,&mut p);
            let q=p.orders.iter().find(|q|q.actor==mine.pointer_self).unwrap();
            assert_eq!(q.kind,kind);
            if staging{
                let i=q.x/256;let j=q.y/256;
                assert!(((x..x+size.w).contains(&i)&&[y-1,y+size.h].contains(&j))||
                    ((y..y+size.h).contains(&j)&&[x-1,x+size.w].contains(&i)));
                assert!(!v.snap.footprint().contains(&(i,j)));
                assert_eq!(q.target,0);
                assert_ne!((q.x,q.y),base);
            }else if kind==2{assert_eq!((q.x,q.y),base);}
            else{assert_eq!((q.target,q.flag),(site.pointer_self,site.unique_id));}
        });
    }
}

#[test]
fn mode_publication_priority_and_short_circuit(){
    let row=|name:&str,p:&str,c:&str,t:&str|[name,p,c,t].map(str::to_owned).to_vec();
    let mut rows=vec![
        row("","30","HasIncome","skip"),
        row("invalid","NaN","HasIncome","skip"),
        row("reserve","1","EnemyBuildingsWithinLand(80)","low"),
        row("first","２_１４７４８３６４８.2","HasIncome; ; EnemyBuildingsWithinLand(50);","one"),
        row("next","2147483648.99","HasIncome","two"),
        row("last","0","Else","fallback")];
    assert!(prepare_modes(&mut rows));
    let order=mode_order(&rows);
    assert_eq!(order,[1,2,0,3]);
    let mut facts=Facts::default();
    facts.vars.insert("HasIncome",1.);
    for (pass,want) in [(true,"one"),(false,"two")]{
        let mut asked=vec![];
        assert_eq!(ordered_mode(&rows,&order,&facts,|n|{asked.push(n);pass}),want);
        assert_eq!(asked,[50.]);
    }
    facts.vars.insert("HasIncome",0.);
    assert_eq!(ordered_mode(&rows,&order,&facts,|_|false),"fallback");
    assert!(!prepare_modes(&mut vec![row("oversized","1e999","HasIncome","skip")]));
}
#[test]
fn mode_terms_and_repeated_parameters(){
    let policy="FixedOrder\nRichThreshold = 5000\nbad\nRichThreshold = １３００\nOrderRich = barracks\nOrderRich = refinery\nOrderPoor = power";
    assert_eq!(economy::fixed_order(policy,1299,[false;4]),Some(0));
    assert_eq!(economy::fixed_order(policy,1300,[false;4]),Some(2));
    assert_eq!(parameter("SellOrder=abc","SellOrder"),None);
    let mut f=Facts::default();
    f.vars.insert("Cash",1200.);
    assert!(mode_condition("Cash - 400 >= Missing + 800",&f,&mut |_|false));
    assert!(mode_condition("Cash-400 == 1200",&f,&mut |_|false));
    assert!(!mode_condition("True",&f,&mut |_|false));
}

#[test]
fn served_field_uses_refinery_radius_including_unordered_values(){
    let mut f=Facts::default();
    for arg in ["NaN","-nan","abc","8","8.01","7.99","-1","inf","-inf"]{
        let c=format!("ServedFieldNoRefinery({arg})");
        let cond=|facts:&Facts|mode_condition(&c,facts,&mut |_|panic!());
        assert!(!cond(&f),"{arg}");
        f.refinery_distances.push(8.);
        assert_eq!(cond(&f),matches!(arg,"NaN"|"-nan"|"7.99"|"-1"|"-inf"),"{arg}");
        f.refinery_distances.clear();
    }
    for c in ["EnemyBuildingsWithinLand(abc)","EnemyBuildingsWithinLand","ServedFieldNoRefinery"]{
        assert!(!mode_condition(c,&f,&mut |_|panic!("invalid argument reached navigation")));
    }
}

#[test]
fn development_uses_diplomacy_without_adding_targets() {
    let w = expansion::tests::fixture_world();
    let info = crate::special::Intel::default();
    let house = |ptr, index, side, faction: &str| House {
        self_: ptr, array_index: index, type_array_index: side,
        faction: faction.into(), ..Default::default()
    };
    let mut s = GameState {
        current_frame: 100,
        houses: vec![
            house(11, 1, 6, "Arabs"), house(22, 2, 0, "Americans"),
            house(33, 0, 9, "YuriCountry"), house(44, 3, 12, "Neutral"),
            house(55, 4, 13, "Special"),
        ],
        ..Default::default()
    };
    // A defeated seat can still occur in the strategic country list. An
    // object left in the snapshot must not become a target or a live count.
    s.objects.push(Object {
        pointer_house: 33, pointer_self: 91, unique_id: 501,
        pointer_technotypeclass: 8, health: 100, on_map: true, object_type: 1,
        coordinates: Some(ground::xy((50 * 256, 35 * 256))), ..Default::default()
    });
    let check = |s: &GameState, countries: &[&str], yuri: f64, active: bool| {
        let snap = Snap::new(&info, &w, s, &[], [0; 4], 0, vec![]);
        let mut v = View::build(&snap, &s.houses[0]);
        v.populate(&w.nav.route(v.home, &[]));
        assert_eq!(v.facts.countries, countries);
        assert_eq!(v.facts.var("YuriEnemies"), yuri);
        assert_eq!(v.facts.var("YuriEnemyRatio"), yuri / countries.len().max(1) as f64);
        assert_eq!(v.facts.hostile("HTNK"), i32::from(active));
        assert_eq!(v.enemy.iter().any(|u| u.pointer_self == 91), active);
    };
    s.houses[2].defeated = true;
    s.houses[2].is_human_player = true;
    check(&s, &["Americans", "YuriCountry"], 1., false);
    s.houses[2].allies_mask = 1 << 1;
    check(&s, &["Americans"], 0., false);
    s.houses[2].allies_mask = 0;
    s.houses[0].allies_mask = 1;
    check(&s, &["Americans"], 0., false);
    s.houses[0].allies_mask = 0;
    s.houses[2].defeated = false;
    s.houses[2].is_human_player = false;
    check(&s, &["Americans", "YuriCountry"], 1., true);
    s.houses[2].type_array_index = 14;
    s.houses[2].faction = "Custom".into();
    check(&s, &["Americans", "Custom"], 0., true);
    s.houses[2].name = "Neutral".into();
    s.houses[2].defeated = true;
    check(&s, &["Americans"], 0., false);
}


#[test]
fn selected_miner_policy_overrides_existing_income(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let (mut w,s,me)=snapshot(&PathBuf::from(root),"recover24-control700",0);
    let faction=s.houses.iter().find(|h|h.self_==me).unwrap().faction.clone();
    for action in ["OnlyBuildMiners","ScoreBuild","SellThenBuildMiner","GrindThenBuildMiner","BuildGrinderThenRecover"]{
        let table=vec![vec!["Development".into(),"25".into(),"Else".into(),action.into()]];
        w.cfg.mode.insert(faction.clone(),table);
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let mut v=View::build(&snap,s.houses.iter().find(|o|o.self_==me).unwrap());
        v.populate(&w.nav.route(v.home,&[]));
        let mut b=Brain::new(1,me);b.opened=true;b.settled=true;
        let mut p=Plan::default();
        let got=b.apply_mode(&mut v,&mut p,&[false;6],1);
        let expected=if action!="ScoreBuild"{production::Intent::Miners}else{production::Intent::Normal};
        assert_eq!(got,expected,"{action}");
        assert!(!p.orders.iter().any(|q|q.op==5));
        assert!(!b.rescue.funding);
    }
}
