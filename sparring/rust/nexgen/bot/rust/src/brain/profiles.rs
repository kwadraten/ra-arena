use super::*;
use anyhow::{ensure,Context};
use std::sync::{Arc,RwLock};
use prost::Message;

#[derive(Clone,Debug)]
pub(super) struct Settings{
    pub high:f64,pub screen:f64,pub splash:f64,pub max_frames:i32,pub close:f64,pub strong:f64,
    pub hold:i32,pub crush:f64,pub controls:i32,pub weight:f64,
}
fn num(value:&str,d:f64)->f64{
    if value.is_empty(){return d}
    crate::config::config_float(value).unwrap_or(d)
}
#[test]
fn model_numeric_settings_use_finite_decimal_syntax(){
    for (s,expected) in [("1_00",100.),(" .1_25 ",0.125),("1e-0_1",0.1),("２_５",25.),("-0_0",-0.)]{
        assert_eq!(num(s,77.).to_bits(),f64::to_bits(expected),"{s}");
    }
    for s in ["","_1","1__0","1_","1._2","1_e2","1e_1","1e-_1","NaN","-inf","1e999","1 2"]{
        assert_eq!(num(s,77.),77.,"{s}");
    }
}
fn enabled(s:&str)->bool{matches!(s.trim().to_ascii_lowercase().as_str(),"yes"|"1"|"true")}
fn negative(s:&str)->bool{matches!(s.to_ascii_lowercase().as_str(),"no"|"false"|"0")}
impl Settings{
    fn read(ini:&Ini)->Result<Self>{
        let value=|key:&str,d:f64,lo:f64,hi:f64|->Result<f64>{
            let mut raw=get(ini,"Estimate",key);
            if key=="MastermindControlLimit"&&!ini.get("Estimate").is_some_and(|r|r.contains_key(key)){raw=get(ini,"Estimate","MastermindSafeCapacity");}
            let v=num(raw,d);
            ensure!((lo..=hi).contains(&v),"CombatEstimate.ini参数超界:{key}");
            Ok(v)
        };
        let settings=Self{
            high:value("HighGroundBonus",0.10,0.,0.5)?,screen:value("ScreenWeight",1.5,0.05,20.)?,
            splash:value("SplashFraction",0.35,0.,1.)?,max_frames:value("MaxFrames",9000.,60.,18000.)? as i32,
            close:value("CloseMargin",0.12,0.,0.4)?,strong:value("StrongMargin",0.30,0.2,1.)?,
            hold:value("MagnetronHoldFrames",60.,1.,600.)? as i32,crush:value("MagnetronCrushChance",0.40,0.,1.)?,
            controls:value("MastermindControlLimit",6.,0.,10.)? as i32,weight:value("MastermindTargetWeight",1.5,1.,5.)?,
        };
        ensure!(settings.strong>settings.close,"StrongMargin必须大于CloseMargin");
        Ok(settings)
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(super) enum Effect{Direct,Magnetic,Control,Parasite,Temporal}
#[derive(Clone,Debug,PartialEq)]
pub(super) struct Arm{
    pub integer_rof:bool,pub integer_splash:bool,pub name:String,pub damage:f64,pub rof:f64,pub burst:i32,pub verses:Arc<[f64]>,pub access:Arc<[u8]>,pub fuse:i32,
    pub aa:bool,pub ag:bool,pub cliffs:bool,pub splash:f64,pub kind:Effect,pub slot:usize,pub range:f64,
}
#[derive(Clone,Debug,PartialEq)]
pub(super) struct Profile{
    pub behavior:String,pub reg:String,pub armor:i32,pub weapons:Vec<Arm>,pub receive:f64,pub firepower:f64,pub protection:f64,
    pub infantry:bool,pub organic:bool,pub naval:i32,pub land:i32,pub immune:bool,pub parasiteable:bool,pub underwater:bool,
}
impl Profile{
    pub fn reach(&self)->f64{self.weapons.iter().map(|w|w.range).fold(0.,f64::max)}
}
#[derive(PartialEq,Eq,Hash)]
struct Shape{
    ty:u32,armor:i32,class:i32,rank:u8,weapon:i32,fp:u64,shield:u64,deployed:bool,
    live:bool,immune:Option<bool>,garrison:Vec<u8>,tactical:bool,
}
impl Arm{
    pub(super) fn permits(&self,armor:i32,action:u8)->bool{
        self.access.get(armor as usize).is_some_and(|m|m&action!=0)
    }
    pub(super) fn engages(&self,armor:i32,actor:&Object,target:&Object)->bool{
        let mode=if actor.target_object!=0&&actor.target_object==target.pointer_self{armor::FIRE}
            else if target.target_object!=0&&target.target_object==actor.pointer_self{armor::RETURN}
            else if actor.object_type==6||actor.opportunity_fire{armor::ACQUIRE}
            else{armor::FIRE};
        self.effective(armor,mode)
    }
    pub(super) fn effective(&self,armor:i32,action:u8)->bool{
        self.permits(armor,action)&&self.verses.get(armor as usize).is_some_and(|x|*x>0.)
    }
}
pub(super) struct Catalog{
    pub(super) side_order:Vec<String>,pub(super) roles:Ini,pub(super) has_versus:bool,
    pub armor:Arc<armor::Registry>,
    registered:HashSet<String>,sections:Ini,overrides:Ini,pub settings:Settings,pub countries:Countries,
    cache:RwLock<HashMap<Shape,Option<Arc<Profile>>>>,
}
fn table(path:&Path)->Result<Vec<(String,BTreeMap<String,String>)>>{
    let bytes=std::fs::read(path)?;
    let decode=if bytes.starts_with(&[255,254]){encoding_rs::UTF_16LE}
        else if bytes.starts_with(&[254,255]){encoding_rs::UTF_16BE}
        else if std::str::from_utf8(&bytes).is_ok(){encoding_rs::UTF_8}else{encoding_rs::GBK};
    let content=decode.decode(&bytes).0;
    let mut names=HashMap::<String,usize>::new();
    let mut rows=Vec::new();let mut slot=None;
    for line in content.trim_start_matches('\u{feff}').split(['\r','\n']){
        let line=line.trim();
        if line.is_empty()||line.starts_with(';'){continue}
        if let Some((name,_))=line.strip_prefix('[').and_then(|s|s.split_once(']')){
            let name=name.trim().to_owned();
            slot=Some(*names.entry(name.clone()).or_insert_with(||{rows.push((name,BTreeMap::new()));rows.len()-1}));
        }else if let (Some(i),Some((k,v)))=(slot,line.split_once('=')){
            if !k.trim().is_empty(){rows[i].1.insert(k.trim().to_owned(),v.split(';').next().unwrap_or("").trim().to_owned());}
        }
    }
    Ok(rows)
}
pub(super) fn compensated(values:impl Iterator<Item=f64>)->f64{
    let (mut sum,mut low)=(0.0f64,0.0f64);
    for x in values{
        let next=sum+x;
        low+=if sum.abs()>=x.abs(){(sum-next)+x}else{(x-next)+sum};
        sum=next;
    }
    sum+low
}
pub(super) use crate::config::rules_layer::Countries;
impl Catalog{
    pub(super) fn load(game:&Path)->Result<Self>{Self::read_layers(game,true)}
    pub(super) fn base(game:&Path)->Result<Self>{Self::read_layers(game,false)}
    #[cfg(test)]
    pub(super) fn estimate_fixture(game:&Path,diffs:Vec<(String,String,String)>,limit:i32)->Self{
        let mut c=Self::base(game).unwrap();
        for (name,key,value)in diffs{
            let id=if c.sections.contains_key(&name){name}else{name.to_ascii_uppercase()};
            c.sections.entry(id).or_default().insert(key,value);
        }
        c.settings.max_frames=limit;
        c
    }
    fn read_layers(game:&Path,include:bool)->Result<Self>{
        Self::with_book(game,include,&rules_layer::Book::load(game)?)
    }
    pub(super) fn with_book(game:&Path,include:bool,book:&rules_layer::Book)->Result<Self>{
        let file=game.join("CombatEstimate.ini");
        let overrides=if include&&file.exists(){table(&file)?.into_iter().collect()}else{Ini::new()};
        let settings=Settings::read(&overrides)?;
        let armor=Arc::new(armor::Registry::new(&book.armor_names,&book.rows)?);
        let registered=book.rows.keys().map(|s|s.to_ascii_uppercase()).collect();
        let mut sections=book.rows.clone();
        for k in &book.order{sections.entry(k.to_ascii_uppercase()).or_insert_with(||book.rows[k].clone());}
        let path=game.join("UnitRoles.ini");
        let roles=if path.is_file(){ini(&path)?}else{Ini::new()};
        let has_versus=book.rows.values().any(|r|r.keys().any(|k|k.get(..7).is_some_and(|v|v.eq_ignore_ascii_case("Versus."))));
        Ok(Self{side_order:book.side_order.clone(),roles,has_versus,armor,registered,sections,settings,overrides,countries:Countries::layer(&book.nations),cache:Default::default()})
    }
    // Golden replays recorded before missile, bomb and case-sensitive
    // warhead support. Recreate their input weapons, keep every old output
    // assertion intact. Current rules have independent end-to-end probes.
    #[cfg(test)]
    pub(in crate::brain) fn historical_inputs(&mut self){
        self.forget();
        for tag in ["V3Warhead","V3EliteWarhead"]{self.sections.get_mut("CombatDamage").unwrap().remove(tag);}
        self.sections.get_mut("IvanBomb").unwrap().remove("IvanBomb");
        self.sections.insert("VIRUS".into(),self.sections["Virus"].clone());
    }
    pub(super) fn behavior<'a>(&'a self,id:&'a str)->&'a str{
        self.roles.get("Aliases").and_then(|row|row.get(id)).filter(|s|!s.is_empty()).map_or(id,String::as_str)
    }
    pub(super) fn section(&self,n:&str)->Option<&BTreeMap<String,String>>{
        self.sections.get(n).or_else(||self.sections.get(&n.to_ascii_uppercase()))
    }
    pub(super) fn get(&self,n:&str,k:&str)->&str{self.section(n).and_then(|r|r.get(k)).map(String::as_str).unwrap_or("")}
    pub(super) fn n(&self,n:&str,k:&str,d:f64)->f64{num(self.get(n,k),d)}
    pub(super) fn yes(&self,n:&str,k:&str)->bool{enabled(self.get(n,k))}
    fn weapon(&self,name:&str)->Result<Option<Arm>>{
        let Some(row)=self.section(name)else{return Ok(None)};
        if row.is_empty()||name.eq_ignore_ascii_case("none")||self.yes(name,"NeverUse"){return Ok(None)}
        let wh=self.get(name,"Warhead");let proj=self.get(name,"Projectile");
        ensure!(self.section(wh).is_some()&&self.section(proj).is_some(),"missing warhead/projectile {name}");
        if self.yes(wh,"BombDisarm"){return Ok(None)}
        let bomb=self.yes(wh,"IvanBomb");
        let wh=if bomb {self.get("CombatDamage","IvanWarhead")}else{wh};
        let (armor,access)=self.armor.resolve(self.section(wh).context("missing damage warhead")?)?;
        let fuse=if bomb{self.n("CombatDamage","IvanTimedDelay",450.).max(1.)as i32}else{0};
        let kind=if self.yes(wh,"IsLocomotor"){Effect::Magnetic}else if self.yes(wh,"MindControl"){Effect::Control}
            else if self.yes(wh,"Parasite"){Effect::Parasite}else if self.yes(wh,"Temporal"){Effect::Temporal}else{Effect::Direct};
        let damage=if bomb{self.n("CombatDamage","IvanDamage",0.)}else{self.n(name,"Damage",0.)};
        if damage<=0.&&kind==Effect::Direct{return Ok(None)}
        Ok(Some(Arm{integer_rof:false,integer_splash:false,name:name.into(),damage,rof:self.n(name,"ROF",60.).max(1.),burst:(self.n(name,"Burst",1.)as i32).clamp(1,100),
            verses:armor.into(),access:access.into(),fuse,aa:self.yes(proj,"AA"),ag:!negative(self.get(proj,"AG")),cliffs:self.yes(proj,"SubjectToCliffs")&&self.n(proj,"ROT",0.)==0.,
            splash:if self.n(wh,"CellSpread",0.)>=0.5{self.settings.splash}else{0.},kind,slot:0,range:self.n(name,"Range",0.)}))
    }

fn slot<'a>(&'a self,n:&str,k:&str,elite:bool)->&'a str{
        if elite{
            if let Some(v)=self.section(n).and_then(|s|s.get(&format!("Elite{k}"))){return v}
        }
        self.get(n,k)
    }
    fn missile(&self,name:&str,slot:usize,wh:&str,damage:f64,custom:bool)->Result<Arm>{
        let (values,access)=self.armor.resolve(self.section(wh).context("missing missile warhead")?)?;
        Ok(Arm{integer_rof:false,integer_splash:!custom,name:name.into(),damage,rof:self.n(name,"ROF",60.).max(1.),
            burst:1,verses:values.into(),access:access.into(),fuse:0,aa:false,ag:true,cliffs:false,
            splash:if custom&&self.n(wh,"CellSpread",0.)>=0.5{self.settings.splash}else{0.},kind:Effect::Direct,slot,range:self.n(name,"Range",0.)})
    }
    fn launcher(&self,reg:&str,name:&str,slot:usize,elite:bool)->Result<Option<Arm>>{
        let spawned=self.get(reg,"Spawns");
        let custom=self.yes(spawned,"Missile.Custom");
        let mut child=if custom{None}else{self.weapon(self.slot(spawned,"Primary",elite))?};
        if custom {
            // Elite missiles do not fall back to Missile.Weapon.
            let prefix=if elite{"Missile.Elite"}else{"Missile."};
            let weapon=self.get(spawned,&format!("{prefix}Weapon"));
            if !weapon.is_empty()&&!weapon.eq_ignore_ascii_case("none"){child=self.weapon(weapon)?;}
            if child.is_none(){
                let wh=self.get(spawned,&format!("{prefix}Warhead"));
                let damage=self.n(spawned,&format!("{prefix}Damage"),0.);
                child=Some(self.missile(name,slot,wh,damage,true)?);
            }
        }else if child.is_none()&&self.yes(spawned,"MissileSpawn"){
            if let Some(k)=["V3Rocket","DMisl","CMisl"].into_iter().find(|key|self.get("General",&format!("{key}Type")).eq_ignore_ascii_case(spawned)){
                let rank=if elite{"Elite"}else{""};
                let head=if k=="V3Rocket"{"V3"}else{k};
                let wh=self.get("CombatDamage",&format!("{head}{rank}Warhead"));
                let damage=self.n("General",&format!("{k}{rank}Damage"),0.);
                child=Some(self.missile(name,slot,wh,damage,false)?);
            }
        }
        let Some(mut w)=child else{return Ok(None)};
        w.rof=w.rof.max(self.n(name,"ROF",0.)).max(self.n(reg,"SpawnReloadRate",0.));
        let mut count=(self.n(reg,"SpawnsNumber",1.) as i32).max(1);
        if self.behavior(spawned)=="ASW"&&self.behavior(&w.name)=="ASWBomb"{count=count.saturating_mul(5)}
        else{w.rof=w.rof.max(self.n(reg,"SpawnRegenRate",0.));}
        w.burst=w.burst.saturating_mul(count).min(100);
        w.name=name.into();w.range=self.n(name,"Range",0.);
        if self.behavior(reg)=="DEST"&&slot==1&&self.behavior(spawned)=="ASW"{
            let sonar=self.n(reg,"SensorsSight",8.).max(0.);
            w.range=if w.range<0.{sonar}else{sonar.min(w.range)};
        }
        Ok(Some(w))
    }
    fn bonuses(&self,reg:&str,rank:u8)->(f64,f64,f64){
        if rank==0{return (1.,1.,1.)}
        let a=self.get(reg,if rank==2{"EliteAbilities"}else{"VeteranAbilities"});
        let bonus=|ability:&str,key:&str,d:f64|if a.split(',').any(|s|s.trim().eq_ignore_ascii_case(ability)){self.n("General",key,d)}else{1.};
        (bonus("FIREPOWER","VeteranCombat",1.1),bonus("STRONGER","VeteranArmor",1.5),bonus("ROF","VeteranROF",0.6))
    }
    fn modifier(&self,n:&str,k:&str,d:f64)->f64{num(get(&self.overrides,&format!("Unit:{n}"),k),d)}
    fn garrison(&self,reg:&str,o:&Object)->Result<Option<Vec<Arm>>>{
        let known=o.garrison_telemetry_version>0;
        let (count,reach,damage,rof)=if known{
            if !o.garrison_can_fire{return Ok(None)}
            (o.garrison_occupants.len(),o.garrison_range_leptons as f64/256.,o.garrison_damage_multiplier,o.garrison_rof_multiplier)
        }else{
            if !self.yes(reg,"CanOccupyFire"){return Ok(None)}
            (self.n(reg,"MaxNumberOccupants",5.)as usize,self.n("General","OccupyWeaponRange",5.)+1.,
             self.n("General","OccupyDamageMultiplier",1.2),self.n("General","OccupyROFMultiplier",1.2))
        };
        if count==0{return Ok(None)}
        let mut groups:Vec<Vec<(Arm,f64)>>=vec![];let mut times=vec![];
        for i in 0..count{
            let(unit,name,rank,fp)=if known{
                let u=&o.garrison_occupants[i];(u.reg_id.as_str(),u.weapon_id.as_str(),rank(u.veterancy),u.firepower_multiplier.max(0.01))
            }else{("E2",self.get("E2","OccupyWeapon"),0,1.)};
            let Some(w)=self.weapon(name)?else{continue};
            let(fire,_,rate)=self.bonuses(unit,rank);
            let factor=fp*fire*self.modifier(unit,"Firepower",1.).max(0.01);
            times.push((w.rof*rate).max(1.));
            let key=|a:&Arm|(a.aa,a.ag,a.cliffs,a.splash,a.kind);
            if let Some(group)=groups.iter_mut().find(|g|key(&g[0].0)==key(&w)){group.push((w,factor));}
            else{groups.push(vec![(w,factor)])}
        }
        if times.is_empty(){return Ok(None)}
        let interval=(compensated(times.iter().copied())/times.len() as f64/count as f64/rof.max(0.01)).trunc().max(1.);
        Ok(Some(groups.into_iter().map(|group|{
            let values=(0..self.armor.len()).map(|i|compensated(group.iter().map(|(w,fp)|w.damage*w.burst as f64*w.verses[i]*fp*damage))/count as f64).collect::<Vec<_>>();
            let flags=(0..self.armor.len()).map(|i|group.iter().fold(0,|m,(w,_)|m|w.access[i])).collect::<Vec<_>>();
            let name=format!("garrison:{}",group.iter().map(|(w,_)|w.name.as_str()).collect::<Vec<_>>().join(","));
            Arm{integer_rof:true,name,damage:1.,rof:interval,burst:1,verses:values.into(),access:flags.into(),range:reach,..group[0].0.clone()}
        }).collect()))
    }
    pub(super) fn origin(&self,o:&Object,n:&str)->Pos{
        let(x,y)=ground::raw(o);
        if o.object_type==6&&self.yes(n,"CanBeOccupied"){
            if let Some(p)=o.garrison_fire_coordinates{return(p.x,p.y)}
            let shape=self.get(n,"Foundation").to_ascii_lowercase();
            if let Some((a,b))=shape.split_once('x'){
                if !b.contains('x'){return(x+((num(a,1.)-1.)*128.)as i32,y+((num(b,1.)-1.)*128.)as i32)}
            }else if n=="NABNKR"&&shape.is_empty(){return(x+128,y+128)}
        }
        (x,y)
    }

fn construct(&self,shape:&Shape,o:&Object,reg:&str)->Result<Profile>{
        let armor=self.armor.slot(shape.armor,self.get(reg,"Armor")).context("unknown armor")?;
        ensure!(self.registered.contains(&reg.to_ascii_uppercase()),"unsupported unit {reg}/{armor}");
        let rank=shape.rank;let elite=rank==2;
        let (fp,prot,rof)=self.bonuses(reg,rank);
        let mut names=vec![];
        let stages=self.n(reg,"WeaponCount",0.)as i32;
        if stages!=0{
            let i=shape.weapon.saturating_add(1).min(stages).max(1);
            let mut push=|index|names.push(self.slot(reg,&format!("Weapon{index}"),elite));
            if self.yes(reg,"IsGattling"){
                let base=(i-1)/2*2+1;push(base);push((base+1).min(stages));
            }else{push(i);}
        }else{
            let deploy=self.yes(reg,"Deployer");
            if !deploy||!shape.deployed{names.push(self.slot(reg,"Primary",elite));}
            if !deploy||shape.deployed{names.push(self.slot(reg,"Secondary",elite));}
        }
        let mut weapons=vec![];
        for (slot,name) in names.into_iter().enumerate(){
            let mut candidate=self.weapon(name);
            if self.yes(name,"Spawner"){
                match self.launcher(reg,name,slot,elite){
                    Ok(Some(w))=>candidate=Ok(Some(w)),Ok(None)=>{},Err(e)=>candidate=Err(e),
                }
            }
            let Some(mut w)=(if shape.tactical{candidate.unwrap_or_default()}else{candidate?})else{continue};
            if matches!(reg,"DOG"|"ADOG"){w.kind=Effect::Direct}
            w.rof=(w.rof*rof).max(1.);w.slot=slot;
            weapons.push(w)
        }
        if shape.class==6&&self.yes(reg,"CanBeOccupied"){
            if let Some(g)=self.garrison(reg,o)?{weapons=g;}
        }
        if shape.tactical&&self.yes(reg,"IsSimpleDeployer"){
            let slot=if shape.deployed{"Secondary"}else{"Primary"};
            weapons.retain(|w|w.name==self.slot(reg,slot,false)||w.name==self.slot(reg,slot,true))
        }
        let receive=self.modifier(reg,"ReceiveFire",if matches!(reg,"DOG"|"ADOG"){self.settings.screen}else{1.}).max(0.05);
        let infantry=shape.class==15;
        Ok(Profile{
            behavior:self.behavior(reg).to_owned(),reg:reg.into(),armor,weapons,receive,firepower:f64::from_bits(shape.fp)*fp*self.modifier(reg,"Firepower",1.).max(0.01),
            protection:f64::from_bits(shape.shield)*prot,infantry,organic:infantry||self.yes(reg,"Organic"),
            naval:self.n(reg,"NavalTargeting",0.)as i32,land:self.n(reg,"LandTargeting",0.)as i32,
            immune:shape.immune.unwrap_or_else(||self.yes(reg,"ImmuneToPsionics")),parasiteable:!negative(self.get(reg,"Parasiteable")),
            underwater:self.yes(reg,"Underwater"),
        })
    }
    pub(super) fn profile(&self,t:&Type,o:&Object,tactical:bool,slot:Option<i32>)->Option<Arc<Profile>>{
        let live=o.combat_telemetry_version>0;
        let mut garrison=vec![];
        if o.object_type==6&&o.garrison_telemetry_version>0{
            garrison.push(1);garrison.push(o.garrison_can_fire as u8);
            garrison.extend(o.garrison_range_leptons.to_le_bytes());
            garrison.extend(o.garrison_damage_multiplier.to_le_bytes());
            garrison.extend(o.garrison_rof_multiplier.to_le_bytes());
            for a in &o.garrison_occupants{a.encode_length_delimited(&mut garrison).unwrap();}
        }
        let scalar=|x:f64|if live&&x.is_finite(){x.max(0.01)}else{1.};
        let shape=Shape{ty:t.pointer_self,armor:t.armor_type,class:o.object_type,rank:if live{rank(o.veterancy)}else{0},
            weapon:slot.unwrap_or(if live{o.current_weapon_number}else{0}),fp:scalar(o.firepower_multiplier).to_bits(),
            shield:scalar(o.armor_multiplier).to_bits(),deployed:o.deployed,live,
            immune:(tactical&&o.maneuver_telemetry_version>0).then_some(o.immune_psionics),garrison,tactical};
        if let Some(value)=self.cache.read().unwrap().get(&shape){return value.clone()}
        let registered=t.reg_id.trim();
        let key=registered.to_string();
        let value=self.construct(&shape,o,&key).ok().map(Arc::new);
        self.cache.write().unwrap().insert(shape,value.clone());value
    }
    // A slow report can still populate its old cache after a type pointer
    // has acquired a new meaning. Give the new bindings a separate cache.
    pub(super) fn for_new_types(self:&Arc<Self>)->Arc<Self>{
        if Arc::strong_count(self)==1{self.forget();return self.clone()}
        Arc::new(Self{
            armor:self.armor.clone(),registered:self.registered.clone(),sections:self.sections.clone(),
            overrides:self.overrides.clone(),settings:self.settings.clone(),
            side_order:self.side_order.clone(),roles:self.roles.clone(),has_versus:self.has_versus,countries:self.countries.clone(),cache:Default::default()
        })
    }
    pub(super) fn forget(&self){self.cache.write().unwrap().clear()}
}
fn rank(x:f32)->u8{if !x.is_finite(){0}else if x>=2.{2}else if x>=1.{1}else{0}}
impl World{
    pub(super) fn profile(&self,o:&Object)->Option<Arc<Profile>>{
        self.catalog.profile(self.types.get(&o.pointer_technotypeclass)?,o,true,None)
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;
    use serde_json::{Value,json};
    fn as_data(p:&Profile)->Value{
        let weapons=p.weapons.iter().map(|w|{
            let kind=match w.kind{Effect::Direct=>"direct",Effect::Control=>"control",Effect::Magnetic=>"magnetic",Effect::Temporal=>"temporal",Effect::Parasite=>"parasite"};
            json!([w.name,w.damage,w.rof,w.burst,w.verses.as_ref(),w.aa,w.ag,w.cliffs,w.splash,kind,w.slot,w.range.max(0.),w.range<0.])
        }).collect::<Vec<_>>();
        json!([p.reg,p.armor,p.receive,p.firepower,p.protection,p.infantry,p.organic,p.naval,p.land,p.immune,p.parasiteable,p.underwater,weapons])
    }
    fn mismatch(a:&Value,b:&Value)->Option<String>{
        if a==b{return None}
        match(a,b){
            (Value::Array(left),Value::Array(right)) if left.len()==right.len()=>left.iter().zip(right).enumerate().find_map(|(i,(u,v))|mismatch(u,v).map(|m|format!("[{i}]{m}"))),
            (Value::Number(x),Value::Number(y)) if x.as_f64()==y.as_f64()=>None,
            _=>Some(format!(" expected {a} actual {b}")),
        }
    }
    #[test]
    fn profiles_from_runtime_binding(){
        let path=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
        let current=Catalog::load(&path).unwrap();
        let mut catalog=Catalog::load(&path).unwrap();
        catalog.historical_inputs();
        catalog.registered.remove("DEATHDUMMY");
        let expected:Vec<Value>=serde_json::from_reader(GzDecoder::new(&include_bytes!("profile_cases.json.gz")[..])).unwrap();
        let mut bytes=vec![];GzDecoder::new(&include_bytes!("profile_cases.pb.gz")[..]).read_to_end(&mut bytes).unwrap();
        let s=GameState::decode(&*bytes).unwrap();
        assert_eq!(s.objects.len(),2384);assert_eq!(expected.len(),s.objects.len());
        let index:HashMap<_,_>=s.object_types.iter().map(|t|(t.pointer_self,t)).collect();assert_eq!(index.len(),569);
        let mut errors=BTreeMap::new();
        for (row,o)in expected.into_iter().zip(&s.objects){
            let t=index[&o.pointer_technotypeclass];
            assert_eq!(row[0],t.reg_id);assert_eq!(row[2],json!(catalog.origin(o,&t.reg_id)),"{} {}",row[0],row[1]);
            let actual=catalog.profile(t,o,true,None).as_deref().map(as_data).unwrap_or(Value::Null);
            let new=current.profile(t,o,true,None);
            match t.reg_id.as_str(){
                "V3"|"IVAN"|"CIVAN"|"VIRUS"=>{
                    let arm=&new.as_ref().unwrap().weapons[0];
                    match t.reg_id.as_str(){
                        "V3"=>assert!(matches!(arm.damage,200.|400.)),
                        "VIRUS"=>assert!(arm.damage>0.&&arm.name.starts_with("Virusgun")),
                        _=>assert_eq!((arm.damage,arm.fuse),(450.,450)),
                    }
                }
                "DeathDummy"=>assert!(new.as_ref().unwrap().weapons.is_empty()),
                _=>assert_eq!(new.as_deref().map(as_data).unwrap_or(Value::Null),actual),
            }
            if let Some(err)=mismatch(&row[3],&actual){errors.entry(t.reg_id.clone()).or_insert((row[1].clone(),err));}
        }
        for (unit,(variant,err))in errors.iter().take(15){println!("{unit} {variant} {}",err.chars().take(185).collect::<String>());}
        assert!(errors.is_empty(),"{} types differ",errors.len());
    }
}

#[cfg(test)]
impl World{
    pub(in crate::brain) fn historical_inputs(&mut self){
        std::sync::Arc::get_mut(&mut self.catalog).unwrap().historical_inputs();
    }
}
