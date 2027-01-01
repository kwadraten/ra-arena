//! One ordered rule set is shared by the economic and combat readers.
//! Layers are published together; an invalid reload must not replace half the world.
use super::Ini;
use anyhow::{bail,ensure,Context,Result};
use indexmap::IndexMap;
use std::{fs,path::Path,collections::HashMap};
pub const PACK:&str="../data/NexGen.rules";
pub const BASE:&str="../data/rulesmd.ini";
pub type Ordered=IndexMap<String,IndexMap<String,String>>;
pub struct Book {
    pub rows:Ini,
    pub types:Vec<(i32,String)>,
    pub nations:[Ini;3],
    pub side_order:Vec<String>,
    pub armor_names:Vec<String>,
    pub order:Vec<String>,
}
pub fn parse(bytes:&[u8])->Result<Ordered>{
    let code=if bytes.starts_with(&[255,254]){encoding_rs::UTF_16LE}
        else if bytes.starts_with(&[254,255]){encoding_rs::UTF_16BE}
        else if std::str::from_utf8(bytes).is_ok(){encoding_rs::UTF_8}else{encoding_rs::GBK};
    let text=code.decode(bytes).0;
    let mut rows=Ordered::new();let mut index=None;
    for raw in text.trim_start_matches('\u{feff}').split(['\r','\n']){
        let line=raw.split(';').next().unwrap_or("").trim();
        if line.is_empty(){continue}
        if let Some(h)=line.strip_prefix('['){
            if let Some((section,_))=h.split_once(']'){
                let name=section.trim();
                index=Some(rows.entry(name.to_owned()).or_default());
            }else{index=None}
        }else if let (Some(row),Some((k,v)))=(index.as_deref_mut(),line.split_once('=')){
            if !k.trim().is_empty(){row.insert(k.trim().to_owned(),v.trim().to_owned());}
        }
    }
    Ok(rows)
}
fn file(path:&Path)->Result<Ordered>{
    parse(&fs::read(path).with_context(||path.display().to_string())?)
}
impl Book{
    pub fn load(game:&Path)->Result<Self>{
        let pack=game.join(PACK);
        let base=if pack.is_file(){read_pack(&pack)?}else{file(&game.join(BASE))?};
        let mut all=Ordered::new();let mut cases:HashMap<String,Option<String>>=HashMap::new();
        let mut nations:[Ini;3]=Default::default();
        let overlay=|n:&str|->Result<Ordered>{
            let p=game.join(n);
            if p.try_exists()?{file(&p)}else{Ok(Ordered::new())}
        };
        for (i,layer) in [base,overlay("rulesmd.ini")?,overlay("spawnmap.ini")?].into_iter().enumerate(){
            for (name,items) in layer{
                // [VIRUS] is an infantry type, [Virus] is a warhead. Keep both.
                let key=name.to_ascii_uppercase();
                let name=if i>0&&!all.contains_key(&name){
                    cases.get(&key).and_then(Clone::clone).unwrap_or(name)
                }else{name};
                cases.entry(key).and_modify(|v|if v.as_ref()!=Some(&name){*v=None}).or_insert_with(||Some(name.clone()));
                if name=="Countries"||name=="Sides" {
                    nations[i].insert(name.clone(),items.iter().map(|(k,v)|(k.clone(),v.clone())).collect());
                }else if let Some(side)=items.get("Side"){nations[i].entry(name.clone()).or_default().insert("Side".into(),side.clone());}
                let row=all.entry(name).or_default();
                for (k,v) in items {
                    if i>0 && !row.contains_key(&k) {
                        if let Some((_,old))=row.iter_mut().find(|(a,_)|a.eq_ignore_ascii_case(&k)){*old=v;continue}
                    }
                    row.insert(k,v);
                }
            }
        }
        let mut types=vec![];
        for (kind,list) in [(16,"InfantryTypes"),(40,"VehicleTypes"),(3,"AircraftTypes"),(7,"BuildingTypes")]{
            if let Some(ids)=all.get(list){types.extend(ids.values().map(|n|(kind,n.clone())));}
        }
        let armor_names=all.get("ArmorTypes").map(|r|r.keys().cloned().collect()).unwrap_or_default();
        let order=all.keys().cloned().collect();
        let side_order=all.get("Sides").map(|r|r.keys().cloned().collect()).unwrap_or_default();
        Ok(Self{side_order,rows:all.into_iter().map(|(n,r)|(n,r.into_iter().collect())).collect(),types,nations,armor_names,order})
    }
}
// The author exports a flattened rules file. No extraction of game archives.
// This is a data projection, not an access-control or confidentiality mechanism.
const MAGIC:&[u8]=b"NEXGEN-RULES-1\n";
const MAX:u64=64*1024*1024;
fn read_pack(path:&Path)->Result<Ordered>{
    use std::io::Read;
    let bytes=fs::read(path)?;
    let data=bytes.strip_prefix(MAGIC).context("Unsupported NexGen.rules file")?;
    let mut decoded=Vec::new();
    flate2::read::ZlibDecoder::new(data).take(MAX+1).read_to_end(&mut decoded)?;
    ensure!(decoded.len()as u64<=MAX,"NexGen.rules exceeds limit");
    let result=parse(&decoded)?;
    ensure!(result.contains_key("General")&&result.contains_key("Countries"),"Incomplete NexGen.rules");
    Ok(result)
}
pub fn export(input:&Path,output:&Path)->Result<()>{
    use std::io::Write;
    let rows=file(input)?;
    ensure!(!output.exists(),"Output exists. Choose a new destination");
    ensure!(rows.contains_key("General")&&rows.contains_key("Countries")&&rows.contains_key("Sides"),"Expected a complete MOD rules file");
    let mut buf=String::new();
    for (name,items) in rows{
        if name.starts_with("#include")||name.starts_with("$Include")||name.eq_ignore_ascii_case("#include"){bail!("Flatten includes first")}
        if matches!(name.as_str(),"AudioVisual"|"Colors"|"Movies"|"MultiplayerDialogSettings"|"Maximums"|"MouseCursors"|"Animations"|"VoxelAnims"|"Particles"|"ParticleSystems"|"SmudgeTypes"|"OverlayTypes"){continue}
        buf.push_str(&format!("[{name}]\n"));
        for (k,v)in items {
            if k=="$Inherits"||k=="$Include"{bail!("Flatten inheritance and includes before exporting")}
            if !matches!(name.as_str(),"InfantryTypes"|"VehicleTypes"|"BuildingTypes"|"AircraftTypes"|"Countries"|"Sides"|"ArmorTypes"|"Warheads"|"WeaponTypes"|"PrerequisiteGroups")&&!field(&k){continue}
            buf.push_str(&format!("{k}={v}\n"));
        }
    }
    ensure!(buf.len()as u64<=MAX,"Rules too large");
    let mut encoder=flate2::write::ZlibEncoder::new(MAGIC.to_vec(),flate2::Compression::default());
    encoder.write_all(buf.as_bytes())?;
    let result=encoder.finish()?;
    let mut f=fs::OpenOptions::new().write(true).create_new(true).open(output)?;
    f.write_all(&result)?;f.sync_all()?;drop(f);
    read_pack(output)?;
    Ok(())
}
fn field(k:&str)->bool {
    const FIELDS:&str=include_str!("ai_fields.txt");
    FIELDS.split_whitespace().any(|s|s.eq_ignore_ascii_case(k))||
    ["Versus.","EliteWeapon","Weapon","Stage","EliteStage","Missile.","Prerequisite","Build","Veteran","V3","DMisl","CMisl","AI."].iter().any(|s|k.get(..s.len()).is_some_and(|a|a.eq_ignore_ascii_case(s)))
}


// Also used by the launcher to resolve native roles against this game and map.
use std::collections::HashSet;
#[derive(Default,Clone)]
pub(crate) struct Countries{
    pub sides:HashSet<String>,pub names:indexmap::IndexMap<String,Option<String>>,
}
impl Countries{
    pub(crate) fn layer(layers:&[Ini;3])->Self{
        let [base,loose,map]=layers;
        let empty=Ini::new();
        let base=if loose.contains_key("Countries")&&loose.contains_key("Sides"){&empty}else{base};
        let registry=|key:&str|{
            let mut items=loose.get(key).or_else(||base.get(key)).cloned().unwrap_or_default();
            if let Some(extra)=map.get(key){items.extend(extra.clone())}
            items
        };
        let mut result=Self{sides:registry("Sides").into_keys().collect(),
            names:registry("Countries").into_values().map(|n|(n,None)).collect()};
        for layer in [base,loose,map]{
            for (side,names)in layer.get("Sides").into_iter().flatten(){
                if !result.sides.contains(side){continue}
                for n in names.split(',').map(str::trim){
                    if let Some(value)=result.names.get_mut(n){*value=Some(side.clone());}
                }
            }
            for (name,entry)in &mut result.names{
                if let Some(side)=layer.get(name).and_then(|row|row.get("Side")){
                    *entry=result.sides.contains(side).then(||side.clone());
                }
            }
        }
        result
    }
    pub fn registered(&self,country:&str)->bool{self.names.contains_key(country)||self.sides.contains(country)}
    pub fn side(&self,country:&str)->Option<&str>{self.names.get(country).and_then(|s|s.as_deref())}
}
