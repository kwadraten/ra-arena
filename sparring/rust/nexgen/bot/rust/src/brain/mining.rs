use super::*;
use anyhow::{ensure, Context};
use formula::{Expr, Inputs, Value};

#[derive(Default)]
pub(super) struct Observations {
    session: Option<(u64, u32)>,
    frame: u32,
    starts: HashMap<u32, Pos>,
    pub target: Option<i64>,
    pub limits: HashMap<String, Option<i64>>,
}
#[derive(Default, Clone)]
pub(super) struct Policy {
    bands: Vec<(f64, Option<f64>, f64)>,
    definitions: Vec<(String, Expr)>,
    rules: Vec<Rule>,
    inventory: bool,
}
#[derive(Clone)]
struct Rule {
    countries: Vec<String>,
    unit: String,
    base: f64,
    limit: Option<Expr>,
    feedback: Option<Expr>,
    target: Expr,
    min: Option<f64>,
    max: Option<f64>,
}
fn number_at(s: &str) -> Result<Option<f64>> {
    if s.is_empty() {
        return Ok(None);
    }
    crate::config::config_float(s).map(Some)
}
// MinCount and MaxCount pass through float() in the workbook reader.
// Compare the original integral bounds before fitting any queue count.
fn count_at(s: &str) -> Result<Option<f64>> {
    let Some(n) = number_at(s)? else {
        return Ok(None);
    };
    ensure!(
        n >= 0. && n.fract() == 0.,
        "invalid count"
    );
    Ok(Some(n))
}
fn optional(s: &str) -> Result<Option<Expr>> {
    (!s.is_empty()).then(|| Expr::compile(s)).transpose()
}
// Most worksheets only use distance, ore and the two army sums. A
// custom rule can also reference the full unit inventory or a sensor.
// Classify once per workbook revision, without adding a second world scan.
fn needs_inventory(expr: &Expr, definitions: &[(String, Expr)]) -> bool {
    let needs = |e: &Expr| needs_inventory(e, definitions);
    match expr {
        Expr::Literal(_) => false,
        Expr::Name(n) => !matches!(n.as_str(), "BaseCount" | "InitialEnemyLandDistance"
            | "OwnAndAlliedLandArmyValue" | "EnemyLandArmyValue" | "EatenFieldsValue"
            | "DistancePressure" | "SurvivalPressure" | "FieldFeedback")
            && !definitions.iter().any(|(key, _)| key == n),
        Expr::Function(name, args) => !matches!(name.as_str(), "floor" | "ceil" | "min" | "max")
            || args.iter().any(needs),
        Expr::Sign(_, x) => needs(x),
        Expr::Binary(_, a, b) => needs(a) || needs(b),
        Expr::Check(a, more) => needs(a) || more.iter().any(|(_, b)| needs(b)),
    }
}
impl Policy {
    pub(super) fn needs_inventory(&self) -> bool {
        self.inventory
    }
    pub fn read(data: &Data) -> Result<Self> {
        let mut policy = Policy::default();
        for row in data.get("Rules").into_iter().flatten() {
            let name = cell(row, 0);
            if name == "DistancePressure" {
                let lo = number_at(cell(row, 2))?.context("missing minimum distance")?;
                let hi = number_at(cell(row, 3))?;
                let pressure = number_at(cell(row, 4))?.context("missing points")?;
                ensure!(
                    lo >= 0. && hi.is_none_or(|end| end >= lo),
                    "invalid pressure interval"
                );
                policy.bands.push((lo, hi, pressure));
            } else {
                ensure!(
                    !policy.definitions.iter().any(|(n, _)| n == name),
                    "duplicate pressure rule {name}"
                );
                policy
                    .definitions
                    .push((name.into(), Expr::compile(cell(row, 1))?));
            }
        }
        for r in data.get("Miners").into_iter().flatten() {
            let min = count_at(cell(r, 6))?;
            let max = count_at(cell(r, 7))?;
            ensure!(
                !min.zip(max).is_some_and(|(a, b)| a > b),
                "minimum exceeds maximum"
            );
            policy.rules.push(Rule {
                countries: cell(r, 0)
                    .split([',', '\n'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect(),
                unit: cell(r, 1).to_owned(),
                base: number_at(cell(r, 2))?.unwrap_or(0.),
                limit: optional(cell(r, 3))?,
                feedback: optional(cell(r, 4))?,
                target: Expr::compile(cell(r, 5))?,
                min,
                max,
            });
        }
        let needs = |expr: &Expr| needs_inventory(expr, &policy.definitions);
        policy.inventory = policy.definitions.iter().any(|(_, expr)| needs(expr))
            || policy.rules.iter().any(|r| needs(&r.target)
                || r.limit.as_ref().is_some_and(needs) || r.feedback.as_ref().is_some_and(needs));
        Ok(policy)
    }
    pub fn validate(&mut self, countries: &profiles::Countries) -> Result<()> {
        ensure!(
            !self.bands.is_empty()
                && self
                    .definitions
                    .iter()
                    .any(|(key, _)| key == "SurvivalPressure"),
            "missing survival pressure"
        );
        for (i, &(lo, hi, _)) in self.bands.iter().enumerate() {
            ensure!(
                self.bands[..i]
                    .iter()
                    .all(|&(a, b, _)| lo > b.unwrap_or(f64::INFINITY)
                        || a > hi.unwrap_or(f64::INFINITY)),
                "overlapping pressure bands"
            );
        }
        for r in &mut self.rules {
            r.countries.retain(|n| countries.names.contains_key(n));
        }
        Ok(())
    }
    pub fn miners<'a>(&'a self, nation: &'a str) -> impl Iterator<Item = &'a str> {
        self.rules
            .iter()
            .filter(move |r| r.countries.iter().any(|n| n == nation))
            .map(|r| r.unit.as_str())
    }
    fn pressure(&self, ctx: &Variables) -> Option<f64> {
        let dist = ctx.variable("InitialEnemyLandDistance")?.floor();
        let &(_, _, points) = self
            .bands
            .iter()
            .find(|&&(a, b, _)| a <= dist && b.is_none_or(|b| dist <= b))?;
        let mut pressure = Variables {
            facts: ctx.facts,
            inventory: ctx.inventory,
            extra: ctx.extra.clone(),
        };
        pressure.extra.insert("DistancePressure", points);
        for (name, expr) in &self.definitions {
            let n = expr.evaluate(&pressure)?;
            pressure.extra.insert(name, n);
        }
        pressure.variable("SurvivalPressure")
    }
    pub fn evaluate(&self, nation: &str, facts: &Facts, obs: &mut Observations) -> Option<f64> {
        self.evaluate_with(nation, facts, None, obs)
    }
    pub(super) fn evaluate_with(&self, nation: &str, facts: &Facts, inventory: Option<&dyn Inputs>, obs: &mut Observations) -> Option<f64> {
        let mut pressure = None;
        obs.limits.clear();
        obs.target = None;
        // A deliberately empty Miners page removes the orders, not the
        // shared survival-pressure input used by other tasks.
        if self.rules.is_empty() {
            return self.pressure(&Variables { facts, inventory, extra: HashMap::new() });
        }
        for rule in self
            .rules
            .iter()
            .filter(|r| r.countries.iter().any(|n| n == nation))
        {
            let mut inputs = Variables {
                facts,
                inventory,
                extra: HashMap::from([("BaseCount", rule.base)]),
            };
            if let Some(expr) = &rule.limit {
                let cap = expr.evaluate(&inputs).map(|x| x.floor().max(0.) as i64);
                obs.limits.insert(rule.unit.clone(), cap);
                if cap.is_none() {
                    continue;
                }
            }
            let Some(n) = self.pressure(&inputs) else {
                continue;
            };
            pressure = Some(n);
            inputs.extra.insert("SurvivalPressure", n);
            if let Some(expr) = &rule.feedback {
                let Some(val) = expr.evaluate(&inputs) else {
                    continue;
                };
                inputs.extra.insert("FieldFeedback", val);
            }
            let Some(raw) = rule.target.evaluate(&inputs) else {
                continue;
            };
            let mut result = raw.ceil().max(0.);
            if let Some(k) = rule.min {
                result = result.max(k);
            }
            if let Some(k) = rule.max {
                result = result.min(k);
            }
            let mut result = result as i64;
            if let Some(Some(k)) = obs.limits.get(&rule.unit) {
                result = result.min(*k);
            }
            obs.target = Some(result);
        }
        pressure
    }
}
struct Variables<'a> {
    facts: &'a Facts<'a>,
    inventory: Option<&'a dyn Inputs>,
    extra: HashMap<&'a str, f64>,
}
impl Inputs for Variables<'_> {
    fn variable(&self, name: &str) -> Option<f64> {
        self.extra
            .get(name)
            .copied()
            .or_else(|| self.facts.vars.get(name).copied())
    }
    fn read(&self, name: &str) -> Option<Value> {
        if let Some(&n) = self.extra.get(name) {
            return Some(Value::Number(n));
        }
        self.facts.vars.get(name).map(|&n| Value::fact(name, n))
    }
    fn invoke(&self, name: &str, args: &[Value]) -> Option<f64> {
        if let Some(input) = self.inventory {
            return input.invoke(name, args);
        }
        match name {
            "OwnCount" => Some(self.facts.count(args.first()?.text()?) as f64),
            "EnemyCount" => Some(self.facts.hostile(args.first()?.text()?) as f64),
            _ => None,
        }
    }
}
impl Observations {
    pub fn observe(&mut self, v: &View) {
        let session = (v.snap.s.economy_session_id, v.h.self_);
        if self.session != Some(session) || v.f < self.frame {
            *self = Self {
                session: Some(session),
                ..Default::default()
            };
        }
        self.frame = v.f;
        // The opening distance is defined by the spawn pair. A mobile
        // base changes current distances but never rewrites this history.
        if v.snap.duel.is_some() {
            self.starts.extend(v.snap.allies.starts.iter().map(|(&h, &p)| (h, p)));
        }
        for o in &v.snap.s.objects {
            if o.health <= 0 || o.in_limbo || self.starts.contains_key(&o.pointer_house) {
                continue;
            }
            if let Some(t) = v.w.types.get(&o.pointer_technotypeclass) {
                if v.w.mcv(&t.reg_id) || v.w.yard(&t.reg_id) {
                    self.starts.insert(o.pointer_house, point(o));
                }
            }
        }
    }
    pub fn anchor(&self, owner: u32) -> Option<Pos> {
        self.starts.get(&owner).copied()
    }
    fn distance(&self, v: &View, enemies: &HashSet<u32>) -> Option<f64> {
        let &start = self.starts.get(&v.h.self_)?;
        if enemies.is_empty() || v.w.nav.cells.is_empty() {
            return None;
        }
        let land = &v.w.ground.survey;
        let field = land.field(&v.w.nav, start, true);
        let mut nearest = f64::INFINITY;
        for h in enemies {
            nearest = nearest.min(land.at(&v.w.nav, &field, *self.starts.get(h)?, true));
        }
        Some(nearest)
    }
    pub fn update(&mut self, v: &mut View) {
        let mut enemies = HashSet::new();
        let mut friend = HashSet::new();
        for h in &v.snap.s.houses {
            if situation::economic_enemy(v.h, h) {
                enemies.insert(h.self_);
            } else if !h.defeated
                && !matches!(h.name.as_str(), "Neutral" | "Special")
                && !matches!(h.faction.as_str(), "Neutral" | "Special")
            {
                friend.insert(h.self_);
            }
        }
        let mut own = 0;
        let mut other = 0;
        for o in &v.snap.s.objects {
            if !matches!(o.object_type, 1 | 15) || o.health <= 0 || o.in_limbo || o.is_harvester {
                continue;
            }
            let Some(t) = v.w.types.get(&o.pointer_technotypeclass) else {
                continue;
            };
            let n = t.reg_id.as_str();
            if !matches!(queue(t), 2 | 3)
                || matches!(
                    n,
                    "SMIN" | "SMON" | "HARV" | "CMIN" | "SLAV" | "AMCV" | "SMCV" | "PCV"
                )
            {
                continue;
            }
            if v.w.flyers.contains(&t.pointer_self) {
                continue;
            }
            if friend.contains(&o.pointer_house) {
                own += t.cost;
            }
            if enemies.contains(&o.pointer_house) {
                other += t.cost;
            }
        }
        let d = self.distance(v, &enemies);
        let eaten = v.w.ore_ready.then(|| v.eaten());
        let x = &mut v.facts;
        x.vars.insert("OwnAndAlliedLandArmyValue", own as f64);
        x.vars.insert("EnemyLandArmyValue", other as f64);
        if let Some(d) = d {
            x.vars.insert("InitialEnemyLandDistance", d);
        } else {
            x.vars.remove("InitialEnemyLandDistance");
        }
        if let Some(z) = eaten {
            x.vars.insert("EatenFieldsValue", z as f64);
        } else {
            x.vars.remove("EatenFieldsValue");
        }
        if v.books.listener.mining.needs_inventory() {
            // choose_units supplies the current inventory after fighter
            // inputs are ready. Never expose a target from a previous turn.
            self.target = None;
            self.limits.clear();
            x.vars.remove("SurvivalPressure");
        } else if let Some(pressure) = v.books.listener.mining.evaluate(&v.h.faction, x, self) {
            x.vars.insert("SurvivalPressure", pressure);
        } else {
            x.vars.remove("SurvivalPressure");
        }
    }
}


// Older clients expose independent ownership for repair and mining. Keep the
// fallback policy independent of the shared ring. The paired game requires all
// native services and does not send these requests through its live writer.
pub(crate) mod legacy {
    use crate::bridge::NativeServices;
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    type Point=(i32,i32);
    type Distances=HashMap<Point,f64>;
    #[derive(Clone,Copy)]
    pub struct Request{
        pub actor:u32, pub house:i32, pub mission:i32, pub target:Option<u32>, pub position:Point,
    }
    pub trait Orders {
        fn distances(&mut self,from:Point)->Distances;
        fn nearest_ore(&mut self,from:Point)->Option<Point>;
        fn mission(&mut self,order:Request)->Result<bool,()>;
    }
    pub struct Vehicle {
        pub name:String, pub id:u32, pub actor:u32, pub position:Point, pub mission:i32,
        pub cargo:f64, pub parasite:bool, pub destination:Option<Point>,
    }
    impl Vehicle {
        fn miner(&self)->bool {self.name.contains("Miner")||self.name.contains("Harvester")}
        fn returning(&self)->bool {matches!(self.mission,7|12|16)}
        fn loaded(&self,gems:&HashSet<Point>)->bool {
            if self.cargo>=1950. {return true}
            if self.cargo<1000. {return false}
            let (x,y)=cell(self.position);
            !(-1..=1).any(|i|(-1..=1).any(|j|gems.contains(&(x+i,y+j))))
        }
    }
    pub struct Refinery {
        pub name:String, pub id:u32, pub actor:u32, pub position:Point,
    }
    impl Refinery {
        fn door(&self)->Point{(self.position.0+3*256,self.position.1+256)}
    }
    pub struct Turn<'a>{
        pub services:NativeServices, pub ready:bool, pub enabled:bool,
        pub geometry:bool, pub minerals:bool, pub player:bool, pub seat:i32,
        pub switches:Option<(bool,bool)>, pub unload:bool, pub frame:u32,
        pub vehicles:&'a [Vehicle], pub refineries:&'a [Refinery], pub ore:&'a [(i32,i32,i32)],
    }
    impl Turn<'_>{
        fn on(&self)->bool{
            let Some((ai,user))=self.switches else{return !self.player};
            if self.player{user}else{ai}
        }
        fn house(&self)->i32{if self.player{0}else{self.seat}}
    }
    struct Depot<'a>{
        r:&'a Refinery, costs:Distances, candidates:Vec<(f64,Point)>, best:f64, healthy:bool,
    }
    fn cell(p:Point)->Point{(p.0.div_euclid(256),p.1.div_euclid(256))}
    fn squared(a:Point,b:Point)->i64{
        let dx=a.0 as i64-b.0 as i64;let dy=a.1 as i64-b.1 as i64;
        dx*dx+dy*dy
    }
    fn within(a:Point,b:Point,r:i64)->bool{squared(a,b)<=(r*256).pow(2)}
    fn near_refinery(p:Point,q:Point,n:i32)->bool{
        (p.0-q.0).abs()<=n && (p.1-q.1).abs()<=n
    }
    fn fields<'a>(t:&Turn<'a>,io:&mut impl Orders)->Vec<Depot<'a>>{
        t.refineries.iter().filter(|r|r.name.contains("Refinery")).map(|r|{
            let costs=io.distances(r.position);
            let mut candidates=vec![];let mut amount=0i64;
            for &(x,y,value)in t.ore{
                if let Some(&cost)=costs.get(&cell((x,y))){
                    candidates.push((cost,(x,y)));
                    if cost<=14.{amount+=value as i64;}
                }
            }
            candidates.sort_by(|a,b|a.0.total_cmp(&b.0));
            let best=candidates.first().map_or(f64::INFINITY,|&(d,_)|d);
            Depot{r,costs,candidates,best,healthy:amount>=1000}
        }).collect()
    }
    fn good(dep:&[Depot],p:Point,healthy_only:bool)->bool{
        dep.iter().any(|d|d.best!=f64::INFINITY && (!healthy_only||d.healthy)
            && d.costs.get(&p).is_some_and(|&v|v<=d.best+10.))
    }
    #[derive(Default)]
    pub struct Miners{
        pub native:bool,
        pub cooldown:BTreeMap<u32,u32>,
        pub busy:BTreeMap<u32,u32>,
        // Retain click order for simultaneous retries.
        pub clicked:Vec<(u32,u32,u32,u32)>,
    }
    impl Miners {
        pub fn update(&mut self,t:&Turn,io:&mut impl Orders){
            if t.services.miners(){
                if !self.native{
                    self.cooldown.clear();
                    self.clicked.clear();
                    self.busy.clear();
                }
                self.native=true;
                return
            }
            self.native=false;
            if !t.enabled||!t.on()||!t.geometry||!t.minerals||!t.ready{return}
            let cars:Vec<_>=t.vehicles.iter().filter(|m|m.miner()).collect();
            if cars.is_empty(){return}
            let dep=fields(t,io);
            if dep.is_empty(){return}
            let ore:HashSet<_>=t.ore.iter().map(|&(x,y,_)|cell((x,y))).collect();
            let mut occupied=HashSet::new();
            let healthy=dep.iter().any(|d|d.healthy);
            if healthy{
                for m in &cars{
                    if m.parasite||m.cargo>=1000.||m.returning()
                        ||self.cooldown.get(&m.id).is_some_and(|&f|f>t.frame)
                        ||t.player&&m.mission!=10{continue}
                    let nearest=dep.iter().min_by_key(|d|squared(d.r.position,m.position)).unwrap();
                    let mut target=dep.iter().filter(|d|d.healthy).min_by_key(|d|squared(d.r.position,m.position)).unwrap();
                    if nearest.r.id!=target.r.id&&io.nearest_ore(m.position).is_some_and(|p|within(m.position,p,12)){
                        target=nearest;
                    }
                    let dst=m.destination.map(cell);
                    let fix=m.cargo>0. &&target.healthy &&dst.is_some_and(|p|dep.iter().any(|f|cell(f.r.door())==p));
                    if m.mission==10&&!fix{
                        if let Some(p)=dst{
                            if !ore.contains(&p){continue}
                            if good(&dep,p,healthy){occupied.insert(p);continue}
                        }
                        if let Some(p)=io.nearest_ore(m.position){
                            if within(m.position,p,3)&&good(&dep,cell(p),healthy){occupied.insert(cell(p));continue}
                        }
                    }
                    if target.candidates.is_empty(){continue}
                    let free=|p|!dep.iter().any(|f|near_refinery(cell(f.r.position),p,2));
                    let selected=target.candidates.iter().take_while(|(d,_)|*d<=target.best+10.)
                        .find(|&&(_,p)|free(cell(p))&&!occupied.contains(&cell(p)))
                        .or_else(||target.candidates.iter().find(|&&(_,p)|free(cell(p))));
                    let Some(&(cost,p))=selected else{continue};
                    if !fix&&dst.filter(|p|ore.contains(p)).and_then(|p|target.costs.get(&p))
                        .is_some_and(|&old|cost>=old-6.){continue}
                    occupied.insert(cell(p));
                    if !fix&&within(m.position,p,3){continue}
                    let order=Request{actor:m.actor,house:t.house(),mission:10,target:None,position:(p.0+128,p.1+128)};
                    if matches!(io.mission(order),Ok(true)){
                        self.cooldown.insert(m.id,t.frame.saturating_add(if fix{600}else{100}));
                    }
                }
            }
            if t.unload&&!t.player{self.coordinate(t,&cars,&dep,io);}
        }
        fn coordinate(&mut self,t:&Turn,cars:&[&Vehicle],dep:&[Depot],io:&mut impl Orders){
            let gems:HashSet<_>=t.ore.iter().filter(|p|p.2>300).map(|&(x,y,_)|cell((x,y))).collect();
            let at=|id|cars.iter().copied().find(|m|m.id==id);
            let mut retry=vec![];
            self.clicked.retain(|&(p,f,r,n)|{
                let car=at(p);
                let elapsed=t.frame.saturating_sub(f);
                if car.is_some_and(|m|m.cargo<500.){return false}
                if let Some(m)=car.filter(|m|m.mission==5 &&elapsed>250){
                    if n>=2{return false}
                    retry.push((m,r,n));return true
                }
                elapsed<=3000
            });
            for &(p,_,r,_)in &self.clicked{
                if retry.iter().any(|(m,_,_)|m.id==p){continue}
                if at(p).is_none_or(|m|m.mission!=5){self.busy.insert(r,t.frame);}
            }
            for m in cars.iter().filter(|m|m.returning()){
                for d in dep{
                    if near_refinery(cell(m.position),cell(d.r.position),4){
                        self.busy.insert(d.r.id,t.frame);
                    }
                }
            }
            let mut used:HashSet<_>=self.busy.iter().filter_map(|(&r,&f)|(t.frame.saturating_sub(f)<150).then_some(r)).collect();
            let click=|m:&Vehicle,r:&Refinery|Request{
                actor:m.actor,house:t.house(),mission:7,target:Some(r.actor),position:r.door()
            };
            for (m,r,n)in retry{
                if used.contains(&r){continue}
                let Some(dest)=dep.iter().find(|d|d.r.id==r)else{
                    self.clicked.retain(|x|x.0!=m.id);
                    continue
                };
                if io.mission(click(m,dest.r)).is_ok(){
                    *self.clicked.iter_mut().find(|x|x.0==m.id).unwrap()=(m.id,t.frame,r,n+1);
                    self.busy.insert(r,t.frame);
                }
            }
            for m in cars.iter().filter(|m|!m.parasite&&m.loaded(&gems)){
                if self.clicked.iter().any(|x|x.0==m.id)||m.returning()||t.player&&m.mission!=10{continue}
                let index=cell(m.position);
                let pick=dep.iter().filter(|d|!used.contains(&d.r.id))
                    .filter_map(|d|d.costs.get(&index).filter(|&&cost|cost<1e9).map(|&cost|(cost,d.r)))
                    .min_by(|a,b|a.0.total_cmp(&b.0));
                let Some((cost,r))=pick else{continue};
                if cost>999.{continue}
                if io.mission(click(m,r)).is_ok(){
                    self.clicked.push((m.id,t.frame,r.id,0));
                    used.insert(r.id);
                }
            }
        }
    }

    pub struct Building{
        pub ptr:u32, pub hp:f64, pub strength:i32, pub mission:i32, pub queued:Option<i32>, pub name:String,
    }
    pub struct RepairTurn<'a>{
        pub services:NativeServices, pub enabled:bool, pub ready:bool, pub money:Option<i32>,
        pub seat:Option<i32>, pub buildings:&'a [Building],
    }
    pub trait RepairOrders{
        fn reload(&mut self)->Result<(),()>;
        fn minimum(&self,name:&str)->Option<i32>;
        fn repair(&mut self,ptr:u32,seat:i32,control:bool)->bool;
    }
    #[derive(Default)]
    pub struct Repairs{
        pub on:BTreeSet<u32>,
        pub last:BTreeMap<u32,f64>,
    }
    impl Repairs{
        pub fn update(&mut self,t:&RepairTurn,io:Option<&mut impl RepairOrders>){
            if !t.enabled||!t.ready||t.services.repairs(){return}
            let (Some(cash),Some(io))=(t.money,io)else{return};
            let _=io.reload();
            let seat=t.seat.unwrap_or(0);
            if seat<=0{return}
            let mut choices=t.buildings.iter().filter(|b|b.mission!=19&&b.queued!=Some(19)&&b.strength>0&&b.hp>0.&&b.hp<1.)
                .filter_map(|b|io.minimum(&b.name).map(|floor|(b,floor))).collect::<Vec<_>>();
            choices.sort_by(|a,b|a.0.hp.total_cmp(&b.0.hp));
            let live:HashSet<_>=choices.iter().map(|(b,_)|b.ptr).collect();
            self.on.retain(|p|live.contains(p));
            self.last.retain(|p,_|live.contains(p));
            let mut sent=0;
            for (b,floor) in choices{
                if cash>=floor{
                    let damage=self.last.get(&b.ptr).is_none_or(|p|b.hp<*p-0.005);
                    if (!self.on.contains(&b.ptr)||damage)&&sent<6&&io.repair(b.ptr,seat,true){
                        self.on.insert(b.ptr);
                        sent+=1;
                    }
                }else if self.on.remove(&b.ptr){io.repair(b.ptr,seat,false);}
                self.last.insert(b.ptr,b.hp);
            }
        }
    }
}
