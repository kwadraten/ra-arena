use super::*;
use super::ground::{raw,mid,gap};
use std::{cmp::Reverse,collections::BinaryHeap};
pub(super) type Zones=Vec<(Pos,f64)>;
pub(super) fn cell(p:Pos)->Pos{(p.0.div_euclid(256),p.1.div_euclid(256))}
pub(super) fn nearest(a:Pos,b:Pos,p:Pos)->f64{
    let (dx,dy)=((b.0-a.0) as f64,(b.1-a.1) as f64);
    let (x,y)=((p.0-a.0) as f64,(p.1-a.1) as f64);
    let t=((x*dx+y*dy)/(dx*dx+dy*dy).max(1.)).clamp(0.,1.);
    (x-dx*t).hypot(y-dy*t)/256.
}
pub(super) fn safe(a:Pos,b:Pos,zones:&[(Pos,f64)])->bool{
    zones.iter().all(|&(p,r)|{
        let dot=(a.0-p.0) as i64*(b.0-a.0) as i64+(a.1-p.1) as i64*(b.1-a.1) as i64;
        let start=gap(a,p);
        nearest(a,b,p)>=r || start<r && dot>=0 && gap(b,p)>start
    })
}
pub(super) fn margin(a:Pos,zones:&[(Pos,f64)])->f64{
    zones.iter().map(|&(p,r)|gap(a,p)-r).fold(f64::INFINITY,f64::min)
}
pub(super) fn destination(o:&Object)->Option<Pos>{o.destination.map(|c|(c.x,c.y)).filter(|&p|p!=(0,0))}
pub(super) fn origin(w:&World,o:&Object)->Pos{
    w.catalog.origin(o,w.name(o))
}
fn pursuit(o:&Object,car:&Object,speed:f64,chase:f64,reach:f64,exposed:f64,local:bool)->f64{
    let mut r=reach+2.;
    if o.object_type==6{return r}
    let a=raw(o);let b=raw(car);
    let approaching=o.target_object==car.pointer_self || matches!(o.current_mission,1|2)&&destination(o).is_some_and(|d|{
        let dot=(d.0-a.0) as i64*(b.0-a.0) as i64+(d.1-a.1) as i64*(b.1-a.1) as i64;
        dot>0 && nearest(a,d,b)<=r+speed
    });
    if approaching{r+=2.*chase+speed}
    else if local{return r}
    else if matches!(o.current_mission,1|2)||chase>speed{r+=chase}
    r+=(chase-speed).max(0.)*exposed;
    if approaching{r}else{r.min(reach+22.)}
}
pub(super) fn factory<'a>(v:&'a View,car:&Object)->Option<&'a Object>{
    v.own.iter().copied().find(|o| o.object_type==6 && get(&v.w.cfg.rules,v.w.name(o),"Factory").eq_ignore_ascii_case("UnitType") &&
        clearance::bounds_distance(raw(car),point(o),v.w.size(o.pointer_technotypeclass))==0.)
}
#[derive(Default)]
pub(super) struct Hazards{
    pub zones:Zones,
    pub radiation:Zones,
}
impl Hazards{
    pub fn new(v:&View,car:&Object,local:bool,shelter:bool)->Self{
        let w=v.w;
        let cfg=&w.cfg.rules;
        let speed=number(get(cfg,w.name(car),"Speed"));
        let cover=v.own.iter().filter(|o|o.object_type==6).map(|b|gap(raw(car),raw(b))).fold(20.,f64::min);
        let exposed=cover/speed.max(1.);
        let mut out=Self::default();
        let vulnerable=car.movement_domain==1 && !car.immune_radiation && !yes(get(cfg,w.name(car),"ImmuneToRadiation"));
        if vulnerable && v.f.abs_diff(w.rad_frame)<=120 {
            out.radiation.extend(w.radiation.iter().filter(|s|s.frames_left>0&&s.level>0).map(|s|((s.x,s.y),s.radius+0.75)));
        }
        for &o in &v.enemy{
            let id=w.name(o);
            if vulnerable && id=="DESO"{
                let mut s=get(cfg,id,"EliteSecondary");
                if o.veterancy<2. || s.is_empty(){s=get(cfg,id,"Secondary")}
                let r=number(get(cfg,get(cfg,s,"Warhead"),"CellSpread"));
                if r>0.{
                    out.radiation.push((raw(o),r+0.75));
                    if let Some(&(f,p))=w.contacts.get(&(o.pointer_self,o.unique_id)){
                        if f<v.f && v.f-f<=600{
                            let (x,y)=raw(o);
                            let dt=45./(v.f-f) as f64;
                            let (dx,dy)=((x-p.0) as f64*dt,(y-p.1) as f64*dt);
                            let l=dx.hypot(dy);
                            if l>128.{
                                let k=(768./l).min(1.);
                                out.radiation.push(((x+(dx*k).round() as i32,y+(dy*k).round() as i32),r+0.75));
                            }
                        }
                    }
                }
            }
            let reach=w.eligible(o,car).iter().map(|a|a.range.max(0.)).fold(0.,f64::max);
            if reach<=0.{continue}
            let radius=if shelter{reach}else{pursuit(o,car,speed,number(get(cfg,id,"Speed")),reach,exposed,local)};
            out.zones.push((origin(w,o),radius));
        }
        out
    }
    pub fn segment(&self,a:Pos,b:Pos)->bool{
        safe(a,b,&self.zones)&&self.radiation.iter().all(|&(p,r)|{
            let d=gap(a,p);
            nearest(a,b,p)>=if d>=r {r-0.001}else{d-0.01}
        })
    }
}
pub(super) fn open(v:&View,p:Pos)->bool{
    !v.w.trees.contains(&p)&&!v.snap.occupied.contains(&p)&&v.w.nav.idx.get(&p).is_some_and(|&i|v.w.ground.land[i as usize])
}
pub(super) fn direct(v:&View,a:Pos,b:Pos)->bool{
    let count=(gap(a,b)*3.).ceil().max(1.) as i64;
    let mut last=cell(a);
    let Some(&mut_i)=v.w.nav.idx.get(&last) else{return false};
    let mut index=mut_i as usize;
    if !v.w.ground.land[index] {return false}
    for i in 1..=count{
        let p=cell((((a.0 as i64*count+(b.0-a.0) as i64*i)/count) as i32,
                    ((a.1 as i64*count+(b.1-a.1) as i64*i)/count) as i32));
        if p==last{continue}
        let Some(&j)=v.w.nav.idx.get(&p) else{return false};
        if v.w.trees.contains(&p) || v.snap.occupied.contains(&p) || !v.w.ground.edges[index].iter().any(|&(k,_)|k==j as usize){return false}
        last=p;index=j as usize;
    }
    true
}
pub(super) fn route(v:&View,from:Pos,goal:Pos,stop:f64,zones:&[(Pos,f64)],goals:Option<&HashSet<Pos>>,limit:usize)->Option<Vec<Pos>>{
    let w=v.w;
    let nav=&w.nav;
    let start=*nav.idx.get(&cell(from))? as usize;
    if !w.ground.land[start]||zones.iter().any(|&(p,r)|gap(from,p)>=r&&gap(goal,p)+stop+0.5<r){return None}
    // Construction vehicles also avoid neutral structures and trees.
    let plan = jump::Route {
        from, goal:(goal.0 as f64,goal.1 as f64), stop, ends:goals,
        limit:f64::INFINITY, cap:limit,
    };
    if let Ok(path) = plan.checked(v,|a,b|open(v,cell(b)) && safe(a,b,zones)) {
        return path;
    }
    let left=|p| (gap(mid(p),goal)-stop).max(0.);
    let mut pending=BinaryHeap::new();
    let mut best=HashMap::new();
    best.insert(start,0.);
    let mut parent=HashMap::new();
    pending.push(Reverse((left(nav.cells[start]).to_bits(),0u64,nav.cells[start],start)));
    let mut n=0;
    while let Some(Reverse((_,bits,p,mut i)))=pending.pop(){
        let cost=f64::from_bits(bits);
        if best[&i]!=cost{continue}
        if n>=limit{break}
        n+=1;
        if goals.map_or_else(||left(p)<=0.5,|g|g.contains(&p)){
            let mut path=vec![];
            while i!=start{path.push(mid(nav.cells[i]));i=parent[&i];}
            path.reverse();
            return Some(path)
        }
        for &(j,step) in &w.ground.edges[i]{
            let next=nav.cells[j];let total=cost+step;
            if best.get(&j).is_some_and(|&b|b<=total)||w.trees.contains(&next)||v.snap.occupied.contains(&next){continue}
            if !safe(if i==start{from}else{mid(p)},mid(next),zones){continue}
            parent.insert(j,i);best.insert(j,total);
            pending.push(Reverse(((total+left(next)).to_bits(),total.to_bits(),next,j)));
        }
    }
    None
}
#[cfg(test)]
mod tests{
    use super::*;
    use ground::xy;
    #[test]
    fn exit_circle_must_increase_distance(){
        let z=[((0,0),4.)];
        assert!(safe((256,0),(512,0),&z));
        assert!(!safe((256,0),(-768,0),&z));
        assert!(!safe((-1280,0),(1280,0),&z));
        assert!(safe((-1280,1024),(1280,1024),&z));
    }
    #[test]
    fn disk_on_short_crossing_leg_is_not_a_pursuer(){
        let car=Object{pointer_self:45,coordinates:Some(xy((25600,25600))),..Default::default()};
        let mut e=Object{current_mission:2,coordinates:Some(xy((0,25600))),destination:Some(xy((15360,25600))),..Default::default()};
        assert_eq!(pursuit(&e,&car,4.,8.,6.,5.,true),8.);
        assert_eq!(pursuit(&e,&car,4.,8.,6.,5.,false),28.);
        e.destination=Some(xy((25600,25600)));
        assert_eq!(pursuit(&e,&car,4.,8.,6.,5.,false),48.);
    }
}
