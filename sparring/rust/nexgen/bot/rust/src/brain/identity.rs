//! Keep game registration IDs intact for workbook lookups and orders. Infer
//! memberships separately from the preferred domestic production target.
use super::*;
const ROLES:[&str;11]=["Power","Barracks","Refinery","WarFactory","Radar","Tech","Miner","MCV","NavalYard","Yard","RepairBay"];
#[derive(Default)]
pub(super) struct Registry {
    by_role:[HashSet<String>;11],
    preferred:HashMap<String,[String;11]>,
    pub(super) mobile: BTreeMap<String,String>,
}
fn each(s:&str)->impl Iterator<Item=&str>{
    s.split(',').map(str::trim).filter(|n|!n.is_empty() && !n.eq_ignore_ascii_case("none")&&*n!="<none>")
}
fn has(s:&str,n:&str)->bool{each(s).any(|k|k.eq_ignore_ascii_case(n))}
impl Registry {
    pub(super) fn new(cfg:&Config,cat:&profiles::Catalog,types:&HashMap<u32,Type>,g:&PrerequisiteGroups)->Self{
        let mut out=Self::default();
        let r=&cfg.rules;
        let mut ids:[indexmap::IndexSet<String>;11]=Default::default();
        for (i,k) in ["BuildPower","BuildBarracks","BuildRefinery","BuildWeapons","BuildRadar","BuildTech","","","BuildNavalYard","BuildConst",""].iter().enumerate(){
            ids[i].extend(each(get(r,"AI",k)).map(str::to_owned));
        }
        for (i,k) in ["PrerequisitePower","PrerequisiteBarracks","PrerequisiteProc","PrerequisiteFactory","PrerequisiteRadar","PrerequisiteTech","HarvesterUnit","BaseUnit","","","RepairBay"].iter().enumerate(){
            ids[i].extend(each(get(r,"General",k)).map(str::to_owned));
        }
        // Stable order even if the live heap was received in a different order.
        let mut buildings=types.values().filter(|t|t.r#type==7&&!t.reg_id.is_empty()).collect::<Vec<_>>();
        buildings.sort_by_key(|t|(t.array_index,&t.reg_id));
        for (i,group) in [&g.power,&g.barracks,&g.proc,&g.factory,&g.radar,&g.tech].iter().enumerate(){
            ids[i].extend(buildings.iter().filter(|t|group.contains(&t.array_index)).map(|t|t.reg_id.clone()));
        }
        for (kind,n) in &cfg.type_order{
            let flag=|k|yes(get(r,n,k));
            if *kind==7{
                if flag("ConstructionYard"){ids[9].insert(n.clone());}
                if flag("Refinery")||each(get(r,n,"Enslaves")).next().is_some(){ids[2].insert(n.clone());}
                if get(r,n,"Factory").eq_ignore_ascii_case("UnitType")||flag("WeaponsFactory"){
                    ids[if flag("Naval"){8}else{3}].insert(n.clone());
                }
                if get(r,n,"Factory").eq_ignore_ascii_case("InfantryType"){ids[1].insert(n.clone());}
                if flag("UnitRepair")&&!flag("Naval"){ids[10].insert(n.clone());}
            }
            if *kind==40&&!get(r,n,"TechLevel").parse::<i32>().is_ok_and(|k|k<0)&&(flag("Harvester")||each(get(r,n,"Enslaves")).next().is_some()){
                ids[6].insert(n.clone());
            }
        }
        for n in cat.countries.names.keys().chain(cat.countries.sides.iter()){
            ids[0].extend(each(get(r,n,"AI.PowerPlants")).map(str::to_owned));
        }
        for (section,row) in &cat.roles{
            if section!="Roles"&&!section.starts_with("Roles."){continue}
            for (i,key) in ROLES.iter().enumerate(){
                if let Some(names)=row.get(*key){ids[i].extend(each(names).map(str::to_owned));}
            }
        }
        for (kind,n) in &cfg.type_order{
            if *kind!=40{continue}
            let target=get(r,n,"DeploysInto");
            if ids[9].contains(target){ids[7].insert(n.clone());}
            if ids[2].contains(target)&&(ids[6].contains(n)||has(get(r,"General","PrerequisiteProcAlternate"),n)||get(r,target,"UndeploysInto")==n){
                ids[6].insert(n.clone());
                out.mobile.insert(target.to_owned(),n.clone());
            }
        }
        for n in ids[9].clone(){ids[7].extend(each(get(r,&n,"UndeploysInto")).map(str::to_owned));}
        for n in ids[7].clone(){ids[9].extend(each(get(r,&n,"DeploysInto")).map(str::to_owned));}
        for n in ids[2].clone(){
            if let Some(m)=each(get(r,&n,"UndeploysInto")).next(){
                if get(r,m,"DeploysInto")==n||ids[6].contains(m){out.mobile.insert(n,m.to_owned());ids[6].insert(m.to_owned());}
            }
        }
        for i in 0..11{out.by_role[i].extend(ids[i].iter().cloned());}
        out.by_role[6].extend(out.mobile.keys().cloned());
        for (country,side) in &cat.countries.names{
            let side=side.as_deref().unwrap_or("");
            let side_index=cat.side_order.iter().position(|n|n==side);
            let local=format!("Roles.{country}");let shared=format!("Roles.{side}");
            let mut chosen:[String;11]=Default::default();
            for (i,key) in ROLES.iter().enumerate(){
                if let Some(id)=[&local,&shared].into_iter().find_map(|s|each(get(&cat.roles,s,key)).next()){
                    chosen[i]=id.to_owned();continue
                }
                let mut best=None;
                for id in &ids[i] {
                    let param=|k|get(r,id,k);
                    let required=param("RequiredHouses");
                    let allowed=|v:&str|has(v,country)||(!side.is_empty()&&has(v,side));
                    if allowed(param("ForbiddenHouses"))||(!required.is_empty()&&!allowed(required)){continue}
                    let owner=param("Owner");
                    if !owner.is_empty()&&!allowed(owner){continue}
                    if i!=9&&param("TechLevel").parse::<i32>().is_ok_and(|k|k<0){continue}
                    let ai=param("AIBasePlanningSide").parse::<usize>().ok();
                    let powers=get(r,country,"AI.PowerPlants");
                    let powers=if powers.is_empty(){get(r,side,"AI.PowerPlants")}else{powers};
                    let nominated=i==0&&has(powers,id);
                    if ai.is_some()&&side_index.is_some()&&ai!=side_index&&!nominated&&required.is_empty(){continue}
                    let score=(nominated,!required.is_empty(),ai.is_some()&&ai==side_index,!owner.is_empty(),r.contains_key(id));
                    if best.is_none_or(|old|score>old){best=Some(score);chosen[i]=id.clone();}
                }
            }
            out.preferred.insert(country.clone(),chosen);
        }
        out
    }
    pub(super) fn choice(&self,country:&str,idx:usize)->&str{
        self.preferred.get(country).map_or("",|row|row[idx].as_str())
    }
    pub(super) fn member(&self,role:usize,id:&str)->bool{self.by_role[role].contains(id)}
    pub(super) fn deployed(&self,id:&str)->Option<&str>{self.mobile.iter().find_map(|(building,m)|(m==id).then_some(building.as_str()))}
}
impl World {
    pub(super) fn mcv(&self,n:&str)->bool{self.ident.member(7,n)}
    pub(super) fn yard(&self,n:&str)->bool{self.ident.member(9,n)}
    pub(super) fn miner(&self,n:&str)->bool{self.ident.member(6,n)}
    pub(super) fn refn(&self,n:&str)->bool{self.ident.member(2,n)}
    pub(super) fn war(&self,n:&str)->bool{self.ident.member(3,n)}
    pub(super) fn depot(&self,n:&str)->bool{self.ident.member(10,n)}
    pub(super) fn psychic_country(&self,id:&str)->bool{
        self.catalog.roles.get("Control").and_then(|r|r.get("PsychicCountries")).map_or(id=="YuriCountry",|v|has(v,id))
    }
    pub(super) fn behavior<'a>(&'a self,n:&'a str)->&'a str{self.catalog.behavior(n)}
}
