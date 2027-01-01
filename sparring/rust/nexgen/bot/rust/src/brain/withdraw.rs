use super::*;
use super::super::timing;
use std::collections::VecDeque;
use std::f64::consts::PI;
type Key=(Ptr,u32);
type Slots=BTreeMap<Ptr,Vector>;
type Heading=(Vector,Vector);
type Towers=Vec<(Ptr,u32,Pos,usize)>;
type Threats<'a>=Vec<(&'a Object,f64)>;
#[derive(Default,Clone)]
pub(super) struct Fallback{pub(super) corners:corner::Escapes, pub goals:HashMap<Ptr,(u32,String,Vector,u32)>}
#[derive(Clone,Debug,Default)]
pub(super) struct Departure{
    pub path:Option<Leg>,pub threats:Vec<Key>,pub checked:u32,pub reason:String,progress:HashMap<Key,Arrival>,
}
#[derive(Clone,Debug)]
struct Arrival{goal:Vector,best:f64,frame:u32,done:bool}
#[derive(Clone,Debug)]
pub(super) struct Leg{
    pub(super) reason:String,keys:HashSet<Key>,pub anchor:Vector,heading:Vector,distance:f64,origin:Vector,slots:Slots,
    pub exposed:bool,towers:Towers,pub routed:bool,progress:u32,best:f64,limits:HashMap<Ptr,f64>,escort:HashMap<Key,f64>,native:Option<Vector>,
}
pub(super) fn vector(p:Pos)->Vector{(p.0 as f64,p.1 as f64)}
pub(super) fn coordinates(p:Vector)->Pos{(p.0 as i32,p.1 as i32)}
pub(super) fn length(a:Vector,b:Vector)->f64{(a.0-b.0).hypot(a.1-b.1)/256.}
pub(super) fn forward(a:Vector,b:Vector)->Vector{
    let (x,y)=(b.0-a.0,b.1-a.1);let n=x.hypot(y).max(1.);(x/n,y/n)
}
pub(super) fn shift(a:Vector,h:Vector,dist:f64)->Vector{(a.0+h.0*dist*256.,a.1+h.1*dist*256.)}
pub(super) fn home<'a>(v:&View<'a>,u:&Object)->Option<&'a Object>{
    home_with_port(v,u,false)
}
pub(super) fn home_with_port<'a>(v:&View<'a>,u:&Object,naval:bool)->Option<&'a Object>{
    let mut choices:Vec<_>=v.snap.s.objects.iter().filter(|o|live(o)&&o.object_type==6&&contact::shared(v,v.h.self_,o.pointer_house)).collect();
    if naval&&choices.iter().any(|o|yes(v.w.catalog.get(v.w.name(o),"Naval"))){
        choices.retain(|o|yes(v.w.catalog.get(v.w.name(o),"Naval")));
    }
    choices.sort_by_key(|o|(gap(raw(u),raw(o)).to_bits(),o.pointer_self));
    let mut best=(f64::INFINITY,0);let mut answer=None;
    for b in choices{
        if gap(raw(u),raw(b))-8.>best.0{continue}
        let dist=march::distance(v,u,raw(b),6.,f64::INFINITY);
        if dist.is_finite()&&(dist,b.pointer_self)<best{best=(dist,b.pointer_self);answer=Some(b)}
    }
    answer
}
fn full(v:&View)->f64{number_setting(v,"SortieRetreatDistance",16.)}
fn allowed(v:&View,u:&Object,p:Vector)->bool{march::allowed(v,road::cell(coordinates(p)),march::domain(v,u))}
pub(super) fn defense_goal<'a>(v:&View<'a>,u:&'a Object,goal:Pos,stop:f64)->(Pos,f64){
    let t=Exposure::new(v,u);
    if !t.defended(){return (goal,stop)}
    let end=timing::approach_point(raw(u),goal,stop);let len=gap(raw(u),goal);
    if t.segment(raw(u),coordinates(end))&&march::direct_to(v,u,end,None){return (goal,stop)}
    let max=(len.max(4.)*number_setting(v,"DetourRatio",2.)).min(len+number_setting(v,"DetourExtra",40.));
    let mut path=if t.clear(end){march::detour(v,u,goal,stop,&HashSet::new(),&[],None,12000,max,|a,b|t.segment(a,b))}else{None};
    if path.is_none()&&len-stop>number_setting(v,"EncounterRadius",12.){
        path=march::detour(v,u,goal,stop,&HashSet::new(),&[],None,12000,f64::INFINITY,|_,_|true);
    }
    let Some(path)=path else{return (goal,stop)};
    let at=raw(u);
    (path.into_iter().rev().find(|&p|gap(at,p)>0.6&&t.segment(at,p)&&march::direct_to(v,u,vector(p),None)).unwrap_or(at),0.)
}
pub(super) fn safe_point(v:&View,u:&Object,goal:Vector,threats:&[(&Object,f64)],margin:f64,max:f64)->Vector{
    let mut candidates=vec![goal];
    for r in [2.,4.,6.]{for i in 0..8{
        let theta=i as f64*PI/4.;candidates.push(shift(goal,(theta.cos(),theta.sin()),r));
    }}
    candidates.retain(|&p|allowed(v,u,p));
    candidates.sort_by_cached_key(|&p|{
        let risk=crate::brain::profiles::compensated(threats.iter().map(|&(o,r)|(r+margin-d(p,raw(o))).max(0.).powi(2)));
        (risk.to_bits(),length(p,goal).to_bits(),p.0.to_bits(),p.1.to_bits())
    });
    candidates.into_iter().find(|&p|march::vector_distance(v,u,p,0.,max).is_finite()).unwrap_or_else(||vector(raw(u)))
}
fn motion(u:&Object,goal:Vector,alternative:Vec<Vector>,target:Ptr,limit:f64,reason:&str,common:bool)->Action{
    let dist=d(goal,raw(u));let hold=if common{dist<=0.6}else{dist<0.6};
    let step=if hold{Step::Hold}else{Step::Move{goal:coordinates(goal),stop:0.,max:limit,exact:false,
        alternatives:alternative.iter().copied().map(coordinates).collect()}};
    let mut action=Action::direct(Purpose::Withdrawal,step,if common&&hold{0}else{target},reason);
    // A blocked local retreat keeps its ground query even when firing is stopped.
    if hold&&!common{action.limits.hold_probe_max=limit;}
    action.precise=Some((goal,alternative));action.safety=true;action.escaping=common;action
}
impl Fallback{
    pub fn single(&mut self,v:&View,units:&[&Object],foes:&[&Object],reason:&str,committed:bool,out:&mut Actions){
        if foes.is_empty(){return}
        let threats:Threats=foes.iter().map(|&u|(u,radius(v,u))).collect();
        self.individual(v,units,&threats,reason,committed,out);
    }
    pub fn individual(&mut self,v:&View,units:&[&Object],threats:&[(&Object,f64)],reason:&str,committed:bool,out:&mut Actions){
        self.with_route(v,units,threats,threats,reason,committed,out)
    }
    pub fn with_route(&mut self,v:&View,units:&[&Object],threats:&[(&Object,f64)],route:&[(&Object,f64)],reason:&str,committed:bool,out:&mut Actions){
        if threats.is_empty(){return}
        let foes=threats.iter().map(|q|q.0).collect::<Vec<_>>();
        let from=origin(&foes);
        for &u in units{
            let p=u.pointer_self;let a=vector(raw(u));let dist=length(from,a);
            let tank=matches!(role(v,u),"T1TANK"|"YURITANK");
            if !tank && !committed && reason.contains(":avoid") {
                let rings=route.iter().map(|&(o,r)|(raw(o),r)).collect::<Vec<_>>();
                if let Some(leg)=self.corners.next(v,u,reason,&rings) {
                    self.goals.remove(&p);
                    out.insert(p,leg.action(route,0,reason));continue
                }
            }
            let leg=if tank{full(v)}else{number_setting(v,"RetreatDistance",8.)};
            let mut desired=if dist<0.01{home(v,u).map_or((a.0+leg*256.,a.1),|b|vector(raw(b)))}else{shift(from,forward(from,a),dist+leg)};
            if let Some((id,old_reason,&old,frame))=self.goals.get(&p).map(|x|(x.0,&x.1,&x.2,x.3)){
                if id==u.unique_id&&old_reason==reason&&(tank||v.f.saturating_sub(frame)<=90){
                    let (dx,dy)=(old.0-a.0,old.1-a.1);let (ex,ey)=(desired.0-a.0,desired.1-a.1);
                    let aligned=dx*ex+dy*ey>=0.95*dx.hypot(dy)*ex.hypot(ey);
                    if length(old,a)>3.&&(committed||aligned&&foes.iter().all(|t|d(old,raw(t))>=d(a,raw(t)))){desired=old;}
                }
            }
            let mut safe=safe_point(v,u,desired,route,number_setting(v,"AvoidMargin",3.),leg*2.);
            let target=contact::best(v,u,&v.enemy,"",radius(v,u)+2.,true,false,None).map_or(0,|t|t.pointer_self);
            let mut options=vec![];
            if u.movement_domain!=3{
                let angle=(a.1-from.1).atan2(a.0-from.0);
                for r in if tank{vec![leg,leg*0.75,leg*0.5,4.,2.,1.]}else{vec![4.,2.,1.]}{
                    for theta in [0.,-PI/4.,PI/4.,-PI/2.,PI/2.]{
                        let q=shift(a,((angle+theta).cos(),(angle+theta).sin()),r);
                        if length(q,from)>dist+0.25&&allowed(v,u,q)&&foes.iter().all(|t|d(q,raw(t))>=d(a,raw(t))-0.25){options.push(q)}
                    }
                }
                if tank{options=options.iter().take(6).chain(&options[options.len().saturating_sub(4)..]).copied().collect();}
                else{options.truncate(8);}
                if length(safe,a)<0.6&&!options.is_empty(){safe=options.remove(0);}
            }
            out.insert(p,motion(u,safe,options,target,leg*2.,reason,false));
            self.goals.insert(p,(u.unique_id,reason.into(),safe,v.f));
        }
    }
}

pub(super) struct Geometry<'a>{unit:&'a Object,limits:Vec<(Pos,f64,bool)>,threats:Vec<(Pos,f64)>,cover:Exposure<'a>}
impl<'a> Geometry<'a>{
    pub(super) fn new(v:&View<'a>,u:&'a Object,foes:&[&Object])->Self{
        let margin=number_setting(v,"AvoidMargin",3.);
        let threats:Vec<_>=foes.iter().map(|o|(raw(o),radius(v,o)+margin)).collect();
        let limits=threats.iter().zip(foes).map(|(&(p,r),t)|(p,gap(raw(u),p).min(r)-0.25,t.object_type==6)).collect();
        Self{unit:u,limits,threats,cover:Exposure::new(v,u)}
    }
    pub(super) fn specialize(&mut self,v:&View,foes:&[&Object]){
        let margin=number_setting(v,"AvoidMargin",3.);
        for (entry,t)in self.limits.iter_mut().zip(foes){
            entry.1=gap(raw(self.unit),raw(t)).min(contact::reach(v,t,self.unit,false)+margin)-0.25;
        }
    }
    fn endpoint(&self,q:Vector)->bool{self.limits.iter().all(|&(p,r,_)|d(q,p)>=r)}
    pub(super) fn mobile(&self,q:Vector)->bool{
        // Invalid destinations must never be used for motion.
        q.0.is_finite()&&q.1.is_finite()&&self.mobile_segment(q)
    }
    fn mobile_segment(&self,q:Vector)->bool{
        let a=vector(raw(self.unit));let (x,y)=(q.0-a.0,q.1-a.1);let den=(x*x+y*y).max(1.);
        self.limits.iter().all(|&(p,r,fixed)|{
            if fixed{return true}
            let k=(((p.0 as f64-a.0)*x+(p.1 as f64-a.1)*y)/den).clamp(0.,1.);
            !(d((a.0+k*x,a.1+k*y),p)<r)
        })
    }
    fn tower(&self,v:&View,q:Vector)->bool{
        self.cover.segment(raw(self.unit),coordinates(q))&&(!self.cover.defended()||march::direct_to(v,self.unit,q,None))
    }
    fn safe(&self,v:&View,q:Vector,tower:bool)->bool{
        self.endpoint(q)&&self.mobile(q)&&march::direct_to(v,self.unit,q,None)&&(!tower||self.tower(v,q))&&allowed(v,self.unit,q)
    }
    pub(super) fn flight(v:&View<'a>,u:&'a Object,rings:&[(&Object,f64)])->Self{
        let margin=number_setting(v,"AvoidMargin",3.);
        Self{unit:u,limits:vec![],threats:rings.iter().map(|&(t,r)|(raw(t),r+margin)).collect(),cover:Exposure::new(v,u)}
    }
    pub(super) fn room(&self,v:&View,anchor:Vector,h:Vector)->(bool,usize){
        if !allowed(v,self.unit,anchor){return (false,0)}
        let n=&v.w.nav;let start=n.idx[&road::cell(coordinates(anchor))]as usize;
        let k=march::domain(v,self.unit);
        let limits:Vec<_>=self.threats.iter().map(|&(p,r)|(p,d(anchor,p).min(r)-0.25)).collect();
        let mut seen=HashSet::from([start]);let mut queue=VecDeque::from([start]);let mut exit=false;
        while seen.len()<160{
            let Some(i)=queue.pop_front()else{break};
            let mut consider=|j:usize|{
                if seen.contains(&j){return}
                let q=n.cells[j];if !march::allowed(v,q,k){return}
                let center=mid(q);let dx=(center.0 as f64-anchor.0)/256.;let dy=(center.1 as f64-anchor.1)/256.;
                if dx*h.0+dy*h.1< -1.||dx.abs()>9.||dy.abs()>9.||limits.iter().any(|&(p,r)|gap(center,p)<r)||!self.cover.clear(vector(center)){return}
                seen.insert(j);queue.push_back(j);exit|=dx.hypot(dy)>=8.;
            };
            if k==3{
                let (x,y)=n.cells[i];
                for q in [(x,y+1),(x+1,y),(x,y-1),(x-1,y)]{if let Some(&j)=n.idx.get(&q){consider(j as usize);}}
            }else{for &(j,_)in march::neighbors(v.w,i,k,false){consider(j)}}
        }
        (exit,seen.len())
    }
}
fn cards(v:&View,g:&[Geometry],anchor:Vector,h:Vector,towers:bool)->Option<Slots>{
    let from=center(g.iter().map(|c|raw(c.unit)))?;
    let width=((g.len()as f64).sqrt().ceil()as usize).clamp(2,7);
    let mut points=vec![];
    for i in 0..g.len(){
        let row=i/width;let col=i%width;let n=width.min(g.len()-row*width);
        let side=(col as f64-(n as f64-1.)/2.)*1.2;
        points.push((anchor.0+256.*(-h.1*side-h.0*row as f64*1.2),anchor.1+256.*(h.0*side-h.1*row as f64*1.2)));
    }
    let mut ordered:Vec<_>=g.iter().collect();
    let along=|a:&Geometry|{let(x,y)=vector(raw(a.unit));-(x-from.0)*h.0-(y-from.1)*h.1};
    ordered.sort_by(|a,b|along(a).total_cmp(&along(b)).then(a.unit.pointer_self.cmp(&b.unit.pointer_self)));
    let mut slots=Slots::new();
    for c in ordered{
        let u=c.unit;let limit=(full(v)*2.).max(d(anchor,raw(u))*1.5+2.);
        let mut candidates=points.clone();candidates.sort_by_key(|&p|d(p,raw(u)).to_bits());candidates.push(anchor);
        let goal=candidates.into_iter().find(|&p|c.safe(v,p,towers)&&march::vector_distance(v,u,p,0.,limit)<=limit)?;
        slots.insert(u.pointer_self,goal);
        if let Some(i)=points.iter().position(|&p|p==goal){points.remove(i);}
    }
    Some(slots)
}


// A cache lives only for this routed group on one immutable navigation graph.
// The same threats can be tested against several anchors. Only static geometry
// is reusable. Ranges, the unit's exact origin and the movement domain matter.
#[derive(PartialEq)]
struct RetreatShape {
    domain:i32, start:Pos, clearance:Vec<(Pos,f64)>,
    radiation:Vec<(Vector,f64)>, towers:Option<Vec<(Pos,f64)>>,
}
impl RetreatShape {
    fn new(v:&View,g:&Geometry)->Self {
        Self {
            domain:march::domain(v,g.unit), start:raw(g.unit),
            clearance:g.limits.iter().map(|&(p,r,_)|(p,r)).collect(),
            radiation:g.cover.radiation.clone(),
            towers:Some(g.cover.towers.iter().map(|t|(t.origin,t.radius+0.125)).collect()),
        }
    }
    fn classify(&self,a:Pos,b:Pos)->u16 {
        use super::super::fire::nearest;
        fn near(x:f64,y:f64)->bool {
            !x.is_finite() || !y.is_finite() || (x-y).abs()<=1e-10*(1.+x.abs()+y.abs())
        }
        for &(p,r) in &self.clearance {
            let end=gap(b,p);
            if near(end,r){return EXACT}
            if end<r{return BLOCK}
        }
        for &(p,r) in &self.radiation {
            let start=length(vector(a),p);
            if near(start,r){return EXACT}
            let limit=if start>=r{r-0.001}else{start-0.01};
            let d=nearest(vector(a),vector(b),p);
            if near(d,limit){return EXACT}
            if d<limit{return BLOCK}
        }
        let Some(towers)=&self.towers else{return EXACT};
        for &(p,r) in towers {
            let d=nearest(vector(a),vector(b),vector(p));
            if d<r||near(d,r){return EXACT}
        }
        CLEAR
    }
}
const BLOCK:u16=1;
const CLEAR:u16=2;
const EXACT:u16=3;
struct RetreatMask {
    shape:RetreatShape,
    // Two bits for each of the eight grid edges. Zero means not classified.
    state:Vec<u16>,
}
impl RetreatMask {
    fn allows(&mut self,edge:Option<(usize,usize)>,a:Pos,b:Pos,exact:impl FnOnce()->bool)->bool {
        let kind=if let Some((node,slot))=edge.filter(|&(_,i)|i<8) {
            let shift=slot*2;
            let previous=(self.state[node]>>shift)&3;
            if previous!=0 {previous} else {
                let k=self.shape.classify(a,b);
                self.state[node]|=k<<shift;
                k
            }
        } else {
            // The first step starts inside the cell and may use special exits.
            self.shape.classify(a,b)
        };
        kind==CLEAR || kind==EXACT && exact()
    }
}
#[derive(Default)]
struct RetreatMasks(VecDeque<RetreatMask>);
impl RetreatMasks {
    fn select(&mut self,shape:RetreatShape,n:usize)->&mut RetreatMask {
        let mask=if let Some(i)=self.0.iter().position(|m|m.shape==shape) {
            self.0.remove(i).unwrap()
        } else {
            if self.0.len()>=128 {self.0.pop_front();}
            RetreatMask{shape,state:vec![0;n]}
        };
        self.0.push_back(mask);
        self.0.back_mut().unwrap()
    }
}
fn routed(v:&View,g:&[Geometry],options:&[Heading])->Option<(Heading,Slots)>{
    let mut masks=RetreatMasks::default();
    let mut best=None;let mut most=0;
    for &(anchor,h)in options.iter().take(12){
        let mut slots=Slots::new();let mut progress=0;
        for c in g{
            let u=c.unit;let a=raw(u);
            // Fractional anchors affect both the search ordering and the arrival disk.
            let mask=masks.select(RetreatShape::new(v,c),v.w.nav.cells.len());
            let path=march::indexed_detour(v,u,anchor,2.,&HashSet::new(),&[],None,12000,full(v)*2.,|edge,x,y|
                mask.allows(edge,x,y,||c.endpoint(vector(y))&&c.cover.segment(x,y)&&c.cover.rad_segment(x,y)));
            let goal=path.into_iter().flatten().rev().find(|&p|gap(a,p)>0.7&&march::direct_to(v,u,vector(p),None)&&
                c.mobile(vector(p))&&c.tower(v,vector(p))&&c.cover.rad_segment(a,p)).unwrap_or(a);
            slots.insert(u.pointer_self,vector(goal));
            if gap(a,goal)>0.7{progress+=1}
        }
        if progress>most{best=Some(((anchor,h),slots));most=progress;}
        if most==g.len(){break}
    }
    best
}
fn course(v:&View,from:Vector,foes:&[&Object],first:&Object)->Vector{
    let enemy=origin(foes);
    if length(enemy,from)<1./256.{home(v,first).map_or((1.,0.),|b|forward(from,vector(raw(b))))}else{forward(enemy,from)}
}
fn select(v:&View,g:&[Geometry],from:Vector,h:Vector,leg:f64,old:Option<&Leg>,reason:&str,towers:Towers)->Option<Leg>{
    let lead=g.iter().min_by_key(|c|d(from,raw(c.unit)).to_bits())?;
    let mut candidates=vec![];
    if let Some(state)=old.filter(|l|l.reason==reason&&l.native.is_some()){candidates.push((state.native.unwrap(),state.heading));}
    let angle=h.1.atan2(h.0);
    for r in [leg,leg*0.75,leg*0.5,4.,2.]{
        for turn in [0.,-PI/8.,PI/8.,-PI/4.,PI/4.]{
            let h=((angle+turn).cos(),(angle+turn).sin());let q=shift(from,h,r);
            if lead.endpoint(q){candidates.push((q,h));}
        }
    }
    for turn in [-PI/2.,PI/2.]{
        let h=((angle+turn).cos(),(angle+turn).sin());candidates.push((shift(from,h,leg),h));
    }
    if let Some(b)=home(v,lead.unit){
        let h=forward(from,vector(raw(b)));
        for r in [leg,leg*0.5]{candidates.push((shift(from,h,r),h));}
    }
    let mut ranked=vec![];
    for (i,&(a,h))in candidates.iter().enumerate(){
        if !lead.endpoint(a)||!march::direct_to(v,lead.unit,a,None){continue}
        let (exit,n)=lead.room(v,a,h);
        let native=old.is_some_and(|l|l.native==Some(a));
        let distance=(leg.min(length(from,a))*10000.).round_ties_even()as i64;
        ranked.push(((exit,native,n.min(80),distance,Reverse(i)),(a,h)));
    }
    ranked.sort_by_key(|(rank,_)|Reverse(*rank));
    let mut picked=None;
    for needed in [true,false]{
        if needed&&towers.is_empty(){continue}
        for &(_,heading)in &ranked{
            if let Some(slots)=cards(v,g,heading.0,heading.1,needed){picked=Some((heading,slots,needed));break}
        }
        if picked.is_some(){break}
    }
    let detour=picked.is_none();
    if let Some(last)=old.filter(|l|l.routed){candidates.insert(0,(last.anchor,last.heading));}
    let ((anchor,heading),slots,safe)=picked.or_else(||routed(v,g,&candidates).map(|(h,s)|(h,s,true)))?;
    let keys=g.iter().map(|c|(c.unit.pointer_self,c.unit.unique_id)).collect();
    Some(Leg{reason:reason.into(),keys,anchor,heading,distance:leg,origin:from,slots,exposed:!towers.is_empty()&&!safe,
        towers,routed:detour,progress:v.f,best:f64::INFINITY,limits:HashMap::new(),escort:HashMap::new(),native:None})
}
impl Leg{
    fn retain(&mut self,v:&View,g:&[Geometry],from:Vector,h:Vector,leg:f64,reason:&str,committed:bool,towers:&Towers)->bool{
        if self.reason!=reason||self.distance!=leg||self.native.is_some()||self.slots.is_empty()||
           !g.iter().all(|c|self.keys.contains(&(c.unit.pointer_self,c.unit.unique_id)))||
           !g.iter().any(|c|d(self.slots[&c.unit.pointer_self],raw(c.unit))>3f64.min(leg*0.25))||
           !g.iter().all(|c|c.safe(v,self.slots[&c.unit.pointer_self],false)){return false}
        if !towers.is_empty(){
            let safe=g.iter().all(|c|c.tower(v,self.slots[&c.unit.pointer_self]));
            if !safe&&!(self.exposed&&&self.towers==towers){return false}
            if safe&&self.exposed{self.exposed=false;self.limits.clear();}
        }
        if !committed&&(self.anchor.0-from.0)*h.0+(self.anchor.1-from.1)*h.1<0.{return false}
        if self.routed{
            let remaining=crate::brain::profiles::compensated(g.iter().map(|c|d(self.slots[&c.unit.pointer_self],raw(c.unit))));
            if remaining<self.best-0.5{self.best=remaining;self.progress=v.f;}
            if v.f.saturating_sub(self.progress)>=formation_grace(v){return false}
        }
        true
    }
}
pub(super) fn stop(s:&Squad,u:&Object,reason:&str,out:&mut Actions){
    let mut cmd=Action::direct(Purpose::Withdrawal,Step::Hold,0,reason);
    cmd.safety=true;cmd.squad=s.id;out.insert(u.pointer_self,cmd);
}
impl Fallback{
    pub fn group<'a>(&mut self,v:&View<'a>,s:&mut Squad,team:&[&'a Object],foes:&[&Object],reason:&str,committed:bool,
                     distance:Option<f64>,origin_override:Option<Vector>,out:&mut Actions){
        if team.is_empty()||foes.is_empty(){return}
        let from=origin_override.unwrap_or_else(||origin(team));let h=course(v,from,foes,team[0]);let leg=distance.unwrap_or_else(||full(v));
        let g:Vec<_>=team.iter().map(|&o|Geometry::new(v,o,foes)).collect();
        let mut towers:Towers=v.enemy.iter().filter(|o|o.object_type==6&&team.iter().any(|u|!v.eligible(o,u).is_empty()))
            .map(|t|(t.pointer_self,t.unique_id,raw(t),v.w.profile(t).map_or(0,|p|std::sync::Arc::as_ptr(&p)as usize))).collect();
        towers.sort_unstable();
        let defended=!towers.is_empty();
        let state=&mut s.state.exit.path;
        if !state.as_mut().is_some_and(|l|l.retain(v,&g,from,h,leg,reason,committed,&towers)){
            if let Some(l)=select(v,&g,from,h,leg,state.as_ref(),reason,towers){*state=Some(l);}
            else{
                for u in team{stop(s,u,&format!("{reason}:no common escape"),out);}
                return
            }
        }
        let l=state.as_mut().unwrap();
        let targets=if s.state.battle.as_ref().is_some_and(|e|e.intercepted){contact::opponents(v,s.state.battle.as_ref())}else{v.enemy.clone()};
        let mut common=vec![l.anchor];
        for ratio in [0.75,0.5,0.25]{common.push((l.origin.0+ratio*(l.anchor.0-l.origin.0),l.origin.1+ratio*(l.anchor.1-l.origin.1)));}
        for c in &g{
            let u=c.unit;let p=u.pointer_self;let goal=l.slots[&p];let safe=defended&&!l.exposed;
            let target=contact::best(v,u,&targets,"",radius(v,u)+2.,true,false,None).map_or(0,|t|t.pointer_self);
            let limit=*l.limits.entry(p).or_insert_with(||if safe{
                d(goal,raw(u)).max(march::vector_distance(v,u,goal,0.,f64::INFINITY))+1.
            }else{(full(v)*2.).max(d(goal,raw(u))*1.5+2.)});
            let alternatives=common.iter().copied().filter(|&q|d(q,raw(u))>=0.6&&c.safe(v,q,safe)).collect();
            let mut a=motion(u,goal,alternatives,target,limit,reason,true);
            a.squad=s.id;a.tower_safe=c.tower(v,goal);out.insert(p,a);
            self.goals.insert(p,(u.unique_id,reason.into(),goal,v.f));
        }
    }
}
impl Director{
    pub(in crate::brain) fn accepted_leg(&mut self,f:u32,p:Ptr,id:u32,planned:Pos,accepted:Pos,reason:&str)->bool{
        let Some(current)=self.fallback.goals.get_mut(&p)else{return false};
        if current.0!=id||current.1!=reason||d(current.2,planned)>=0.01{return false}
        current.2=vector(accepted);current.3=f;
        for s in &mut self.roster.squads{
            if let Some(l)=s.state.exit.path.as_mut().filter(|l|l.reason==reason&&l.keys.contains(&(p,id))){
                l.slots.insert(p,vector(accepted));
                if gap(planned,accepted)>2.{l.native=Some(vector(accepted));}
            }
        }
        true
    }
}

pub(super) fn threats<'a>(v:&View<'a>,team:&[&Object])->Vec<&'a Object>{
    let margin=number_setting(v,"AvoidMargin",3.);
    let own:Vec<_>=team.iter().map(|&u|(u,radius(v,u))).collect();
    v.enemy.iter().copied().filter(|&t|{
        let limit=radius(v,t);
        own.iter().any(|&(u,r)|{
            let length=gap(raw(u),raw(t));
            if length>limit.max(r)+margin{return false}
            let a=v.eligible(u,t);let b=v.eligible(t,u);
            (!a.is_empty()||!b.is_empty())&&length<=a.iter().chain(&b).map(|arm|arm.range).fold(0.,f64::max)+margin
        })
    }).collect()
}
fn unfinished(v:&View,team:&[&Object],d:&mut Departure,prior:&Fallback)->bool{
    let mut pending=false;
    for &u in team{
        let Some(&(id,_,goal,_))=prior.goals.get(&u.pointer_self).filter(|g|g.0==u.unique_id)else{continue};
        let r=d.progress.entry((u.pointer_self,id)).or_insert(Arrival{goal,best:march::d(goal,raw(u)),frame:v.f,done:false});
        if r.done{continue}
        if march::d(goal,raw(u))<=3.{r.done=true;continue}
        let gap=march::d(r.goal,raw(u));
        if gap<r.best-0.5{r.best=gap;r.frame=v.f;}
        if v.f.saturating_sub(r.frame)<formation_grace(v){pending=true}else{r.done=true;}
    }
    pending
}
fn release(s:&mut Squad,busy:&HashSet<Ptr>,team:&[&Object],out:&mut Actions){
    if s.members.iter().any(|p|busy.contains(p)){
        for u in team{stop(s,u,"T1TANK:await priority task return",out);}
        return
    }
    s.retreat=false;s.state.released=true;s.state.battle=None;s.state.engaged=false;s.state.encounter=false;
}
impl Director{
    fn recheck<'a>(&mut self,v:&View<'a>,i:usize,core:&[&'a Object],all:&[&'a Object])->Result<bool>{
        let s=&mut self.roster.squads[i];
        if v.f.saturating_sub(s.state.exit.checked)<elapsed_frames(formation_wait(v)){return Ok(false)}
        s.state.exit.checked=v.f;
        let r=number_setting(v,"AssemblyRadius",5.);
        let a=origin(core);let mut team=core.to_vec();let mut rear=s.rear.clone();
        for &u in all{
            if s.rear.contains(&u.pointer_self)&&d(a,raw(u))<=r&&march::vector_distance(v,u,a,0.,r)<=r{
                team.push(u);rear.remove(&u.pointer_self);
            }
        }
        s.retreat=false;let target=s.target;
        let result=contact::encounter(v,&self.roster,&self.awareness,&team,None,None,target,&rear,None);
        let s=&mut self.roster.squads[i];s.retreat=true;
        let Some(fresh)=result?.encounter else{return Ok(false)};
        let fight=fresh.fight;
        s.state.engaged=fresh.engaged;s.state.encounter=true;s.state.battle=Some(fresh);
        if !fight{return Ok(false)}
        s.rear=rear;s.retreat=false;s.state.exit=Departure::default();s.state.escape=false;
        self.awareness.formations.remove(&s.id);
        for u in team{self.fallback.goals.remove(&u.pointer_self);}
        Ok(true)
    }
    pub(super) fn depart<'a>(&mut self,v:&View<'a>,i:usize,begin:Option<&str>,out:&mut Actions)->Result<()>{
        let s=&mut self.roster.squads[i];
        if let Some(reason)=begin{
            s.retreat=true;s.state.regroup=false;s.state.commitment=None;
            let e=&mut s.state.exit;e.checked=v.f;e.progress.clear();e.reason=reason.into();
            if let Some(b)=&s.state.battle{
                for &p in &b.order{
                    if let Some(t)=e.threats.iter_mut().find(|k|k.0==p){t.1=b.targets[&p]}else{e.threats.push((p,b.targets[&p]))}
                }
            }
        }
        let members=body(v,s,&self.awareness.priority);
        let team:Vec<_>=members.iter().copied().filter(|u|!s.rear.contains(&u.pointer_self)).collect();
        if team.is_empty(){release(s,&self.awareness.priority,&[],out);return Ok(())}
        if begin.is_none()&&self.recheck(v,i,&team,&members)?{return Ok(())}
        let s=&mut self.roster.squads[i];let danger=threats(v,&team);
        let path=&mut s.state.exit;let reason=path.reason.clone();
        for t in &danger{
            if let Some(k)=path.threats.iter_mut().find(|k|k.0==t.pointer_self){k.1=t.unique_id}
            else{path.threats.push((t.pointer_self,t.unique_id))}
        }
        let known:Vec<_>=path.threats.iter().filter_map(|&(p,id)|enemy(v,p).filter(|o|o.unique_id==id)).collect();
        if danger.is_empty()&&begin.is_none(){
            if !unfinished(v,&team,path,&self.fallback)||known.is_empty(){release(s,&self.awareness.priority,&team,out);return Ok(())}
            self.fallback.group(v,s,&team,&known,&reason,true,None,None,out);
        }else{
            path.progress.clear();
            if known.is_empty(){release(s,&self.awareness.priority,&team,out);return Ok(())}
            let mut fleeing=vec![];let warn=number_setting(v,"EncounterRadius",12.).max(s.state.battle.as_ref().map_or(0.,|e|e.warning));
            let margin=number_setting(v,"FormationTriggerMargin",6.);
            for &u in &team{
                let retreat=if !danger.is_empty()&&begin.is_none(){
                    !threats(v,&[u]).is_empty()||self.fallback.goals.get(&u.pointer_self).is_some_and(|g|g.0==u.unique_id&&d(g.2,raw(u))>3.)
                }else{known.iter().any(|t|{
                    let max=v.eligible(u,t).into_iter().chain(v.eligible(t,u)).map(|a|a.range).fold(0.,f64::max);
                    gap(raw(u),raw(t))<=warn.max(max+margin)
                })};
                if retreat{fleeing.push(u)}else{stop(s,u,"T1TANK:await squad disengagement",out);}
            }
            self.fallback.group(v,s,&fleeing,if danger.is_empty(){&known}else{&danger},&reason,false,None,None,out);
        }
        for u in members{if self.roster.squads[i].rear.contains(&u.pointer_self){self.reinforce(v,i,u,&team,out);}}
        Ok(())
    }
    pub(super) fn escort<'a>(&mut self,v:&View<'a>,i:usize,u:&'a Object,role:&str,out:&mut Actions){
        let s=&mut self.roster.squads[i];let units=body(v,s,&self.awareness.priority);
        if units.is_empty(){return}
        let state=&mut s.state.exit.path;
        let goal=state.as_ref().map_or_else(||{
            let list:Vec<_>=units.iter().filter_map(|o|self.fallback.goals.get(&o.pointer_self).map(|x|x.2)).collect();
            if list.is_empty(){origin(&units)}else{mean(&list)}
        },|l|l.anchor);
        let mut limit=(full(v)*2.).max(d(goal,raw(u))*1.5+2.);
        if let Some(l)=state{limit=*l.escort.entry((u.pointer_self,u.unique_id)).or_insert(limit);}
        let target=contact::best(v,u,&v.enemy,role,radius(v,u)+1.,true,false,None).map_or(0,|t|t.pointer_self);
        let (p,stop)=defense_goal(v,u,coordinates(goal),1.);
        let end=if p==coordinates(goal)&&stop==1.{goal}else{vector(p)};
        let moving=d(end,raw(u))>stop.max(0.6);
        let step=if moving{Step::Move{goal:p,stop,max:limit,exact:false,alternatives:vec![]}}else{Step::Hold};
        let mut order=Action::direct(Purpose::Withdrawal,step,if moving{target}else{0},&format!("{role}:follow retreat"));
        if moving{order.precise=Some((end,vec![]));}
        order.squad=s.id;order.safety=true;out.insert(u.pointer_self,order);
    }
}
pub(super) fn mean(positions:&[Vector])->Vector{
    let n=positions.len()as f64;
    (crate::brain::profiles::compensated(positions.iter().map(|p|p.0))/n,crate::brain::profiles::compensated(positions.iter().map(|p|p.1))/n)
}

#[cfg(test)]
impl Departure{
    pub(super) fn interrupted(key:Key)->Self{
        let q=(512.,256.);
        let mut d=Self::default();
        d.threats.push(key);
        d.progress.insert(key,Arrival{goal:q,best:2.,frame:1,done:false});
        d.path=Some(Leg{reason:"withdrawal".into(),keys:HashSet::from([key]),anchor:q,heading:(1.,0.),distance:3.,origin:q,slots:Slots::new(),
            exposed:false,towers:vec![],routed:true,progress:1,best:2.,limits:HashMap::new(),escort:HashMap::new(),native:None});
        d
    }
    pub(super) fn has_progress(&self)->bool{!self.progress.is_empty()}
}
