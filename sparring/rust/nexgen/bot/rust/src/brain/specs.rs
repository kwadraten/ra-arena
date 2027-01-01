use super::*;
use super::ground::Foundation;

struct Entry{
    heap:i32,name:String,reg:String,meta:Foundation,
}
#[derive(Default)]
struct Catalog{
    pid:u32,entries:HashMap<u32,Entry>,
}
impl Catalog{
    fn decode(bytes:&[u8])->Option<Self>{
        let mut rows=std::str::from_utf8(bytes).ok()?.lines();
        let header:Vec<_>=rows.next()?.trim().split('\t').collect();
        if header.len()!=4||header[0]!="NX_BUILDING_SPECS"||header[1]!="1"{return None}
        let pid=header[2].parse::<u32>().ok()?;
        header[3].parse::<u32>().ok()?;
        if pid==0{return None}
        let mut entries=HashMap::new();
        for line in rows.filter(|r|!r.trim().is_empty()){
            let a:Vec<_>=line.split('\t').collect();
            if a.len()!=16||a[0]!="B"||a[12].is_empty()||a[13].is_empty(){return None}
            let ptr=a[1].parse::<u32>().ok()?;
            let heap=a[2].parse::<i32>().ok()?;
            if ptr==0||heap<0||entries.contains_key(&ptr){return None}
            let meta=Foundation::parse(&a)?;
            entries.insert(ptr,Entry{heap,name:a[13].into(),reg:a[12].into(),meta});
        }
        (!entries.is_empty()).then_some(Self{pid,entries})
    }
    fn metadata<'a>(&'a self,types:&HashMap<u32,Type>,pid:u32,name:&str,query:Option<&Type>)->Option<(u32,&'a Entry)>{
        if pid!=0 && self.pid!=pid{return None}
        let valid=|ptr:u32,item:&'a Entry|{
            let matches=|t:&Type|t.pointer_self==ptr&&t.r#type==7&&t.array_index==item.heap&&t.name==item.name;
            item.name==name && types.get(&ptr).is_some_and(matches) && query.is_none_or(matches)
        };
        if let Some(t)=query{
            let ptr=t.pointer_self;
            let entry=self.entries.get(&ptr)?;
            return valid(ptr,entry).then_some((ptr,entry))
        }
        // A display name is a usable key only among unambiguous live types.
        let mut found=self.entries.iter().filter_map(|(&ptr,e)|valid(ptr,e).then_some((ptr,e)));
        let first=found.next()?;
        found.next().is_none().then_some(first)
    }
    fn live(&self,types:&HashMap<u32,Type>,pid:u32)->HashMap<u32,Foundation>{
        if pid!=0&&self.pid!=pid{return HashMap::new()}
        types.iter().filter_map(|(&ptr,t)|{
            if t.r#type!=7||ptr!=t.pointer_self{return None}
            let (_,entry)=self.metadata(types,pid,&t.name,Some(t))?;
            Some((ptr,entry.meta.clone()))
        }).collect()
    }
}
#[derive(Default)]
pub(super) struct Source{
    bytes:Vec<u8>,catalog:Catalog,expected:u32,applied:u32,
}
impl Source{
    fn refresh(&mut self,data:Vec<u8>,pid:u32,types:&HashMap<u32,Type>,rebind:bool)->Option<HashMap<u32,Foundation>>{
        if pid!=0{self.expected=pid}
        let changed=data!=self.bytes;
        if changed{
            self.catalog=Catalog::decode(&data).unwrap_or_default();
            self.bytes=data;
        }else if !rebind&&self.expected==self.applied{return None}
        self.applied=self.expected;
        Some(self.catalog.live(types,self.expected))
    }
}
// Only the four TechnoType categories participate in production and combat.
// Retain overlay aliases in the registration index without creating extra units.
#[derive(Default)]
pub(super) struct Registrations {
    pub(super) revision:u64,
    raw: Vec<Type>,
    by_ptr: HashMap<u32,String>,
}
impl Registrations {
    pub(super) fn publication(&self)->GameState{
        GameState{object_types:self.raw.clone(),..Default::default()}
    }
    pub(super) fn other(&self,ptr:u32)->Option<&str> {
        self.by_ptr.get(&ptr).map(String::as_str)
    }
}
pub(super) fn resolve(cfg:&Config,rows:&[Type])->(Registrations,HashMap<u32,Type>,HashMap<String,u32>) {
    let mut by_ptr=HashMap::new();
    let mut ids=HashMap::new();
    let mut names:HashMap<(i32,&str),Option<u32>>=HashMap::new();
    let mut types=HashMap::new();
    for t in rows {
        let ptr=t.pointer_self;
        let active=matches!(t.r#type,3|7|16|40);
        let reg=t.reg_id.trim();
        if !reg.is_empty() {
            if active || !ids.contains_key(reg){ ids.insert(reg.to_string(),ptr); }
            by_ptr.insert(ptr,reg.to_string());
        }
        if active {
            names.entry((t.r#type,t.name.as_str())).and_modify(|p|*p=None).or_insert(Some(ptr));
            types.insert(ptr,t.clone());
        }
    }
    for (kind,id) in &cfg.type_order {
        let reg=id.trim();
        if ids.contains_key(reg){continue}
        let name=cfg.rules.get(reg).and_then(|s|s.get("Name")).map_or(reg,String::as_str);
        if let Some(&Some(ptr))=names.get(&(*kind,name)) {
            ids.insert(reg.to_string(),ptr);
            by_ptr.entry(ptr).or_insert_with(||reg.to_string());
        }
    }
    for (&ptr,t) in &mut types {
        t.reg_id=by_ptr.get(&ptr).cloned().unwrap_or_default();
    }
    (Registrations{revision:0,raw:rows.to_vec(),by_ptr},types,ids)
}
impl World{
    pub(super) fn rebind_rules(&mut self){
        let next=self.registrations.revision.wrapping_add(1);
        (self.registrations,self.types,self.ids)=resolve(&self.cfg,&self.registrations.raw);
        self.registrations.revision=next;
        self.refresh_classifications();
    }
    fn refresh_classifications(&mut self){
        self.ident=identity::Registry::new(&self.cfg,&self.catalog,&self.types,&self.groups);
        self.weapons=self.types.iter().map(|(&ptr,t)|(ptr,tactics::weapon(&self.cfg,&t.reg_id))).collect();
        self.flyers=self.types.values().filter(|t|production::air_types(&self.cfg.rules,t)).map(|t|t.pointer_self).collect();
        self.aa_types=self.types.values().filter(|t|production::anti_air(&self.cfg.rules,&t.reg_id)).map(|t|t.pointer_self).collect();
        self.armies=situation::army_types(&self.types);
    }
    fn refresh_types(&mut self,s:&GameState)->bool {
        let rows=&s.object_types;
        // Empty frames carry no catalog. A nonempty publication replaces the old one.
        if rows.is_empty() || rows==&self.registrations.raw {return false}
        let next=self.registrations.revision.wrapping_add(1);
        (self.registrations,self.types,self.ids)=resolve(&self.cfg,rows);
        self.registrations.revision=next;
        if let Some(groups)=&s.prerequisite_groups {self.groups=groups.clone();}
        self.refresh_classifications();
        true
    }
    pub fn refresh_specs(&mut self,game:&Path,pid:u32,s:&GameState)->bool{
        let data=std::fs::read(game.join("nx_building_specs.txt")).unwrap_or_default();
        let rebind = self.refresh_types(s);
        if rebind{self.catalog=self.catalog.for_new_types();}
        let Some(shapes)=self.source.refresh(data,pid,&self.types,rebind)else{return false};
        if !rebind&&self.shapes==shapes{return false}
        self.specs=shapes.iter().map(|(&k,m)|(k,m.size)).collect();
        // load_live_footprints uses the numeric heap index for all entries
        // of the production table, even transports. This is only the ring
        // for Mission_Enter, never navigation or placement geometry.
        let by_heap:HashMap<_,_>=shapes.iter().filter_map(|(p,b)|
            self.types.get(p).map(|t|(t.array_index,b.size))).collect();
        self.entry_sizes=self.types.iter().filter(|(_,t)|t.r#type!=7)
            .filter_map(|(&p,t)|by_heap.get(&t.array_index).map(|&s|(p,s))).collect();
        self.shapes=shapes;
        self.fields_dirty=true;
        self.spec_revision+=1;
        true
    }
    pub fn ready_ground(&self)->bool{!self.ground.terrain.is_empty()}
    pub fn spec_count(&self)->usize{self.shapes.len()}
}
#[cfg(test)]
mod tests{
    use super::*;
    fn sample()->(HashMap<u32,Type>,String){
        let t=Type{pointer_self:1234,array_index:3,r#type:7,name:"Plant".into(),reg_id:"GAPOWR".into(),..Default::default()};
        ([(1234,t)].into(),String::from("NX_BUILDING_SPECS\t1\t42\t80\nB\t1234\t3\t2\t2\t2\t1\t0\t0\t256\t0\t0\tGAPOWR\tPlant\t0,0;1,0;0,1;1,1\t0,0;1,0;0,1;1,1;0,2;1,2\n"))
    }
    #[test]
    fn current_match_requires_the_live_building_type_and_identity(){
        let(mut types,row)=sample();
        let parsed=Catalog::decode(row.as_bytes()).unwrap();
        let a=parsed.live(&types,42);
        let m=&a[&1234];
        assert_eq!(m.size,Size{w:2,h:2,adj:2,base:true});assert_eq!(m.exit,(256,0,0));assert_eq!(m.body.len(),4);assert_eq!(m.placement.len(),6);
        assert!(parsed.live(&types,41).is_empty());
        for i in 0..4{
            let mut t=types[&1234].clone();
            match i{0=>t.r#type=40,1=>t.name="Other".into(),2=>t.array_index=9,_=>t.pointer_self=4567};
            assert!(parsed.live(&[(1234,t)].into(),42).is_empty())
        }
        let mut twin=types[&1234].clone();twin.pointer_self=3456;types.insert(3456,twin);
        let duplicate=row.clone()+&row.lines().nth(1).unwrap().replace("1234","3456");
        assert_eq!(Catalog::decode(duplicate.as_bytes()).unwrap().live(&types,42).len(),2);
    }
    #[test]
    fn same_length_replacement_missing_file_and_live_rebind(){
        let(mut types,row)=sample();let mut source=Source::default();
        let bytes=row.as_bytes().to_vec();
        assert!(source.refresh(bytes.clone(),42,&types,false).unwrap()[&1234].size.base);
        assert!(source.refresh(bytes.clone(),42,&types,false).is_none());
        types.get_mut(&1234).unwrap().name="Other".into();
        assert!(source.refresh(bytes.clone(),42,&types,true).unwrap().is_empty());
        types.get_mut(&1234).unwrap().name="Plant".into();
        assert!(!source.refresh(bytes.clone(),42,&types,true).unwrap().is_empty());
        let other=row.replace("\t1\t0\t0\t256","\t0\t0\t0\t256").into_bytes();
        assert_eq!(bytes.len(),other.len());assert!(!source.refresh(other,42,&types,false).unwrap()[&1234].size.base);
        assert!(source.refresh(row.replace("42","43").into_bytes(),42,&types,false).unwrap().is_empty());
        assert!(source.refresh(bytes.clone(),42,&types,false).unwrap()[&1234].size.base);
        assert!(source.refresh(Vec::new(),42,&types,false).unwrap().is_empty());
        for broken in [row.replace("\t1\t42","\t2\t42"),row.replace("0,0;1,0","0,0;0,0"),row.replace("0,2","0,257"),row.clone()+row.lines().nth(1).unwrap()]{
            assert!(Catalog::decode(broken.as_bytes()).is_none());
        }
    }
}

#[test]
fn decode_recorded_engine_specifications(){
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let p=Path::new(&root).join("rooms/valley-scan/nx_building_specs.txt");
    let catalog=Catalog::decode(&std::fs::read(&p).unwrap()).expect("recorded specifications");
    let expected:Vec<u32>=serde_json::from_slice(&std::fs::read(p.with_file_name("matched-specs.json")).unwrap()).unwrap();
    let mut keys=catalog.entries.keys().copied().collect::<Vec<_>>();keys.sort_unstable();
    assert_eq!(keys,expected);
    let yuri=catalog.entries.values().find(|m|m.reg=="YAREFN").unwrap();
    assert!(!yuri.meta.size.base);
    assert!(!yuri.meta.refinery);
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let cfg=Config::base(&game).unwrap();
    let cat=profiles::Catalog::base(&game).unwrap();
    let roles=identity::Registry::new(&cfg,&cat,&HashMap::new(),&Default::default());
    assert!(roles.member(2,&yuri.reg)&&roles.member(6,&yuri.reg));
}

#[test]
fn uf23_catalog_replaces_all_categories() {
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE") else {return};
    let out=Path::new(&root).join("rooms/egypt-paraweak2");
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut init=GameState::decode(&*std::fs::read(out.join("initial.pb")).unwrap()).unwrap();
    let map=NavalMapQuery::decode(&*std::fs::read(out.join("map.pb")).unwrap()).unwrap();
    let tank=init.object_types.iter_mut().find(|t|t.reg_id=="HTNK").unwrap();
    let ptr=tank.pointer_self;
    tank.reg_id.clear();
    let mut world=World::new(&game,&init,&map).unwrap();
    assert_eq!(world.by("GAFWLL").unwrap().r#type,7);
    assert_eq!(world.by("HTNK").map(|t|t.pointer_self),Some(ptr),"unique unmapped display name");
    let mut more=init.object_types.iter().find(|t|t.pointer_self==ptr).unwrap().clone();
    more.pointer_self=9; more.array_index+=100;
    init.object_types.push(more);
    assert!(world.refresh_specs(&game,0,&init));
    assert!(world.by("HTNK").is_none(),"ambiguous names cannot be used to build");
    init.object_types.pop();
    assert!(world.refresh_specs(&game,0,&init));
    assert_eq!(world.by("HTNK").unwrap().pointer_self,ptr);
    let removed=world.by("HARV").unwrap().pointer_self;
    init.object_types.retain(|t|t.reg_id!="HARV");
    assert!(world.refresh_specs(&game,0,&init));
    assert!(!world.types.contains_key(&removed));
    assert!(world.producible("HARV").is_none(),"retired queue key must not point at an unloading miner");
    assert_eq!(world.by("HARV").unwrap().reg_id,"HORV");
    init.object_types.retain(|t|t.reg_id!="HORV");
    assert!(world.refresh_specs(&game,0,&init));
    assert!(world.by("HARV").is_none(),"removed registrations are not live");
    assert!(!world.refresh_specs(&game,0,&init));
    let tank=init.object_types.iter_mut().find(|t|t.pointer_self==ptr).unwrap();
    tank.reg_id=" ALTERNATE ".to_owned();
    assert!(world.refresh_specs(&game,0,&init));
    assert_eq!(world.by("HTNK").unwrap().pointer_self,ptr);
    assert!(world.producible("HTNK").is_none());
    assert_eq!(world.by("ALTERNATE").unwrap().reg_id,"ALTERNATE","alias must not overwrite the primary");
    assert!(!world.refresh_specs(&game,0,&GameState::default()));
    assert_eq!(world.by("ALTERNATE").unwrap().pointer_self,ptr);
}

#[test]
fn uf23_compare_original_tables(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let root=Path::new(&root);
    let expected:serde_json::Value=serde_json::from_slice(&std::fs::read(root.join("uf23-reference.json")).unwrap()).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let cfg=Config::base(&game).unwrap();
    let check=|case:&str,rows:&[Type]|{
        let (index,types,ids)=resolve(&cfg,rows);
        assert_eq!(serde_json::to_value(&ids).unwrap(),expected[case]["reg"],"{case}: registration");
        assert_eq!(serde_json::to_value(&index.by_ptr).unwrap(),expected[case]["ptr"],"{case}: pointer");
        let q:HashMap<_,_>=types.iter().filter(|(_,t)|matches!(t.r#type,16|40|3)&&!t.reg_id.is_empty())
            .map(|(&ptr,t)|(t.reg_id.as_str(),ptr)).collect();
        assert_eq!(serde_json::to_value(&q).unwrap(),expected[case]["produce"],"{case}: production");
        println!("{case}: {} registrations, {} pointers, {} production",ids.len(),index.by_ptr.len(),q.len());
    };
    for room in ["valley-cash-iron23","egypt-paraweak2","heck-reactor-after"] {
        let mut rows=GameState::decode(&*std::fs::read(root.join("rooms").join(room).join("initial.pb")).unwrap()).unwrap().object_types;
        check(room,&rows);
        if room!="egypt-paraweak2" {continue}
        let i=rows.iter().position(|x|x.reg_id=="HTNK").unwrap();
        rows[i].reg_id.clear();check("unique",&rows);
        rows[i].reg_id=" ALTERNATE ".into();check("alias",&rows);
        rows[i].reg_id.clear();
        let mut duplicate=rows[i].clone();duplicate.pointer_self=9;duplicate.array_index+=100;
        rows.push(duplicate);check("ambiguous",&rows);
        rows.reverse();let (_,types,ids)=resolve(&cfg,&rows);
        assert_eq!(types[&ids["GAFWLL"]].r#type,7);
    }
}
