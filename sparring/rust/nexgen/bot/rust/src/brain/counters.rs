use super::*;
use indexmap::IndexMap;

type Goals=HashMap<(u32,String),i32>;

// UnitConfig reads both ends through number() before checking integrality.
// Keep wide bounds intact for overlap checks. Only a count actually observed
// in the current world is ever narrowed to the engine's integer type.
pub(super) fn band(row:&[String])->Result<(f64,f64,f64)>{
    use crate::config::config_float;
    let lo=config_float(cell(row,2))?;
    let hi=if cell(row,3).is_empty(){f64::INFINITY}else{config_float(cell(row,3))?};
    let rate=config_float(cell(row,5))?;
    anyhow::ensure!(lo>=1. && lo.fract()==0. && hi>=lo &&
        (hi.is_infinite() || hi.fract()==0.) && rate>=0., "invalid counter range");
    Ok((lo,hi,rate))
}
#[derive(Default,Clone)]
struct Sum{
    // Repeated products such as 0.07 * 100 must not round up to 8.
    // Each digit is a decimal place relative to 10^0.
    digits:BTreeMap<i32,i64>,
}
impl Sum{
    fn add(&mut self,n:f64,count:i32){
        if count<=0{return}
        let decimal=n.to_string();
        let (whole,fraction)=decimal.split_once('.').unwrap_or((&decimal,""));
        for (i,b)in whole.bytes().chain(fraction.bytes()).filter(u8::is_ascii_digit).enumerate(){
            let pos=whole.len()as i32-1-i as i32;
            *self.digits.entry(pos).or_default()+=i64::from(b-b'0')*i64::from(count);
        }
    }
    fn ceiling(&self)->i32{
        let mut carry=0;
        let mut more=false;
        for pos in self.digits.keys().next().copied().unwrap_or(0)..0{
            carry+=self.digits.get(&pos).copied().unwrap_or(0);
            more|=carry%10!=0;
            carry/=10;
        }
        for (&pos,&digit)in self.digits.range(0..){
            carry=carry.saturating_add(digit.saturating_mul(10i64.saturating_pow(pos as u32)));
        }
        carry.saturating_add(i64::from(more)).min(i64::from(i32::MAX))as i32
    }
}
pub(super) fn policies<'a>(table:&'a Data,countries:&profiles::Countries,country:&str,all:bool)->Vec<&'a Vec<String>>{
    let selected=if countries.registered(country)&&table.contains_key(country){Some(country)}else{countries.side(country)};
    let mut rows=selected.and_then(|s|table.get(s)).or_else(||table.get("Default")).map(|s|s.iter().collect::<Vec<_>>()).unwrap_or_default();
    if all{
        let mut seen:HashSet<_>=rows.iter().map(|r|cell(r,4)).collect();
        for (sheet,entries)in table{
            if !countries.registered(sheet){continue}
            let base=rows.len();
            rows.extend(entries.iter().filter(|row|!seen.contains(cell(row,4))));
            seen.extend(rows[base..].iter().map(|r|cell(r,4)));
        }
    }
    rows
}
#[cfg(test)]
fn targets(facts:&Facts,rows:&[&Vec<String>])->IndexMap<String,i32>{
    calculate(facts,rows,|s|facts.eval(s).is_some_and(|v|v!=0.))
}
pub(super) fn calculate(facts:&Facts,rows:&[&Vec<String>],passes:impl Fn(&str)->bool)->IndexMap<String,i32>{
    let mut by_source=IndexMap::<(&str,&str),Sum>::new();
    for &r in rows{
        let enemy=cell(r,1);
        let name=cell(r,4);
        let condition=cell(r,6);
        if !condition.is_empty()&&condition!="/"&&!passes(condition){continue}
        let count=facts.hostile(enemy);
        let Ok((lo,hi,rate))=band(r)else{continue};
        let n=(f64::from(count).min(hi)-lo+1.).max(0.) as i32;
        // Retain even empty target keys for workbook parity. Production
        // still needs a registered unit or an actual passenger recipe.
        by_source.entry((enemy,name)).or_default().add(rate,n);
    }
    let mut result=IndexMap::<String,i32>::new();
    for ((_,unit),value)in by_source{
        let n=result.entry(unit.to_owned()).or_default();
        *n=n.saturating_add(value.ceiling());
    }
    result
}
impl Brain{
    pub(super) fn air_goals(&self)->Goals{
        self.counter_targets.iter().map(|(n,&cnt)|((self.ptr,n.clone()),cnt)).collect()
    }
}
#[cfg(test)]
#[test]
fn counter26_text_numbers_and_empty_keys(){
    let row=|lo:&str,hi:&str,name:&str,rate:&str|["","X",lo,hi,name,rate,""].map(str::to_owned).to_vec();
    let accepts=|rows:Vec<Vec<String>>|{
        let mut data=Data::new();
        data.insert("Arabs".into(),rows);
        production::Policy::read(&Data::new(),&data).is_ok()
    };
    let mut facts=Facts::default();
    facts.enemy.insert("X",3);
    for (lo,hi,rate) in [("2.0","3e0","７.２５"),("２e０","٣.0","7.2_5"),
                          ("+2_0e-1","100000000000","７２５e-２")]{
        let rule=row(lo,hi,"HTK",rate);
        assert!(accepts(vec![rule.clone()]));
        assert_eq!(targets(&facts,&[&rule])["HTK"],15);
    }
    let empty=row("1","","","0.07");
    let silent=row("4","","HTK","2");
    let seen=targets(&facts,&[&empty,&silent]);
    assert_eq!((seen[""],seen["HTK"]),(1,0));
    assert!(!accepts(vec![row("1","2.0","HTK","1"),row("2e0","","HTK","2")]));
    assert!(accepts(vec![row("1","2.0","HTK","1"),row("3e0","","HTK","2")]));
    for (lo,hi,rate) in [("0","","1"),("1.5","","1"),("1","2.5","1"),("2","1","1"),
        ("1","inf","1"),("1","","nan"),("1","","-0.01"),("1","","7._25"),
        ("1","","1e400"),("1","",""),("","","2"),("²","","1")]{
        assert!(!accepts(vec![row(lo,hi,"HTK",rate)]));
    }
}

#[cfg(test)]
#[test]
fn counter_by_source_and_rule(){
    use directions::tests::{replay_setup,march_data};
    use serde_json::{json,Value,from_value};
    fn decode<T:serde::de::DeserializeOwned>(x:&Value)->T{from_value(x.clone()).unwrap()}
    let Some((w,dir))=replay_setup()else{return};
    let data=march_data(&dir,"counters");
    let mut errors=0;
    for group in 0..2{
        for row in data[group].as_array().unwrap(){
            let mut facts=Facts::default();
            let counts=decode::<HashMap<String,i32>>(&row[if group==0{2}else{1}]);
            facts.enemy=counts.iter().map(|(k,&n)|(k.as_str(),n)).collect();
            let fixture;
            let (rules,expected)=if group==0{
                if let Some(flag)=row[3].as_bool(){facts.vars.insert("NoEnemyLandConnection",flag as u8 as f64);}
                (policies(&w.cfg.counter,&w.catalog.countries,row[0].as_str().unwrap(),row[1]==true),&row[4])
            }else{
                facts.vars.insert("NoEnemyLandConnection",1.);
                let rate=row[0].as_f64().unwrap();
                let entry=|s:&str,min:&str,max:&str,name:&str,a:f64,test:&str|vec!["".into(),s.to_owned(),min.into(),max.into(),name.into(),a.to_string(),test.into()];
                fixture=[entry("X","1","4","A",rate,""),entry("X","5","","A",rate/2.,""),entry("Y","1","","A",0.05,""),entry("Y","1","","B",1.25,"NoEnemyLandConnection")];
                (fixture.iter().collect(),&row[2])
            };
            let got:HashMap<_,_>=targets(&facts,&rules).into_iter().collect();
            if &json!(got)!=expected{
                errors+=1;if errors<=4{println!("{row} produced {got:?}");}
            }
        }
    }
    assert_eq!(data[0].as_array().unwrap().len(),6276);assert_eq!(data[1].as_array().unwrap().len(),72);
    println!("6276 policy comparisons + 72 changed rates, differences={errors}");
    assert_eq!(errors,0);
}

#[cfg(test)]
#[test]
fn producing_house_counts_before_detection(){
    use super::directions::tests::{replay_setup,march_data};
    use prost::Message;
    let Some((w,dir))=replay_setup()else{return};
    let mut mismatches=0;
    let mut checked=0;
    let intel=crate::special::Intel::default();
    for row in march_data(&dir,"situation"){
        let s=GameState::decode(&*std::fs::read(dir.join(row[1].as_str().unwrap())).unwrap()).unwrap();
        let snap=Snap::new(&intel,&w,&s,&[],[0;4],0,vec![]);
        let h=s.houses.iter().find(|h|h.array_index==row[2]["seat"]).unwrap();
        let v=View::build(&snap,h);
        let counts=serde_json::json!(v.facts.enemy);
        if counts!=row[2]["counts"]{
            if mismatches<3{println!("seat {} f{} {} / {}",h.array_index,v.f,counts,row[2]["counts"]);}
            mismatches+=1;
        }
        checked+=1;
    }
    println!("strategic enemy counts before detection, {checked} snapshots, {mismatches} divergent");
    assert!(checked>=219);
    assert_eq!(mismatches,0);
}
