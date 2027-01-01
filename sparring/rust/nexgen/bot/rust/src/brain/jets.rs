use super::*;
use crate::brain::profiles::compensated;
type Id=(Ptr,u32,Ptr);
type Gun=(Pos,Vec<(f64,f64,f64)>);
type Jets<'a>=Vec<&'a Object>;
type Path=Vec<Pos>;
const INF:f64=f64::INFINITY;
fn identity(u:&Object)->Id{(u.pointer_self,u.unique_id,u.pointer_house)}

fn exposure(a:Pos,b:Pos,g:Pos,r:f64)->f64{
    let (dx,dy)=(f64::from(b.0-a.0)/256.,f64::from(b.1-a.1)/256.);
    let (x,y)=(f64::from(g.0-a.0)/256.,f64::from(g.1-a.1)/256.);
    let length=dx.hypot(dy);
    if length==0.{return 0.}
    let across=(x*dy-y*dx)/length;
    if across.abs()>=r{return 0.}
    let middle=(x*dx+y*dy)/length;
    let half=(r*r-across*across).max(0.).sqrt();
    (length.min(middle+half)-(middle-half).max(0.)).max(0.)
}
fn guns(v:&View,u:&Object)->Vec<Gun>{
    let Some(armor)=v.w.profile(u)else{return vec![]};
    v.enemy.iter().copied().filter(|t|!t.immobilized).filter_map(|t|{
        let p=v.w.profile(t)?;
        let arms:Vec<_>=p.weapons.iter().filter(|a|a.aa).filter_map(|a|{
            let damage=a.damage*f64::from(a.burst)*a.verses[armor.armor as usize]*p.firepower/armor.protection;
            (damage>0.).then_some((a.range,damage,a.rof.max(1.)))
        }).collect();
        (!arms.is_empty()).then(||(v.w.catalog.origin(t,v.w.name(t)),arms))
    }).collect()
}
fn loss(path:&[Pos],guns:&[Gun],speed:f64,limit:f64,margin:f64)->f64{
    let frames=112./speed.max(1.);let mut sum=0.;
    for (origin,weapons)in guns{
        let worst=weapons.iter().map(|&(r,damage,cycle)|{
            let inside=compensated(path.windows(2).map(|p|exposure(p[0],p[1],*origin,r+margin)));
            damage*(inside*frames/cycle).ceil()
        }).fold(0.,f64::max);
        sum+=worst;
        if sum>=limit{break}
    }
    sum
}
fn bypass(start:Pos,end:Pos,home:Pos,guns:&[Gun],hp:f64,speed:f64,cells:&HashMap<Pos,i32>)->Option<Path>{
    let mut best=loss(&[start,end,home],guns,speed,hp,1.);
    let mut choice=(best<hp).then(Vec::new);
    let span=gap(start,end);
    if best==0.||cells.is_empty()||span<6.{return choice}
    best=best.min(hp);
    let scale=112./speed.max(1.);
    let (ux,uy)=(f64::from(end.0-start.0)/256./span,f64::from(end.1-start.1)/256./span);
    let mut unavoidable=0.;let mut blockers=vec![];
    for (origin,weapons)in guns{
        let radius=weapons.iter().map(|w|w.0).fold(0.,f64::max);
        if exposure(start,end,*origin,radius+1.)==0.{continue}
        let dist=gap(*origin,end);
        unavoidable+=weapons.iter().map(|&(r,hit,cycle)|hit*(2.*span.min((r+1.-dist).max(0.))*scale/cycle).ceil()).fold(0.,f64::max);
        if unavoidable>=hp{return None}
        let (dx,dy)=(f64::from(origin.0-start.0)/256.,f64::from(origin.1-start.1)/256.);
        let along=dx*ux+dy*uy;
        if 0.<along&&along<span{blockers.push((along,dy*ux-dx*uy,radius));}
    }
    if blockers.is_empty(){return choice}
    let cell=|x:f64,y:f64|{
        let i=(start.0 as f64/256.+x*ux-y*uy).floor()as i32;
        let j=(start.1 as f64/256.+x*uy+y*ux).floor()as i32;
        cells.contains_key(&(i,j)).then(||mid((i,j)))
    };
    let low=blockers.iter().map(|b|b.0).fold(INF,f64::min);
    let high=blockers.iter().map(|b|b.0).fold(-INF,f64::max);
    let width=blockers.iter().map(|b|b.2).fold(0.,f64::max);
    let mut candidates=Vec::with_capacity(12);
    for side in [1.,-1.]{
        let outside=blockers.iter().map(|b|side*b.1+b.2).fold(-INF,f64::max);
        for margin in [4.,8.]{
            let offset=side*(outside+margin);
            if offset.abs()>24.{continue}
            let far=(span+4.).min(high+width);
            for xs in [&[(low+high)/2.][..],&[far],&[(low-width).max(2.),(span-2.).min(high+width)]]{
                let Some(turns)=xs.iter().map(|&x|cell(x,offset)).collect::<Option<Path>>()else{continue};
                let mut last=start;
                let length=compensated(turns.iter().chain([&end]).map(|&p|{let a=last;last=p;gap(a,p)}));
                if length<=span+28.{candidates.push((length,turns));}
            }
        }
    }
    candidates.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_,turns) in candidates{
        let route:Path=[start].into_iter().chain(turns.iter().copied()).chain([end]).chain(turns.iter().rev().copied()).chain([home]).collect();
        let cost=loss(&route,guns,speed,best,1.5);
        if cost<best{choice=Some(turns);best=cost;if cost==0.{break}}
    }
    choice
}

#[derive(Clone)]
pub(super) struct Flight{
    pub target:Id,pub pad:Id,pub turns:Path,pub expires:u32,pub passed:usize,pub returning:bool,
}
#[derive(Default)]
pub(super) struct Wings{
    pub routes:HashMap<Id,Flight>,pub targets:HashMap<Id,Id>,pub impacts:HashMap<Id,u32>,pub escorted:HashSet<Id>,
}
fn get<'a>(v:&View<'a>,key:Id)->Option<&'a Object>{
    v.snap.index.get(&key.0).copied().filter(|o|identity(o)==key&&live(o))
}
fn enemy<'a>(v:&View<'a>,key:Id)->Option<&'a Object>{
    get(v,key).filter(|o|v.enemy.iter().any(|t|t.pointer_self==o.pointer_self))
}
fn rounds(v:&View,u:&Object)->Option<i32>{
    let key=identity(u);
    v.snap.ammo.iter().rev().find_map(|&(p,n,h,r)|((p,n,h)==key).then_some(r))
}
fn pads<'a>(v:&View<'a>,owner:Ptr)->Jets<'a>{
    v.snap.s.objects.iter().filter(|o|o.pointer_house==owner&&o.object_type==6&&live(o)&&matches!(v.w.name(o),"GAAIRC"|"AMRADR")).collect()
}
fn speed(v:&View,u:&Object)->f64{v.w.catalog.get(v.w.name(u),"Speed").trim().parse().unwrap_or(14.)}
fn send<'a>(v:&View<'a>,u:&'a Object,point:Pos,reason:&str,out:&mut Actions){
    let step=Step::Move{goal:point,stop:0.,max:0.,alternatives:vec![],exact:false};
    let mut a=Action::direct(Purpose::Advance,step,0,reason);
    let cover=Exposure::new(v,u);
    a.tower_safe=cover.defended()&&cover.segment(raw(u),point);
    out.insert(u.pointer_self,a);
}
fn land(u:&Object,pad:&Object,reason:&str,out:&mut Actions){
    let mut a=Action::direct(Purpose::Advance,Step::Hold,pad.pointer_self,reason);
    a.limits.fighter_return=true;out.insert(u.pointer_self,a);
}
fn attack(u:&Object,t:&Object,reason:&str,out:&mut Actions){
    out.insert(u.pointer_self,Action::direct(Purpose::Fire,Step::Attack,t.pointer_self,reason));
}
fn unsafe_trip(u:&Object,end:Pos,home:&Object,cover:&[Gun],speed:f64)->bool{
    let hp=u.health as f64;
    loss(&[raw(u),end,raw(home)],cover,speed,hp,1.)>=hp
}

struct Apron<'a>{
    home:&'a Object,speed:f64,armor:(i32,u64),
}
#[derive(Default)]
struct Sortie<'a>{
    apron:HashMap<Ptr,Apron<'a>>,coverage:HashMap<(i32,u64),Vec<Gun>>,
    paths:HashMap<(Ptr,Ptr),Option<Path>>,ready:Jets<'a>,parked:Jets<'a>,
}
impl<'a> Sortie<'a>{
    fn package(&mut self,v:&View,all:bool,t:&Object)->(Jets<'a>,f64){
        let mut hits=vec![];
        for &u in if all{&self.parked}else{&self.ready}{
            let damage=contact::hp_damage(v.w,u,t,&v.eligible(u,t));
            if damage<=0.{continue}
            let info=&self.apron[&u.pointer_self];
            let cover=&self.coverage[&info.armor];
            let plan=self.paths.entry((u.pointer_self,t.pointer_self)).or_insert_with(||
                bypass(raw(u),raw(t),raw(info.home),cover,u.health as f64,info.speed,&v.w.nav.idx));
            if plan.is_some(){hits.push((damage,gap(raw(u),raw(t)),u));}
        }
        hits.sort_by(|a,b|b.0.total_cmp(&a.0).then(a.1.total_cmp(&b.1)).then(a.2.pointer_self.cmp(&b.2.pointer_self)));
        let mut group=vec![];let mut total=0.;
        for (hit,_,u)in hits{
            group.push(u);total+=hit;
            if total>=t.health as f64{break}
        }
        (group,total)
    }
    fn dispatch(&mut self,v:&View,wings:&mut Wings,group:Jets<'a>,t:&Object,reserved:&mut HashSet<Ptr>,out:&mut Actions){
        reserved.insert(t.pointer_self);
        for u in group{
            let ptr=u.pointer_self;
            let turns=self.paths.remove(&(ptr,t.pointer_self)).flatten().unwrap();
            if let Some(&q)=turns.first(){
                let expires=v.f+(900.+30.*gap(raw(u),raw(t)))as u32;
                wings.routes.insert(identity(u),Flight{target:identity(t),pad:identity(self.apron[&ptr].home),turns,expires,passed:0,returning:false});
                send(v,u,q,"FTRMOV:outbound",out);
            }else{attack(u,t,if t.object_type==6{"FTRMOV:building salvo"}else{"FTRMOV:unit strike"},out);}
            self.ready.retain(|jet|jet.pointer_self!=ptr);
            self.parked.retain(|jet|jet.pointer_self!=ptr);
        }
    }
}
impl Wings{
    fn follow(&mut self,v:&View,u:&Object,mut route:Flight,info:&Apron,cover:&[Gun],n:i32,reserved:&mut HashSet<Ptr>,out:&mut Actions){
        let key=identity(u);let home=get(v,route.pad).unwrap_or(info.home);
        if v.f>route.expires{
            if u.airborne{land(u,home,"FTRMOV:expired",out);}
            return
        }
        if let Some(t)=enemy(v,route.target).filter(|_|n!=0&&!route.returning){
            while route.passed<route.turns.len()&&gap(raw(u),route.turns[route.passed])<=3.{route.passed+=1;}
            let remaining=&route.turns[route.passed..];
            let path:Path=[raw(u)].into_iter().chain(remaining.iter().copied()).chain([raw(t)])
                .chain(route.turns.iter().rev().copied()).chain([raw(home)]).collect();
            let hp=u.health as f64;
            if loss(&path,cover,info.speed,hp,1.)<hp&&!v.eligible(u,t).is_empty(){
                reserved.insert(t.pointer_self);
                if let Some(&next)=remaining.first(){send(v,u,next,"FTRMOV:outbound",out);}
                else{
                    self.targets.insert(key,route.target);
                    if u.current_mission!=1||u.target_object!=t.pointer_self{attack(u,t,"FTRMOV:flank strike",out);}
                }
                self.routes.insert(key,route);return
            }
        }
        route.returning=true;
        if u.airborne{
            while route.passed>0&&gap(raw(u),route.turns[route.passed-1])<=3.{route.passed-=1;}
            if route.passed>0{
                send(v,u,route.turns[route.passed-1],"FTRMOV:return leg",out);
                self.routes.insert(key,route);return
            }
            land(u,home,"FTRMOV:land",out);
        }
    }

    fn strike<'a>(&mut self,v:&View<'a>,jets:&[&'a Object],reserved:&mut HashSet<Ptr>,out:&mut Actions){
        let bases=pads(v,jets[0].pointer_house);
        if bases.is_empty(){return}
        let mut line=Sortie::default();
        for &u in jets{
            let (Some(n),Some(profile))=(rounds(v,u),v.w.profile(u))else{continue};
            let key=identity(u);let p=u.pointer_self;
            if let Some(previous)=self.targets.remove(&key).filter(|_|n==0){
                self.impacts.insert(previous,v.f+45);reserved.insert(previous.0);
            }
            let home=*bases.iter().min_by_key(|b|(gap(raw(b),raw(u)).to_bits(),b.pointer_self)).unwrap();
            let armor=(profile.armor,profile.protection.to_bits());
            let cover=line.coverage.entry(armor).or_insert_with(||guns(v,u));
            let speed=speed(v,u);
            let info=Apron{home,speed,armor};
            if let Some(route)=self.routes.remove(&key){
                self.follow(v,u,route,&info,cover,n,reserved,out);continue
            }
            if matches!(u.current_mission,1|5|11)&&u.target_object!=0&&n!=0{
                if let Some(&t)=v.enemy.iter().find(|t|t.pointer_self==u.target_object){
                    if !unsafe_trip(u,raw(t),home,cover,speed){
                        reserved.insert(t.pointer_self);self.targets.insert(key,identity(t));continue
                    }
                }
                if u.current_mission==1&&u.airborne{land(u,home,"FTRMOV:abort unsafe run",out);continue}
            }
            if u.airborne||matches!(u.current_mission,1|7|12){continue}
            line.apron.insert(p,info);line.parked.push(u);
            if n>0{line.ready.push(u);}
        }
        if line.ready.is_empty(){return}
        let mut targets:Jets=v.enemy.iter().copied().filter(|t|!reserved.contains(&t.pointer_self)&&
            !yes(v.w.catalog.get(v.w.name(t),"Immune"))&&!yes(v.w.catalog.get(v.w.name(t),"Spawned"))).collect();
        targets.sort_by_key(|t|(t.object_type!=6,Reverse(v.w.price(t)),t.health,gap(raw(t),raw(jets[0])).to_bits(),t.pointer_self));
        let mut partial=None;
        for t in targets{
            let (group,damage)=line.package(v,false,t);
            if damage>=t.health as f64{
                line.dispatch(v,self,group,t,reserved,out);partial=None;
                if line.ready.is_empty(){return}
            }else if t.object_type==6{
                if line.parked.len()>line.ready.len()&&line.package(v,true,t).1>=t.health as f64{return}
            }else if !group.is_empty()&&partial.is_none(){partial=Some((group,t));}
        }
        if let Some((group,t))=partial{line.dispatch(v,self,group,t,reserved,out);}
    }
    pub(super) fn plan<'a>(&mut self,v:&View<'a>,jets:&[&'a Object],out:&mut Actions){
        if jets.is_empty(){return}
        let mut groups=indexmap::IndexMap::<Ptr,Jets>::new();
        for &u in jets{groups.entry(u.pointer_house).or_default().push(u);}
        let controlled:HashSet<_>=jets.iter().map(|u|identity(u)).collect();
        self.routes.retain(|k,_|controlled.contains(k));
        self.targets.retain(|k,t|get(v,*k).is_some()&&get(v,*t).is_some());
        self.impacts.retain(|k,end|*end>=v.f&&get(v,*k).is_some());
        let mut reserved=self.impacts.keys().map(|k|k.0).collect();
        for team in groups.values(){self.strike(v,team,&mut reserved,out);}
        for &u in jets{
            if !self.escorted.remove(&identity(u))||out.contains_key(&u.pointer_self)||!u.airborne||matches!(u.current_mission,1|7|12){continue}
            if let Some(b)=pads(v,u.pointer_house).into_iter().min_by_key(|b|gap(raw(u),raw(b)).to_bits()){
                land(u,b,"FTRMOV:escort complete",out);
            }
        }
    }
    pub(super) fn coordinate(&mut self,v:&View,u:&Object,goal:Pos,out:&mut Actions){
        let key=identity(u);
        self.routes.remove(&key);
        if matches!(u.current_mission,7|12)||rounds(v,u).unwrap_or_default()<=0{return}
        let Some(home)=pads(v,u.pointer_house).into_iter().min_by_key(|b|gap(raw(u),raw(b)).to_bits())else{return};
        let cover=guns(v,u);let speed=speed(v,u);
        let radius=number_setting(v,"EncounterRadius",12.);
        let targets:Jets=v.enemy.iter().copied().filter(|t|gap(raw(t),goal).min(gap(raw(t),raw(u)))<=radius&&
            !v.eligible(u,t).is_empty()&&!unsafe_trip(u,raw(t),home,&cover,speed)).collect();
        self.escorted.insert(key);
        if let Some(t)=contact::best(v,u,&targets,"",INF,false,false,None){
            if u.current_mission!=1||u.target_object!=t.pointer_self{attack(u,t,"COORD:air support",out);}
        }else if unsafe_trip(u,goal,home,&cover,speed){
            if u.airborne{land(u,home,"COORD:unsafe",out);}
        }else if gap(raw(u),goal)>3.{send(v,u,goal,"COORD:air escort",out);}
    }
}


#[cfg(test)]
#[test]
fn jet_paths(){
    let Some((mut w,dir))=crate::brain::directions::tests::replay_setup()else{return};
    super::coordination::tests::map(&mut w,false);
    let file=std::fs::File::open(dir.parent().unwrap().join("jet-paths.json.gz")).unwrap();
    type Case=(Pos,Pos,Pos,Vec<Gun>,f64,f64,Option<Path>,f64);
    let cases:Vec<Case>=serde_json::from_reader(flate2::read::GzDecoder::new(file)).unwrap();
    assert_eq!(cases.len(),320);
    for (i,(a,b,h,g,hp,speed,want,cost))in cases.into_iter().enumerate(){
        assert_eq!(loss(&[a,b,h],&g,speed,hp,1.),cost,"loss {i}");
        assert_eq!(bypass(a,b,h,&g,hp,speed,&w.nav.idx),want,"path {i}");
    }
    assert_eq!(exposure((0,0),(2560,0),(1280,512),2.),0.);
    assert_eq!(exposure((0,0),(2560,0),(1280,0),2.),4.);
}

#[cfg(test)]
#[test]
fn jet_flank_and_overlapping_fire(){
    let cell=|x:i32,y:i32|(256*x+128,256*y+128);
    let cells:HashMap<Pos,i32>=(50..=180).flat_map(|x|(60..=160).map(move|y|((x,y),0))).collect();
    let start=cell(67,109);let home=cell(66,109);let end=cell(134,107);
    let mut guns=vec![(cell(126,102),vec![(12.,40.,20.)]),(cell(132,86),vec![(12.,40.,20.)]),
                      (cell(123,97),vec![(10.,35.,20.)]),(cell(146,95),vec![(12.,40.,20.)])];
    assert!(loss(&[start,end,home],&guns,14.,200.,1.)>=200.);
    let turns=bypass(start,end,home,&guns,200.,14.,&cells).unwrap();
    assert!(!turns.is_empty());
    let mut path=vec![start];path.extend(turns.iter().copied());path.push(end);path.extend(turns.iter().rev().copied());path.push(home);
    let expected=loss(&path,&guns,14.,200.,1.);
    assert!(expected>0.&&expected<200.);
    assert_eq!(turns,[(35456,30336)]);
    assert_eq!(expected,160.);
    assert!(bypass(start,end,home,&guns,100.,14.,&cells).is_none());
    guns.push((end,vec![(12.,40.,20.)]));
    assert!(bypass(start,end,home,&guns,200.,14.,&cells).is_none());
    for (damage,lethal) in [(25.,false),(100.,true)]{
        let route=[(0,0),(2560,0),(0,0)];
        assert_eq!(loss(&route,&[((1280,0),vec![(2.,damage,80.)])],14.,200.,1.)>=200.,lethal);
    }
}
