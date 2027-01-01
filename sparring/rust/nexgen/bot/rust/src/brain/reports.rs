use super::*;
use crate::brain::units::Troop;
use serde_json::{json,Value};
use std::collections::BTreeSet;
use prost::Message;
fn rounded(x:f64,places:usize)->f64{format!("{x:.places$}").parse::<f64>().unwrap()}
impl Duel<'_>{
    pub(super) fn breakdown(&self,runs:&[Run;3],side:usize)->Value{
        type Counts<'a>=BTreeMap<&'a str,[u32;3]>;
        let mut initial=BTreeMap::new();
        let mut counts:[Counts;4]=Default::default();
        for u in &self.forces[side].units{
            let key=u.p.reg.as_str();
            *initial.entry(key).or_insert(0u32)+=1;
            counts[0].entry(key).or_default();counts[1].entry(key).or_default();
        }
        let mut value=[0.;3];
        let mut held=[false;3];
        for (r,run)in runs.iter().enumerate(){
            let mut index=0;
            for (original,group)in self.forces.iter().enumerate(){
                for (u,&hp)in group.units.iter().zip(&run.hp[original]){
                    let owner=run.owners.as_ref().map_or(original,|o|o[index]);index+=1;
                    let category=if original==side{
                        if hp<=0.{1}else if owner==side{0}else{2}
                    }else if owner==side&&hp>0.{3}else{continue};
                    counts[category].entry(&u.p.reg).or_default()[r]+=1;
                    if owner==side{
                        // An empty controlled side starts with integer zero. NumPy
                        // scalar HP promotes the sum to binary64 for damaged units.
                        held[r]=true;
                        let x=u.cost*(hp/u.max).min(1.);
                        value[r]+=x;
                    }
                }
            }
        }
        let [survivors,losses,captured,gained]=counts.map(|c|c.into_iter().map(|(name,mut n)|{
            n.sort_unstable();(name,(n[0],n[2]))
        }).collect::<BTreeMap<_,_>>());
        let show=|i:usize|if held[i]{json!((value[i]*10.).round_ties_even()/10.)}else{json!(0)};
        let mut lo=0;let mut hi=0;
        for i in 1..3{if value[i]<value[lo]{lo=i}if value[i]>value[hi]{hi=i}}
        json!({"initial":initial,"survivors":survivors,"losses":losses,"captured":captured,"gained":gained,
            "remaining_value":[show(lo),show(hi)]})
    }
}

fn in_range(w:&World,u:&Object,v:&Object)->bool{
    let (Some(a),Some(b))=(w.profile(u),w.profile(v))else{return false};
    let d=gap(w.catalog.origin(u,&a.reg),raw(v));
    a.weapons.iter().any(|t|accepts(&a,&b,v,target_domain(v),t)&&t.effective(b.armor,crate::brain::armor::FIRE)
        &&(!t.cliffs||effect(w,u,v,true)&1==0)&&(t.range<0.||d<=t.range))
}
fn notes(w:&World,u:&Unit,reasons:&mut BTreeSet<String>){
    let reg=u.p.reg.as_str();
    let mut note=|x:&str|{reasons.insert(x.to_owned());};
    if u.obj.combat_telemetry_version==0{note("旧快照未提供等级，按新兵估算")}
    if yes(w.catalog.get(reg,"IsGattling")){note("盖特按持续开火升档、停火降档粗估")}
    if matches!(reg,"DESO"|"DTRUCK"|"TERROR"|"BFRT"){note("辐射/自爆/载员附加效果仅粗估")}
    for t in &u.p.weapons{
        match t.kind{
            Effect::Parasite|Effect::Temporal=>note("寄生/控制/超时空按等效消耗粗算"),
            Effect::Control=>note("心控换边立即减员，被控单位正常参战；计脑车目标偏好、过载和死亡归还"),
            Effect::Magnetic=>note("磁电提车停火，成功砸车直接减员；不计防空打提车/扔水"),
            _=>{}
        }
        if yes(w.catalog.get(&t.name,"Spawner")){
            if w.catalog.get(reg,"Spawns")=="ASW"{note("反潜按本舰探测范围和副武器射程取近，另计子机投弹与装填，未模拟途中被击落")}
            else{note("发射器按实际载荷/数量/补充周期粗估，未模拟飞行与拦截")}
        }
    }
    if u.obj.object_type==6&&yes(w.catalog.get(reg,"CanBeOccupied"))&&!u.p.weapons.is_empty(){
        if u.obj.garrison_telemetry_version>0{note("驻军按实际人数、驻军武器和建筑射程计入，开火周期为近似")}
        else{note("旧快照缺少驻军信息，可驻军建筑暂按满员动员兵防守估算")}
    }
}
fn terrain_note(missing:bool,reasons:&mut BTreeSet<String>){
    if missing{reasons.insert("部分地形资料缺失，该部分暂按平地；结果仅供参考".into());}
}
fn calculate(snap:&Snap,groups:[&[&Object];2],op:Option<Opening>)->Result<Value>{
    let w=snap.w;let defense=op.is_some();
    let duel=Duel::new(snap,groups,true,true,op)?;
    let runs=[duel.simulate(w,0)?,duel.simulate(w,1)?,duel.simulate(w,2)?];
    let result=duel.score(&w.catalog.settings,&runs);
    let grade=result.grade.map(|n|["明显劣势","小劣","接近","小优","明显优势"][(n+2)as usize]);
    let mut reasons=BTreeSet::new();
    for f in &duel.forces{
        for n in &f.missing{reasons.insert(format!("未计入 {n}"));}
    }
    for u in duel.forces.iter().flat_map(|a|a.units.iter()){notes(w,u,&mut reasons);}
    let missing=duel.tables.iter().any(|t|t.missing);
    let low=missing||!reasons.is_empty()||result.status.contains("推演未结束");
    terrain_note(missing,&mut reasons);
    if !defense&&duel.opening.is_some(){reasons.insert("接敌推演计入当前到开火位的先后；移速/路线为近似，不含装填与转炮塔".into());}
    if defense{reasons.insert("固定防御按当前及计划路径/射击位置逐单位计入火力；塔外目标不借用防御火力".into());}
    for (side,t) in ["我方","敌方"].into_iter().zip(&duel.tables){
        if t.blocked!=0{reasons.insert(format!("{side}部分攻击受悬崖阻挡"));}
        if t.high!=0{reasons.insert(format!("{side}有小幅高地修正"));}
    }
    if duel.forces.iter().flat_map(|a|&a.units).any(|u|u.p.receive>1.){reasons.insert("计入挡枪，挡枪单位阵亡后不再吸收攻击".into());}
    if result.lo< -w.catalog.settings.close&&result.hi>w.catalog.settings.close{
        reasons.insert("目标分配稍变即可翻转胜负".into());
        if duel.special{reasons.insert("特殊阵容按中位情景分档，仍存在集火/控制中断后反转风险".into());}
    }
    if result.status.contains("推演未结束"){
        if result.status.starts_with("未参战"){reasons.insert("经济目标未参战且均可攻击，不计其还击战力".into());}
        reasons.insert("达到估算时限，损失只表示已推演部分".into());
    }
    Ok(json!({"first_army":duel.breakdown(&runs,0),"second_army":duel.breakdown(&runs,1),
        "status":result.status,"score":[rounded(result.lo,4),rounded(result.hi,4)],"grade":grade,
        "confidence":if low{"低"}else{"一般"},"reasons":reasons}))
}

fn same_or_ally(a:&House,b:&House)->bool{
    let link=|x:&House,y:&House|(0..32).contains(&y.array_index)&&x.allies_mask&(1<<y.array_index)!=0;
    a.defeated||b.defeated||a.self_==b.self_||link(a,b)||link(b,a)
}
type Signature=Arc<Vec<u8>>;
struct Cached{
    signature:[Signature;2],defense:Vec<u8>,result:Arc<Value>,
}
#[derive(Default)]
pub(in crate::brain) struct Estimator{
    cache:HashMap<(u32,u32),Cached>,last:Option<u32>,
}
pub(in crate::brain) struct Report{
    pub frame:u32,pub ready:bool,pub terrain:Option<u32>,pub pairs:Vec<Arc<Value>>,pub reasons:Vec<String>,pub reused:usize,
}
impl Report{
    fn unknown(f:u32,why:&str)->Self{Self{frame:f,ready:false,pairs:vec![],terrain:None,reasons:vec![why.into()],reused:0}}
    #[cfg(test)]
    pub(in crate::brain) fn value(&self)->Value{
        json!({"frame":self.frame,"ready":self.ready,"terrain_frame":self.terrain.map_or(-1,i64::from),
            "reasons":self.reasons,"pairs":self.pairs.iter().map(AsRef::as_ref).collect::<Vec<&Value>>()})
    }
    pub(in crate::brain) fn summary(&self)->String{
        if self.pairs.is_empty(){
            return if self.ready{"无敌我配对".into()}else{format!("待查 {}",self.reasons.join("、"))}
        }
        let mut c=indexmap::IndexMap::new();
        for pair in &self.pairs{
            let label=pair["grade"].as_str().or_else(||pair["status"].as_str()).unwrap();
            *c.entry(label).or_insert(0)+=1;
        }
        c.into_iter().map(|(k,v)|format!("{k}{v}组")).collect::<Vec<_>>().join(" / ")
    }
}

struct Group<'a>{
    troop:&'a Troop,units:Vec<&'a Object>,signature:Signature,
}
impl<'a> Group<'a>{
    fn collect(s:&'a Snap,g:&'a Troop)->Self{
        let mut data=Vec::new();data.extend(g.owner.to_le_bytes());data.extend(g.domain.to_le_bytes());
        let units=g.members.iter().filter_map(|k|s.index.get(k).copied()).collect::<Vec<_>>();
        for u in &units{
            u.encode_length_delimited(&mut data).unwrap();
            data.push(u8::from(s.participant(u)));
        }
        Self{troop:g,units,signature:Arc::new(data)}
    }
}
impl Estimator{
    pub(in crate::brain) fn assess(&mut self,s:&Snap,owner:u32)->Report{
        let f=s.s.current_frame;
        if !s.troops.ready(f){return Report::unknown(f,"部队团资料未就绪")}
        let Some(me)=s.s.houses.iter().find(|h|h.self_==owner)else{return Report::unknown(f,"己方身份不可用")};
        if self.last.is_some_and(|n|n>f){self.cache.clear();}
        self.last=Some(f);
        let foes=s.s.houses.iter().filter(|h|!same_or_ally(me,h)).map(|h|h.self_).collect::<HashSet<_>>();
        let own=s.troops.list.iter().filter(|g|g.owner==owner).map(|g|Group::collect(s,g)).collect::<Vec<_>>();
        let enemy=s.troops.list.iter().filter(|g|foes.contains(&g.owner)).map(|g|Group::collect(s,g)).collect::<Vec<_>>();
        let mut report=Report{frame:f,ready:true,terrain:Some(s.troops.terrain),pairs:vec![],reasons:vec![],reused:0};
        let mut towers=HashMap::<u32,Vec<&Object>>::new();
        for b in &s.s.objects{
            if b.object_type==6&&live(b)&&s.w.profile(b).is_some_and(|p|!p.weapons.is_empty()){
                towers.entry(b.pointer_house).or_default().push(b);
            }
        }
        let mut next=HashMap::new();
        let mut range=HashMap::new();
        for a in &own{
            for b in &enemy{
                let mut us=[a.units.clone(),b.units.clone()];
                let mut defense=vec![];
                let mut op=None;
                for (i,group,foe)in [(0,a,b),(1,b,a)]{
                    if let Some(fixed)=towers.get(&group.troop.owner){
                        for &t in fixed{
                            let covers=foe.units.iter().any(|u|*range.entry((t.pointer_self,u.pointer_self)).or_insert_with(||in_range(s.w,t,u)));
                            if covers{us[i].push(t);t.encode_length_delimited(&mut defense).unwrap();}
                        }
                    }
                }
                if !defense.is_empty(){
                    let mut fire=Opening::default();
                    for i in 0..2{
                        for &t in us[i].iter().filter(|t|t.object_type==6){
                            for &u in &us[1-i]{
                                let k=(t.pointer_self,u.pointer_self);
                                if !*range.entry(k).or_insert_with(||in_range(s.w,t,u)){
                                    fire.disabled.insert(k);fire.at.insert(k,f64::INFINITY);
                                }
                            }
                        }
                    }
                    op=Some(fire);
                }
                let (i,j)=(a.troop.id,b.troop.id);
                let signature=[a.signature.clone(),b.signature.clone()];
                let result=if let Some(old)=self.cache.get(&(i,j)).filter(|c|c.signature==signature&&c.defense==defense){
                    report.reused+=1;old.result.clone()
                }else{
                    let mut entry=calculate(s,[&us[0],&us[1]],op).unwrap_or_else(|e|json!({
                        "first_army":null,"second_army":null,"status":"资料不足","score":[0.,0.],"grade":null,"confidence":"低","reasons":[e.to_string()]}));
                    entry["first"]=json!(i);entry["second"]=json!(j);
                    entry["first_owner"]=json!(owner);entry["second_owner"]=json!(b.troop.owner);
                    Arc::new(entry)
                };
                report.ready&=result["status"]!="资料不足";
                next.insert((i,j),Cached{signature,defense,result:result.clone()});
                report.pairs.push(result);
            }
        }
        self.cache=next;report
    }
}

#[cfg(test)]
#[test]
fn report_matches_main(){
    use crate::brain::{directions::tests::replay_setup,units::Groups};
    let Some((w,dir))=replay_setup()else{return};
    let dir=dir.join("reports");
    let data=flate2::read::GzDecoder::new(std::fs::File::open(dir.join("index.json.gz")).unwrap());
    let cases:Vec<(String,u32,Value)>=serde_json::from_reader(data).unwrap();
    let mut e=Estimator::default();
    let mut errors=BTreeMap::new();
    let(mut pairs,mut cached)=(0,0);
    for (label,owner,r)in &cases{
        let s=GameState::decode(&*std::fs::read(dir.join(format!("{label}.pb"))).unwrap()).unwrap();
        let intel=crate::special::Intel::default();
        let mut snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        snap.troops=Groups::upper_bound(&s);snap.troops.terrain=s.current_frame;
        let report=e.assess(&snap,*owner);
        let actual=report.value();let _=report.summary();cached+=report.reused;pairs+=report.pairs.len();
        for k in ["ready","frame","terrain_frame","reasons"]{assert_eq!(actual[k],r[k],"{label}: {k}");}
        let exp=r["pairs"].as_array().unwrap();
        assert_eq!(report.pairs.len(),exp.len(),"{label}");
        for (x,y)in report.pairs.iter().zip(exp){
            for (key,value)in y.as_object().unwrap(){
                if &x[key]!=value{
                    let n=errors.entry(key.to_owned()).or_insert(0);*n+=1;
                    if *n<=2{println!("{label} {} {} {key} {} vs {value}",x["first"],x["second"],x[key]);}
                }
            }
        }
    }
    println!("reports {} pairs {pairs} cached {cached} mismatches {errors:?}",cases.len());
    assert!(cached>0&&errors.is_empty());
}

use std::sync::{OnceLock,mpsc};
use std::io::Write;
#[derive(Default)]
struct Generation{
    current:Option<Arc<crate::config::Config>>,
    types:u64,publication:Option<Arc<GameState>>,
    map:Arc<NavalMapQuery>,
    topology:u64,
    revision:u64,
    model:OnceLock<Result<World,String>>,
}
struct Frame{
    generation:Arc<Generation>,catalog:Arc<crate::brain::profiles::Catalog>,failure:Option<String>,
    state:GameState,groups:crate::brain::units::Groups,
}
// An invalid edit leaves model_rev unchanged. Its error must still
// invalidate the current report, even when the simulation clock is paused.
#[derive(Clone,PartialEq,Eq)]
struct Version{
    types:u64,
    revision:u64,topology:u64,issue:Option<String>,
}
type ReportInput=Arc<(std::path::PathBuf,GameState,Config)>;
struct Worker{
    tx:mpsc::SyncSender<Arc<Frame>>,rx:mpsc::Receiver<Report>,thread:std::thread::JoinHandle<()>,
}
impl Worker{
    fn start(init:ReportInput,owner:u32,seat:i32)->std::io::Result<Self>{
        let(tx,frames)=mpsc::sync_channel::<Arc<Frame>>(1);
        let(results,rx)=mpsc::channel();
        let thread=std::thread::Builder::new().name(format!("strength-{seat}")).spawn(move||{
            let mut revision=None;
            let mut calc=Estimator::default();
            while let Ok(job)=frames.recv(){
                let key=(job.generation.revision,job.generation.topology,job.generation.types);
                if revision!=Some(key){calc=Estimator::default();revision=Some(key);}
                if results.send(job.assess(&init,owner,&mut calc)).is_err(){break}
            }
        })?;
        Ok(Self{tx,rx,thread})
    }
    fn close(self){
        drop(self.tx);drop(self.rx);
        let _=self.thread.join();
    }
}
impl Frame{
    fn assess(&self,init:&ReportInput,owner:u32,calc:&mut Estimator)->Report{
        let f=self.state.current_frame;
        if let Some(e)=self.failure.as_ref(){return Report::unknown(f,e)}
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
            let w=self.generation.model.get_or_init(||World::with_policy(&init.0,
                self.generation.publication.as_deref().unwrap_or(&init.1),&self.generation.map,
                self.generation.current.as_deref().unwrap_or(&init.2).clone(),Default::default(),self.catalog.clone()).map_err(|e|format!("{e:#}")));
            match w{
                Err(e)=>Report::unknown(f,e),
                Ok(w)=>{
                    let empty=crate::special::Intel::default();
                    let mut snap=Snap::new(&empty,w,&self.state,&[],[!0;4],0,vec![]);
                    snap.troops=self.groups.clone();
                    calc.assess(&snap,owner)
                }
            }
        })).unwrap_or_else(|_|{*calc=Estimator::default();Report::unknown(f,"战力推演中断")})
    }
}
#[derive(Default)]
struct Slot{
    worker:Option<Worker>,failed:bool,local:Option<Report>,submitted:Option<Arc<Frame>>,
    pending:Option<Version>,latest:Option<(Version,Report)>,
}
impl Slot{
    fn needs_worker(s:&Snap,owner:u32)->bool{
        if !s.troops.ready(s.s.current_frame){return false}
        let Some(me)=s.s.houses.iter().find(|h|h.self_==owner)else{return false};
        s.troops.list.iter().any(|g|g.owner==owner)&&s.troops.list.iter().any(|g|
            s.s.houses.iter().any(|h|h.self_==g.owner&&!same_or_ally(me,h)))
    }
    fn stop(&mut self){
        if let Some(w)=self.worker.take(){w.close();}
    }
    fn send(&mut self,init:&ReportInput,owner:u32,seat:i32,s:&Snap,job:&mut Option<Arc<Frame>>,generation:&Arc<Generation>,log:&mut std::fs::File)->Result<()>{
        if self.worker.is_none()&&!self.failed&&Self::needs_worker(s,owner){
            match Worker::start(init.clone(),owner,seat){
                Ok(w)=>self.worker=Some(w),
                Err(e)=>{
                    self.failed=true;
                    writeln!(log,"部队战力报表 h{seat} 线程未启动，本地计算 {e}")?;
                }
            }
        }
        if let Some(w)=&self.worker{
            let next=job.get_or_insert_with(||Arc::new(Frame{generation:generation.clone(),catalog:s.w.catalog.clone(),
                failure:s.w.listener.issue.clone(),state:s.s.clone(),groups:s.troops.clone()}));
            // One pending report per seat. Keep the exact request until a reply
            // arrives so a lost worker cannot substitute a newer observation.
            if w.tx.try_send(next.clone()).is_ok(){
                self.submitted=Some(next.clone());
                return Ok(())
            }
            self.stop();self.failed=true;
            writeln!(log,"部队战力报表 h{seat} 提交失败，本地计算")?;
        }
        self.local=Some(match s.w.listener.issue.as_ref(){
            Some(e)=>Report::unknown(s.s.current_frame,e),
            None=>std::panic::catch_unwind(std::panic::AssertUnwindSafe(||Estimator::default().assess(s,owner)))
                .unwrap_or_else(|_|Report::unknown(s.s.current_frame,"战力推演中断")),
        });
        Ok(())
    }
    fn receive(&mut self,init:&ReportInput,owner:u32,seat:i32,flush:bool,log:&mut std::fs::File)->Result<Option<Report>>{
        if let Some(r)=self.local.take(){return Ok(Some(r))}
        let Some(worker)=self.worker.as_ref()else{anyhow::bail!("missing report worker for h{seat}")};
        let answer=if flush{worker.rx.recv().ok()}else{match worker.rx.try_recv(){
            Ok(r)=>Some(r),Err(mpsc::TryRecvError::Empty)=>return Ok(None),Err(_)=>None,
        }};
        let saved=self.submitted.take();
        if answer.is_some(){return Ok(answer)}
        self.stop();self.failed=true;
        writeln!(log,"部队战力报表 h{seat} 线程已退出，本地重算同一帧")?;
        let Some(job)=saved else{anyhow::bail!("missing pending report for h{seat}")};
        Ok(Some(job.assess(init,owner,&mut Estimator::default())))
    }
}
impl Slot{
    fn current(&self,frame:u32,version:&Version)->Option<&Report>{
        let (key,report)=self.latest.as_ref()?;
        (key==version&&report.frame==frame).then_some(report)
    }
}
pub(crate) struct Live{
    input:ReportInput,
    generation:Arc<Generation>,workers:Vec<(u32,i32,Slot)>,
    evidence:Option<std::io::BufWriter<std::fs::File>>,
}
impl Drop for Live{
    fn drop(&mut self){self.close_workers();}
}
impl Live{
    fn close_workers(&mut self){
        for (_,_,slot)in &mut self.workers{slot.stop();}
    }
    pub(crate) fn new(game:&Path,initial:GameState,map:Arc<NavalMapQuery>,brains:&[Brain],cfg:&Config,testing:Option<&Path>)->Result<Self>{
        let input=Arc::new((game.to_owned(),initial,cfg.clone()));
        let workers=brains.iter().map(|b|(b.ptr,b.id,Slot::default())).collect();
        Ok(Self{input,generation:Arc::new(Generation{map,..Default::default()}),workers,evidence:testing.map(|p|std::fs::File::create(p.join("strength.jsonl")).map(std::io::BufWriter::new)).transpose()?})
    }
    pub(crate) fn update_map(&mut self,map:Arc<NavalMapQuery>){
        self.generation=Arc::new(Generation{map,current:self.generation.current.clone(),topology:self.generation.topology+1,
            types:self.generation.types,publication:self.generation.publication.clone(),
            revision:self.generation.revision,..Default::default()});
    }
    pub(crate) fn publish(&mut self,s:Option<&Snap>,log:&mut std::fs::File)->Result<()>{
        let mut snapshot=None;
        if let Some(s)=s{
            // The type publication may predate this reporting tick. Retain the
            // last nonempty table, including across terrain or INI refreshes.
            let types=s.w.registrations.revision;
            if self.generation.revision!=s.w.listener.model_rev||self.generation.types!=types{
                let publication=if self.generation.types==types{self.generation.publication.clone()}
                    else{Some(Arc::new(s.w.registrations.publication()))};
                self.generation=Arc::new(Generation{current:Some(Arc::new(s.w.cfg.clone())),revision:s.w.listener.model_rev,types,publication,
                    map:self.generation.map.clone(),topology:self.generation.topology,..Default::default()});
            }
        }
        let version=s.map(|snap|Version{revision:self.generation.revision,topology:self.generation.topology,types:self.generation.types,
            issue:snap.w.listener.issue.clone()});
        for (owner,seat,slot) in &mut self.workers{
            if slot.pending.is_some(){
                let Some(report)=slot.receive(&self.input,*owner,*seat,s.is_none(),log)?else{continue};
                let submitted=slot.pending.take().unwrap();
                writeln!(log,"部队战力报表 h{} f{} {}",seat,report.frame,report.summary())?;
                if let Some(output)=&mut self.evidence{
                    let example=report.pairs.iter().take(6).map(AsRef::as_ref).collect::<Vec<&Value>>();
                    writeln!(output,"{}",json!({"seat":seat,"owner":owner,"f":report.frame,"terrain":report.terrain,"ready":report.ready,
                        "collected":s.map(|x|x.s.current_frame),"cached":report.reused,"pairs":report.pairs.len(),"reasons":report.reasons,"first":example}))?;
                }
                slot.latest=Some((submitted,report));
            }
            let Some(s)=s else{continue};
            if !s.s.houses.iter().any(|h|h.self_==*owner&&controlled(h)){continue}
            let key=version.as_ref().unwrap();
            if let Some(current)=slot.current(s.s.current_frame,key){
                writeln!(log,"部队战力 h{} f{} {}",seat,current.frame,current.summary())?;
            }
            slot.send(&self.input,*owner,*seat,s,&mut snapshot,&self.generation,log)?;
            slot.pending=Some(key.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path="report_tests.rs"] mod report_tests;

#[cfg(test)]
#[test]
fn combat24_reference_estimates(){
    compare_reports("resume24/combat24a/data.json","NX_COMBAT_RESULTS",188,false);
}
#[cfg(test)]
#[test]
fn special_profiles_disabled_fire_and_invalid_overload(){
    compare_reports("resume25/extra-cap2.json","NX_SPECIAL_RESULTS",52,true);
}
#[cfg(test)]
fn compare_reports(path:&str,variable:&str,total:usize,strict:bool){
    use crate::brain::{directions::tests::replay_setup,profiles::Catalog,Nav};
    use serde_json::from_value;
    let Some((mut w,dir))=replay_setup()else{return};
    let path=dir.parent().unwrap().join(path);
    let data:Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let game=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let catalogs=data["cfgs"].as_array().unwrap().iter().map(|r|{
        Arc::new(Catalog::estimate_fixture(&game,from_value(r["diff"].clone()).unwrap(),
            r["settings"]["max_frames"].as_i64().unwrap()as i32))
    }).collect::<Vec<_>>();
    let mut prev=None;
    let mut results=vec![];let mut errors=vec![];
    fn same(a:&Value,b:&Value)->bool{
        match (a,b){
            (Value::Number(x),Value::Number(y))=>{
                let (x,y)=(x.as_f64().unwrap(),y.as_f64().unwrap());
                (x-y).abs()<=1e-12
            }
            (Value::Array(a),Value::Array(b))=>a.len()==b.len()&&a.iter().zip(b).all(|(x,y)|same(x,y)),
            (Value::Object(a),Value::Object(b))=>a.len()==b.len()&&a.iter().all(|(k,v)|b.get(k).is_some_and(|x|same(v,x))),
            _=>a==b
        }
    }
    for (i,r)in data["rows"].as_array().unwrap().iter().enumerate(){
        let mode=r["mode"].as_str().unwrap();
        w.catalog=catalogs[r["cfg"].as_u64().unwrap()as usize].clone();
        let m=r["terrain"].as_u64().unwrap()as usize;
        if prev!=Some(m){
            // Translate negative synthetic coordinates as a block, keeping all
            // local levels, directed edges, distances and relative order.
            let grid=from_value::<Vec<(i32,i32,i32,u32)>>(data["maps"][m].clone()).unwrap();
            let mut map=NavalMapQuery{width:108,height:6,..Default::default()};
            for (x,y,level,mask)in grid{
                map.cells.push(NavalTerrainCell{x:x+2,y:y+2,level,bridge_level:level,land:true,
                    land_edges:mask,transport_edges:mask,..Default::default()});
            }
            if map.cells.is_empty(){map.cells.push(NavalTerrainCell{land:true,..Default::default()});}
            w.nav=Nav::new(&game,&map).unwrap();
            prev=Some(m);
        }
        let mut s=GameState::default();
        for row in ["a","b"].iter().flat_map(|k|r[*k].as_array().unwrap()){
            let reg=row[1].as_str().unwrap();
            let p=if row[18]==false{
                // The reference Unit still has its display name after losing
                // the registration. A raw object has no such field of its own.
                let p=u32::MAX;
                w.types.insert(p,crate::brain::Type{pointer_self:p,name:reg.to_owned(),..Default::default()});
                p
            }else{w.ids[reg]};
            if let Some(ty)=w.types.get_mut(&p){
                ty.strength=row[7].as_i64().unwrap()as i32;
                ty.cost=row[8].as_i64().unwrap()as i32;
            }
            let number=|n:usize|row[n].as_i64().unwrap()as i32;
            s.objects.push(Object{
                pointer_self:number(0)as u32,unique_id:number(0)as u32,object_type:number(2),
                pointer_house:number(3)as u32,coordinates:Some(crate::brain::ground::xy((number(4)+512,number(5)+512))),
                health:number(6),current_mission:number(9),deployed:row[10]==true,movement_domain:number(11),on_map:true,
                airborne:row[12]==true,on_bridge:row[13]==true,veterancy:row[14].as_f64().unwrap()as f32,
                firepower_multiplier:row[15].as_f64().unwrap(),armor_multiplier:row[16].as_f64().unwrap(),
                current_weapon_number:number(17),pointer_technotypeclass:p,combat_telemetry_version:1,..Default::default()
            });
        }
        let intel=crate::special::Intel::default();
        let snap=Snap::new(&intel,&w,&s,&[],[!0;4],0,vec![]);
        let all=s.objects.iter().collect::<Vec<_>>();
        let (a,b)=all.split_at(r["a"].as_array().unwrap().len());
        if let Some(obj)=all.iter().find(|u|u.pointer_technotypeclass==u32::MAX){
            let mut anonymous=(**obj).clone();anonymous.pointer_technotypeclass=0;
            assert!(!w.types.contains_key(&0));
            assert_eq!(Force::new(&snap,&[&anonymous],true).err().unwrap().to_string(),"未知兵种");
        }
        let out=match mode{
            "terrain"=>{
                let fx=effect(&w,a[0],b[0],true);
                json!({"cliff":fx&1!=0,"high_ground":fx&2!=0,"known":fx&4!=0})
            }
            "profile"=>{
                let p=w.catalog.profile(&w.types[&a[0].pointer_technotypeclass],a[0],false,None).unwrap();
                json!({"weapons":p.weapons.iter().map(|w|&w.name).collect::<Vec<_>>(),
                    "firepower":p.firepower,"armor_bonus":p.protection})
            }
            "guns"=>{
                let p=w.catalog.profile(&w.types[&a[0].pointer_technotypeclass],a[0],false,None).unwrap();
                json!(p.weapons.iter().map(|w|(&w.name,w.cliffs,w.aa)).collect::<Vec<_>>())
            }
            "matrix"=>json!(Duel::new(&snap,[a,b],false,true,None).unwrap().tables[0].values),
            "sim"=>{
                let duel=Duel::new(&snap,[a,b],false,true,None).unwrap();
                json!(duel.simulate(&w,r["scenario"].as_u64().unwrap()as usize).unwrap().hp)
            }
            "report"=>calculate(&snap,[a,b],r["disabled"].as_array().map(|_|Opening{
                disabled:from_value(r["disabled"].clone()).unwrap(),..Default::default()
            })).unwrap_or_else(|e|json!({"first_army":null,"second_army":null,
                "status":"资料不足","score":[0.,0.],"grade":null,"confidence":"低","reasons":[e.to_string()]})),
            _=>panic!()
        };
        if if strict{out!=r["out"]}else{!same(&out,&r["out"])}{
            errors.push(i);
            if errors.len()<=8{eprintln!("combat24 {i} {mode} {out} expected {}",r["out"]);}
        }
        results.push(out);
    }
    if let Some(path)=std::env::var_os(variable){
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(),&results).unwrap();
    }
    eprintln!("combat {} trials differences {errors:?}",results.len());
    assert_eq!(results.len(),total);assert!(errors.is_empty());
}

#[cfg(test)]
pub(in crate::brain) fn economic_shot(w:&World,u:&Object,v:&Object)->bool{in_range(w,u,v)}
#[cfg(test)]
pub(in crate::brain) fn economic_report(s:&Snap,teams:[&[&Object];2])->Value{
    let mut opening=None;
    for i in 0..2{
        for &t in teams[i].iter().filter(|t|t.object_type==6){
            let op=opening.get_or_insert_with(||Opening{frames:0.,..Default::default()});
            for &u in teams[1-i]{
                if !in_range(s.w,t,u){
                    let k=(t.pointer_self,u.pointer_self);
                    op.disabled.insert(k);op.at.insert(k,f64::INFINITY);
                }
            }
        }
    }
    let mut out=calculate(s,teams,opening).unwrap();
    for (n,a)in ["first","second"].into_iter().zip(teams){
        out[n]=json!(a.iter().map(|u|u.pointer_self).min().unwrap());
        out[format!("{n}_owner")]=json!(a[0].pointer_house);
    }
    out
}

#[cfg(test)]
#[path="salvo_tests.rs"] mod salvo_tests;
