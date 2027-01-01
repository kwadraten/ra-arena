use super::profiles::{Profile,Effect};
use blake2::{Blake2bVar,digest::{Update,VariableOutput}};
use std::fmt::Write;

pub(super) fn quoted(s:&str)->String{
    let quote=if s.contains('\'')&&!s.contains('"'){'"'}else{'\''};
    let mut out=String::new();out.push(quote);
    for c in s.chars(){
        if c==quote||c=='\\'{out.push('\\');out.push(c);}
        else{match c{
            '\n'=>out.push_str("\\n"),'\t'=>out.push_str("\\t"),'\r'=>out.push_str("\\r"),
            c if c.is_control()=>write!(&mut out,"\\x{:02x}",c as u32).unwrap(),
            _=>out.push(c),
        }}
    }
    out.push(quote);out
}
pub(super) fn float(x:f64)->String{
    let text=format!("{x:?}");
    if let Some((a,b))=text.split_once('e'){format!("{a}e{:+03}",b.parse::<i32>().unwrap())}else{text}
}
pub(super) fn item(p:&Profile,hp:impl std::fmt::Display)->String{
    let mut value=format!("({}, {hp}, {}, {}, (",quoted(&p.reg),float(p.firepower),float(p.protection));
    let boolean=|b|if b{"True"}else{"False"};
    for(i,w)in p.weapons.iter().enumerate(){
        if i>0{value.push_str(", ");}
        let kind=match w.kind{Effect::Direct=>"direct",Effect::Magnetic=>"magnetic",Effect::Temporal=>"temporal",Effect::Control=>"control",Effect::Parasite=>"parasite"};
        write!(&mut value,"Weapon(name={}, damage={}, rof={}, burst={}, verses=({}), aa={}, ag={}, cliffs={}, splash={}, kind='{}', slot={})",
            quoted(&w.name),float(w.damage),if w.integer_rof{w.rof.to_string()}else{float(w.rof)},w.burst,w.verses.iter().copied().map(float).collect::<Vec<_>>().join(", "),
            boolean(w.aa),boolean(w.ag),boolean(w.cliffs),if w.integer_splash{w.splash.to_string()}else{float(w.splash)},kind,w.slot).unwrap();
    }
    if p.weapons.len()==1{value.push(',');}value.push_str("))");value
}
pub(super) fn seed<'a,H:Copy+Eq+std::hash::Hash+std::fmt::Display>(army:impl Iterator<Item=(&'a Profile,H)>)->u64{
    let mut state=Blake2bVar::new(8).unwrap();
    let mut memo=std::collections::HashMap::new();
    state.update(b"[");
    for (i,(p,hp))in army.enumerate(){
        if i!=0{state.update(b", ");}
        let part=memo.entry((p as *const Profile,hp)).or_insert_with(||item(p,hp));
        state.update(part.as_bytes());
    }
    state.update(b"]");let mut bytes=[0;8];state.finalize_variable(&mut bytes).unwrap();
    u64::from_le_bytes(bytes)
}

// NumPy default_rng for a scalar integer seed. SeedSequence emits little-endian
// pairs of words. PCG64 uses each pair of u64s as high and low halves, in order.
fn state_words(seed:u64)->[u64;4]{
    fn hash(x:u32,key:&mut u32,mult:u32)->u32{
        let a=x^*key;
        *key=key.wrapping_mul(mult);
        let h=a.wrapping_mul(*key);h^(h>>16)
    }
    let mut key=0x43b0d7e5;
    let mut next=|x|hash(x,&mut key,0x931e8875);
    let mut pool=[next(seed as u32),next((seed>>32)as u32),next(0),next(0)];
    for s in 0..4{
        for t in 0..4{
            if s==t{continue}
            let x=pool[t].wrapping_mul(0xca01f9dd).wrapping_sub(next(pool[s]).wrapping_mul(0x4973f715));
            pool[t]=x^(x>>16);
        }
    }
    let mut key=0x8b51f9dd;
    let a:[u32;8]=std::array::from_fn(|i|hash(pool[i%4],&mut key,0x58f38ded));
    std::array::from_fn(|i|u64::from(a[2*i])|u64::from(a[2*i+1])<<32)
}
pub(super) struct Stream{state:u128,inc:u128,upper:Option<u32>}
impl Stream{
    pub fn new(seed:u64)->Self{
        let [a,b,c,d]=state_words(seed);
        let initial=(u128::from(a)<<64)|u128::from(b);
        let seq=(u128::from(c)<<64)|u128::from(d);
        let inc=(seq<<1)|1;
        let mut r=Self{state:inc.wrapping_add(initial),inc,upper:None};r.step();r
    }
    fn step(&mut self){
        self.state=self.state.wrapping_mul(0x2360ed051fc65da44385df649fccf645).wrapping_add(self.inc);
    }
    fn next(&mut self)->u64{
        self.step();let n=self.state;
        ((n>>64)as u64^n as u64).rotate_right((n>>122)as u32)
    }
    pub fn draw(&mut self)->f64{(self.next()>>11)as f64*(1.0/9007199254740992.0)}
    pub fn index(&mut self,n:usize)->usize{
        if n<=1{return 0}
        let limit=n as u32;let threshold=limit.wrapping_neg()%limit;
        loop{
            let lo=self.upper.take().unwrap_or_else(||{let x=self.next();self.upper=Some((x>>32)as u32);x as u32});
            let product=u64::from(lo)*n as u64;
            if product as u32>=threshold{return (product>>32)as usize}
        }
    }
}
#[test]
fn two_streams(){
    let mut rng=Stream::new(42);
    assert_eq!(rng.draw(),0.7739560485559633);
    assert_eq!(rng.draw(),0.4388784397520523);
    let mut rng=Stream::new(0);assert_eq!(rng.draw(),0.6369616873214543);
}

#[test]
fn ordered_seeds_and_fresh_draws(){
    use super::profiles::Arm;
    use std::io::Write;
    use serde_json::{Value,json};
    use std::fs;
    let Some(root)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let data:Value=serde_json::from_slice(&fs::read(root.join("resume25/seed-cap1-data.json")).unwrap()).unwrap();
    let profile=|reg:&str,firepower:f64|Profile{
        behavior:reg.into(),reg:reg.into(),armor:0,firepower,protection:1.,receive:1.,infantry:false,organic:false,naval:0,land:0,
        immune:false,parasiteable:true,underwater:false,
        weapons:vec![Arm{integer_rof:false,integer_splash:false,name:"rifle".into(),damage:10.,rof:20.,burst:1,
            verses:vec![1.;11].into(),access:vec![7;11].into(),fuse:0,aa:false,ag:true,cliffs:true,splash:0.,kind:Effect::Direct,slot:0,range:0.}],
    };
    let mut seeds=Vec::new();
    let mut n=0;
    for (idx,call)in data["calls"].as_array().unwrap().iter().enumerate(){
        let mut profiles=std::collections::HashMap::new();
        let mut army=vec![];
        let mut integers=Vec::new();
        for u in call["input"].as_array().unwrap(){
            let hp=&u[0];
            let h=match hp[0].as_str().unwrap(){
                "int"=>{let v=hp[1].as_i64().unwrap()as i32;integers.push(v);v.to_string()},
                "bool"=>(if hp[1]==true{"True"}else{"False"}).to_string(),
                "float"=>{
                    let x=f64::from_bits(hp[1].as_u64().unwrap());
                    if x.is_nan(){"nan".to_string()}else{float(x)}
                }
                _=>unreachable!(),
            };
            let reg=u[1].as_str().unwrap();let fp=u[2].as_f64().unwrap();
            let key=(reg,fp.to_bits());
            profiles.entry(key).or_insert_with(||profile(reg,fp));
            army.push((key,h));n+=1;
        }
        let value=seed(army.iter().map(|(k,h)|(&profiles[k],h.as_str())));
        if army.len()==integers.len(){
            assert_eq!(value,seed(army.iter().zip(integers).map(|((k,_),h)|(&profiles[k],h))));
        }
        assert_eq!(value,call["seed"].as_u64().unwrap(),"call {idx}");
        seeds.push(value);
    }
    let mut draws=vec![];
    for run in data["arrays"].as_array().unwrap(){
        let key=seeds[run["call"].as_u64().unwrap()as usize]^run["case"].as_u64().unwrap();
        let mut stream=Stream::new(key);
        draws.push((0..run["n"].as_u64().unwrap()).map(|_|stream.draw().to_bits()).collect::<Vec<_>>());
    }
    assert_eq!((seeds.len(),n,draws.iter().map(Vec::len).sum::<usize>()),(1521,14173,73728));
    for part in draws.chunks_exact(3){assert_eq!(part[0],part[1]);assert_eq!(part[0],part[2]);}
    if let Some(file)=std::env::var_os("NX_SEED_RESULTS"){
        fs::OpenOptions::new().create_new(true).write(true).open(file).unwrap()
            .write_all(serde_json::to_string(&json!({"seeds":seeds,"draws":draws})).unwrap().as_bytes()).unwrap();
    }
    eprintln!("{} seeds, {n} entries and {} independent streams",seeds.len(),draws.len());
}

#[test]
fn binding_seed_cases(){
    use super::*;
    use prost::Message;
    use serde_json::Value;
    use std::io::Read;
    let Some(dir)=std::env::var_os("NX_EVIDENCE").map(std::path::PathBuf::from)else{return};
    let cases:Vec<Value>=serde_json::from_reader(flate2::read::GzDecoder::new(std::fs::File::open(dir.join("original40064/seed.json.gz")).unwrap())).unwrap();
    let mut bytes=vec![];
    flate2::read::GzDecoder::new(&include_bytes!("profile_cases.pb.gz")[..]).read_to_end(&mut bytes).unwrap();
    let s=GameState::decode(&*bytes).unwrap();
    let mut catalog=profiles::Catalog::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI")).unwrap();
    catalog.historical_inputs();
    let index:HashMap<_,_>=s.object_types.iter().map(|a|(a.pointer_self,a)).collect();
    let mut fails=BTreeMap::new();let mut bad=0;assert_eq!(cases.len(),2384);
    for (o,r)in s.objects.iter().zip(&cases){
        let t=index[&o.pointer_technotypeclass];
        let profile=catalog.profile(t,o,false,None);
        if profile.is_none()!=r.is_null(){fails.insert(&t.reg_id,format!("registry {}",r.is_null()));bad+=1;continue}
        let Some(p)=profile else{continue};
        if seed(std::iter::once((&*p,o.health)))!=r[0]{
            let a=item(&p,o.health);let b=r[1].as_str().unwrap();
            let pos=a.bytes().zip(b.bytes()).position(|(x,y)|x!=y).unwrap_or(a.len().min(b.len())).saturating_sub(20);
            fails.entry(&t.reg_id).or_insert_with(||format!("{:?} vs {:?}",a.chars().skip(pos).take(80).collect::<String>(),b.chars().skip(pos).take(80).collect::<String>()));bad+=1;
        }
    }
    println!("seeds {} failed {bad}",cases.len());
    for(n,diff)in fails.iter().take(18){println!("{n} {diff}")}
    assert_eq!(bad,0);
}
