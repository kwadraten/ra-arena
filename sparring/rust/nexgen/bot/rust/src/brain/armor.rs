//! Ares armor IDs start after the eleven stock slots. Keep declaration order,
//! including across overrides; never index by the alphabetic order of an INI map.
use super::*;
use anyhow::{ensure, bail, Context};
const BUILTIN:[&str;11]=["none","flak","plate","light","medium","heavy","wood","steel","concrete","special_1","special_2"];
pub const FIRE:u8=1;
pub const RETURN:u8=2;
pub const ACQUIRE:u8=4;
#[derive(Clone,Debug)]
enum Origin{Stock,Percent(f64),From(usize)}
#[derive(Clone,Debug)]
pub struct Registry{names:Vec<String>,sources:Vec<Origin>,order:Vec<usize>}
fn lookup<'a>(row:&'a BTreeMap<String,String>,key:&str)->Option<&'a str>{
    row.get(key).or_else(||row.iter().find_map(|(k,v)|k.eq_ignore_ascii_case(key).then_some(v))).map(String::as_str)
}
fn decimal(v:&str,stock:bool)->Result<f64>{
    let n=config_float(v.trim().trim_end_matches('%').trim())?;
    ensure!(n.is_finite()&&n>=0.,"invalid armor multiplier {v}");
    Ok(if stock||v.trim().ends_with('%'){n/100.}else{n})
}
fn default_flags(rate:f64)->u8 {
    if rate==0.{0}else if rate==0.01{FIRE}else if rate==0.02{FIRE|RETURN}else{FIRE|RETURN|ACQUIRE}
}
impl Registry{
    pub fn new(declared:&[String],rules:&Ini)->Result<Self>{
        let mut names=BUILTIN.iter().map(|k|k.to_string()).collect::<Vec<_>>();
        let mut index:HashMap<_,_>=names.iter().enumerate().map(|(i,n)|(n.to_ascii_lowercase(),i)).collect();
        for k in declared{
            let name=k.to_ascii_lowercase();
            ensure!(!index.contains_key(&name),"duplicate armor {k}");
            index.insert(name,names.len());names.push(k.clone());
        }
        let mut sources=vec![Origin::Stock;11];
        for k in declared {
            let v=get(rules,"ArmorTypes",k).trim();
            if let Some(&id)=index.get(&v.to_ascii_lowercase()){sources.push(Origin::From(id));}
            else{sources.push(Origin::Percent(decimal(v,false).with_context(||format!("unknown armor parent {k}={v}"))?));}
        }
        // Non-recursive topological sort also rejects self and indirect cycles.
        let mut order=vec![];
        let mut state=vec![0u8;names.len()];
        for i in 0..names.len(){
            let mut trail=vec![];let mut j=i;
            while state[j]!=2 {
                ensure!(state[j]==0,"cyclic ArmorTypes entry {}",names[j]);state[j]=1;trail.push(j);
                if let Origin::From(k)=sources[j]{j=k}else{break}
            }
            for k in trail.into_iter().rev(){state[k]=2;order.push(k)}
        }
        Ok(Self{names,sources,order})
    }
    pub fn len(&self)->usize{self.names.len()}
    pub fn slot(&self,reported:i32,name:&str)->Option<i32>{
        // A native custom ID can differ if a MOD reordered the declarations.
        if self.len()>11 && !name.is_empty(){
            if let Some(i)=self.names[11..].iter().position(|n|n.eq_ignore_ascii_case(name)){return Some((i+11)as i32)}
        }
        (reported>=0&&(reported as usize)<self.len()).then_some(reported)
    }
    pub fn resolve(&self,wh:&BTreeMap<String,String>)->Result<(Vec<f64>,Vec<u8>)>{
        let text=lookup(wh,"Verses").unwrap_or("");
        let mut stock=Vec::new();
        if !text.is_empty(){
            for token in text.split(',').take(11){stock.push(decimal(token,true)?)}
        }
        ensure!(text.is_empty()||stock.len()==11,"incomplete stock armor table");
        // A Versus-only warhead starts with normal damage. Do
        // not invent a damaging weapon when there is no damage model at all.
        if stock.is_empty()&&!wh.keys().any(|k|k.get(..7).is_some_and(|s|s.eq_ignore_ascii_case("Versus."))){bail!("missing warhead verses")}
        stock.resize(11,1.);
        let mut values=vec![0.;self.len()]; let mut flags=vec![0;self.len()];
        let explicit=wh.keys().any(|k|k.get(..7).is_some_and(|s|s.eq_ignore_ascii_case("Versus.")));
        for &i in &self.order{
            let (mut v,mut access)=match self.sources[i]{
                Origin::From(parent)=>(values[parent],flags[parent]),
                Origin::Percent(n)=>(n,default_flags(n)),
                Origin::Stock=>(stock[i],default_flags(stock[i])),
            };
            if explicit{
                let key=format!("Versus.{}",self.names[i]);
                if let Some(raw)=lookup(wh,&key){v=decimal(raw,false)?;access=default_flags(v);}
                for (field,bit)in [("ForceFire",FIRE),("Retaliate",RETURN),("PassiveAcquire",ACQUIRE)]{
                    if let Some(raw)=lookup(wh,&format!("{key}.{field}")){
                        if yes(raw){access|=bit}
                        else if matches!(raw.to_ascii_lowercase().as_str(),"no"|"false"|"0"|"off"){access&=!bit}
                        else{bail!("invalid {key}.{field}")}
                    }
                }
            }
            values[i]=v;flags[i]=access;
        }
        Ok((values,flags))
    }
}
#[test]
fn named_armor_values_and_access(){
    let names=["Zinc","Carbon","Aura"].map(String::from);
    let defs=BTreeMap::from([("ArmorTypes".into(),BTreeMap::from([("Zinc".into(),"heavy".into()),("Carbon".into(),"Zinc".into()),("Aura".into(),"15%".into())]))]);
    let r=Registry::new(&names,&defs).unwrap();
    let wh=BTreeMap::from([("Verses".into(),"0%,1%,2%,10%,20%,90%,0%,0%,0%,0%,0%".into()),("Versus.zinc".into(),"80%".into()),("Versus.Zinc.ForceFire".into(),"no".into()),("Versus.Carbon.PassiveAcquire".into(),"no".into()),("Versus.Aura.Retaliate".into(),"no".into())]);
    let (x,m)=r.resolve(&wh).unwrap();
    assert_eq!(&x[11..],&[0.8,0.8,0.15]);assert_eq!(&m[11..],&[6,2,5]);
    assert_eq!(&m[..3],&[0,1,3]);assert_eq!(r.slot(12,"ZINC"),Some(11));
    let mut bad=defs;bad.get_mut("ArmorTypes").unwrap().insert("Zinc".into(),"Carbon".into());
    assert!(Registry::new(&names,&bad).is_err());
}
