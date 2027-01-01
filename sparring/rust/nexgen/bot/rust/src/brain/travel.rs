use super::*;
use super::ground::{raw,mid,gap,xy};
use super::road::{self,cell,margin,destination,Hazards};
use super::expansion::Engine;

#[derive(Clone,Copy,PartialEq,Debug)]
enum Leg { Exit, Evade, Route }
#[derive(Default)]
pub(super) struct Travel{
    pos:Pos,
    pub since:u32,
    pub local:bool,
    pub shelter:bool,
    pub search_at:u32,
    issued:Option<(Pos,Leg,u32)>,
    turns:Vec<(Pos,u32)>,
    rejected:HashSet<Pos>,
}
#[derive(PartialEq,Debug)]
pub(super) enum Action{Proceed,Handled,Cornered}
// Like Navigation.can_start, admit an occupied vehicle source only
// for a dock or vehicle factory. Explicit factory exits use their own path.
fn mobile_start(v:&View,o:&Object)->bool{
    road::open(v,cell(raw(o)))||directions::can_exit(v,o)
}
impl Travel{
    pub fn start(o:&Object,f:u32)->Self{Self{pos:raw(o),since:f,..Default::default()}}
    pub fn rejected_order(&mut self,q:Order){
        if self.issued.is_some_and(|k|k.0==(q.x,q.y)){self.issued=None;}
    }
    fn observe(&mut self,at:Pos,f:u32){
        if gap(at,self.pos)>=0.35{self.pos=at;self.since=f;self.rejected.clear()}
        if let Some((goal,_,sent))=self.issued{
            if f.saturating_sub(sent.max(self.since))>=90 {self.rejected.insert(cell(goal));self.issued=None;}
        }
    }
    fn continuing(&self,v:&View,o:&Object,h:&Hazards,kind:Leg)->bool{
        let Some((goal,old,sent))=self.issued else{return false};
        let a=raw(o);
        old==kind&&mobile_start(v,o)&&gap(goal,a)>=0.8 && (v.f.saturating_sub(sent)<=90||o.current_mission==2)
            && destination(o).is_none_or(|p|road::safe(a,p,&h.zones))&&h.segment(a,goal)&&road::direct(v,a,goal)
    }
    fn valid(&self,v:&View,o:&Object,h:&Hazards,kind:Leg,answer:&ManeuverProbe)->Option<Pos>{
        // The DLL checks owner before setting valid, but echoes unit and UID only.
        if !answer.valid||!answer.reachable||answer.unit!=o.pointer_self||answer.unique_id!=o.unique_id||
            (answer.owner!=0 && answer.owner!=o.pointer_house){return None}
        let next=answer.waypoint?;
        let p=(next.x,next.y);
        let a=raw(o);
        if cell(p)==point(o)||self.rejected.contains(&cell(p))||!h.segment(a,p){return None}
        if kind==Leg::Exit {
            if !road::open(v,cell(p))||answer.distance_cells>gap(a,p)+2.{return None}
        }else if !mobile_start(v,o)||!road::direct(v,a,p)||answer.distance_cells>gap(a,p)+0.75{return None}
        Some(p)
    }
    fn issue(&mut self,v:&View,o:&Object,h:&Hazards,p:&mut Plan,io:&mut impl Engine,kind:Leg,pts:impl IntoIterator<Item=Pos>)->Result<bool>{
        if kind!=Leg::Exit&&!mobile_start(v,o){return Ok(false)}
        let mut seen=HashSet::new();
        let a=raw(o);
        let probes:Vec<_>=pts.into_iter().filter(|&to|seen.insert(to)&&!self.rejected.contains(&cell(to))&&cell(to)!=point(o)&&
            h.segment(a,to)&&(kind==Leg::Exit||road::direct(v,a,to))).take(8).map(|to|ManeuverProbe{
                unit:o.pointer_self,unique_id:o.unique_id,owner:o.pointer_house,goal:Some(xy(to)),max_cells:32.,..Default::default()
            }).collect();
        if probes.is_empty(){return Ok(false)}
        let (answer,latest)=io.probe(ManeuverQuery{probes,..Default::default()})?;
        let current;
        let view;
        let hazards;
        let (v,o,h)=if let Some(state)=latest.as_ref().filter(|s|s.current_frame>v.f){
            let Some(owner)=state.houses.iter().find(|x|x.self_==v.h.self_ && controlled(x))else{return Ok(false)};
            current=Snap::new(v.snap.intel,v.w,state,v.snap.ore,v.snap.masks,v.snap.min_ore,v.snap.markers.clone());
            view=View::build(&current,owner);
            let Some(car)=view.own.iter().copied().find(|x|x.pointer_self==o.pointer_self && x.unique_id==o.unique_id && !x.deployed&&!x.deploying)else{return Ok(false)};
            hazards=Hazards::new(&view,car,self.local,self.shelter);
            (&view,car,&hazards)
        }else{(v,o,h)};
        // A probe can finish after the vehicle enters a short backup
        // waypoint. Check higher-priority legs first. Never backtrack to
        // a lower choice after arrival or renew a completed factory exit.
        let reached=if cell(a)!=point(o){
            answer.probes.iter().position(|q|q.unit==o.pointer_self&&q.unique_id==o.unique_id
                &&q.valid&&q.reachable&&q.waypoint.is_some_and(|p|cell((p.x,p.y))==point(o)))
        }else{None};
        let limit=match reached{
            Some(_) if kind==Leg::Exit=>0,
            Some(i)=>i,
            None=>answer.probes.len(),
        };
        for candidate in &answer.probes[..limit]{
            if let Some(pos)=self.valid(v,o,h,kind,candidate){
                // Native 0x77 is idempotent in flight, but resolves to a
                // protected hold if a renewal executes after arrival.
                if self.issued.is_some_and(|(g,k,_)|g==pos&&k==kind)&&o.current_mission==2
                    && destination(o).is_some_and(|d|cell(d)==cell(pos)) && v.f.saturating_sub(self.since)<90 {
                    return Ok(true)
                }
                if kind==Leg::Evade{
                    if self.turns.len()>=6{self.turns.remove(0);}
                    self.turns.push((raw(o),v.f));
                }
                p.cancel_moves.push(o.pointer_self);
                p.orders.push(Order::unit(v.h.array_index,o,0x77).pos(pos.0,pos.1));
                self.issued=Some((pos,kind,v.f));
                return Ok(true)
            }
        }
        if reached.is_some(){
            self.observe(raw(o),v.f);
            self.issued=None;
            p.cancel_moves.push(o.pointer_self);
            return Ok(true)
        }
        Ok(false)
    }
    fn nearby(v:&View,o:&Object,radii:&[f64])->Vec<Pos>{
        let occupied:HashSet<_>=v.own.iter().filter(|x|x.object_type!=6 && x.pointer_self!=o.pointer_self).map(|x|point(x)).collect();
        let mut out:Vec<_>=clearance::circular(raw(o),radii,24).into_iter().filter(|&p|!occupied.contains(&cell(p))&&road::open(v,cell(p))).collect();
        out.sort_unstable();
        out
    }
    pub fn stop_unsafe(&mut self,v:&View,p:&mut Plan,o:&Object,h:&Hazards){
        let a=raw(o);
        if destination(o).is_some_and(|d|!road::safe(a,d,&h.zones)){
            let mut cmd=Order::unit(v.h.array_index,o,0x77).pos(a.0,a.1);
            cmd.z=0x484f4c44;
            self.issued=None;
            p.cancel_moves.push(o.pointer_self);
            p.orders.push(cmd);
        }
    }
    pub fn respond(&mut self,v:&View,p:&mut Plan,o:&Object,h:&Hazards,target:Option<Pos>,io:&mut impl Engine)->Result<Action>{
        let a=raw(o);
        let f=v.f;
        self.observe(a,f);
        if let Some(b)=road::factory(v,o){
            if f.saturating_sub(self.since)<180||self.issued.is_some_and(|(_,kind,t)|kind==Leg::Exit&&f.saturating_sub(t)<90){return Ok(Action::Handled)}
            let size=v.w.size(b.pointer_technotypeclass);
            let (x,y)=point(b);
            let out=mid((x+size.w+1,y+(size.h-1)/2));
            let mut pts=Self::nearby(v,o,&[2.,3.,5.]);
            pts.sort_by_key(|&q|(gap(q,out).to_bits(),gap(q,a).to_bits()));
            if !self.issue(v,o,h,p,io,Leg::Exit,pts)?{self.rejected.clear()}
            return Ok(Action::Handled)
        }
        let clearance=margin(a,&h.zones);
        if let Some(goal)=target.filter(|_|self.shelter){
            if cell(a)==cell(goal)||margin(goal,&h.zones)>=0. && (clearance>=0.||road::safe(a,goal,&h.zones)){return Ok(Action::Proceed)}
            self.stop_unsafe(v,p,o,h);return Ok(Action::Cornered)
        }
        let intercepted=target.is_some_and(|goal|h.zones.iter().any(|&(c,r)|gap(goal,c)<r&&gap(a,c)<r+10.));
        if clearance>2. && !intercepted{self.turns.clear();return Ok(Action::Proceed)}
        if self.turns.iter().take(self.turns.len().saturating_sub(2)).any(|&(q,t)|f.saturating_sub(t)<=360 && gap(q,a)<2.){
            self.turns.clear();
            self.stop_unsafe(v,p,o,h);return Ok(Action::Cornered)
        }
        if self.continuing(v,o,h,Leg::Evade){return Ok(Action::Handled)}
        let home=sites::base(v);
        let better=|q:&Pos|margin(*q,&h.zones)>clearance;
        if home!=(0,0)&&gap(a,home)>6.&&margin(home,&h.zones)>clearance{
            if let Some(path)=road::route(v,a,home,5.,&h.zones,None,4096){
                if self.issue(v,o,h,p,io,Leg::Evade,path.into_iter().take(10).rev().filter(better))?{return Ok(Action::Handled)}
            }
        }
        let mut pts=Self::nearby(v,o,&[8.,5.,3.,1.5]);
        pts.retain(better);
        let rank=|&q:&Pos|{let m=margin(q,&h.zones);(gap(q,home)-m,-m)};
        pts.sort_by(|a,b|rank(a).partial_cmp(&rank(b)).unwrap());
        if self.issue(v,o,h,p,io,Leg::Evade,pts)?{return Ok(Action::Handled)}
        self.stop_unsafe(v,p,o,h);
        Ok(Action::Cornered)
    }
    pub fn advance(&mut self,v:&View,p:&mut Plan,o:&Object,h:&Hazards,goal:Pos,io:&mut impl Engine)->Result<bool>{
        if !mobile_start(v,o){self.stop_unsafe(v,p,o,h);return Ok(false)}
        if self.continuing(v,o,h,Leg::Route){return Ok(true)}
        if self.shelter&&self.issue(v,o,h,p,io,Leg::Route,[goal])?{return Ok(true)}
        if let Some(path)=road::route(v,raw(o),goal,0.,&h.zones,None,12000){
            if self.issue(v,o,h,p,io,Leg::Route,path.into_iter().take(10).rev())?{return Ok(true)}
        }
        self.stop_unsafe(v,p,o,h);Ok(false)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn watch_actual_displacement_and_rejections(){
        let mut t=Travel{pos:(0,0),since:30,issued:Some(((4000,4000),Leg::Route,40)),..Default::default()};
        t.observe((89,0),129);assert!(t.issued.is_some());
        t.observe((89,0),130);assert!(t.issued.is_none());assert!(t.rejected.contains(&(15,15)));
        t.observe((90,0),131);assert_eq!(t.since,131);assert!(t.rejected.is_empty());
    }
}
