use super::*;

type Centre=(f64,f64);
type Identity=(u32,u32);
#[derive(Default)]
struct Awaiting{frame:u32,initial:u32,wanted:u32,tries:u8}
#[derive(Default)]
pub(super) struct Cannons{
    session:(u64,u32),
    aimed:HashSet<Identity>,
    pending:HashMap<Identity,Awaiting>,
}
fn distance(a:Centre,p:Pos)->f64{(a.0-p.0 as f64).hypot(a.1-p.1 as f64)}
fn xy(q:Pos)->Centre{(q.0 as f64,q.1 as f64)}
fn center(w:&World,o:&Object)->Centre{
    let (x,y)=point(o);let s=w.size(o.pointer_technotypeclass);
    (x as f64+0.5*(s.w.max(1)-1)as f64,y as f64+0.5*(s.h.max(1)-1)as f64)
}
fn bearing(a:Centre,b:Centre)->u32{
    (((b.0-a.0).atan2(-(b.1-a.1))*65536./std::f64::consts::TAU).round_ties_even()as i32&0xffff)as u32
}
fn lane(origin:Centre,previous:&[Centre],fronts:&[fronts::Front],blind:f64,radius:f64)->Option<Pos>{
    let covers=|a,p|(blind..=radius).contains(&distance(a,p));
    fronts.iter().filter_map(|f|{
        let total=f.samples.len();
        let used=|p|previous.iter().any(|&a|covers(a,p));
        let mut count=0;let mut fresh=0;let mut old=0;
        let mut nearest=None;
        for &p in &f.samples{
            let already=used(p);
            old+=usize::from(already);
            if !covers(origin,p){continue}
            count+=1;fresh+=usize::from(!already);
            let rank=(already,distance(xy(f.gate),p).to_bits(),p);
            if nearest.is_none_or(|k|rank<k){nearest=Some(rank);}
        }
        let (_,_,sample)=nearest?;
        let q=f.line.iter().rev().copied().find(|&p|covers(origin,p)).unwrap_or(sample);
        let gain=2*old<total&&total<=2*(old+fresh);
        Some((!gain,std::cmp::Reverse((fresh as f64/total as f64).to_bits()),
             std::cmp::Reverse((count as f64/total as f64).to_bits()),f.arrival.to_bits(),q))
    }).min().map(|k|k.4)
}
fn ident(o:&Object)->Identity{(o.pointer_self,o.unique_id)}
impl Cannons{
    fn waiting(&mut self,o:&Object,f:u32)->bool{
        let key=ident(o);
        if self.aimed.contains(&key)||o.in_limbo{return false}
        if o.target_object!=0||o.current_mission==1{
            self.aimed.insert(key);self.pending.remove(&key);
            return false
        }
        if o.current_mission!=5{return false}
        if let Some(p)=self.pending.get(&key){
            if o.body_facing!=p.initial||o.body_facing==p.wanted{
                self.aimed.insert(key);self.pending.remove(&key);
                return false
            }
            if f.saturating_sub(p.frame)<30||p.tries>=3{return false}
        }
        true
    }
    fn admit(&mut self,o:&Object,f:u32,wanted:u32){
        let p=self.pending.entry(ident(o)).or_default();
        *p=Awaiting{frame:f,initial:o.body_facing,wanted,tries:p.tries+1};
    }
    fn update(&mut self,v:&View,mut send:impl FnMut(Order)->bool){
        let session=(v.snap.s.economy_session_id,v.h.self_);
        if self.session!=session{*self=Self{session,..Default::default()}}
        if !yes(get(&v.books.cfg.tactical,"Maneuver","DirectionCannons"))||
            !yes(get(&v.books.cfg.defense,"Settings","Enabled")){return}
        let buildings=v.own.iter().copied().filter(|o|o.object_type==6).collect::<Vec<_>>();
        let guns=buildings.iter().copied().filter(|o|v.w.name(o)=="GTGCAN").collect::<Vec<_>>();
        self.pending.retain(|id,_|guns.iter().any(|o|ident(o)==*id));
        let mut active=guns.iter().copied().filter(|o|self.waiting(o,v.f)).collect::<Vec<_>>();
        if active.is_empty()||v.w.nav.cells.is_empty(){return}
        let sites=buildings.iter().copied().filter(|o|!defense(&v.w.types[&o.pointer_technotypeclass])).collect::<Vec<_>>();
        let bases=v.enemy.iter().copied().filter(|o|o.object_type==6).collect::<Vec<_>>();
        if bases.is_empty()||sites.is_empty(){return}
        let front=fronts::Map::land(v,false).geometry(v,sites,bases.clone());
        let rules=&v.w.cfg.rules;
        let weapon=|slot| get(rules,"GTGCAN",slot);
        let radius=["Primary","Secondary","ElitePrimary","EliteSecondary"].into_iter()
            .map(|slot|number(get(rules,weapon(slot),"Range"))).fold(0.,f64::max);
        let blind=number(get(rules,weapon("Primary"),"MinimumRange"));
        let mut previous=guns.iter().copied().filter(|o|self.aimed.contains(&ident(o))||
            self.pending.contains_key(&ident(o))&&!active.iter().any(|a|ident(a)==ident(o)))
            .map(|o|center(v.w,o)).collect::<Vec<_>>();
        active.sort_by_key(|o|o.unique_id);
        for b in active{
            let origin=center(v.w,b);
            let goal=lane(origin,&previous,&front.fronts,blind,radius).map(xy)
                .or_else(||front.fronts.iter().min_by_key(|g|distance(origin,g.gate).to_bits()).map(|g|xy(g.gate)))
                .unwrap_or_else(||bases.iter().map(|o|center(v.w,o)).min_by_key(|p|(origin.0-p.0).hypot(origin.1-p.1).to_bits()).unwrap());
            let raw=bearing(origin,goal);
            if send(Order::unit(v.h.array_index,b,0x71).pos(raw as i32,0)){
                self.admit(b,v.f,raw);previous.push(origin);
            }
        }
    }
}
impl Brain{
    pub(crate) fn aim_cannons(&mut self,s:&Snap,send:impl FnMut(Order)->bool){
        if self.reading.frame!=Some(s.s.current_frame){return}
        let Some(h)=s.s.houses.iter().find(|h|h.self_==self.ptr&&controlled(h))else{return};
        if self.cannons.pending.is_empty()&&!s.s.objects.iter().any(|o|o.pointer_house==self.ptr&&o.object_type==6&&s.w.name(o)=="GTGCAN"){return}
        self.cannons.update(&View::build(s,h),send);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn early4_bearings_and_covered_gates(){
        assert_eq!([(0,-1),(1,0),(0,1),(-1,0),(1,1)].map(|p|bearing((0.,0.),xy(p))),[0,16384,32768,49152,24576]);
        let f=|p,q|fronts::Front{gate:p,primary:0,sites:vec![],samples:vec![p],line:vec![p,q],arrival:0.};
        let both=[f((-6,0),(-10,0)),f((6,0),(10,0))];
        assert_eq!(lane((0.,0.),&[(-11.,0.)],&both,3.,15.),Some((10,0)));
        assert_eq!(lane((0.,0.),&[],&[f((1,0),(1,1))],3.,15.),None);
        assert_eq!(lane((0.,0.),&[],&[f((3,0),(15,0))],3.,15.),Some((15,0)));
    }
    #[test]
    fn early4_guard_before_retry_and_release(){
        let mut c=Cannons::default();
        let mut b=Object{pointer_self:201,unique_id:870,..Default::default()};
        let mut issued=0;
        for (frame,mission,expect) in [(1,-1,0),(5,18,0),(50,5,1),(51,5,1),(82,5,2),(100,5,2),(140,5,2)] {
            b.current_mission=mission;
            if frame==100{b.body_facing=1200;}
            if c.waiting(&b,frame){c.admit(&b,frame,16384);issued+=1;}
            assert_eq!(issued,expect);
        }
        c.aimed.clear();b.target_object=123;
        assert!(!c.waiting(&b,141));
        b.target_object=0;
        assert!(!c.waiting(&b,145));
        b.unique_id+=1;
        for f in [146,176,206]{
            assert!(c.waiting(&b,f));
            assert!(c.waiting(&b,f)); // failed submission
            c.admit(&b,f,65535);
            assert!(!c.waiting(&b,f+29));
        }
        assert!(!c.waiting(&b,236));
        b.body_facing=65535;
        assert!(!c.waiting(&b,245));
        assert!(c.aimed.contains(&ident(&b)));
    }
}

#[cfg(test)]
#[test]
fn valley_sense_missing_slew(){
    use prost::Message;
    let Ok(root)=std::env::var("NX_EVIDENCE")else{return};
    let room=Path::new(&root).join("rooms/valley-sense");
    let read=|file:&str|std::fs::read(room.join(file)).unwrap();
    let before:serde_json::Value=serde_json::from_slice(&read("gun-check.json")).unwrap();
    assert_eq!(before["issued"],serde_json::json!([]));
    let map=NavalMapQuery::decode(&*read("map.pb")).unwrap();
    let t=GameState::decode(&*read("initial.pb")).unwrap();
    let mut w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&t,&map).unwrap();
    let meta=read("nx_building_specs.txt");
    let pid=std::str::from_utf8(meta.split(|&b|b==b'\t').nth(2).unwrap()).unwrap().parse().unwrap();
    w.refresh_specs(&room,pid,&t);
    let intel=Default::default();
    let mut guns=Cannons::default();
    let mut emitted=vec![];
    for r in before["observed"].as_array().unwrap(){
        let s=GameState::decode(&*read(&format!("gun-frames/{}.pb",r[0]))).unwrap();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let v=View::build(&snap,s.houses.iter().find(|h|h.array_index==3).unwrap());
        guns.update(&v,|q|{
            assert_eq!((q.seat,q.kind,q.target,q.flag,q.y),(3,0x71,0,0,0));
            emitted.push((v.f,q.heap,q.x));true
        });
    }
    println!("Old snapshots {}; orders {:?}",before["observed"].as_array().unwrap().len(),emitted);
    assert_eq!(serde_json::json!(emitted),before["expected"]);
    assert_eq!(emitted.len(),3);
}
