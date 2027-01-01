#[path="reports.rs"] pub(in crate::brain) mod reports;
use super::*;
use super::super::{draws,profiles::{Arm,Profile,Effect,Settings},fire::{accepts,target_domain,lifted},ground::{gap,raw}};
use std::sync::Arc;
use anyhow::{ensure,Context};
type Pair=(u32,u32);
#[derive(Debug,Clone)]
pub(in crate::brain) struct Opening{
    pub at:HashMap<Pair,f64>,pub aims:HashMap<Pair,f64>,pub frames:f64,pub disabled:HashSet<Pair>,
}
impl Default for Opening{
    fn default()->Self{Self{at:HashMap::new(),aims:HashMap::new(),frames:90.,disabled:HashSet::new()}}
}
#[derive(Clone)]
struct Unit<'a>{
    obj:&'a Object,p:Arc<Profile>,max:f64,cost:f64,
}
struct Force<'a>{
    units:Vec<Unit<'a>>,passive:bool,seed:u64,missing:Vec<String>,
}
impl<'a> Force<'a>{
    fn new(snap:&Snap,objects:&[&'a Object],filter:bool)->Result<Self>{
        let w=snap.w;
        let mut units=Vec::new();let mut missing=Vec::new();
        for &u in objects.iter().filter(|u|u.health>0&&!lifted(u)){
            let Some(ty)=w.types.get(&u.pointer_technotypeclass)else{missing.push("未知兵种".into());continue};
            let Some(p)=w.catalog.profile(ty,u,false,None)else{
                let n=if ty.reg_id.trim().is_empty(){ty.name.trim()}else{ty.reg_id.trim()};
                let label=if n.is_empty(){"未知兵种".to_owned()}
                    else if ty.reg_id.trim().is_empty()||w.catalog.section(n).is_none(){format!("未知兵种:{n}")}
                    else if w.catalog.armor.slot(ty.armor_type,w.catalog.get(n,"Armor")).is_none(){format!("未知装甲:{n}")}
                    else{format!("缺少武器资料:{n}")};
                missing.push(label);continue;
            };
            units.push(Unit{obj:u,p,max:ty.strength.max(1)as f64,cost:f64::from(ty.cost.max(0))});
        }
        if units.is_empty(){
            if let Some(reason)=missing.first(){anyhow::bail!("{}",reason)}
            if objects.iter().any(|u|u.health>0&&lifted(u)){anyhow::bail!("在场车辆均被吊起，落地后重新估算")}
            anyhow::bail!("空部队团")
        }
        units.sort_by(|x,y|x.p.reg.cmp(&y.p.reg).then_with(||{
            let key=|o:&Object|(o.health,raw(o),o.pointer_self);
            key(x.obj).cmp(&key(y.obj))
        }));
        let passive=filter&&!units.iter().any(|u|snap.participant(u.obj));
        if passive{
            for u in &mut units{let p=Arc::make_mut(&mut u.p);p.weapons.clear();p.receive=1.;}
        }else if filter{units.retain(|u|snap.participant(u.obj));}
        let seed=draws::seed(units.iter().map(|u|(&*u.p,u.obj.health)));
        Ok(Self{units,passive,seed,missing})
    }
}
#[derive(Default)]
struct Table{
    #[cfg(test)]
    completed_rows:usize,
    hp:Vec<f64>,names:Vec<i32>,values:[Vec<f64>;5],arrival:Vec<f64>,aim:Vec<f64>,
    blocked:usize,high:usize,missing:bool,
}
fn effect(w:&World,u:&Object,v:&Object,terrain:bool)->i32{
    if target_domain(u)==3||target_domain(v)==3{return 4}
    if !terrain{return 0}
    w.nav.effect(point(u),point(v),u.on_bridge,v.on_bridge)
}
fn weapon_damage(u:&Unit,v:&Unit,arm:&Arm)->(f64,f64){
    let (d,uses)=match arm.kind{
        Effect::Control|Effect::Magnetic=>(0.,1.),
        Effect::Temporal=>(v.max*0.25,0.),
        _=>(arm.damage*arm.verses[v.p.armor as usize]*u.p.firepower/v.p.protection,0.),
    };
    (d*arm.burst as f64,uses)
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
struct Place{cell:Pos,domain:i32,bridge:bool}
impl Place{
    fn of(o:&Object)->Self{Self{cell:point(o),domain:target_domain(o),bridge:o.on_bridge}}
    fn trace(self,w:&World,b:Self)->i32{
        if self.domain==3||b.domain==3{4}
        else{w.nav.effect(self.cell,b.cell,self.bridge,b.bridge)}
    }
}
// Synchronous matrices only. Unit references are immutable native objects and
// geometry comes from this World. Replacing the snapshot drops all signatures.
struct Geometry{
    places:HashMap<u32,Place>,cache:HashMap<(Place,Place),i32>,
}
impl Geometry{
    fn prepare(forces:&[Force;2],terrain:bool)->Option<Self>{
        if !terrain||forces[0].units.len().saturating_mul(forces[1].units.len())<128{return None}
        let mut places=HashMap::new();
        for o in forces.iter().flat_map(|g|g.units.iter().map(|u|u.obj)){
            let key=Place::of(o);
            if places.insert(o.pointer_self,key).is_some_and(|prev|prev!=key){return None}
        }
        Some(Self{places,cache:HashMap::new()})
    }
    fn read(&mut self,w:&World,u:&Object,v:&Object)->i32{
        let a=self.places[&u.pointer_self];let b=self.places[&v.pointer_self];
        *self.cache.entry((a,b)).or_insert_with(||a.trace(w,b))
    }
}
fn make_table(w:&World,own:&Force,foe:&Force,terrain:bool,names:&BTreeMap<&str,i32>,mut geometry:Option<&mut Geometry>)->Result<Table>{
    let n=own.units.len().checked_mul(foe.units.len()).context("army size overflow")?;
    ensure!(n<=i32::MAX as usize,"native matrix index overflow");
    let mut t=Table::default();
    for a in &mut t.values{a.try_reserve_exact(n)?;a.resize(n,0.)}
    for (i,u)in own.units.iter().enumerate(){
        t.hp.push(u.obj.health as f64);t.names.push(names[u.p.reg.as_str()]);
        let contact=matches!(u.p.reg.as_str(),"DOG"|"ADOG"|"DRON"|"SQD");
        for(j,v)in foe.units.iter().enumerate(){
            let mut trace=|a:&Object,b:&Object|if let Some(g)=geometry.as_mut(){g.read(w,a,b)}else{effect(w,a,b,terrain)};
            let e=trace(u.obj,v.obj);
            t.missing|=e&4==0;
            let blocked=contact&&(e&1!=0||trace(v.obj,u.obj)&1!=0);
            let mut best=None;
            for a in &u.p.weapons{
                if !a.engages(v.p.armor,u.obj,v.obj)||!accepts(&u.p,&v.p,v.obj,target_domain(v.obj),a){continue}
                if blocked||a.cliffs&&e&1!=0{t.blocked+=1;continue}
                let (damage,uses)=weapon_damage(u,v,a);
                let value=if uses>0.{v.max}else{damage}/a.rof;
                if best.is_none_or(|(old,_,_,_)|value>old){best=Some((value,a,damage,uses));}
            }
            if let Some((_,a,damage,uses))=best{
                let rof=if e&2!=0{t.high+=1;a.rof/(1.+w.catalog.settings.high)}else{a.rof};
                let weight=v.p.receive*(damage/v.max).max(0.01).powf(0.25);
                for (column,x)in t.values.iter_mut().zip([damage,rof,a.splash,uses,weight]){column[i*foe.units.len()+j]=x;}
            }
        }
        #[cfg(test)]
        { t.completed_rows+=1; }
    }
    Ok(t)
}
fn asw(w:&World,forces:&[Force;2],tables:&mut [Table;2],opening:&mut Option<Opening>){
    let c=&w.catalog;
    if !forces.iter().any(|f|f.units.iter().any(|u|u.p.underwater)){return}
    let number=|r:&str,key:&str,d|c.get(r,key).parse::<f64>().unwrap_or(d);
    for side in 0..2{
        let us=&forces[side].units;let them=&forces[1-side].units;
        for(i,u)in us.iter().enumerate(){
            let plane=c.get(&u.p.reg,"Spawns");
            if u.p.behavior!="DEST"||c.behavior(plane)!="ASW"{continue}
            let drop=number(c.get(plane,"Primary"),"Range",0.);
            let speed=number(plane,"Speed",12.).max(1.);
            let Some(arm)=u.p.weapons.iter().find(|a|a.slot==1&&c.get(&a.name,"Spawner").eq_ignore_ascii_case("yes"))else{continue};
            let limit=if arm.range<0.{f64::INFINITY}else{arm.range};
            for(j,v)in them.iter().enumerate(){
                let k=i*them.len()+j;
                if !v.p.underwater||tables[side].values[0][k]<=0.{continue}
                let info=opening.get_or_insert_with(Opening::default);
                let dist=gap(raw(u.obj),raw(v.obj));
                let sub=number(&v.p.reg,"Speed",0.)/60.;
                let close=(number(&u.p.reg,"Speed",0.)/60.+sub).max(0.001);
                let launch=(dist-limit).max(0.)/close;let flight=(dist.min(limit)-drop).max(0.)*112./speed;
                let pair=(u.obj.pointer_self,v.obj.pointer_self);
                let a=info.at.entry(pair).or_default();*a=a.max(launch)+flight;
                let torpedo=v.p.weapons.iter().filter(|a|accepts(&v.p,&u.p,u.obj,target_domain(u.obj),a)&&a.engages(u.p.armor,v.obj,u.obj))
                    .map(|a|a.range.max(0.)).fold(0.,f64::max);
                let near=(dist.min(limit).min(torpedo)-drop).max(0.)*112./speed;
                tables[side].values[1][k]+=flight+near;
                if tables[1-side].values[0][j*us.len()+i]>0.&&sub>0.{
                    let travel=(dist-torpedo).max(0.);let shared=launch.min(travel/close);
                    let a=info.at.entry((pair.1,pair.0)).or_default();*a=a.max(shared+(travel-shared*close).max(0.)/sub)
                }
            }
        }
    }
}

struct Duel<'a>{
    forces:[Force<'a>;2],tables:[Table;2],opening:Option<Opening>,special:bool,staged:bool,terrain:bool,
}
#[derive(Debug)]
struct Run{events:[usize;10],hp:[Vec<f64>;2],state:i32,steps:usize,owners:Option<Vec<usize>>}
struct Batch{rng:draws::Stream,values:Vec<f64>,offset:usize}
impl Batch{
    fn supply(&mut self,n:usize){
        let available=self.values.len()-self.offset;
        if available<n{
            self.values.copy_within(self.offset..,0);self.values.truncate(available);self.offset=0;
            self.values.extend((0..4096.max(n-available)).map(|_|self.rng.draw()));
        }
    }
    fn ptr(&self)->V{self.values[self.offset..].as_ptr()}
    fn count(&self)->i32{(self.values.len()-self.offset).min(i32::MAX as usize)as i32}
}
// In the reference, sums over long contiguous rows are reduced in separate
// NumPy buffers. One full-width pairwise tree can change the chosen target.
const SUM_BLOCK:usize=8192;

unsafe fn wide_salvos(api:&Battle,handle:Ptr,limit:f64,batches:&mut [Batch;2],
                      sums:[&mut [f64];2])->Result<(i32,usize)>{
    // Only the very wide case needs individual entry points. The handle is
    // owned by simulate. Prepare, target selection, hits and damage stay native.
    let prepare=*api._lib.get::<unsafe extern "C" fn(Ptr,i32,f64)->i32>(b"battle_prepare")?;
    let weights=*api._lib.get::<unsafe extern "C" fn(Ptr,i32)->V>(b"battle_weights")?;
    let reduce=*api._lib.get::<unsafe extern "C" fn(Ptr,i32,*mut f64)->i32>(b"battle_reduce")?;
    let fire=*api._lib.get::<unsafe extern "C" fn(Ptr,i32,f64,V,V)->i32>(b"battle_fire")?;
    let finish=*api._lib.get::<unsafe extern "C" fn(Ptr)->f64>(b"battle_finish")?;
    let sizes=sums.each_ref().map(|s|s.len());
    let (mut clock,mut steps)=(0.,0);
    while clock<=limit{
        let mut attack=false;
        for (i,batch) in batches.iter_mut().enumerate(){
            let side=i as i32;
            let n=prepare(handle,side,clock);
            ensure!(n>=0&&n as usize<=sizes[i],"invalid native salvo size {n}");
            if n==0{continue}
            let width=sizes[1-i];
            let ready=if width<=4096{
                reduce(handle,side,sums[i].as_mut_ptr())
            }else{
                // The contiguous active rows remain valid until fire.
                let rows=weights(handle,side);
                ensure!(!rows.is_null(),"missing native weights");
                let len=(n as usize).checked_mul(width).context("native weights overflow")?;
                let values=std::slice::from_raw_parts(rows,len);
                let mut count=0;
                for (out,row) in sums[i].iter_mut().zip(values.chunks_exact(width)){
                    *out=numpy_sum(row);
                    count+=i32::from(*out>0.);
                }
                count
            };
            ensure!((0..=n).contains(&ready),"invalid native ready count {ready}");
            batch.supply(ready as usize);
            let fired=fire(handle,side,clock,sums[i].as_ptr(),batch.ptr());
            ensure!(fired==ready,"native salvo draw count {fired} vs {ready}");
            batch.offset+=fired as usize;
            attack|=ready>0;
        }
        let next=finish(handle);
        steps+=1;
        if next<0.{return Ok((1,steps))}
        if !next.is_finite()||next<=clock&&!attack{return Ok((2,steps))}
        clock=next;
    }
    Ok((3,steps))
}
impl<'a> Duel<'a>{
    fn forces(snap:&Snap,groups:[&[&'a Object];2],filter:bool)->Result<[Force<'a>;2]>{
        Ok([Force::new(snap,groups[0],filter)?,Force::new(snap,groups[1],filter)?])
    }
    fn new(snap:&Snap,groups:[&[&'a Object];2],filter:bool,terrain:bool,opening:Option<Opening>)->Result<Self>{
        Self::from_forces(snap,Self::forces(snap,groups,filter)?,terrain,opening)
    }
    fn from_forces(snap:&Snap,forces:[Force<'a>;2],terrain:bool,mut opening:Option<Opening>)->Result<Self>{
        let w=snap.w;
        let (mut special,mut staged)=(false,false);
        let mut names=BTreeMap::new();
        for u in forces.iter().flat_map(|a|&a.units){
            names.insert(u.p.reg.as_str(),0);
            special|=u.p.weapons.iter().any(|a|matches!(a.kind,Effect::Control|Effect::Magnetic));
            staged|=yes(w.catalog.get(&u.p.reg,"IsGattling"))||u.p.weapons.iter().any(|a|a.fuse>0);
        }
        for(i,n)in names.values_mut().enumerate(){*n=i as i32;}
        let mut prepared=Geometry::prepare(&forces,terrain);
        let mut tables=[make_table(w,&forces[0],&forces[1],terrain,&names,prepared.as_mut())?,
            make_table(w,&forces[1],&forces[0],terrain,&names,prepared.as_mut())?];
        asw(w,&forces,&mut tables,&mut opening);
        if let Some(op)=&opening{
            for(i,t)in tables.iter_mut().enumerate(){
                for u in &forces[i].units{
                    for v in &forces[1-i].units{
                        let key=(u.obj.pointer_self,v.obj.pointer_self);
                        if op.disabled.contains(&key){for m in &mut t.values{m[t.arrival.len()]=0.;}}
                        t.arrival.push(op.at.get(&key).copied().unwrap_or(0.));
                        t.aim.push(op.aims.get(&key).copied().unwrap_or(1.));
                    }
                }
            }
        }
        Ok(Self{forces,tables,opening,special,staged,terrain})
    }
    fn simulate(&self,w:&World,scenario:usize)->Result<Run>{
        if self.special||self.staged{return mixed::simulate(w,self,scenario)}
        let api=&w.battle;let op=self.opening.as_ref();let t=&self.tables;
        let screen=self.forces.each_ref().map(|a|a.units.iter().map(|u|if u.p.receive>1.{[0.8,1.,1.2][scenario]}else{1.}).collect::<Vec<f64>>());
        let mut batches=self.forces.each_ref().map(|a|Batch{rng:draws::Stream::new(a.seed^[11,29,47][scenario]),values:vec![],offset:0});
        let [mut left,mut right]=t.each_ref().map(|a|vec![0.;a.hp.len()]);
        // Matrices, screens and HP are borrowed for the lifetime of the native handle.
        unsafe{
            let handle=(api.create)(t[0].hp.len() as i32,t[1].hp.len() as i32,t[0].hp.as_ptr(),t[1].hp.as_ptr(),
                t[0].names.as_ptr(),t[1].names.as_ptr(),screen[0].as_ptr(),screen[1].as_ptr(),
                op.map_or(0.,|o|o.frames),i32::from(op.is_some()));
            ensure!(!handle.is_null(),"battle_create failed");
            let _lease=Instance(api,handle);
            for (i,m)in t.iter().enumerate(){
                let [damage,delay,splash,control,weight]=m.values.each_ref().map(|a|a.as_ptr());
                let optional=|v:&[f64]|if op.is_some(){v.as_ptr()}else{std::ptr::null()};
                (api.matrix)(handle,i as i32,damage,delay,splash,control,weight,optional(&m.arrival),optional(&m.aim));
            }
            let hp=|i:usize|->Result<Vec<f64>>{
                let p=(api.hp)(handle,i as _);ensure!(!p.is_null(),"missing native hp");
                Ok(std::slice::from_raw_parts(p,t[i].hp.len()).to_vec())
            };
            if left.len().max(right.len())>SUM_BLOCK{
                let (state,steps)=wide_salvos(api,handle,w.catalog.settings.max_frames as f64,
                    &mut batches,[&mut left,&mut right])?;
                return Ok(Run{events:[0;10],hp:[hp(0)?,hp(1)?],state,steps,owners:None})
            }
            let mut clock=0.;let mut steps=0;
            loop{
                for(i,b)in batches.iter_mut().enumerate(){b.supply(t[i].hp.len());}
                let mut used=[0;3];
                let state=(api.slice)(handle,&mut clock,w.catalog.settings.max_frames as f64,16,batches[0].ptr(),batches[0].count(),
                    batches[1].ptr(),batches[1].count(),left.as_mut_ptr(),right.as_mut_ptr(),used.as_mut_ptr());
                ensure!((0..=3).contains(&state)&&used[2]>=0&&(state!=0||used[2]>0),"invalid native slice {state} {used:?}");
                steps+=used[2]as usize;
                for(i,b)in batches.iter_mut().enumerate(){
                    ensure!((0..=b.count()).contains(&used[i]),"native draw count");b.offset+=used[i]as usize;
                }
                if state!=0{
                    return Ok(Run{events:[0;10],hp:[hp(0)?,hp(1)?],state,steps,owners:None})
                }
            }
        }
    }
    fn score(&self,settings:&Settings,runs:&[Run;3])->Verdict{
        let values:[Vec<f64>;2]=std::array::from_fn(|i|{
            let t=&self.tables[i];let n=self.forces[1-i].units.len();
            self.forces[i].units.iter().enumerate().map(|(j,u)|if (j*n..j*n+n).any(|k|t.values[0][k]>0.||t.values[3][k]>0.){u.cost.max(1.)}else{0.}).collect()
        });
        let power=|side:usize,hp:&[f64]|{
            let entries:Vec<_>=self.forces[side].units.iter().enumerate().map(|(i,u)|values[side][i]*hp[i]/u.max).collect();
            numpy_sum(&entries)
        };
        let divisor=power(0,&self.tables[0].hp).max(power(1,&self.tables[1].hp)).max(1.);
        let scores=runs.each_ref().map(|run|{
            if let Some(owners)=&run.owners{
                let entries:Vec<_>=(0..2).flat_map(|s|self.forces[s].units.iter().enumerate().map(move |(i,u)|(s,i,u)))
                   .enumerate().map(|(j,(s,i,u))|values[s][i]*run.hp[s][i]/u.max*if owners[j]==0{1.}else{-1.}).collect();
                numpy_sum(&entries)/divisor
            }else{(power(0,&run.hp[0])-power(1,&run.hp[1]))/divisor}
        });
        let mut sorted=scores;sorted.sort_by(f64::total_cmp);let [lo,median,hi]=sorted;
        let mut status="完成";
        let mut grade=Some(if median.abs()<=settings.close{0}else if median>0.{if lo>=settings.strong{2}else{1}}
            else if hi<=-settings.strong{-2}else{-1});
        if !self.special&&lo< -settings.close&&hi>settings.close{grade=Some(0)}
        if !values.iter().flatten().any(|&v|v>0.){status="互相无法有效攻击";grade=None;}
        else if runs.iter().any(|r|r.state==3){
            let passive=(0..2).any(|i|{
                let n=self.forces[1-i].units.len();
                self.forces[1-i].passive&&!self.forces[i].passive&&(0..n).all(|j|self.tables[i].values[0].iter().skip(j).step_by(n).any(|&v|v>0.))
            });
            if passive{status="未参战经济目标，损失推演未结束"}else{status="推演未结束";grade=None}
        }else if runs.iter().any(|r|r.state!=1){status="剩余单位无法继续有效交战"}
        if grade.is_some()&&self.forces.iter().any(|f|!f.missing.is_empty()){
            status="部分单位资料不足，仅计算已知单位";
        }
        Verdict{grade,lo,hi,median,status}
    }
}
fn numpy_sum(a:&[f64])->f64{
    // NumPy's reduction starts at +0. The pairwise tree itself must still
    // preserve -0 in all-negative-zero leaves, as in battle_row_sums.
    if a.len()<=SUM_BLOCK{return 0.0 + pair_sum(a)}
    a.chunks(SUM_BLOCK).fold(0.0,|sum,row|sum+pair_sum(row))
}
fn pair_sum(a:&[f64])->f64{
    match a.len(){
        0..=7=>a.iter().fold(-0.,|t,x|t+x),
        8..=128=>{
            let mut r:[f64;8]=a[..8].try_into().unwrap();let mut blocks=a[8..].chunks_exact(8);
            for block in &mut blocks{for i in 0..8{r[i]+=block[i]}}
            let v=((r[0]+r[1])+(r[2]+r[3]))+((r[4]+r[5])+(r[6]+r[7]));
            blocks.remainder().iter().fold(v,|t,x|t+x)
        }
        _=>{let k=(a.len()/2)&!7;pair_sum(&a[..k])+pair_sum(&a[k..])}
    }
}
#[derive(Clone,Copy,Debug)]
pub(in crate::brain) struct Verdict{
    pub grade:Option<i32>,pub lo:f64,pub hi:f64,pub median:f64,pub status:&'static str,
}
#[cfg(test)]
thread_local! {
    pub(in crate::brain) static CASUALTIES:std::cell::RefCell<Option<(BTreeMap<String,usize>,[usize;3])>>=const{std::cell::RefCell::new(None)};
}
pub(in crate::brain) fn evaluate(snap:&Snap,groups:[&[&Object];2],filter:bool,terrain:bool,opening:Option<Opening>)->Result<Verdict>{
    // strength._estimate_steps returns an ungraded encounter on unavailable
    // unit data. Preserve diagnostics in reports and propagate native failures.
    let forces=match Duel::forces(snap,groups,filter){
        Ok(armies)=>armies,
        Err(_)=>return Ok(Verdict{grade:None,lo:0.,hi:0.,median:0.,status:"资料不足"}),
    };
    let duel=Duel::from_forces(snap,forces,terrain,opening)?;
    let runs=[duel.simulate(snap.w,0)?,duel.simulate(snap.w,1)?,duel.simulate(snap.w,2)?];
    #[cfg(test)]
    CASUALTIES.with(|slot| {
        if let Some((enemies,losses))=slot.borrow_mut().as_mut(){
            enemies.clear();
            for t in &duel.forces[1].units{*enemies.entry(t.p.reg.clone()).or_default()+=1;}
            *losses=runs.each_ref().map(|r|r.hp[0].iter().filter(|&&h|h<=0.).count());
        }
    });
    Ok(duel.score(&snap.w.catalog.settings,&runs))
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::super::directions::tests::replay_setup;
    use serde_json::{Value,json,from_value};
    use prost::Message;
    fn start(row:&Value)->Option<Opening>{
        if row.is_null(){return None}
        let (a,b,c,d)=from_value::<(Vec<(Pair,Value)>,Vec<(Pair,f64)>,f64,HashSet<Pair>)>(row.clone()).unwrap();
        let a=a.into_iter().map(|(pair,x)|(pair,if x=="Infinity"{f64::INFINITY}else{x.as_f64().unwrap()}));
        Some(Opening{at:a.collect(),aims:b.into_iter().collect(),frames:c,disabled:d})
    }
    fn cases(name:&str)->usize{
        let Some((w,dir))=replay_setup()else{return 0};
        let dir=match name{"group"=>dir.join("special"),"wide"=>dir.join("wide"),_=>dir};
        let rows:Vec<Value>={
            use std::io::Read;
            let mut text=String::new();
            let path=if name=="project25"{dir.parent().unwrap().join("resume25/open-cap1.json.gz")}
                else{dir.join(format!("{name}.json.gz"))};
            let file=std::fs::File::open(path).unwrap();
            flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
            serde_json::from_str(&text.replace(",Infinity]",",\"Infinity\"]")).unwrap()
        };
        let mut diffs=vec![];let mut counts=[0usize;6];
        for (ix,r)in rows.iter().enumerate(){
            let f=r["f"].as_u64().unwrap();
            let source=if r["source"]=="special"{dir.join("special")}else{dir.clone()};
            let s=GameState::decode(&*std::fs::read(source.join(format!("{f}.pb"))).unwrap()).unwrap();
            let intel=crate::special::Intel::default();let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
            let groups=from_value::<[Vec<u32>;2]>(r["groups"].clone()).unwrap().map(|g|g.into_iter().map(|p|snap.index[&p]).collect::<Vec<_>>());
            let op=if name=="project25"{
                let got=crate::brain::directions::tests::project_for_duel(&snap,[&groups[0],&groups[1]],r);
                let want=start(&r["projected"]).unwrap();
                if got.aims!=want.aims||got.frames!=want.frames||got.disabled!=want.disabled||
                    got.at.len()!=want.at.len(){diffs.push(format!("{ix}/{f} pairs {} vs {}, aims {} vs {}",
                        got.at.len(),want.at.len(),got.aims.len(),want.aims.len()));}
                for (key,t) in want.at{
                    let value=got.at.get(&key).copied().unwrap_or(-1.);
                    if value.to_bits()!=t.to_bits(){
                        diffs.push(format!("{ix}/{f} {} -> {} {key:?} time {value:?} vs {t:?}",
                            w.name(snap.index[&key.0]),w.name(snap.index[&key.1])));
                    }
                }
                Some(got)
            }else{start(r.get("input").unwrap_or(&r["opening"]))};
            let duel=Duel::new(&snap,[&groups[0],&groups[1]],true,r["terrain"]==true,op).unwrap();
            if name=="project25"{
                let adjusted=duel.opening.as_ref().unwrap();let want=start(&r["opening"]).unwrap();
                if adjusted.at!=want.at||adjusted.aims!=want.aims||adjusted.disabled!=want.disabled||
                    adjusted.frames!=want.frames{diffs.push(format!("{ix}/{f} post-ASW opening"));}
            }
            counts[0]+=1;
            for i in 0..2{
                let force=&duel.forces[i];
                let actual=force.units.iter().map(|u|u.obj.pointer_self).collect::<Vec<_>>();
                if json!(actual)!=r["units"][i]{diffs.push(format!("{ix}/{i} units {actual:?} vs {}",r["units"][i]));continue}
                let active=groups[i].iter().filter(|o|snap.participant(o)).map(|u|u.pointer_self).collect::<Vec<_>>();
                if json!(active)!=r["active"][i]{diffs.push(format!("{ix}/{i} participation {active:?} vs {}",r["active"][i]));}
                let seed=r["seeds"][i].as_u64().unwrap();
                let mut rng=draws::Stream::new(seed^11);
                for x in r["draws"][i].as_array().unwrap(){assert_eq!(rng.draw(),x.as_f64().unwrap());counts[1]+=1}
                if force.seed!=seed{
                    let src=format!("[{}]",force.units.iter().map(|u|draws::item(&u.p,u.obj.health)).collect::<Vec<_>>().join(", "));
                    let text=r["repr"][i].as_str().unwrap();
                    let at=src.bytes().zip(text.bytes()).position(|(x,y)|x!=y).unwrap_or(src.len().min(text.len()));
                    diffs.push(format!("{ix}/{i} seed {} vs {seed} repr {:?} vs {:?}",force.seed,src.chars().skip(at.saturating_sub(25)).take(70).collect::<String>(),text.chars().skip(at.saturating_sub(25)).take(70).collect::<String>()));
                }
                for j in 0..5{
                    let arr=&duel.tables[i].values[j];
                    let expected=from_value::<Vec<f64>>(r["matrix"][i][j].clone()).unwrap();
                    assert_eq!(arr.len(),expected.len());counts[2]+=arr.len();
                    if let Some((k,(x,y)))=arr.iter().zip(&expected).enumerate().find(|(_,(&x,&y))|x!=y){
                        diffs.push(format!("{ix}/{i} matrix {j} index {k} {x} vs {y}"));
                    }
                }
            }
            if r["stateful"]!= (duel.special||duel.staged){diffs.push(format!("{ix} category"))}
            let runs:[Run;3]=std::array::from_fn(|i|duel.simulate(&w,i).unwrap());
            for(j,run)in runs.iter().enumerate(){
                let e=&r["runs"][j];counts[3]+=1;
                let st=match run.state{1=>"完成",2=>"无法继续有效交战",3=>"推演时限",_=>"错误"};
                if e[1]!=st{diffs.push(format!("{ix}/{j} state {st} vs {}",e[1]));}
                if let Some(owners)=&run.owners{
                    if json!(run.events)!=r["events"][j]{diffs.push(format!("{ix}/{j} events {:?} vs {}",run.events,r["events"][j]));}
                    if json!(owners)!=e[2]||json!(run.hp.iter().flatten().collect::<Vec<_>>())!=e[0]{diffs.push(format!("{ix}/{j} owners and damage {run:?} vs {e}"))}
                }else{
                    if e[2]!=run.steps{diffs.push(format!("{ix}/{j} steps {} vs {}",run.steps,e[2]));}
                    let health=from_value::<[Vec<f64>;2]>(e[0].clone()).unwrap();
                    counts[4]+=health[0].len()+health[1].len();
                    if health!=run.hp{diffs.push(format!("{ix}/{j} hp {:?} vs {health:?}",run.hp));}
                }
            }
            let result=duel.score(&w.catalog.settings,&runs);let answer=&r["report"];
            for (i,key) in ["first_army","second_army"].iter().enumerate(){
                let actual=duel.breakdown(&runs,i);
                if actual!=answer[*key]{diffs.push(format!("{ix} {key} {actual} vs {}",answer[*key]));}
            }
            let grade=result.grade.map(|n|["明显劣势","小劣","接近","小优","明显优势"][(n+2)as usize]);
            let rounded=|n:f64|format!("{n:.4}").parse::<f64>().unwrap();
            if json!(grade)!=answer["grade"]||answer["score"]!=json!([rounded(result.lo),rounded(result.hi)])||answer["status"]!=result.status{
                diffs.push(format!("{ix} score {result:?} vs {} {} {}",answer["grade"],answer["score"],answer["status"]));
            }
            counts[5]+=1;
        }
        println!("duels, draws, values, runs, HP, results {counts:?}, {} discrepancies",diffs.len());
        for l in diffs.iter().take(24){println!("{l}")}
        assert_eq!(diffs.len(),0);rows.len()
    }
    #[test]
    fn projected_special_and_recorded_duels(){
        if std::env::var_os("NX_EVIDENCE").is_some(){assert_eq!(cases("project25"),147)}
    }
    #[test]
    fn mixed_duels(){if std::env::var_os("NX_EVIDENCE").is_some(){assert_eq!(cases("group"),100)}}
    #[test]
    fn wide_duels(){if std::env::var_os("NX_EVIDENCE").is_some(){assert_eq!(cases("wide"),24)}}
    #[test]
    fn heck_duels(){if std::env::var_os("NX_EVIDENCE").is_some(){assert_eq!(cases("duels"),106)}}
}

#[path="mixed.rs"] mod mixed;

#[cfg(test)]
pub(in crate::brain) fn direct26_runs(snap:&Snap,teams:[&[&Object];2],opening:Opening)->serde_json::Value{
 use serde_json::json;
 let verdict=evaluate(snap,teams,true,true,Some(opening.clone())).unwrap();
 let duel=Duel::new(snap,teams,true,true,Some(opening)).unwrap();
 assert!(!duel.special);
 let mut runs=vec![];
 for mode in 0..3{
  let trial=duel.simulate(snap.w,mode).unwrap();
  assert!(trial.owners.is_none());
  let mut sides=vec![];
  for side in 0..2{
   let data=duel.forces[side].units.iter().zip(&trial.hp[side]).map(|(u,h)|{
    json!([u.obj.pointer_self,u.p.reg,u.cost.to_bits(),u.max.to_bits(),h.to_bits()])
   }).collect::<Vec<_>>();
   sides.push(data);
  }
  runs.push(sides);
 }
 json!({"runs":runs,"grade":verdict.grade,"score":[verdict.lo.to_bits(),verdict.hi.to_bits()],"status":verdict.status})
}
