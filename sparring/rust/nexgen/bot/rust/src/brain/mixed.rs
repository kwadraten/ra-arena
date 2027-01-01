use super::*;
use super::super::super::profiles::Catalog;
const INF:f64=f64::INFINITY;
const EPS:f64=1e-8;

struct Heat{
    stages:Vec<Arc<Profile>>,threshold:Vec<f64>,up:f64,down:f64,
    value:f64,slot:usize,last:f64,active:bool,
}
impl Heat{
    fn new(w:&World,u:&Unit)->Result<Option<Self>>{
        let c=&w.catalog;let name=&u.p.reg;
        if !yes(c.get(name,"IsGattling")){return Ok(None)}
        let numeric=|key:&str,default:f64|c.get(name,key).parse::<f64>().ok().filter(|x|x.is_finite()).unwrap_or(default);
        let n=numeric("WeaponStages",1.)as i32;ensure!((1..=16).contains(&n),"invalid weapon stages {name}");
        let known=u.obj.combat_telemetry_version!=0;let elite=known&&u.obj.veterancy>=2.;
        let mut threshold=vec![];let mut stages=vec![];
        for i in 0..n{
            let k=format!("Stage{}",i+1);
            let ordinary=numeric(&k,-1.);
            let value=if elite{numeric(&format!("Elite{k}"),ordinary)}else{ordinary};
            ensure!(value>threshold.last().copied().unwrap_or(0.),"invalid gattling threshold {name}");
            threshold.push(value);
            stages.push(c.profile(&w.types[&u.obj.pointer_technotypeclass],u.obj,false,Some(2*i)).context("missing gattling stage")?);
        }
        let slot=if known{(u.obj.current_weapon_number/2).clamp(0,n-1)as usize}else{0};
        Ok(Some(Self{value:if slot==0{0.}else{threshold[slot-1]},slot,threshold,stages,last:0.,active:false,
            up:numeric("RateUp",1.).max(0.),down:numeric("RateDown",0.).max(0.)}))
    }
    fn advance(&mut self,t:f64){
        let delta=(t-self.last).max(0.);
        if self.active{self.value=(self.value+delta*self.up).min(*self.threshold.last().unwrap());}
        else if delta>0.{self.value=if self.down>0.{(self.value-delta*self.down).max(0.)}else{0.}}
        self.slot=self.threshold.partition_point(|x|*x<=self.value).min(self.stages.len()-1);self.last=t;
    }
    fn switch(&mut self,active:bool)->f64{
        self.active=active;
        if !active&&self.down==0.{self.value=0.;self.slot=0;}
        if active&&self.up>0.&&self.slot+1<self.stages.len(){
            self.last+((self.threshold[self.slot]-self.value)/self.up).max(1.)
        }else if !active&&self.slot>0&&self.down>0.{
            self.last+((self.value-self.threshold[self.slot-1])/self.down+1e-6).max(1.)
        }else{INF}
    }
}
fn overload(c:&Catalog)->Result<Vec<(f64,f64,f64)>>{
    let parse=|key,d:&str|->Result<Vec<f64>>{
        let text=c.section("General").and_then(|r|r.get(key)).map_or(d,String::as_str);
        text.split(',').map(|x|{
            let token=x.trim();
            let b=token.as_bytes();
            let clean;
            let value=if token.contains('_')&&b.iter().enumerate().all(|(i,&v)|v!=b'_'||
                i>0&&b[i-1].is_ascii_digit()&&b.get(i+1).is_some_and(u8::is_ascii_digit)){
                clean=token.replace('_',"");clean.as_str()
            }else{token};
            value.parse::<f64>().map_err(|_|anyhow::anyhow!("could not convert string to float: {}",draws::quoted(token)))
        }).collect()
    };
    let count=parse("OverloadCount","3,6,10,50")?;
    let damage=parse("OverloadDamage","0,50,100,500")?;
    let ticks=parse("OverloadFrames","30,60,60,60")?;
    ensure!(!count.is_empty()&&count.len()==damage.len()&&damage.len()==ticks.len(),"脑车过载参数长度不一致");
    ensure!(count.iter().chain(&damage).chain(&ticks).all(|&x|x.is_finite()&&x>=0.)&&
        count.windows(2).all(|p|p[0]<=p[1])&&ticks.iter().all(|&n|n>0.),"脑车过载参数无效");
    Ok((0..count.len()).map(|i|(count[i],damage[i],ticks[i].max(1.))).collect())
}
#[derive(Clone,Copy)]
struct Shot{slot:usize,kind:Effect,damage:f64,delay:f64,cap:usize}
#[derive(Clone,Copy)]
struct Pick{j:usize,shot:Shot,weight:f64}
fn ability(k:Effect)->bool{matches!(k,Effect::Control|Effect::Magnetic)}
struct Sim<'a>{
    w:&'a World,units:Vec<Unit<'a>>,order:Vec<usize>,scenario:usize,cut:usize,op:Option<&'a Opening>,terrain:bool,
    rng:[draws::Stream;2],drop_rng:[draws::Stream;2],rules:Vec<(f64,f64,f64)>,
    side:Vec<usize>,hp:Vec<f64>,next:Vec<f64>,held:Vec<Option<usize>>,end:Vec<f64>,
    reload:Vec<f64>,lifted:Vec<bool>,control:Vec<Option<usize>>,infinite:Vec<bool>,over:Vec<f64>,
    heat:Vec<Option<Heat>>,clock:f64,events:[usize;10],
    cache:HashMap<(usize,usize,usize),Vec<Shot>>,
}
impl Sim<'_>{
    fn base(&self,i:usize)->usize{usize::from(i>=self.cut)}
    fn vehicle(&self,i:usize)->bool{
        let u=self.units[i].obj;!matches!(u.object_type,6|15)&&target_domain(u)!=3
    }
    fn targets(&self,i:usize)->impl Iterator<Item=usize>{
        let (a,b)=if i<self.cut{(0..self.cut,self.cut..self.units.len())}else{(self.cut..self.units.len(),0..self.cut)};
        a.chain(b)
    }
    fn clear(&mut self){
        let mut changed=false;
        loop{
            let start=self.held.clone();let mut crushed=vec![false;self.hp.len()];
            for &i in &self.order{
                let Some(source)=self.held[i]else{continue};
                let valid=self.hp[i]>0.&&self.hp[source]>0.&&start[source].is_none()&&self.side[i]!=self.side[source];
                if valid&&self.end[i]>self.clock{continue}
                if valid{
                    let victims:Vec<_>=self.targets(source).filter(|&j|j!=i&&self.hp[j]>0.&&self.side[j]!=self.side[source]&&
                        self.vehicle(j)&&start[j].is_none()).collect();
                    if !victims.is_empty(){
                        let chance=(self.w.catalog.settings.crush*[0.75,1.,1.25][self.scenario]).min(1.);
                        let original=self.base(source);let rng=&mut self.drop_rng[original];self.events[7]+=1;
                        if rng.draw()<chance{
                            let other=victims[rng.index(victims.len())];crushed[i]=true;crushed[other]=true;self.events[5]+=1;
                        }
                    }
                }
                self.held[i]=None;self.end[i]=INF;
                if self.hp[i]>0.{self.next[i]=if self.next[i].is_finite(){self.next[i].max(self.clock+1.)}else{self.clock+1.}}
                self.next[source]=self.next[source].min(self.clock+self.reload[source]);changed=true;
            }
            let mut again=false;
            for(i,&dead)in crushed.iter().enumerate(){
                if dead&&self.hp[i]>0.{self.hp[i]=0.;self.events[8]+=1;again=true}
                if self.hp[i]<=0.{self.next[i]=INF}
            }
            for &i in &self.order{
                if let Some(c)=self.control[i]{
                    if self.hp[c]>0.&&self.hp[i]>0.{continue}
                    self.control[i]=None;
                    if self.hp[i]>0.{
                        self.side[i]=self.base(i);
                        if !self.next[i].is_finite(){self.next[i]=self.clock+1.}
                        self.events[2]+=1;
                    }
                    changed=true;
                }
            }
            if !again{break}
        }
        if changed{
            for i in 0..self.hp.len(){if self.hp[i]>0.&&!self.next[i].is_finite(){self.next[i]=self.clock}}
        }
    }
    fn links(&self,i:usize)->usize{(0..self.hp.len()).filter(|&j|self.hp[j]>0.&&self.control[j]==Some(i)).count()}
    fn overload(&mut self,apply:bool){
        let mut pending=vec![];
        for &i in &self.order{
            if !self.infinite[i]{continue}
            let n=self.links(i)as f64;
            let &(_,damage,interval)=self.rules.iter().find(|&&(limit,_,_)|n<=limit).unwrap_or(self.rules.last().unwrap());
            if self.hp[i]<=0.||damage<=0.{self.over[i]=INF}
            else if !self.over[i].is_finite(){self.over[i]=self.clock+interval}
            else if apply&&self.over[i]<=self.clock+EPS{
                pending.push((i,damage));self.over[i]=self.clock+interval;self.events[6]+=1;
            }
        }
        if !pending.is_empty(){
            for(i,x)in pending{
                self.hp[i]=(self.hp[i]-x).max(0.);
                if self.hp[i]<=0.{self.over[i]=INF}
            }
            self.clear()
        }
    }
}

impl Sim<'_>{
    fn options(&mut self,i:usize,j:usize)->&[Shot]{
        let u=&self.units[i];let v=&self.units[j];
        if self.held[j].is_some()||self.op.is_some_and(|o|o.disabled.contains(&(u.obj.pointer_self,v.obj.pointer_self))){return &[]}
        let slot=self.heat[i].as_ref().map_or(0,|h|h.slot);
        self.cache.entry((i,j,slot)).or_insert_with(||{
            let e=effect(self.w,u.obj,v.obj,self.terrain);
            let contact=matches!(u.p.reg.as_str(),"DOG"|"ADOG"|"DRON"|"SQD");
            if contact&&(e&1!=0||effect(self.w,v.obj,u.obj,self.terrain)&1!=0){return vec![]}
            let c=&self.w.catalog;let strength=v.p.armor as usize;
            let mut out=vec![];
            for(k,a)in u.p.weapons.iter().enumerate(){
                if !accepts(&u.p,&v.p,v.obj,target_domain(v.obj),a)||!a.engages(v.p.armor,u.obj,v.obj)||a.cliffs&&e&1!=0{continue}
                let rof=if e&2==0{a.rof}else{a.rof/(1.+c.settings.high)};
                let damage=match a.kind{
                    Effect::Magnetic if matches!(v.obj.object_type,6|15)||target_domain(v.obj)==3=>continue,
                    Effect::Control|Effect::Magnetic=>0.,
                    Effect::Temporal=>v.max*0.25,
                    _=>a.damage*a.burst as f64*a.verses[strength]*u.p.firepower/v.p.protection,
                };
                let cap=if yes(c.get(&a.name,"InfiniteMindControl")){c.settings.controls as usize}else{(a.damage as usize).max(1)};
                out.push(Shot{slot:k,kind:a.kind,damage,delay:rof.max(1.),cap});
            }
            out
        })
    }
    fn arrival(&self,i:usize,j:usize)->f64{
        self.op.and_then(|o|o.at.get(&(self.units[i].obj.pointer_self,self.units[j].obj.pointer_self))).copied().unwrap_or(0.)
    }
    fn candidates(&mut self,i:usize)->Vec<Pick>{
        let linked=self.links(i);let holding=self.held.iter().enumerate().any(|(j,k)|*k==Some(i)&&self.hp[j]>0.);
        let vehicles=(0..self.hp.len()).filter(|&k|self.hp[k]>0.&&self.side[i]!=self.side[k]&&self.vehicle(k)).count();
        let mut out=vec![];let cut=if i<self.cut{0}else{self.cut};
        for j in (cut..self.hp.len()).chain(0..cut){
            if self.hp[j]<=0.||self.side[i]==self.side[j]||self.arrival(i,j)>self.clock+EPS{continue}
            let u=&self.units[i];let v=&self.units[j];
            let scale=v.p.receive;
            let aim=self.op.filter(|o|self.clock<o.frames).and_then(|o|o.aims.get(&(u.obj.pointer_self,v.obj.pointer_self))).copied().unwrap_or(1.);
            let screen=if scale>1.{[0.8,1.,1.2][self.scenario]}else{1.};
            let vehicle_weight=v.cost.max(1.)/u.cost.max(1.);let hp=v.max;
            let mind=if v.p.behavior=="MIND"{self.w.catalog.settings.weight}else{1.};
            let controlled=self.control[j].is_some();let done=self.lifted[j];
            let mut top=None;let mut choice=None;
            for &shot in self.options(i,j){
                let skill=ability(shot.kind);
                let suitability=match shot.kind{
                    Effect::Control if shot.cap>0&&linked>=shot.cap||controlled=>continue,
                    Effect::Magnetic if holding||done&&vehicles<2=>continue,
                    _ if skill=>vehicle_weight,
                    _ if shot.damage<=0.=>continue,
                    _=>(shot.damage/hp).max(0.01).powf(0.25),
                };
                let priority=(skill,shot.damage/shot.delay);
                if top.is_none_or(|old|priority>old){
                    top=Some(priority);
                    let weight=scale*suitability*aim*(if skill{1.}else{mind})*screen;
                    choice=Some(Pick{j,shot,weight});
                }
            }
            if let Some(c)=choice.filter(|c|c.weight>0.){out.push(c)}
        }
        out
    }
    fn pick(&mut self,i:usize,skill:bool)->Option<Pick>{
        let mut options=self.candidates(i);
        options.retain(|a|ability(a.shot.kind)==skill);
        let mut total=0.;
        for a in &mut options{total+=a.weight;a.weight=total;}
        if options.is_empty(){return None}
        #[cfg(test)]
        mixed_tests::record_trigger(self,i);
        let original=self.base(i);let p=self.rng[original].draw()*total;
        options.into_iter().find(|a|a.weight>p)
    }
    fn heat_step(&mut self,advance:bool)->f64{
        let mut next=INF;
        for i in 0..self.heat.len(){
            if self.heat[i].is_none(){continue}
            let active=!advance&&self.hp[i]>0.&&self.held[i].is_none()&&!self.candidates(i).is_empty();
            let h=self.heat[i].as_mut().unwrap();let old=h.slot;
            if advance{h.advance(self.clock);}
            else{
                let change=h.switch(active);
                if self.hp[i]>0.{next=next.min(change)}
            }
            if h.slot!=old{self.events[9]+=1;}
            self.units[i].p=h.stages[h.slot].clone();
        }
        next
    }
    fn salvo(&mut self,pending:&[f64],controls:&[(usize,usize)],lifts:&[(usize,usize)]){
        for(i,&x)in pending.iter().enumerate(){self.hp[i]=(self.hp[i]-x).max(0.);}
        self.clear();
        for &(i,j)in controls{
            if self.hp[i]<=0.||self.hp[j]<=0.||self.side[i]==self.side[j]||self.control[j].is_some(){continue}
            self.control[j]=Some(i);self.side[j]=self.side[i];
            self.next[j]=if self.next[j].is_finite(){self.next[j].max(self.clock+1.)}else{self.clock+1.};self.events[1]+=1;
        }
        for &(i,j)in lifts{
            if self.hp[i]<=0.||self.hp[j]<=0.||self.side[i]==self.side[j]||self.held[j].is_some(){continue}
            self.held[j]=Some(i);self.lifted[j]=true;self.end[j]=self.clock+self.w.catalog.settings.hold as f64;
            self.reload[i]=(self.next[i]-self.clock).max(1.);self.next[i]=self.end[j]+self.reload[i];self.events[3]+=1;
        }
        self.clear();self.overload(false);
    }
    fn finished(&self)->bool{
        let mut parties=0;
        for (i,&hp)in self.hp.iter().enumerate(){if hp>0.{parties|=1<<self.side[i];if parties==3{return false}}}true
    }
    fn compute(&mut self)->i32{
        let n=self.units.len();let mut pending=vec![0.;n];let mut controls=vec![];let mut lifts=vec![];
        // Ivan places one charge per target. Detonation survives the loss
        // of the sapper. The simulator models delay, not a second instant shot.
        let mut bombs=vec![None::<(f64,f64)>;n];
        while self.clock<=self.w.catalog.settings.max_frames as f64{
            self.heat_step(true);self.clear();self.overload(true);
            if self.finished(){return 1}
            pending.fill(0.);controls.clear();lifts.clear();
            for (j,bomb) in bombs.iter_mut().enumerate(){
                if let Some((time,damage))=*bomb{if time<=self.clock+EPS{pending[j]+=damage;*bomb=None;}}
            }
            for index in 0..n{
                let i=self.order[index];
                if self.hp[i]<=0.||self.held[i].is_some()||self.next[i]>self.clock+EPS{continue}
                let Some(p)=self.pick(i,true)else{continue};
                self.next[i]=self.clock+p.shot.delay;
                if p.shot.kind==Effect::Control{controls.push((i,p.j))}else{lifts.push((i,p.j))}
            }
            self.salvo(&pending,&controls,&lifts);
            pending.fill(0.);
            for index in 0..n{
                let i=self.order[index];
                if self.hp[i]<=0.||self.held[i].is_some()||self.next[i]>self.clock+EPS{continue}
                let Some(p)=self.pick(i,false)else{
                    self.next[i]=(0..n).filter(|&j|self.hp[j]>0.&&self.side[j]!=self.side[i]).map(|j|self.arrival(i,j))
                        .filter(|&t|t>self.clock+EPS).fold(INF,f64::min);
                    continue
                };
                let j=p.j;self.next[i]=self.clock+p.shot.delay;
                let fuse=self.units[i].p.weapons[p.shot.slot].fuse;
                if fuse>0{
                    if bombs[j].is_none(){bombs[j]=Some((self.clock+fuse as f64,p.shot.damage));}
                    continue
                }
                pending[j]+=p.shot.damage;self.events[4]+=usize::from(self.held[j].is_some());
                let splash=self.units[i].p.weapons[p.shot.slot].splash;
                if splash!=0.{
                    let keep=self.units[i].p.clone();let name=&keep.weapons[p.shot.slot].name;
                    let start=if i<self.cut{0}else{self.cut};
                    for k in (start..n).chain(0..start){
                        if k==j||self.hp[k]<=0.||self.side[k]==self.side[i]||self.units[k].p.reg!=self.units[j].p.reg{continue}
                        if let Some(other)=self.options(i,k).iter().find(|a|keep.weapons[a.slot].name==*name){
                            pending[k]+=other.damage*splash;break
                        }
                    }
                }
            }
            self.salvo(&pending,&[],&[]);self.events[0]+=1;
            if self.finished(){return 1}
            let mut t=INF;
            for i in 0..n{
                if (!controls.is_empty()||!lifts.is_empty())&&self.hp[i]>0.&&!self.next[i].is_finite(){self.next[i]=self.clock+1.;}
                if self.hp[i]>0.&&self.held[i].is_none(){t=t.min(self.next[i]);}
                if let Some((time,_))=bombs[i]{t=t.min(time);}
                t=t.min(self.end[i]).min(self.over[i]);
            }
            t=t.min(self.heat_step(false));if !t.is_finite(){return 2}
            self.clock=if t<=self.clock+EPS{self.clock+1.}else{t};
        }
        3
    }
}
fn initialize<'a>(w:&'a World,duel:&'a Duel<'a>,scenario:usize)->Result<Sim<'a>>{
    let units:Vec<_>=duel.forces.iter().flat_map(|a|a.units.clone()).collect();let n=units.len();
    let cut=duel.forces[0].units.len();
    let mut order:Vec<_>=(0..n).collect();
    order.sort_by_key(|&i|(&units[i].p.reg,raw(units[i].obj),units[i].obj.pointer_self));
    let heat=units.iter().map(|u|Heat::new(w,u)).collect::<Result<Vec<_>>>()?;
    let infinite=units.iter().map(|u|u.p.weapons.iter().any(|a|a.kind==Effect::Control&&yes(w.catalog.get(&a.name,"InfiniteMindControl")))).collect();
    let hp=units.iter().map(|u|u.obj.health as f64).collect();
    let streams=|salt|duel.forces.each_ref().map(|f|draws::Stream::new(f.seed^salt));
    Ok(Sim{
        w,units,order,scenario,cut,op:duel.opening.as_ref(),terrain:duel.terrain,
        rng:streams([11,29,47][scenario]),drop_rng:streams([101,131,173][scenario]),rules:overload(&w.catalog)?,
        side:(0..n).map(|i|usize::from(i>=cut)).collect(),hp,next:vec![0.;n],held:vec![None;n],end:vec![INF;n],
        reload:vec![1.;n],lifted:vec![false;n],control:vec![None;n],infinite,over:vec![INF;n],heat,
        clock:0.,events:[0;10],cache:HashMap::new(),
    })
}
pub(super) fn simulate(w:&World,duel:&Duel,scenario:usize)->Result<Run>{
    let mut sim=initialize(w,duel,scenario)?;
    let cut=sim.cut;
    let state=sim.compute();
    #[cfg(test)]
    mixed_tests::record_end(&sim,duel,state);
    let other=sim.hp.split_off(cut);
    Ok(Run{events:sim.events,hp:[sim.hp,other],state,steps:sim.events[0],owners:Some(sim.side)})
}

#[cfg(test)]
#[path="mixed_tests.rs"] mod mixed_tests;
