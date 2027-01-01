use super::*;
use super::{ground::{gap,raw},profiles::{Profile,Arm,Effect}};

pub(super) fn target_domain(u:&Object)->i32{
    if u.combat_telemetry_version==0{u.movement_domain}
    else if u.airborne{3}else if u.movement_domain==2{2}else{1}
}
// New captures include the physical control interval, including the initial
// pickup and descent, independent of the victim's current mission. Retain
// the original airborne Hunt test for snapshots lacking that information.
pub(super) fn lifted(u:&Object)->bool{
    u.magnetic_motion || (u.maneuver_telemetry_version<2 && u.airborne &&
        u.movement_domain==1 && u.current_mission==15 && u.object_type==1)
}
pub(super) fn magnetic(w:&World,u:&Object)->bool{
    u.has_locomotor_attack||w.profile(u).is_some_and(|p|p.weapons.iter().any(|a|a.kind==Effect::Magnetic))
}
pub(super) fn beam_active(s:&Snap,u:&Object)->bool{
    if u.locomotor_target==0 || !magnetic(s.w,u) {return false}
    let Some(t)=s.index.get(&u.locomotor_target).copied().or_else(||{
        s.filtered_lifts.iter().find_map(|&(uid,owner,t)|
            (u.unique_id==uid&&u.pointer_house==owner&&t.pointer_self==u.locomotor_target).then_some(t))
    })else{return false};
    // Locomotor links are transient. Recheck both ends in the *same* map,
    // leaving normal targeting, unrelated units and other roles available.
    if t.locomotor_source!=u.pointer_self || !t.magnetic_motion || t.health<=0 ||
        !matches!(t.object_type,1|2) || t.pointer_house==u.pointer_house {return false}
    s.s.houses.iter().any(|h|h.self_==u.pointer_house &&
        matches!(directions::owner_assignment(s.w,h,s.w.name(u),s.allies.cohort(s.s,h).len()>1)
            .split(',').next(),Some("YURITANK"|"NESTMOV")) &&
        s.s.houses.iter().any(|owner|owner.self_==t.pointer_house &&
            (0..32).contains(&owner.array_index) && h.allies_mask&(1<<owner.array_index)==0))
}
pub(super) fn magnetic_lock(s:&Snap,u:&Object)->bool{lifted(u)||beam_active(s,u)}
// Both conditions reserve commands. Only magnetic movement changes weapon
// availability and formation forecasts. Gas does not erase an enemy threat.
pub(super) fn order_locked(s:&Snap,u:&Object)->bool{u.berserk||magnetic_lock(s,u)}
pub(super) fn accepts(a:&Profile,b:&Profile,v:&Object,domain:i32,w:&Arm)->bool{
    if a.behavior=="TELE"&&w.slot==1&&w.kind!=Effect::Magnetic&&v.object_type!=6{return false}
    if domain==3{return w.aa}
    if !w.ag||a.naval==1&&w.slot!=usize::from(b.underwater){return false}
    if domain==2{
        if a.naval==6||b.underwater&&a.naval==0||!b.underwater&&a.naval==2{return false}
        let slot=match a.naval{
            2 if a.behavior=="ASW"=>Some(0),
            2 if b.underwater=>Some(1),
            3 if b.organic=>Some(1),
            4=>Some(usize::from(!b.organic)),
            5|7=>Some(0),
            _=>None
        };
        if slot.is_some_and(|n|n!=w.slot){return false}
    }else if a.land==1||(a.land==2||a.naval==7)&&w.slot!=1{return false}
    !(matches!(a.reg.as_str(),"DOG"|"ADOG")&&!b.infantry||
      w.kind==Effect::Control&&b.immune||w.kind==Effect::Parasite&&!b.organic&&!b.parasiteable)
}
impl World{
    pub(super) fn eligible(&self,u:&Object,v:&Object)->Vec<Arm>{
        if lifted(u){return vec![]}
        let(Some(p),Some(q))=(self.profile(u),self.profile(v))else{return vec![]};
        let domain=if v.object_type==6&&!(v.combat_telemetry_version>0&&v.airborne)&&yes(self.catalog.get(&q.reg,"Naval")){2}else{target_domain(v)};
        p.weapons.iter().filter(|arm|accepts(&p,&q,v,domain,arm)&&if u.object_type==6 {arm.engages(q.armor,u,v)}else{arm.effective(q.armor,armor::FIRE)}
            &&(arm.kind!=Effect::Magnetic || match v.object_type {
                1 => target_domain(v)!=3,
                2 => domain==1 && !v.airborne && !lifted(v) &&
                    gap(raw(u),raw(v))>=number(self.catalog.get(&arm.name,"MinimumRange")),
                _ => false,
            })).cloned().collect()
    }
    pub(super) fn clear_shot(&self,u:&Object,from:Pos,v:&Object,goal:Pos,w:&Arm)->bool{
        if target_domain(u)==3||target_domain(v)==3{return true}
        let contact=matches!(self.name(u),"DOG"|"ADOG"|"DRON"|"SQD");
        if !w.cliffs&&!contact{return true}
        let a=road::cell(from);let b=road::cell(goal);
        !self.nav.cliff(a,b,u.on_bridge,v.on_bridge)&&(!contact||!self.nav.cliff(b,a,v.on_bridge,u.on_bridge))
    }
}
pub(super) struct Battery<'a>{
    pub tower:&'a Object,pub origin:Pos,arms:Vec<Arm>,pub radius:f64,
}
fn ratio(a:Pos,b:Pos,i:usize,n:usize)->(f64,f64){
    (a.0 as f64+(b.0-a.0)as f64*i as f64/n as f64,a.1 as f64+(b.1-a.1)as f64*i as f64/n as f64)
}
fn length(a:Pos,b:(f64,f64))->f64{(b.0-a.0 as f64).hypot(b.1-a.1 as f64)/256.}
pub(super) fn nearest(a:(f64,f64),b:(f64,f64),p:(f64,f64))->f64{
    let (x,y)=(b.0-a.0,b.1-a.1);let n=x*x+y*y;
    let t=if n>0.{(((p.0-a.0)*x+(p.1-a.1)*y)/n).clamp(0.,1.)}else{0.};
    (a.0+t*x-p.0).hypot(a.1+t*y-p.1)/256.
}
pub(super) struct Exposure<'a>{
    world:&'a World,unit:&'a Object,pub towers:Vec<Battery<'a>>,
    pub radiation:Vec<((f64,f64),f64)>,
}
impl<'a> Exposure<'a>{
    pub fn new(v:&View<'a>,u:&'a Object)->Self{
        let w=v.w;
        let towers=v.enemy.iter().filter(|o|o.object_type==6).filter_map(|&o|{
            let arms=v.cached_eligible(o,u);
            if arms.is_empty(){return None}
            let radius=arms.iter().map(|a|if a.range<0.{f64::INFINITY}else{a.range}).fold(0.,f64::max);
            Some(Battery{tower:o,origin:w.catalog.origin(o,w.name(o)),arms,radius})
        }).collect();
        let n=w.name(u);
        let immune=if u.maneuver_telemetry_version>0{u.immune_radiation}else{yes(w.catalog.get(n,"ImmuneToRadiation"))};
        let special=|s:&str|matches!(s,"DESO"|"SNIPE"|"GHOST"|"TANY");
        let anti=special(n)||matches!(n,"FV"|"BFRT")&&v.snap.s.objects.iter().any(|p|p.transporter==u.pointer_self&&special(w.name(p)));
        let mut radiation=vec![];
        let history=v.maneuver_contacts.borrow();
        if history.as_ref().is_none_or(|t|t.owners.contains(&u.pointer_house))&&u.object_type!=6&&u.movement_domain==1&&!u.is_harvester&&!immune&&!anti&&n!="YTNK"&&
                !(matches!(n,"HTNK"|"MTNK"|"LTNK")&&u.veterancy>=2.){
            for &e in v.enemy.iter().filter(|o|w.name(o)=="DESO"){
                let mut secondary=w.catalog.get("DESO","Secondary");
                let elite=w.catalog.get("DESO","EliteSecondary");
                if e.veterancy>=2.&&!elite.is_empty(){secondary=elite;}
                let r=number(w.catalog.get(w.catalog.get(secondary,"Warhead"),"CellSpread"));
                if r<=0.{continue}
                let pos=raw(e);radiation.push(((pos.0 as f64,pos.1 as f64),r+0.75));
                let previous=match history.as_ref(){
                    Some(turn)=>turn.previous.get(&e.pointer_self),
                    None=>w.contacts.get(&(e.pointer_self,e.unique_id)),
                };
                if let Some(&(last,p))=previous{
                    if last<v.f&&v.f-last<=600{
                        let dx=(pos.0-p.0)as f64*45./(v.f-last)as f64;
                        let dy=(pos.1-p.1)as f64*45./(v.f-last)as f64;
                        let len=dx.hypot(dy);let scale=(768./len).min(1.);
                        if len>128.{radiation.push(((pos.0 as f64+dx*scale,pos.1 as f64+dy*scale),r+0.75));}
                    }
                }
            }
            if v.f.abs_diff(w.rad_frame)<=120{
                radiation.extend(w.radiation.iter().filter(|s|s.frames_left>0&&s.level>0).map(|s|((s.x as f64,s.y as f64),s.radius+0.75)));
            }
        }
        Self{world:w,unit:u,towers,radiation}
    }
    pub fn covered(&self,t:&Battery,p:(f64,f64),margin:f64)->bool{
        let d=length(t.origin,p);
        d<=t.radius+margin&&t.arms.iter().any(|a|(a.range<0.||d<=a.range.max(0.)+margin)&&
            self.world.clear_shot(t.tower,raw(t.tower),self.unit,(p.0 as i32,p.1 as i32),a))
    }
    pub fn defended(&self)->bool{!self.towers.is_empty()}
    pub fn clear(&self,p:(f64,f64))->bool{!self.towers.iter().any(|t|self.covered(t,p,0.125))}
    pub fn point(&self,p:Pos)->bool{
        self.radiation.iter().all(|&(o,r)|length(p,o)>=r)&&!self.towers.iter().any(|t|self.covered(t,(p.0 as f64,p.1 as f64),0.125))
    }
    pub fn segment(&self,a:Pos,b:Pos)->bool{
        self.to_point(a,(b.0 as f64,b.1 as f64))
    }
    pub fn to_point(&self,a:Pos,b:(f64,f64))->bool{self.margin(a,b,0.125)}
    pub fn margin(&self,a:Pos,b:(f64,f64),margin:f64)->bool{
        let dx=b.0-a.0 as f64;let dy=b.1-a.1 as f64;
        let norm=(dx*dx+dy*dy).max(1.);
        self.towers.iter().all(|t|{
            let x=(t.origin.0-a.0)as f64;let y=(t.origin.1-a.1)as f64;
            // Omit only batteries outside the entire segment's bounding
            // rectangle, retaining one lepton of slack at range boundaries.
            let extent=(t.radius+margin)*256.+1.;
            if x.abs()>dx.abs()+extent||y.abs()>dy.abs()+extent{return true}
            let r=((dx*x+dy*y)/norm).clamp(0.,1.);
            if (x-r*dx).hypot(y-r*dy)/256.>t.radius+margin{return true}
            let initial=gap(a,t.origin);let exposed=self.covered(t,(a.0 as f64,a.1 as f64),margin);
            let n=((length(a,b)*4.).ceil() as usize).max(1);
            (0..=n).all(|i|{
                let p=(a.0 as f64+dx*i as f64/n as f64,a.1 as f64+dy*i as f64/n as f64);
                exposed&&length(t.origin,p)>=initial-0.01||!self.covered(t,p,margin)})
        })
    }
    pub fn rad_segment(&self,a:Pos,b:Pos)->bool{self.rad_to(a,(b.0 as f64,b.1 as f64))}
    pub fn rad_to(&self,a:Pos,b:(f64,f64))->bool{
        self.radiation.iter().all(|&(pos,r)|{
            let initial=length(a,pos);let closest=nearest((a.0 as f64,a.1 as f64),(b.0 as f64,b.1 as f64),pos);
            if initial>=r{closest>=r-0.001}else{closest>=initial-0.01}
        })
    }
}

#[test]
fn reference_eligible_slots(){
    use prost::Message;
    use std::io::Read;
    fn decode(bytes:&[u8])->Vec<u8>{
        let mut d=Vec::new();
        flate2::read::GzDecoder::new(bytes).read_to_end(&mut d).unwrap();d
    }
    let mut w=expansion::tests::fixture_world();
    w.historical_inputs();
    let types=GameState::decode(&*decode(include_bytes!("profile_cases.pb.gz"))).unwrap();
    w.types=types.object_types.into_iter().map(|t|(t.pointer_self,t)).collect();
    let s=GameState::decode(&*decode(include_bytes!("fire_actors.pb.gz"))).unwrap();
    let ids:Vec<usize>=serde_json::from_slice(&decode(include_bytes!("fire_targets.json.gz"))).unwrap();
    let masks=decode(include_bytes!("fire_eligible.bin.gz"));
    assert_eq!(ids.len()*s.objects.len(),133504);
    assert_eq!(masks.len(),2*ids.len()*s.objects.len());
    for(i,u)in s.objects.iter().enumerate(){
        let profile=w.profile(u);
        for(j,&k)in ids.iter().enumerate(){
            let v=&s.objects[k];let weapons=w.eligible(u,v);
            let mut mask=0u16;
            if let Some(a)=&profile{
                for (i,a)in a.weapons.iter().enumerate(){
                    if weapons.iter().any(|w|a.name==w.name&&a.slot==w.slot){mask|=1<<i}
                }
            }
            let offset=2*(i*ids.len()+j);
            assert_eq!(mask,u16::from_le_bytes([masks[offset],masks[offset+1]]),"{} -> {} ({i} {k})",w.name(u),w.name(v));
        }
    }
}

impl World{
    pub(super) fn in_range(&self,u:&Object,v:&Object)->bool{
        let length=gap(self.catalog.origin(u,self.name(u)),raw(v));
        self.eligible(u,v).iter().any(|a|(a.range<0.||length<=a.range)&&self.clear_shot(u,raw(u),v,raw(v),a))
    }
}
impl Snap<'_>{
    pub(super) fn participant(&self,o:&Object)->bool{
        if lifted(o){return false}
        if !matches!(self.w.behavior(self.w.name(o)),"HARV"|"HORV"|"SMIN"|"YAREFN"){return true}
        let Some(&t)=self.index.get(&o.target_object)else{return false};
        if !live(o)||!live(t)||o.transporter!=0||t.transporter!=0||o.pointer_house==t.pointer_house{return false}
        let house=|p|self.s.houses.iter().find(|h|h.self_==p&&!h.defeated&&(0..32).contains(&h.array_index));
        let(Some(a),Some(b))=(house(o.pointer_house),house(t.pointer_house))else{return false};
        if a.allies_mask&(1<<b.array_index)!=0||b.allies_mask&(1<<a.array_index)!=0{return false}
        o.current_mission==1||(o.current_mission==2&&o.opportunity_fire||matches!(o.current_mission,5|6|11|14|15|25|29))&&self.w.in_range(o,t)
    }
}

#[cfg(test)]
#[test]
fn magnetic_ownership_and_landing_follow_live_links(){
    use prost::Message;
    let Some(path)=std::env::var_os("NX_EVIDENCE")else{return};
    let d=Path::new(&path).join("rooms/lan23-economy");
    let load=|n:&str|std::fs::read(d.join(n)).unwrap();
    let init=GameState::decode(&*load("initial.pb")).unwrap();
    let map=NavalMapQuery::decode(&*load("map.pb")).unwrap();
    let w=World::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&init,&map).unwrap();
    let mut s=GameState::decode(&*load("mag23-air.pb")).unwrap();
    let ground=GameState::decode(&*load("mag23-resume.pb")).unwrap();
    let ix=|uid|s.objects.iter().position(|u|u.unique_id==uid).unwrap();
    let m=ix(1073769);let t=ix(1073621);
    let a=s.objects[m].pointer_self;let b=s.objects[t].pointer_self;
    assert!(s.objects[t].airborne && s.objects[t].current_mission==5);
    assert_eq!(s.objects[m].target_object,b);
    let check=|s:&GameState,actor:bool,victim:bool|{
        let intel=Default::default();
        let snap=Snap::new(&intel,&w,s,&[],[0;4],0,vec![]);
        let u=snap.index[&a];let v=snap.index[&b];
        assert_eq!(beam_active(&snap,u),actor);
        assert_eq!(lifted(v),victim);
        assert!(!lifted(u));
        for (o,pause) in [(u,actor),(v,victim)] {
            let h=s.houses.iter().find(|h|h.self_==o.pointer_house).unwrap();
            let brain=Brain::new(h.array_index,h.self_);
            let q=Order{op:7,kind:0x77,seat:h.array_index,actor:o.pointer_self,heap:o.unique_id,..Default::default()};
            assert_eq!(brain.keep_deferred(&snap,q,s.current_frame),!pause);
        }
    };
    // Reproduce the old published state. The attack target alone cannot
    // distinguish a live beam from an ordinary targeting order.
    check(&s,false,false);
    for &i in &[m,t]{s.objects[i].maneuver_telemetry_version=2;}
    s.objects[m].locomotor_target=b;
    check(&s,false,false);
    s.objects[t].magnetic_motion=true;
    s.objects[t].locomotor_source=a;
    for height in [true,false] {
        s.objects[t].airborne=height;
        check(&s,true,true);
        assert!(!lifted(&Object{airborne:true,object_type:2,movement_domain:3,current_mission:15,..Default::default()}));
    }
    let mut aircraft=s.clone();
    aircraft.objects[t].object_type=2;
    aircraft.objects[t].movement_domain=3;
    aircraft.objects[t].pointer_technotypeclass=w.ids["BEAG"];
    aircraft.objects[t].combat_telemetry_version=1;
    check(&aircraft,true,true);
    let origin=raw(&aircraft.objects[m]);
    aircraft.objects[t].coordinates=Some(ground::xy((origin.0+6*256,origin.1)));
    aircraft.objects[t].magnetic_motion=false;
    aircraft.objects[t].locomotor_source=0;
    for airborne in [false,true]{
        aircraft.objects[t].airborne=airborne;
        assert_eq!(w.eligible(&aircraft.objects[m],&aircraft.objects[t]).iter().any(|x|x.kind==Effect::Magnetic),!airborne);
    }
    aircraft.objects[t].airborne=false;
    aircraft.objects[t].coordinates=Some(ground::xy((origin.0+256,origin.1)));
    assert!(!w.eligible(&aircraft.objects[m],&aircraft.objects[t]).iter().any(|x|x.kind==Effect::Magnetic));
    // The native pickup can briefly remove the victim from the map.
    s.objects[t].on_map=false;
    let intel=Default::default();
    let pickup=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
    assert!(beam_active(&pickup,pickup.index[&a]));
    s.objects[t].on_map=true;
    s.objects[t].locomotor_source=0;
    check(&s,false,true);
    s.objects[t].magnetic_motion=false;
    check(&s,false,false);
    s.objects[t].airborne=true;
    s.objects[t].current_mission=15;
    check(&s,false,false);
    s.objects[t].maneuver_telemetry_version=1;
    check(&s,false,true);
    check(&ground,false,false);
}

impl View<'_> {
    #[inline]
    pub(super) fn can_aim(&self,actor:&Object,target:u32)->bool {
        self.unrecognized.is_empty() || !self.unrecognized.contains(&(actor.pointer_house,target))
    }
    #[inline]
    pub(super) fn eligible(&self,u:&Object,t:&Object)->Vec<Arm>{
        if (t.disguised||t.cloak_state==2) && !self.can_aim(u,t.pointer_self){return Vec::new()}
        self.cached_eligible(u,t)
    }
    // Exposure already knows the opposing tower. Keep the same visibility
    // policy as World::eligible, independent of the actor's target lock.
    fn cached_eligible(&self,u:&Object,t:&Object)->Vec<Arm>{
        // Match only objects owned by this snapshot. A simulated position or
        // deployment can share both the pointer ID and the unique ID.
        let objects=self.snap.s.objects.as_ptr_range();
        let a=u as *const Object;
        let b=t as *const Object;
        if !objects.contains(&a)||!objects.contains(&b){return self.w.eligible(u,t)}
        let key=(a as usize,b as usize);
        if let Some(arms)=self.weapon_pairs.borrow().get(&key){return arms.clone()}
        let arms=self.w.eligible(u,t);
        // Cache eligibility only. The directional terrain check is per shot.
        let mut pairs=self.weapon_pairs.borrow_mut();
        if pairs.len()<4096{pairs.insert(key,arms.clone());}
        arms
    }
    #[inline]
    pub(super) fn in_range(&self,u:&Object,t:&Object)->bool{
        if (t.disguised||t.cloak_state==2)&&!self.can_aim(u,t.pointer_self){return false}
        let length=gap(self.w.catalog.origin(u,self.w.name(u)),raw(t));
        self.cached_eligible(u,t).iter().any(|a|(a.range<0.||length<=a.range)&&self.w.clear_shot(u,raw(u),t,raw(t),a))
    }
}
