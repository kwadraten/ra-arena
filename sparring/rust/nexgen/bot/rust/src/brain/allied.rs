use super::*;
use withdraw::{vector,coordinates};

// The engine forces a soldier on a building foundation to stand up and
// scatter. Pick a firing cell clear of it before beginning the animation.
fn clear_deployment(ctx:&Director,v:&View,u:&Object,standing:&Object,targets:&[&Object],out:&mut Actions)->bool{
    let here=point(u);
    if !march::on_own_foundation(v,u){return false}
    let p=u.pointer_self;
    if u.current_mission==2&&u.destination.is_some_and(|g|(g.x,g.y)!=(0,0)&&
        !v.snap.footprint().contains(&road::cell((g.x,g.y)))){
        out.shift_remove(&p);
        return true
    }
    let cover=Exposure::new(v,u);
    let cost=circles::Cost::new(v,u,&[],&ctx.protection);
    let mut cells=Vec::new();
    let mut deployed=standing.clone();
    for dx in -1..=1{for dy in -1..=1{
        let at=(here.0+dx,here.1+dy);
        if !march::open(v,at){continue}
        let dest=mid(at);
        if !cover.segment(raw(u),dest)||!cost.rad_safe(vector(raw(u)),vector(dest),false){continue}
        deployed.coordinates=Some(ground::xy(dest));
        let retained=targets.iter().filter(|t|v.in_range(&deployed,t)).count();
        let occupied=v.own.iter().filter(|o|o.object_type!=6&&point(o)==at).count();
        cells.push((Reverse(retained),occupied,gap(raw(u),dest).to_bits(),dest));
    }}
    cells.sort_unstable();
    let mut points=cells.into_iter().map(|t|t.3);
    if let Some(goal)=points.next(){
        // A sub-cell walk can be the entire distance out of the footprint.
        let step=Step::Move{goal,exact:true,stop:0.,max:24.,alternatives:points.collect()};
        let mut a=Action::direct(Purpose::Advance,step,0,"GI:clear foundation");
        a.limits.egress=true;a.limits.pressure=true;
        out.insert(p,a);
    }
    true
}

fn deploy(ctx:&Director,v:&View,u:&Object,out:&mut Actions){
    let p=u.pointer_self;
    if u.in_limbo||out.get(&p).is_some_and(|a|a.safety||a.limits.egress||a.reason.to_ascii_lowercase().contains("return"))||
        !infantry::danger(v,u).is_empty(){return}
    let mut standing=u.clone();
    standing.deployed=true;
    let bound=radius(v,&standing)+4.;
    let targets=v.enemy.iter().copied().filter(|t|gap(raw(u),raw(t))<=bound&&v.in_range(&standing,t)).collect::<Vec<_>>();
    let want=!targets.is_empty();
    if want&&!u.deployed&&clear_deployment(ctx,v,u,&standing,&targets,out){return}
    if u.deployed!=want{
        let mut a=Action::direct(Purpose::Guard,Step::Hold,0,if want{"GI:deploy on contact"}else{"GI:stand up"});
        a.limits.toggle=Some(want);
        out.insert(p,a);
    }else if want{
        if let Some(t)=contact::best(v,u,&targets,"",f64::INFINITY,true,false,None){
            out.insert(p,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"GI:deployed"));
        }else{out.shift_remove(&p);}
    }
}
impl Director{
    pub(super) fn allied_contact<'a>(&self,v:&View<'a>,available:&[&'a Object],out:&mut Actions){
        for &u in available{
            match active_role(v,u){
                "GI"=>deploy(self,v,u,out),
                "YAOSAI"|"FRYAOSAI"=>self.fortress(v,u,out),
                "NESTMOV" if v.snap.crews.contains_key(&u.pointer_self) &&
                    yes(v.w.catalog.get(v.w.name(u),"OpenTopped")) => self.fortress(v,u,out),
                _=>{}
            }
        }
    }
}

fn assigned<'a>(v:&View<'a>,o:&Object,key:&str)->&'a str{
    match for_name(v,o,key).split(',').next().unwrap_or("").trim(){""=>"DUMMY",s=>s}
}
fn loaded<'a>(v:&View<'a>,o:&Object)->&'a str{
    let Some(passengers)=v.snap.crews.get(&o.pointer_self)else{return innate(v,o)};
    if v.w.name(o)=="BFRT"{
        if let Some(recipe)=v.w.books(o.pointer_house).cfg.passengers.get("BFRT1").filter(|r|r.vehicle=="BFRT"&&r.crew.len()==passengers.len()){
            if recipe.crew.iter().all(|n|recipe.crew.iter().filter(|s|*s==n).count()==passengers.iter().filter(|p|v.w.name(p)==n).count()){
                return assigned(v,o,"BFRT1")
            }
        }
    }
    innate(v,o)
}
pub(in crate::brain) fn active_role<'a>(v:&View<'a>,o:&Object)->&'a str{
    if v.w.name(o)=="FV"{
        if let Some(crew)=v.snap.crews.get(&o.pointer_self){
            if crew.iter().any(|s|v.w.name(s)=="ENGINEER"){return "REPAIR"}
            if crew.len()==1&&v.w.name(crew[0])=="GGI"{return assigned(v,o,"GGIFV")}
            if crew.iter().any(|s|v.w.name(s)=="SNIPE"){return assigned(v,o,"SNIPEFV")}
        }
    }
    loaded(v,o)
}
// Share the proven tank and screen controllers. Keep active_role available
// for target eligibility, passenger range, and role-specific reporting.
pub(super) fn role_for<'a>(v:&View<'a>,o:&Object)->&'a str{
    match active_role(v,o){
        "NESTMOV"=>"YURITANK","NESTDOGMOV"=>"DOGTANK",
        "GI"=>"JJ","MCVMOV"=>"NONE","YAOKONG"|"YAOSAI"|"FRMOV"|"FRYAOKONG"|"FRYAOSAI"=>"T1TANK",r=>r
    }
}
pub(super) fn french(v:&View,u:&Object)->bool{matches!(loaded(v,u),"FRMOV"|"FRYAOKONG"|"FRYAOSAI")}

pub(super) fn reach(v:&View,u:&Object,t:&Object)->f64{
    v.eligible(u,t).into_iter().map(|a|a.range).reduce(f64::max).unwrap_or(0.)
}
pub(super) fn leg(v:&View,u:&Object,goal:Pos,stop:f64,threats:&[(&Object,f64)])->Option<Pos>{
    let circles=threats.iter().map(|(e,r)|(raw(e),*r)).collect::<Vec<_>>();
    let path=march::detour(v,u,goal,stop,&HashSet::new(),&circles,None,12000,f64::INFINITY,|_,_|true)?;
    path.into_iter().take(12).rev().find(|&q|march::direct_to(v,u,vector(q),None)&&
        circles.iter().all(|&(p,r)|escort::nearest(raw(u),vector(q),p)>=r))
}
pub(super) fn march_to(u:&Object,goal:Vector,stop:f64,exact:bool,label:&str)->Action{
    let a=raw(u);
    let arrived=if exact{a.0.div_euclid(256)==(goal.0/256.).floor()as i32&&a.1.div_euclid(256)==(goal.1/256.).floor()as i32}else{d(goal,a)<=stop.max(0.6)};
    if arrived{return Action::direct(Purpose::Screen,Step::Hold,0,label)}
    let mut cmd=Action::direct(Purpose::Screen,Step::Move{goal:coordinates(goal),max:0.,stop,exact,alternatives:vec![]},0,label);
    cmd.precise=Some((goal,vec![]));cmd
}
impl Director{
    fn fortress<'a>(&self,v:&View<'a>,u:&'a Object,out:&mut Actions){
        let p=u.pointer_self;
        let Some(a)=out.get(&p)else{return};
        let fr=french(v,u);
        if a.safety||a.limits.egress||self.awareness.priority.contains(&p)||a.limits.sentry||a.limits.pressure||
            a.limits.toggle.is_some()||a.purpose==Purpose::Tree||!matches!(a.step,Step::Move{..}|Step::Hold|Step::Attack)||
            fr&&(a.reason.contains("return")||a.reason.contains("retreat")){return}
        let Some(crew)=v.snap.crews.get(&p)else{return};
        let special=fr&&a.reason.starts_with("FRMOV:");
        let label=if fr{"FRYAOSAI"}else if active_role(v,u)=="NESTMOV"{"NESTMOV"}else{"YAOSAI"};
        let bound=crew.iter().map(|s|radius(v,s)).fold(10.,f64::max)+6.;
        let target=v.enemy.iter().filter_map(|&t|{
            let dist=gap(raw(u),raw(t));
            if dist>bound{return None}
            let r=crew.iter().map(|s|reach(v,s,t)).fold(0.,f64::max);
            if special&&a.target!=t.pointer_self&&dist>r{return None}
            (r>0.&&dist<=r+6.).then_some((dist-r,t,r))
        }).min_by(|a,b|a.0.total_cmp(&b.0).then(a.1.pointer_self.cmp(&b.1.pointer_self)));
        if let Some((diff,t,r))=target{
            if (-1.15..=0.).contains(&diff){
                out.insert(p,Action::direct(Purpose::Fire,Step::Hold,0,&format!("{label}:passenger fire")));
            }else if let Some(q)=yuri::range_point(v,u,t,r,false){
                if special&&a.target==0&&!contact::home(v,v.h.self_,coordinates(q)){return}
                out.insert(p,march_to(u,q,0.,true,&format!("{label}:passenger reach")));
            }
        }
    }
    fn sniper<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions){
        let margin=number_setting(v,"AvoidMargin",3.);
        let pos=raw(u);let p=u.pointer_self;
        let mut threats=vec![];let mut close=vec![];let mut prey=vec![];
        for &e in &v.enemy{
            let r=reach(v,e,u);
            if r>0.{
                let pair=(e,r+margin);threats.push(pair);
                if gap(raw(e),pos)<=r+margin{close.push(pair);}
            }
            if e.object_type==15&&!v.eligible(u,e).is_empty(){prey.push(e)}
        }
        if !close.is_empty(){
            self.fallback.with_route(v,&[u],&close,&threats,"SNIPEFVMOV:avoid fire",false,out);
            return
        }
        let rank=|t:&Object|(gap(pos,raw(t)).to_bits(),t.pointer_self);
        prey.sort_by_key(|t|rank(t));
        if let Some(t)=prey.iter().copied().filter(|e|v.in_range(u,e))
            .min_by_key(|e|(v.w.name(e)!="DESO",Reverse(v.w.price(e)),rank(e))){
            out.insert(p,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,"SNIPEFVMOV:snipe"));return
        }
        let mut checked=vec![];
        for t in prey{
            if checked.iter().any(|&q|gap(q,raw(t))<3.){continue}
            checked.push(raw(t));
            let mut r=(reach(v,u,t)-1.).max(1.);
            let dist=gap(pos,raw(t));if dist<=r{r=(dist-2.).max(1.);}
            if let Some(q)=leg(v,u,raw(t),r,&threats){
                if Exposure::new(v,u).segment(pos,q)&&circles::Cost::new(v,u,&[],&self.protection).rad_safe(vector(pos),vector(q),false){
                    out.insert(p,march_to(u,vector(q),0.,true,"SNIPEFVMOV:hunt"));return
                }
            }
            if checked.len()>=6{break}
        }
        out.insert(p,Action::direct(Purpose::Guard,Step::Hold,0,"SNIPEFVMOV:wait for clear shot"));
    }
    fn dolphin<'a>(&mut self,v:&View<'a>,u:&'a Object,out:&mut Actions){
        let pos=raw(u);let p=u.pointer_self;
        let threats=v.enemy.iter().copied().filter(|t|matches!(v.w.behavior(v.w.name(t)),"SUB"|"DEST"))
            .map(|t|(t,reach(v,t,u).max(4.)+2.)).collect::<Vec<_>>();
        let ally=v.snap.s.objects.iter().filter(|t|live(t)&&self.awareness.owners.contains(&t.pointer_house)&&
            !self.awareness.excluded.contains(&t.pointer_self)&&role(v,t)=="T1NAVI").min_by_key(|t|gap(raw(t),pos).to_bits());
        if let Some(friend)=ally.filter(|t|gap(raw(t),pos)<=8.){
            let targets=v.enemy.iter().copied().filter(|t|t.movement_domain==2&&gap(raw(friend),raw(t))<=12.).collect::<Vec<_>>();
            if let Some(t)=contact::best(v,u,&targets,"",f64::INFINITY,true,false,None){
                let cmd=clash::engage(v,u,t,&self.awareness.owners,"HAITUN:fleet battle");
                if !cmd.reason.ends_with(":no firing position"){out.insert(p,cmd);return}
            }
        }
        if threats.iter().any(|&(e,r)|gap(raw(e),pos)<=r){
            self.fallback.individual(v,&[u],&threats,"HAITUN:avoid naval escort",false,out);return
        }
        let mut bases=v.enemy.iter().copied().filter(|t|matches!(v.w.name(t),"GAYARD"|"NAYARD"|"YAYARD"|"DRED"|"CARRIER")).collect::<Vec<_>>();
        bases.sort_by_key(|t|gap(raw(t),pos).to_bits());
        for t in bases{
            if v.in_range(u,t){out.insert(p,clash::engage(v,u,t,&self.awareness.owners,"HAITUN:raid"));return}
            if let Some(q)=leg(v,u,raw(t),reach(v,u,t).max(1.),&threats){
                out.insert(p,march_to(u,vector(q),0.,false,"HAITUN:flank"));return
            }
        }
        let cmd=if let Some(t)=ally{march_to(u,vector(raw(t)),2.,false,"HAITUN:join fleet")}
            else{self.watch.guard(v,&self.awareness,u,"HAITUN",true,false)};
        out.insert(p,cmd);
    }
    pub(super) fn allied_orders<'a>(&mut self,v:&View<'a>,available:&[&'a Object],out:&mut Actions){
        for &u in available{
            if out.contains_key(&u.pointer_self){continue}
            match role(v,u){
                "SNIPEFVMOV"=>self.sniper(v,u,out),
                "HAITUN"=>self.dolphin(v,u,out),
                "REPAIR"=>{
                    let target=available.iter().copied().filter(|t|role(v,t)=="T1TANK").min_by_key(|t|
                        (t.health>=v.w.types[&t.pointer_technotypeclass].strength,gap(raw(t),raw(u)).to_bits()));
                    if let Some(t)=target{
                        let q=escort::toward(vector(raw(t)),vector(raw(u)),2.);
                        out.insert(u.pointer_self,march_to(u,q,1.,false,"repair IFV:escort"));
                    }
                }
                _=>{}
            }
        }
    }
}

#[cfg(test)]
#[path="allied_tests.rs"] mod tests;
