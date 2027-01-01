use super::*;
use std::collections::BTreeSet;

// Legacy full MapData also accepts width zero (one column). Keep source
// order and duplicates until the ore field grid takes the last value.
fn mineral_cells(data:&MapData)->impl Iterator<Item=(i64,i64,i32)>+'_{
    let width=i64::from(data.width.max(1));
    data.cells.iter().filter(|c|c.tiberium_value>0).map(move |c|{
        let i=i64::from(c.index);
        (i.rem_euclid(width),i.div_euclid(width),c.tiberium_value)
    })
}

// One complete read shared by the seats that consume mineral facts
// on this planning pass. A delta from the last engine tick would miss
// intervening mining, regrowth and destroyed resources.
#[derive(Default)]
pub(crate) struct MineralSurvey {
    retry:u32,
    pub(crate) data:Option<MapData>,
}
impl MineralSurvey {
    pub(crate) fn due(&self,f:u32)->bool{f>=self.retry}
    pub(crate) fn apply(&mut self,w:&mut World,f:u32,reply:Result<OreMapQuery>)->Result<bool>{
        // Preserve annotations for placement. A failed publication must not
        // supply last tick's remaining value to miner selection or sales.
        w.ore_ready=false;
        self.retry=f.saturating_add(60);
        let q=reply?;
        anyhow::ensure!(q.version==1 && q.frame>=f,"mineral version={} frame={} need={f}",q.version,q.frame);
        let data=q.map_data.ok_or_else(||anyhow::anyhow!("missing mineral map"))?;
        anyhow::ensure!(data.width!=0 && data.height!=0,"uninitialized mineral dimensions");
        self.retry=0;
        let mut changed=true;
        if let Some(prev)=self.data.as_ref().filter(|p|
             p.width==data.width && p.height==data.height && p.offset_x==data.offset_x && p.offset_y==data.offset_y &&
             p.cells.len()==data.cells.len() && p.cells.iter().zip(&data.cells)
                .all(|(a,b)|a.index==b.index && (a.tiberium_value>0)==(b.tiberium_value>0))){
            // An identical ordered set of positive indices has identical
            // components, centers, margins and building distances. Values
            // still update in wire order, including repeated indices.
            changed=prev.cells.iter().zip(&data.cells).any(|(a,b)|a.tiberium_value!=b.tiberium_value);
            if changed{
                for (col,row,value) in mineral_cells(&data){
                    if let (Ok(x),Ok(y))=(i32::try_from(col),i32::try_from(row)){
                        w.deposits.insert((x,y),value);
                    }
                }
                for field in &mut w.fields{
                    field.total=0;
                    field.rich=0;
                    for key in &field.cells{
                        let v=i64::from(w.deposits[key]);
                        field.total+=v;
                        if v>300{field.rich+=v}
                    }
                }
            }
        }else{
            w.replace_minerals(&data);
        }
        w.ore_ready=true;
        self.data=Some(data);
        Ok(changed)
    }
}

#[test]
fn ore26_publication_and_retry(){
    let mut w=expansion::tests::fixture_world();
    let mut survey=MineralSurvey::default();
    let query=|frame,items:&[(i32,i32)]|OreMapQuery{version:1,frame,
        map_data:Some(MapData{width:100,height:40,cells:items.iter().map(|&(index,tiberium_value)|
            Cell{index,tiberium_value,..Default::default()}).collect(),..Default::default()})};
    let first=query(501,&[(201,4),(201,301),(202,300),(298,20)]);
    assert!(survey.apply(&mut w,500,Ok(first.clone())).unwrap());
    assert_eq!((w.fields[0].total,w.fields[0].rich),(601,301));
    assert!(!survey.apply(&mut w,501,Ok(first.clone())).unwrap());
    let mut v=first.clone();v.version=2;
    let mut missing=first.clone();missing.map_data=None;
    let mut zero=first.clone();zero.map_data.as_mut().unwrap().width=0;
    let mut flat=first.clone();flat.map_data.as_mut().unwrap().height=0;
    let mut stale=first.clone();stale.frame=499;
    for reply in [Err(anyhow::anyhow!("query")),Ok(stale),Ok(v),Ok(missing),Ok(zero),Ok(flat)]{
        assert!(survey.apply(&mut w,500,reply).is_err());
        assert!(!survey.due(559)&&survey.due(560)&&!w.ore_ready);
        assert_eq!(w.fields[0].total,601);
        assert!(!survey.apply(&mut w,560,Ok(OreMapQuery{frame:560,..first.clone()})).unwrap());
        assert!(w.ore_ready);
    }
    for raw in [vec![(201,500),(201,2),(202,300),(298,i32::MAX)],
                vec![(202,300),(201,2),(298,7)],vec![(202,0),(201,2),(298,7)],
                vec![(201,2),(202,9),(298,0)],vec![]]{
        let q=query(720,&raw);
        let mut direct=expansion::tests::fixture_world();
        direct.update_minerals(q.map_data.clone().unwrap());
        assert!(survey.apply(&mut w,600,Ok(q)).unwrap());
        assert!(w.ore_ready);
        assert_eq!(w.deposits,direct.deposits);
        assert_eq!(w.ore_margin,direct.ore_margin);
        let folds=|world:&World|world.fields.iter().map(|x|(x.cells.clone(),x.centroid,x.total,x.rich,x.rich())).collect::<Vec<_>>();
        assert_eq!(folds(&w),folds(&direct));
    }
}

impl World {
    #[cfg(test)]
    pub(crate) fn update_minerals(&mut self, data: MapData) -> usize {
        self.replace_minerals(&data)
    }
    fn replace_minerals(&mut self, data:&MapData) -> usize {
        self.ore_ready=true;
        self.deposits.clear();
        let mut ordered=vec![];
        for (col,row,value) in mineral_cells(data) {
            // The engine grid is signed. A wire column outside this range
            // cannot be addressed by any placement or navigation request.
            let (Ok(x),Ok(y))=(i32::try_from(col),i32::try_from(row))else{continue};
            let key=(x,y);
            if self.deposits.insert(key,value).is_none(){ordered.push(key);}
        }
        self.fields=fields::cluster(&self.deposits,&ordered);
        self.ore_margin.clear();
        for &(x,y) in &ordered{
            for i in x.saturating_sub(1)..=x.saturating_add(1){
                for j in y.saturating_sub(1)..=y.saturating_add(1){self.ore_margin.insert((i,j));}
            }
        }
        self.fields_dirty=true;
        self.deposits.len()
    }
}

#[test]
fn ore26_order_limits_and_centroids(){
    use prost::Message;
    use serde_json::{Value,json};
    use std::{fs,path::PathBuf};
    let dir=PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap()).join("ore26_cases");
    let rows:Vec<Value>=serde_json::from_slice(&fs::read(dir.join("checked.json")).unwrap()).unwrap();
    let mut w=expansion::tests::fixture_world();
    let mut records=vec![];
    let (mut deposits,mut patches)=(0,0);
    for r in rows{
        let bytes=fs::read(dir.join(r["pb"].as_str().unwrap())).unwrap();
        let data=MapData::decode(&*bytes).unwrap();
        assert_eq!((json!(data.width),json!(data.height)),(r["width"].clone(),r["height"].clone()));
        let cells=mineral_cells(&data).map(|(x,y,v)|(x*256,y*256,v)).collect::<Vec<_>>();
        assert_eq!(json!(cells),r["ordered"]);
        assert_eq!(json!(!cells.is_empty()),r["ready"]);
        deposits+=cells.len();
        let n=w.update_minerals(data);
        let fields=w.fields.iter().map(|f|json!([f.total,f.rich,f.cells.len(),
            [f.centroid.0.to_bits(),f.centroid.1.to_bits()],f.rich()])).collect::<Vec<_>>();
        assert_eq!(json!(fields),r["fields"],"{}",r["pb"]);
        assert_eq!(n,w.fields.iter().map(|f|f.cells.len()).sum::<usize>());
        patches+=fields.len();
        records.push(json!([r["pb"],r["frame"],cells.len(),n,fields]));
    }
    assert_eq!((records.len(),deposits,patches),(26,10966,2359));
    if let Some(out)=std::env::var_os("NX_ORE26_RESULTS"){
        fs::write(out,serde_json::to_vec(&records).unwrap()).unwrap();
    }
}


// DevConfig._parse_action uses the first nonempty line as the action
// and keeps the last assignment to each parameter.
fn policy_lines(text:&str)->impl DoubleEndedIterator<Item=&str>{
    text.split(['\n','\r','\x0b','\x0c','\x1c','\x1d','\x1e','\u{85}','\u{2028}','\u{2029}'])
        .map(str::trim).filter(|s|!s.is_empty())
}
pub(super) fn parameter<'a>(action: &'a str, key: &str) -> Option<&'a str> {
    let mut lines=policy_lines(action);
    lines.next()?;
    lines.rev().filter_map(|l|l.split_once('=')).find_map(|(k,v)|(k.trim()==key).then(||v.trim()))
}
pub(super) fn mode_action(policy:&str)->&str{policy_lines(policy).next().unwrap_or("")}

// score_dsl._NUM_RE permits a minus and a trailing decimal point, but no
// exponents, separators or plus signs. RichThreshold uses this same grammar.
pub(super) fn mode_number(s:&str)->Option<f64>{
    let raw=s.trim();
    let digits=raw.strip_prefix('-').unwrap_or(raw);
    let valid=|s:&str|s.chars().all(|c|c.is_ascii_digit()||!c.is_ascii()&&decimal_digit(c).is_some());
    let (integer,fraction)=digits.split_once('.').unwrap_or((digits,""));
    if integer.is_empty()||!valid(integer)||!valid(fraction){return None}
    setting_float(raw).ok()
}

// score_dsl.eval_value reads a sequence of signed decimal terms or names.
// In particular a minus touching digits forms a signed term. It is not an
// operator in "Cash-500", and an unknown name contributes zero.
fn mode_value(mut s:&str,facts:&Facts)->f64{
    let digit=|c:char|c.is_ascii_digit()||!c.is_ascii()&&decimal_digit(c).is_some();
    let mut token=||{
        while let Some(c)=s.chars().next(){
            let run=s;
            s=&s[c.len_utf8()..];
            if c=='_'||c.is_ascii_alphabetic(){
                s=s.trim_start_matches(|q:char|q=='_'||q.is_alphanumeric());
            }else if digit(c)||c=='-'&&s.starts_with(digit){
                s=s.trim_start_matches(digit);
                if let Some(rest)=s.strip_prefix('.') {s=rest.trim_start_matches(digit)}
            }else if !matches!(c,'-'|'+'){continue}
            return Some(&run[..run.len()-s.len()])
        }
        None
    };
    let value=|key:&str|facts.vars.get(key).copied().or_else(||mode_number(key)).unwrap_or(0.);
    let mut total=token().map(value).unwrap_or(0.);
    while let Some(op @ ("+"|"-"))=token(){
        let Some(arg)=token()else{break};
        let n=value(arg);
        total=if op=="+"{total+n}else{total-n};
    }
    total
}
fn mode_condition(expr:&str,facts:&Facts,near:&mut impl FnMut(f64)->bool)->bool{
    let s=expr.trim();
    if s.is_empty(){return true}
    if let Some((name,arg))=s.strip_suffix(')').and_then(|v|v.split_once('(')){
        let name=name.trim_end();
        if !arg.contains(')')&&name.starts_with(|c:char|c=='_'||c.is_ascii_alphabetic())
            &&name.chars().all(|c|c=='_'||c.is_alphanumeric()){
            return match name{
                "EnemyBuildingsWithinLand"=>mode_number(arg).is_some_and(near),
                "ServedFieldNoRefinery"=>{
                    let limit=setting_float(arg).unwrap_or(8.);
                    // OreFieldManager tests not (distance <= radius), including NaN.
                    facts.refinery_distances.iter().any(|&x|!(x<=limit))
                }
                _=>facts.var(name)!=0.,
            }
        }
    }
    if !s.contains('\n'){
        for (i,ch)in s.char_indices(){
            if i==0||!matches!(ch,'<'|'>'|'!'|'='){continue}
            let rest=&s[i..];
            let len=if rest.as_bytes().get(1)==Some(&b'=')&&rest.len()>2{2}
                else if matches!(ch,'<'|'>')&&rest.len()>1{1}else{continue};
            let a=mode_value(&s[..i],facts);
            let b=mode_value(&rest[len..],facts);
            return match &rest[..len]{"=="=>a==b,"!="=>a!=b,"<="=>a<=b,">="=>a>=b,"<"=>a<b,_=>a>b}
        }
    }
    facts.var(s)!=0.
}

// Called once on publication. A nonfinite overflow raises OverflowError in
// int(float(...)); NaN and malformed text merely skip the row.
pub(super) fn prepare_modes(rows:&mut Vec<Vec<String>>)->bool{
    let mut valid=true;
    rows.retain(|r|{
        let Ok(x)=setting_float(cell(r,1))else{return false};
        valid &= !x.is_infinite();
        x.is_finite()&&!cell(r,0).is_empty()
    });
    valid
}
fn priority(r:&[String])->Option<f64>{
    if cell(r,0).is_empty(){return None}
    let text=cell(r,1);
    if let Ok(n)=text.parse::<i32>(){return Some(n as f64)}
    config_float(text).ok().map(f64::trunc)
}
pub(super) fn mode_order(table:&[Vec<String>])->Vec<usize>{
    let mut order=Vec::with_capacity(table.len());
    let mut fallback=None;
    for (i,r)in table.iter().enumerate(){
        let Some(p)=priority(r)else{continue};
        if cell(r,2)=="Else"{fallback=Some(i)}else{order.push((i,p))}
    }
    order.sort_by(|a,b|b.1.partial_cmp(&a.1).unwrap());
    order.into_iter().map(|p|p.0).chain(fallback).collect()
}
fn ordered_mode<'a>(table:&'a [Vec<String>],order:&[usize],facts:&Facts,mut near:impl FnMut(f64)->bool)->&'a str{
    for &index in order{
        let r=&table[index];let when=cell(r,2);
        if when=="Else"||when.split(';').all(|part|mode_condition(part,facts,&mut near)){return cell(r,3)}
    }
    ""
}
#[cfg(test)]
fn select<'a>(table:&'a [Vec<String>],facts:&Facts)->&'a str{
    ordered_mode(table,&mode_order(table),facts,|r|facts.var("EnemyDistance")<=r)
}


pub(super) fn gems(deposits: &BTreeMap<Pos, i32>, single: bool) -> Vec<(Vec<Pos>, i32)> {
    let mut todo: BTreeSet<_> = deposits
        .iter()
        .filter(|(_, v)| **v > 300)
        .map(|(&p, _)| p)
        .collect();
    if single && !todo.is_empty() {
        let total = todo.iter().map(|p| deposits[p]).sum();
        return vec![(todo.into_iter().collect(), total)];
    }
    let mut groups = vec![];
    while let Some(pos) = todo.pop_first() {
        let mut queue = vec![pos];
        let mut i = 0;
        let mut value = 0;
        while i < queue.len() {
            let pt = queue[i];
            value += deposits[&pt];
            for (x, y) in DIR {
                let p = (pt.0 + x, pt.1 + y);
                if todo.remove(&p) {
                    queue.push(p)
                }
            }
            i += 1;
        }
        groups.push((queue, value))
    }
    groups
}

// The opening commander uses ordinary NX_MISSION Move. The protected
// vehicle controller is used on checked *expansion* legs, not opening travel.
pub(super) fn opening_move(id: i32, o: &Object, target: Pos) -> Order {
    Order::unit(id, o, 2).pos(target.0 * 256 + 128, target.1 * 256 + 128)
}

pub(super) fn recyclable(w:&World,u:&Object)->bool{
    u.object_type==1 && u.movement_domain==1 &&
        !(w.miner(w.name(u))||w.mcv(w.name(u))||matches!(w.name(u),"SMON"))
}
// The mode table still decides entry (including TankValue). Only unborrowed
// vehicles count toward the extra minimum for starting a new grinder.
fn self_funded_grinder(w:&World,units:&[&Object],policy:&str)->bool{
    let minimum=parameter(policy,"MinOwnVehicleValue").and_then(|s|s.parse::<i64>().ok()).unwrap_or(3000);
    units.iter().copied().filter(|u|!u.mind_controlled&&recyclable(w,u))
        .map(|u|i64::from(w.price(u))).sum::<i64>()>=minimum
}
fn miner_bill(factory: &Factory, full: i32, cash: i32) -> i32 {
    if factory.completed {
        0
    } else if factory.total_cost > 0 || factory.original_balance > 0 {
        factory.balance.max(0)
    } else if cash > 0 {
        0
    } else {
        full
    }
}
#[derive(Default)]
pub(super) struct Rescue {
    building:bool,
    pub(super) funding:bool,
    pub(super) waiting:bool,
    active:HashSet<(u32,u32)>,
    sent:HashMap<(u32,u32),u32>,
    admission:HashMap<(u32,u32),(u32,std::time::Instant)>,
}
impl Rescue {
    // The original asynchronous Abandon sender waits up to two seconds for
    // a free slot. While waiting the product can leave or change ownership.
    // Recheck the live factory each tick without blocking the other seats.
    fn attempt(&mut self,q:Order,f:u32,ready:bool,now:std::time::Instant)->bool{
        let k=(q.actor,q.x as u32);
        if !self.active.contains(&k){return true}
        if !ready{return false}
        if let Some(&(at,first))=self.admission.get(&k){
            if now.saturating_duration_since(first)<std::time::Duration::from_secs(2){return true}
            self.admission.remove(&k);
            self.sent.insert(k,at);
            if f.saturating_sub(at)<60{return false}
        }
        self.admission.insert(k,(f,now));
        true
    }
    pub(super) fn sent(&mut self,q:Order,f:u32) {
        let k=(q.actor,q.x as u32);
        if self.active.contains(&k){
            let at=self.admission.remove(&k).map_or(f,|(attempt,_)|attempt);
            self.sent.insert(k,at);
        }
    }
    fn cancel(&mut self, seat:i32, frame:u32, t:&Type, o:&Object, p:&mut Plan){
        let k=(o.pointer_self,o.unique_id);
        self.waiting=true;
        self.active.insert(k);
        if self.sent.get(&k).is_some_and(|&f|frame>=f&&frame-f<60)
            ||p.orders.iter().any(|q|q.op==8&&(q.actor,q.x as u32)==k){return}
        let mut q=Order::factory(seat,t,8);
        q.actor=k.0;
        q.x=k.1 as i32;
        p.orders.push(q);
    }
    fn reconcile(&mut self){
        self.sent.retain(|k,_|self.active.contains(k));
        self.admission.retain(|k,_|self.active.contains(k));
    }
}
fn continue_order<'a>(table:&'a[Vec<String>],normal:&'a str,building:bool,live:bool)->&'a str{
    if building&&live{
        if let Some(other)=table.iter().map(|r|cell(r,3)).find(|s|mode_action(s)=="BuildGrinderThenRecover"){
            return other
        }
    }
    normal
}
fn rescue_eligible(t:&Type,completed:bool,repair:bool,keep:&[u32])->bool{
    keep.contains(&t.pointer_self)||repair&&completed&&t.r#type!=7
}
impl Brain{
    // Retain the exact product identity until it disappears. Accepting
    // Abandon does not guarantee its refund is in this frame's balance.
    pub(crate) fn cancel_attempt(&mut self,q:Order,f:u32,ready:bool)->bool{
        self.rescue.attempt(q,f,ready,std::time::Instant::now())
    }
    fn clear_spending(&mut self,v:&View,p:&mut Plan,repair:bool,keep:&[u32])->bool{
        if repair&&v.h.current_player{self.rescue.admission.clear();return false}
        for &(f,o,t) in &v.factories{
            if rescue_eligible(t,f.completed,repair,keep){continue}
            self.rescue.cancel(self.id,v.f,t,o,p);
        }
        self.rescue.reconcile();
        self.rescue.waiting
    }
}
impl Brain {
    fn recovery(
        &mut self,
        v: &View,
        p: &mut Plan,
        action: &str,
        miner_type: &Type,
        cash: i32,
        grind: bool,
    ) {
        let need = v
            .factories
            .iter()
            .filter(|(_, _, t)| t.pointer_self == miner_type.pointer_self)
            .map(|(f, _, _)| miner_bill(f, miner_type.cost, cash))
            .min()
            .unwrap_or(miner_type.cost);
        if cash >= need || !self.due(26, 0, v.f) {
            return;
        }
        let w = v.w;
        if let Some((ptr, uid, at)) = self.sale {
            if let Some(o) = v
                .own
                .iter()
                .find(|o| o.pointer_self == ptr && o.unique_id == uid)
            {
                if o.current_mission==19{return}
                if w.war(w.name(o))&&v.own.iter().filter(|q|w.war(w.name(q))&&q.current_mission!=19).count()<=1{
                    self.sale=None;
                    return
                }
                if v.f.saturating_sub(at)<180{return}
                p.orders.push(Order {
                    op: 5,
                    seat: self.id,
                    actor: ptr,
                    x:uid as i32,
                    ..Default::default()
                });
                self.sale = Some((ptr, uid, v.f));
                return;
            }
            // An address can already belong to another building. Only
            // retire the timer recorded for this particular submission.
            if self.timers.get(&(5,ptr))==Some(&at.saturating_add(60))
                && v.own.iter().any(|o|o.object_type==6 && o.pointer_self==ptr && o.unique_id!=uid)
            {
                self.timers.remove(&(5,ptr));
            }
            self.sale = None;
        }
        if grind && self.recycle_for_income(v,p) {
            return;
        }
        if let Some(target)=Self::recovery_sale(v,action){
            if !self.due(5, target.pointer_self, v.f) {
                return;
            }
            p.orders.push(Order {
                op: 5,
                seat: self.id,
                actor: target.pointer_self,
                x:target.unique_id as i32,
                ..Default::default()
            });
            self.sale = Some((target.pointer_self, target.unique_id, v.f));
            self.timers.insert((26, 0), v.f + 10);
            return;
        }
    }
    fn recovery_sale<'a>(v:&View<'a>,action:&str)->Option<&'a Object>{
        let w=v.w;
        let order=parameter(action,"SellOrder")?;
        for token in order.split(',').map(str::trim) {
            let (key, mut keep) = match token.split_once(":keep") {
                Some((k, n)) => (k.trim(), n.trim().parse::<usize>().unwrap_or(1)),
                None => (token, 0),
            };
            let excess = key == "ExcessRefineries";
            if excess || w.war(key) { keep=keep.max(1); }
            let candidates: Vec<_> = v
                .own
                .iter()
                .copied()
                .filter(|o| {
                    o.object_type == 6
                        && o.unique_id != 0
                        && !matches!(o.current_mission, 18 | 19)
                        && if excess {
                            w.refn(w.name(o))&&!w.miner(w.name(o))
                        } else {
                            w.name(o) == key
                        }
                })
                .collect();
            if candidates.len() <= keep {
                continue;
            }
            // Explicit names follow the house list. For redundant refineries
            // retain the one closest to ore, breaking ties by address.
            if excess {
                // World-model building coordinates may lie between cells.
                // Rank once per candidate without discarding subcell offsets.
                return candidates.into_iter().max_by_key(|o|{
                    let (x,y)=ground::raw(o);
                    let d=w.deposits.keys().map(|&(u,v)|{
                        let dx=i128::from(u)*256-i128::from(x);
                        let dy=i128::from(v)*256-i128::from(y);
                        dx*dx+dy*dy
                    }).min().unwrap_or(0);
                    (d,o.pointer_self)
                });
            }
            return Some(candidates[0]);
        }
        None
    }
    pub(super) fn apply_mode(
        &mut self,
        v: &mut View,
        p: &mut Plan,
        busy: &[bool; 6],
        miners: i32,
    ) -> production::Intent {
        use production::Intent::*;
        let w = v.w;
        let roles = v.roles();
        self.expansion.enabled=false;
        self.building_policy=economy::BuildPolicy::None;
        self.recover_by_grinding=false;
        let continuing=std::mem::take(&mut self.rescue.building);
        self.rescue.funding=false;
        self.rescue.waiting=false;
        self.rescue.active.clear();
        let Some(mt) = w.by(roles[6]) else {
            return Normal;
        };
        let price = |n| w.by(n).map_or(0, |t| t.cost) as f64;
        let count =
            |pred: fn(&World,&str) -> bool| v.own.iter().filter(|o| pred(w,w.name(o))).count() as f64;
        let cash = v.h.available_money.max(v.h.money);
        let repair = v
            .own
            .iter()
            .copied()
            .find(|o| w.miner(w.name(o)) && o.parasite_eating_me != 0);
        let ratio=v.army_ratio();
        let eaten=v.eaten();
        let actual_mcv=v.own.iter().filter(|o|w.mcv(w.name(o))&&!o.deployed).count();
        let all_tech = production::all_tech(v);
        let x = &mut v.facts;
        x.vars.insert("EatenFieldsValue",eaten as f64);
        x.refinery_distances=w.fields.iter().filter(|f|f.mine(v.h.self_)).map(|f|f.refinery_distance(v.h.self_)).collect();
        // Recovery counts only land vehicles. Combat value also includes
        // infantry and aircraft, which cannot pay for a miner at a grinder.
        let tank=if v.h.faction=="YuriCountry" || all_tech{
            v.own.iter().copied().filter(|u|recyclable(w,u)).map(|u|w.price(u) as f64).sum()
        }else{0.};
        // The recovery interlocks need a physical source of income. Only
        // the worksheet condition also considers recently observed unloads.
        let income = miners > 0 || x.count("CAOILD") > 0;
        let has_income = income || x.var("Income") > 0.;
        let yards = count(World::yard);
        let wf=x.count(roles[3]) as f64;
        let physical_factories=count(World::war);
        let express = |b: bool| b as u8 as f64;
        x.vars.extend([
            // No MCV means no settlement task this tick. Keep the actual
            // settlement latch open so a later MCV can still take control.
            ("NotSettled", express(!self.settled&&yards==0.&&actual_mcv>0)),
            ("OpeningDone", express(self.opened)),
            ("NotOpeningDone", express(!self.opened)),
            ("Cash", cash as f64),
            ("InitialMoney", self.initial_cash.unwrap_or(v.h.money) as f64),
            ("Barracks", x.count(roles[1]) as f64),
            ("Miners", miners as f64),
            ("Refineries", count(World::refn)),
            ("MinerCost", mt.cost as f64),
            ("RefineryCost", price(roles[2])),
            ("OilDerricks", x.count("CAOILD") as f64),
            ("HasIncome", express(has_income)),
            (
                "ServiceDepots",
                count(World::depot),
            ),
            ("WarFactories", wf),
            ("AnyWarFactories", physical_factories),
            ("MCV", actual_mcv as f64),
            ("ConstructionYards", yards),
            ("HasConstructionYard", express(yards > 0.)),
            ("ArmyRatio", ratio),
            ("TankValue", tank),
            ("TwoThirds", 2. / 3.),
            ("MinerParasited", express(repair.is_some())),
            ("Grinders", x.count("YAGRND") as f64),
            ("GrinderCost", price("YAGRND")),
        ]);
        let lost=actual_mcv==0&&yards==0.&&!self.expansion.relocating();
        x.vars.insert("ExpansionFieldExists",express(self.expansion.planned.is_some()));
        x.vars.insert("WantMCV",express(lost&&wf>=2.&&ratio>=0.5&&eaten<=8000&&self.expansion.planned.is_some()));
        let page=self.active_books.mode_page(v.books,&v.h.faction);
        let table=page.as_ref().map_or(&[][..],|p|p.table.as_slice());
        let order=page.as_ref().map_or(&[][..],|p|p.order.as_slice());
        let in_progress=!income && x.count("YAGRND")==0 &&
            v.factories.iter().any(|(_,_,t)| t.reg_id=="YAGRND");
        let choose=|view:&View|ordered_mode(table,order,&view.facts,|n|self.defenses.building_routes(view,n));
        let mut normal=choose(v);
        // A captured factory must not permanently finish the opening. For
        // immediate repair or mining recovery keep the working factory usable.
        if physical_factories>wf && (repair.is_some() || !income){
            v.facts.vars.extend([("OpeningDone",1.),("NotOpeningDone",0.),("WarFactories",physical_factories)]);
            let rescue=choose(v);
            if matches!(mode_action(rescue),
                "BuildDepotAndRepairMiner"|"OnlyBuildMiners"|"SellThenBuildMiner"|"GrindThenBuildMiner"|"BuildGrinderThenRecover"){
                normal=rescue;
            }
            v.facts.vars.extend([("OpeningDone",express(self.opened)),("NotOpeningDone",express(!self.opened)),("WarFactories",wf)]);
        }
        let policy=continue_order(table,normal,continuing,in_progress);
        let action=mode_action(policy);
        self.recover_by_grinding=matches!(action,"GrindThenBuildMiner"|"BuildGrinderThenRecover")&&v.facts.count("YAGRND")>0;
        if !self.recover_by_grinding {self.operations.recycler=None;}
        if action=="FixedOrder"{
            self.tasks.opening.get_or_insert(v.f);
            let initial=*self.initial_cash.get_or_insert(v.h.money);
            if let Some((ptr,reserve))=economy::next_opening(v,policy,initial,self.arena_order.as_mut()){
                if reserve>0{v.facts.vars.insert("ReservedForOrder",reserve as f64);}
                self.building_policy=economy::BuildPolicy::Fixed(ptr);
            }else if self.arena_order.is_none() || yards>0. { self.opened=true; }
        }
        if action=="ScoreBuild"||action=="ExpandNewBase"&&v.facts.var("ServiceDepots")>0.&&
            (yards>1.||actual_mcv>0||self.expansion.relocating()||v.f<self.expansion.cooldown){
            self.building_policy=economy::BuildPolicy::Score;
        }
        self.expansion.enabled=action=="ExpandNewBase"&&v.facts.var("ServiceDepots")>0.;
        if income {
            self.sale = None;
            self.operations.recycler = None;
        }
        let recovering=matches!(action,"OnlyBuildMiners"|"SellThenBuildMiner"|"GrindThenBuildMiner"|"BuildGrinderThenRecover");
        if !recovering&&action!="BuildDepotAndRepairMiner"{self.rescue.sent.clear();self.rescue.admission.clear();}
        if action=="BuildDepotAndRepairMiner" && repair.is_some(){
            let depot=w.ident.choice(&v.h.faction,10);
            let mut keep=Vec::with_capacity(2);
            let mut next=None;
            if let Some(t)=w.by(depot){
                keep.push(t.pointer_self);
                if v.facts.var("ServiceDepots")==0.{
                    Self::visit_bridge(v,t,&mut HashSet::new(),&mut |c|{
                        next=Some(c.pointer_self);
                        if c.pointer_self!=t.pointer_self{keep.push(c.pointer_self);}
                        true
                    });
                }
            }
            if v.facts.var("ServiceDepots")==0.{
                if let Some(&goal)=keep.first(){self.building_policy=economy::BuildPolicy::RepairDepot(next,goal);}
            }
            if self.clear_spending(v,p,true,&keep){return Stop}
            if !busy[0]{
                if let Some(t)=next.and_then(|ptr|w.types.get(&ptr)){self.start(v,t,p);}
            }
            return Stop
        }
        match action {
            "OnlyBuildMiners"
            | "SellThenBuildMiner"
            | "GrindThenBuildMiner"
            | "BuildGrinderThenRecover" => {
                // A custom recovery policy can remain selected after a miner
                // arrives. Finish queue cleanup without another sale.
                if income || wf == 0. {
                    self.clear_spending(v,p,false,&[mt.pointer_self]);
                    return Miners;
                }
                // An already affordable factory order needs just its unpaid
                // balance. Do not re-enter fundraising as that balance falls.
                let paid_up=w.ident.deployed(&mt.reg_id).is_some()&&v.factories.iter().any(|(f,_,t)|
                    t.pointer_self==mt.pointer_self&&miner_bill(f,mt.cost,cash)<=cash);
                let short=w.ident.deployed(&mt.reg_id).is_some()&&!paid_up&&cash<mt.cost&&action!="OnlyBuildMiners";
                let grind_mode=matches!(action,"GrindThenBuildMiner"|"BuildGrinderThenRecover");
                let station=w.by("YAGRND");
                self.rescue.building=grind_mode&&v.facts.count("YAGRND")==0&&!paid_up&&
                    (in_progress||v.own.iter().any(|b|w.yard(w.name(b))&&b.current_mission!=19)&&
                     station.is_some_and(|t|self.allowed(v,t)&&self_funded_grinder(w,&v.own,policy)));
                // Losing the yard can strand a house with only its production
                // facility. Do not interrupt normal orders for an impossible
                // rescue. An in-flight sale or a sufficient refund still counts.
                if short&&!self.rescue.building&&!self.recover_by_grinding&&
                    !v.own.iter().any(|o|o.object_type==6&&o.current_mission==19)&&
                    Self::recovery_sale(v,policy).is_none(){
                    let refundable=v.factories.iter().map(|(f,_,_)|i64::from(f.total_cost.saturating_sub(f.balance).max(0))).sum::<i64>();
                    if i64::from(cash)+refundable<i64::from(mt.cost){
                        self.sale=None;self.rescue.sent.clear();self.rescue.admission.clear();
                        return Normal
                    }
                }
                if paid_up{
                    self.operations.recycler=None;
                    self.recover_by_grinding=false;
                }
                self.rescue.funding=short||self.rescue.building;
                let intent=if self.rescue.funding{Stop}else{Miners};
                let mut keep=Vec::new();
                if !self.rescue.funding{keep.push(mt.pointer_self);}
                if self.rescue.building{
                    if let Some(t)=station{keep.push(t.pointer_self);}
                }
                // Never spend a requested refund until the old product really
                // disappears. No SMIN budget or new unit orders while funding.
                if self.clear_spending(v,p,false,&keep){return intent}
                if self.rescue.building{
                    if let Some(t)=station{
                        if yards>0.&&!busy[0]{self.bridge_build(v,t,p,&mut HashSet::new());}
                        if short&&in_progress{self.recovery(v,p,policy,t,cash,false);}
                    }
                }else if !paid_up&&action!="OnlyBuildMiners"{
                    self.recovery(v,p,policy,mt,cash,self.recover_by_grinding);
                }
                intent
            }
            "BuildMCV" => {
                if !lost{return Normal}
                Replace(true)
            }
            "ExpandNewBase" => {
                if !self.expansion.enabled {
                    let id=w.ident.choice(&v.h.faction,10);
                    if let Some(t)=w.by(id){
                        let mut next=None;
                        Self::visit_bridge(v,t,&mut HashSet::new(),&mut |c|{
                            next.get_or_insert(c.pointer_self);
                            busy[0]||!self.expansion.has_production_yard(v)||self.start(v,c,p)
                        });
                        self.building_policy=economy::BuildPolicy::ExpandDepot(next,t.pointer_self);
                    }
                }
                Normal
            }
            "BuildDepotAndRepairMiner" => Stop,
            "InitialSettlement"=>Stop,
            _ => Normal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_commander_uses_ordinary_movement() {
        let o = Object {pointer_self: 17, unique_id: 29, ..Default::default()};
        let m = opening_move(3, &o, (144, 90));
        assert_eq!((m.op, m.kind, m.seat, m.actor, m.heap), (7, 2, 3, 17, 29));
        assert_eq!((m.x,m.y), (36992,23168));
    }
    #[test]
    fn rescue_waits_for_each_real_queue_to_clear_and_reuses_no_stale_id(){
        let mut r=Rescue::default();
        let mut p=Plan::default();
        let mut obj=Object{pointer_self:131,unique_id:1001,..Default::default()};
        let mut t=Type{pointer_self:257,r#type:40,array_index:30,..Default::default()};
        assert!(rescue_eligible(&t,false,false,&[257]));
        assert!(!rescue_eligible(&t,true,false,&[256]));
        assert!(rescue_eligible(&t,true,true,&[256]));
        t.r#type=7;
        assert!(!rescue_eligible(&t,true,true,&[256]));
        assert!(rescue_eligible(&t,false,false,&[256,257]));
        r.cancel(2,12,&t,&obj,&mut p);
        r.cancel(2,12,&t,&obj,&mut p);
        assert!(r.waiting);
        assert_eq!(p.orders.len(),1);
        let q=p.orders.pop().unwrap();
        assert_eq!((q.seat,q.op,q.actor,q.x,q.target),(2,8,131,1001,257));
        r.sent(q,12);
        r.cancel(2,71,&t,&obj,&mut p);
        assert!(p.orders.is_empty());
        r.cancel(2,72,&t,&obj,&mut p);
        assert_eq!(p.orders.len(),1);
        obj.unique_id=1002;
        r.cancel(2,72,&t,&obj,&mut p);
        assert_eq!(p.orders.len(),2);
        assert_eq!(p.orders[1].x,1002);
        r.active.clear();
        r.reconcile();
        assert!(r.sent.is_empty());
    }
    #[test]
    fn repair24_ready_queue_timeout_and_product_replacement(){
        use std::time::{Instant,Duration};
        let origin=Instant::now();
        let ms=|m|origin+Duration::from_millis(m);
        let mut r=Rescue::default();
        let k=(112,12);
        r.active.insert(k);
        let q=Order{op:8,seat:1,actor:112,x:12,..Default::default()};
        assert!(!r.attempt(q,2,false,origin));
        assert!(r.admission.is_empty()&&r.sent.is_empty());
        assert!(r.attempt(q,4,true,origin));
        assert!(r.attempt(q,35,true,ms(1999)));
        assert!(!r.attempt(q,36,true,ms(2000)));
        assert!(r.admission.is_empty());
        assert_eq!(r.sent[&k],4);
        let mut p=Plan::default();
        let mut o=Object{pointer_self:112,unique_id:12,..Default::default()};
        let t=Type{pointer_self:15,r#type:7,..Default::default()};
        r.cancel(1,63,&t,&o,&mut p);assert!(p.orders.is_empty());
        r.cancel(1,64,&t,&o,&mut p);assert_eq!(p.orders.len(),1);
        assert!(r.attempt(q,64,true,ms(3000)));
        r.sent(q,65);
        assert_eq!(r.sent[&k],64);
        o.unique_id=50;
        r.cancel(1,65,&t,&o,&mut p);assert_eq!(p.orders.len(),2);
        let next=p.orders[1];
        assert!(r.attempt(next,65,true,ms(4000)));
        assert!(r.attempt(next,125,true,ms(6000)));
        assert_eq!(r.admission[&(112,50)].0,125);
        r.active.clear();r.reconcile();
        assert!(r.sent.is_empty()&&r.admission.is_empty());
        assert!(r.attempt(q,126,true,ms(6100)));
        assert!(r.admission.is_empty());
    }
    #[test]
    fn recovery_stays_in_build_mode_only_while_draining_the_correct_queue(){
        let list=vec![vec!["Recovery".into(),"18".into(),"Cash > GrinderCost".into(),"BuildGrinderThenRecover".into()]];
        let fallback="SellThenBuildMiner";
        assert_eq!(continue_order(&list,fallback,true,true),"BuildGrinderThenRecover");
        for (a,b) in [(false,true),(true,false),(false,false)]{
            assert_eq!(continue_order(&list,fallback,a,b),fallback);
        }
        assert_eq!(continue_order(&[],fallback,true,true),fallback);
    }

    #[test]
    fn recovery24_mode_selection_matches_country_tests(){
        let Some((w,_))=super::super::directions::tests::replay_setup()else{return};
        let policies=rows(&w.cfg.mode,"YuriCountry").iter().filter(|r|cell(r,0).contains("Recovery")).cloned().collect::<Vec<_>>();
        let choose=|cash:f64,grinders:f64,miners:f64,yards:f64,tank:f64|{
            let mut f=Facts::default();
            f.vars.extend([("OpeningDone",1.),("Miners",miners),("OilDerricks",0.),("WarFactories",1.),
                ("GrinderCost",1000.),("MinerCost",1750.),("TankValue",tank),("HasIncome",miners),
                ("MCV",0.),("ConstructionYards",yards),("ArmyRatio",1.),("TwoThirds",2./3.),
                ("Cash",cash),("Grinders",grinders)]);
            select(&policies,&f).lines().next().unwrap_or("").trim().to_string()
        };
        for (cash,n,expected) in [(1750.,0.,"OnlyBuildMiners"),(1749.,1.,"GrindThenBuildMiner"),
             (1001.,0.,"BuildGrinderThenRecover"),(1000.,0.,"SellThenBuildMiner")]{
            assert_eq!(choose(cash,n,0.,1.,4000.),expected);
        }
        assert_eq!(choose(100.,1.,1.,1.,4000.),"");
        assert_eq!(choose(5001.,1.,1.,0.,4000.),"BuildMCV");
        assert_eq!(choose(1001.,0.,0.,1.,3999.),"SellThenBuildMiner");
    }
    #[test]
    fn recovery24_cash_grinder_and_paid_queues(){
        use prost::Message;
        use std::io::Read;
        use production::Intent::{Miners,Normal,Stop};
        let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
        let dir=std::path::PathBuf::from(root).join("rooms/recover24-control700");
        let bytes=|name:&str|std::fs::read(dir.join(name)).unwrap();
        let start=GameState::decode(&*bytes("initial.pb")).unwrap();
        let map=NavalMapQuery::decode(&*bytes("map.pb")).unwrap();
        let mut world=World::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI"),&start,&map).unwrap();
        world.init_terrain(&MapData::decode(&*bytes("terrain.pb")).unwrap());
        let mut fp=std::io::BufReader::new(std::fs::File::open(dir.join("decisions.bin")).unwrap());
        let mut next=||{
            let mut h=[0u8;4];fp.read_exact(&mut h).unwrap();
            let mut data=vec![0;u32::from_le_bytes(h)as usize];fp.read_exact(&mut data).unwrap();
            GameState::decode(data.as_slice()).unwrap()
        };
        let initial=next();let stalled=loop{let s=next();if s.current_frame>=350{break s}};
        world.refresh_fields(&initial);
        let me=initial.houses.iter().find(|h|h.array_index==1).unwrap().self_;
        let ptr=|key|world.by(key).unwrap().pointer_self;
        let evaluate=|s:&GameState,cash:i32,continuing:bool,settled:bool,denied:bool|{
            let no_station_until=if denied{Some(s.current_frame+150)}else{None};
            let mut state=s.clone();
            let h=state.houses.iter_mut().find(|h|h.self_==me).unwrap();
            h.available_money=cash;h.money=cash;
            let intel=crate::special::Intel::default();
            let snap=Snap::new(&intel,&world,&state,&[],[!0;4],0,vec![]);
            let mut v=View::build(&snap,state.houses.iter().find(|h|h.self_==me).unwrap());
            let mut b=Brain::new(1,me);b.opened=true;b.settled=settled;b.rescue.building=continuing;
            if let Some(f)=no_station_until{b.unavailable.insert(ptr("YAGRND"),f);}
            let mut plan=Plan::default();
            let mut busy=[false;6];
            for &(_,_,t)in &v.factories{busy[queue(t)]=true;}
            let miners=v.own.iter().filter(|u|world.miner(world.name(u))).count();
            v.populate(&world.nav.route(v.home,&[]));
            let intent=b.apply_mode(&mut v,&mut plan,&busy,miners as i32);
            b.choose_units(&v,intent);
            if !b.rescue.waiting&&intent!=production::Intent::Normal{b.submit_units(&v,&mut plan,&busy);}
            let assignee=|p|v.own.iter().find(|u|u.pointer_self==p).map(|o|world.name(o).to_owned());
            let orders=plan.orders.iter().map(|o|(o.op,if o.op==5{assignee(o.actor).unwrap()}else{
                world.types.get(&o.target).map(|t|t.reg_id.clone()).unwrap_or_default()
            })).collect::<Vec<_>>();
            (intent,b.rescue.building,b.rescue.funding,b.recover_by_grinding,orders)
        };
        let check=|s:&GameState,cash,continuing|evaluate(s,cash,continuing,true,false);
        let mut orphan=initial.clone();
        orphan.objects.retain(|o|world.name(o)!="YACNST");
        let sale=vec![(5,"NAPSIS".to_owned())];
        assert_eq!(evaluate(&orphan,1540,false,false,false),(Stop,false,true,false,sale.clone()));
        assert_eq!(evaluate(&initial,1540,false,true,true),(Stop,false,true,false,sale));
        let mut alone=orphan.clone();
        alone.objects.retain(|o|o.pointer_house!=me||o.object_type!=6||world.name(o)=="YAWEAP");
        for cash in [0,700,1540,1749]{
            assert_eq!(evaluate(&alone,cash,false,false,false),(Normal,false,false,false,vec![]));
        }
        assert_eq!(evaluate(&alone,1750,false,false,false),(Miners,false,false,false,vec![(1,"SMIN".to_string())]));
        let mut later=orphan.clone();
        let vehicle=later.objects.iter_mut().find(|o|o.pointer_house==me&&world.name(o)=="YTNK").unwrap();
        vehicle.pointer_technotypeclass=ptr("PCV");
        assert_eq!(evaluate(&later,1540,false,false,false),(Stop,false,false,false,vec![]));
        assert_eq!(evaluate(&later,1540,false,true,false).4,vec![(5,"NAPSIS".to_string())]);
        for cash in [601,700,1540,1749]{
            let r=check(&initial,cash,false);
            assert_eq!(r,(Stop,true,true,false,vec![(1,"YAGRND".to_owned())]),"cash {cash}");
        }
        for cash in [1750,5000]{
            assert_eq!(check(&initial,cash,false),(Miners,false,false,false,vec![(1,"SMIN".to_owned())]));
        }
        for cash in [0,600]{
            assert_eq!(check(&initial,cash,false),(Stop,false,true,false,vec![(5,"NAPSIS".to_owned())]));
        }
        let mut low=initial.clone();
        let tanks=low.objects.iter().enumerate().filter(|(_,o)|o.pointer_house==me&&recyclable(&world,o))
            .map(|(i,_)|i).collect::<Vec<_>>();
        assert_eq!(tanks.len(),7);
        // 3800 plus a PCV or an infantryman still fails the table's 4000 gate.
        low.objects[tanks[1]].pointer_technotypeclass=ptr("PCV");
        assert_eq!(check(&low,700,false).4,[(5,"NAPSIS".to_owned())]);
        // The 4000 gate remains true in both of these cases.
        let mut own=initial.clone();
        for o in &mut own.objects{if world.name(o)=="LTNK"{o.mind_controlled=true;}}
        assert_eq!(check(&own,700,false).4,[(1,"YAGRND".to_owned())]); // 3000
        own.objects[tanks[1]].mind_controlled=true;
        assert_eq!(check(&own,700,false).4,[(5,"NAPSIS".to_owned())]);
        assert_eq!(check(&stalled,7,true),(Stop,true,true,false,vec![(8,"SMIN".to_owned())]));
        let mut started=stalled.clone();
        let objs=started.objects.iter().filter(|o|world.name(o)=="SMIN").map(|o|o.pointer_self).collect::<Vec<_>>();
        started.factories.retain(|f|objs.contains(&f.object));
        let due=started.factories.iter().find(|f|f.owner==me).unwrap().balance;
        assert!(due>0&&due<1750);
        assert_eq!(check(&started,due,false),(Miners,false,false,false,vec![]));
        assert_eq!(check(&started,due-1,false),(Stop,true,true,false,vec![(8,"SMIN".to_owned())]));
        for reg in ["SMIN","YAREFN","CAOILD"]{
            let mut s=initial.clone();let o=&mut s.objects[tanks[1]];
            o.pointer_technotypeclass=ptr(reg);if reg!="SMIN"{o.object_type=6;}
            let r=check(&s,700,false);
            assert!(!r.1&&!r.2&&!r.3&&r.4.is_empty(),"{reg} {r:?}");
        }
    }
    #[test]
    fn ore_group_boundary() {
        let ore = BTreeMap::from([((1, 0), 300), ((2, 1), 500), ((3, 2), 600), ((6, 1), 550)]);
        let a = gems(&ore, false);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].1, 1100);
        assert_eq!(gems(&ore, true)[0].1, 1650);
    }
    #[test]
    fn queued_miner_remaining_balance() {
        let mut f = Factory {
            balance: 120,
            total_cost: 1400,
            ..Default::default()
        };
        assert_eq!(miner_bill(&f, 1400, 135), 120);
        f.completed = true;
        assert_eq!(miner_bill(&f, 1400, 0), 0);
    }
    #[test]
    fn priority_and_fallback() {
        let row = |p: &str, c: &str, a: &str| vec!["name".into(), p.into(), c.into(), a.into()];
        let table = vec![
            row("19", "Else", "normal"),
            row("17", "OpeningDone; Cash<1400", "sale"),
            row("18", "Cash<200", "rescue"),
        ];
        let mut f = Facts::default();
        f.vars.extend([("OpeningDone", 1.), ("Cash", 250.)]);
        assert_eq!(select(&table, &f), "sale");
        f.vars.insert("Cash", 70.);
        assert_eq!(select(&table, &f), "rescue");
        f.vars.insert("Cash", 1500.);
        assert_eq!(select(&table, &f), "normal");
    }
}

#[cfg(test)]
#[path="mode_tests.rs"]
mod workbook_trials;
