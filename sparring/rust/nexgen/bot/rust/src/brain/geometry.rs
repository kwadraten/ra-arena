use super::*;
use std::{cmp::Reverse,collections::BinaryHeap,sync::{Arc,Mutex}};

// The commander's land grid and the unit movement graph have distinct meanings.
// Full fields retain exact distances and are refreshed on field reads.
// The cap only limits point queries without an existing source field.
#[derive(Default)]
pub(super) struct Geometry {
    static_field:std::sync::OnceLock<Option<StaticGraph>>,
    index:HashMap<Pos,usize>,
    pos:Vec<Pos>,
    components:Vec<usize>,
    edges:Vec<Vec<(usize,f64)>>,
    cached:Mutex<indexmap::IndexMap<usize,Arc<Vec<f64>>>>,
}
pub(super) struct Land<'a>{
    grid:&'a Geometry,
    distances:Option<Arc<Vec<f64>>>,
}
impl Geometry {
    pub fn new(passable:&HashSet<Pos>)->Self{
        let mut pos=passable.iter().copied().collect::<Vec<_>>();
        pos.sort_unstable();
        let index:HashMap<_,_>=pos.iter().copied().enumerate().map(|(i,p)|(p,i)).collect();
        // Use the reference's OCTILE_STEPS order here. DIR indexes native edge masks elsewhere.
        const STEPS:[Pos;8]=[(-1,-1),(-1,0),(-1,1),(0,-1),(0,1),(1,-1),(1,0),(1,1)];
        let edges:Vec<Vec<(usize,f64)>>=pos.iter().map(|&(x,y)|STEPS.iter().filter_map(|&(dx,dy)|{
            index.get(&(x+dx,y+dy)).map(|&j|(j,if dx*dy==0{1.}else{std::f64::consts::SQRT_2}))
        }).collect()).collect();
        let mut components=vec![usize::MAX;pos.len()];
        for i in 0..pos.len(){
            if components[i]!=usize::MAX{continue}
            components[i]=i;
            let mut stack=vec![i];
            while let Some(j)=stack.pop(){
                for &(k,_)in &edges[j]{if components[k]==usize::MAX{components[k]=i;stack.push(k);}}
            }
        }
        Self{pos,index,edges,components,cached:Default::default(),static_field:Default::default()}
    }
    pub fn capped(&self,nav:&Nav,a:Pos,b:Pos,limit:i32)->(f64,bool){
        let Some((i,j))=self.nearest(a).zip(self.nearest(b))else{return (f64::INFINITY,false)};
        if self.components[i]!=self.components[j]{return (f64::INFINITY,true)}
        if i==j{return (0.,false)}
        if let Some(values)=self.cached.lock().unwrap().get(&i){return (values[j],false)}
        let cap=self.static_field.get_or_init(||nav.static_graph(&self.edges).ok());
        if let Some(value)=cap.as_ref().and_then(|g|g.capped(i,j,limit).ok()){
            if value.is_finite(){return (value,false)}
            let dx=self.pos[i].0.abs_diff(self.pos[j].0);
            let dy=self.pos[i].1.abs_diff(self.pos[j].1);
            return (dx.max(dy)as f64+(std::f64::consts::SQRT_2-1.)*dx.min(dy)as f64,false)
        }
        (self.compute(i,limit.max(0)as usize)[j],false)
    }
    pub fn component(&self,p:Pos)->Option<usize>{
        self.index.get(&p).map(|&i|self.components[i])
    }
    fn nearest(&self,(x,y):Pos)->Option<usize>{
        if let Some(&i)=self.index.get(&(x,y)){return Some(i)}
        for r in 1..=6 {for i in x-r..=x+r{for j in y-r..=y+r{
            if let Some(&k)=self.index.get(&(i,j)){return Some(k)}
        }}}
        None
    }
    pub fn from(&self,p:Pos)->Land<'_>{
        let distances=self.nearest(p).map(|i|{
            let lookup=|cache:&mut indexmap::IndexMap<usize,Arc<Vec<f64>>>|{
                let index=cache.get_index_of(&i)?;
                let last=cache.len()-1;
                if index!=last{cache.move_index(index,last);}
                Some(cache[last].clone())
            };
            if let Some(hit)=lookup(&mut self.cached.lock().unwrap()){return hit}
            let d=Arc::new(self.compute(i,usize::MAX));
            let mut cache=self.cached.lock().unwrap();
            // Another thread may have published this source during the search.
            if let Some(hit)=lookup(&mut cache){return hit}
            if cache.len()>=40{cache.shift_remove_index(0);}
            cache.insert(i,d.clone());
            d
        });
        Land{grid:self,distances}
    }
    fn compute(&self,start:usize,limit:usize)->Vec<f64>{
        let mut d=vec![f64::INFINITY;self.pos.len()];
        let mut queue=BinaryHeap::new();
        d[start]=0.;
        queue.push(Reverse((0u64,start)));
        let mut tail=Vec::new();
        let mut count=0;
        while let Some(Reverse((bits,i)))=queue.pop(){
            let v=f64::from_bits(bits);
            if v!=d[i]{continue}
            if count>limit{tail.push(i)}
            count+=1;
            for &(j,cost) in &self.edges[i]{
                if v+cost<d[j]{d[j]=v+cost;queue.push(Reverse((d[j].to_bits(),j)));}
            }
        }
        for j in tail {
            let x=self.pos[j].0.abs_diff(self.pos[start].0);
            let y=self.pos[j].1.abs_diff(self.pos[start].1);
            d[j]=x.max(y) as f64+(std::f64::consts::SQRT_2-1.)*x.min(y) as f64;
        }
        d
    }
}
impl Land<'_>{
    pub fn distance(&self,p:Pos)->f64{
        self.distances.as_ref().and_then(|d|self.grid.nearest(p).map(|i|d[i])).unwrap_or(f64::INFINITY)
    }
    pub fn reachable(&self,p:Pos)->bool{
        self.distances.as_ref().is_none_or(|d|self.grid.nearest(p).is_none_or(|i|d[i].is_finite()))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn disconnected_and_capped_queries(){
        let g=Geometry::new(&[(0,0),(0,1),(1,2),(2,1),(2,0),(10,0)].into());
        let land=g.from((0,0));
        assert!(!land.reachable((10,0)));
        assert!(land.reachable((100,0)) && land.distance((100,0)).is_infinite());
        assert!(land.distance((2,0))>4.);
        assert_eq!(g.compute(0,1)[g.index[&(2,0)]],2.);
        assert_eq!(land.distance((-1,-1)),0.);
    }
}

#[cfg(test)]
#[test]
fn geo26_field_history(){
    use serde_json::{Value,json};
    use std::{fs,path::PathBuf};
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let dir=PathBuf::from(root).join("双对话续工_20261227/A/geo26");
    let (w,_)=directions::tests::replay_setup().unwrap();
    let load=|file:&str|serde_json::from_slice::<Value>(&fs::read(dir.join(file)).unwrap()).unwrap();
    let xy=|v:&Value|super::situation::grid((f64::from_bits(v[0].as_u64().unwrap()),f64::from_bits(v[1].as_u64().unwrap())));
    let pos=|v:&Value|serde_json::from_value::<Pos>(v.clone()).unwrap();
    let mut bad=vec![];let mut counts=[0usize;5];let mut samples=vec![];
    let maps=load("maps.json");let more=load("more.json");
    for (k,map) in maps.as_array().unwrap().iter().chain(more.as_array().unwrap()).enumerate(){
        let cells:Vec<Pos>=serde_json::from_value(map["cells"].clone()).unwrap();
        let g=Geometry::new(&cells.iter().copied().collect());
        if map["native"]==false{assert!(g.static_field.set(None).is_ok());}
        for (i,q) in map["ops"].as_array().unwrap().iter().enumerate(){
            if q[0]=="cap"{
                let result=g.capped(&w.nav,xy(&q[1]),xy(&q[2]),q[3].as_i64().unwrap()as i32);
                counts[usize::from(q[5]!=0)]+=1;
                if q[4]!=result.0.to_bits(){bad.push(json!(["cap",k,i,q[4],result.0.to_bits()]));}
            }else{
                let field=g.from(xy(&q[1]));
                let mut actual=cells.iter().filter_map(|&p|{let d=field.distance(p);d.is_finite().then_some((p,d.to_bits()))}).collect::<Vec<_>>();
                let mut expected:Vec<(Pos,u64)>=serde_json::from_value(q[2].clone()).unwrap();expected.sort_unstable();actual.sort_unstable();
                counts[2]+=1;counts[3]+=actual.len();
                if actual!=expected{bad.push(json!(["field",k,i]));}
            }
            let cache=g.cached.lock().unwrap();
            let slot=if q[0]=="cap"{5}else{3};
            if q[slot]!=cache.len(){bad.push(json!(["size",k,i]));}
            if let Some(order)=q.get(slot+1){
                let keys=cache.keys().map(|&id|g.pos[id]).collect::<Vec<_>>();
                if *order!=json!(keys){bad.push(json!(["order",k,i]));}
            }
        }
    }
    for map in load("history.json").as_array().unwrap(){
        let n=map["size"].as_i64().unwrap()as i32;
        let cells=(0..n).flat_map(|x|(0..n).map(move|y|(x,y))).filter(|&(x,y)|x!=n/2||y==n-1).collect();
        let g=Geometry::new(&cells);
        assert_eq!(map["cells"],g.pos.len());
        for (i,q)in map["ops"].as_array().unwrap().iter().enumerate(){
            let from=pos(&q[1]);let to=pos(&q[2]);
            let actual=if q[0]=="cap"{g.capped(&w.nav,from,to,q[3].as_i64().unwrap()as i32).0}else{g.from(from).distance(to)};
            let keys=g.cached.lock().unwrap().keys().map(|&k|g.pos[k]).collect::<Vec<_>>();
            if q[4]!=actual.to_bits(){bad.push(json!(["history",n,i,q[4],actual.to_bits()]));}
            if q[5]!=json!(keys){bad.push(json!(["lru",n,i,keys.len()]));}
            samples.push(json!([n,i,actual,keys.len()]));counts[4]+=1;
        }
    }
    if let Some(path)=std::env::var_os("NX_GEO26_RESULT"){
        fs::write(path,serde_json::to_vec(&json!({"diff":bad,"counts":counts,"history":samples})).unwrap()).unwrap();
    }
    assert_eq!(counts,[9100,376,614,134024,151]);
    assert!(bad.is_empty(),"{} differences, first {:?}",bad.len(),bad.first());
}

#[cfg(test)]
#[test]
fn static_route_inputs(){
    use serde_json::{Value,from_value};
    let Some((w,dir))=directions::tests::replay_setup()else{return};
    let mut n=[0;5];
    for row in directions::tests::march_data(&dir,"static"){
        let edges:Vec<Vec<(usize,f64)>>=from_value(row[1].clone()).unwrap();
        let g=w.nav.static_graph(&edges).unwrap();
        n[0]+=1;
        for r in row[2].as_array().unwrap(){
            let (initial,blocked,expected):(Vec<(usize,f64)>,Vec<i32>,Vec<(usize,f64)>)=from_value(r.clone()).unwrap();
            let (field,order)=g.distances(&initial,&blocked).unwrap();
            assert_eq!(field.iter().filter(|x|x.is_finite()).count(),expected.len());
            assert_eq!(order.len(),expected.len());
            for (&i,&(j,d))in order.iter().zip(&expected){
                assert_eq!(i as usize,j);
                assert_eq!(field[j],d);
            }
            n[1]+=1;n[2]+=expected.len();n[3]+=usize::from(!blocked.is_empty());
        }
        let check=|r:&Value|{
            let (a,b,cap,expected):(usize,usize,i32,Option<f64>)=from_value(r.clone()).unwrap();
            let got=g.capped(a,b,cap).unwrap();
            assert_eq!(got,expected.unwrap_or(f64::INFINITY));
        };
        let cases=row[3].as_array().unwrap();
        if row[0].as_str().unwrap().contains("thread_safe"){
            use rayon::prelude::*;
            cases.par_iter().for_each(check);
        }else{cases.iter().for_each(check)}
        n[4]+=cases.len();
    }
    println!("graphs queries items masked caps {n:?}");
    assert_eq!((n[0],n[1],n[4]),(166,623,3640));
}

#[test]
fn land_neighbors_follow_reference_discovery_order(){
    let cells=(-1..=1).flat_map(|x|(-1..=1).map(move|y|(x,y))).collect();
    let g=Geometry::new(&cells);
    let order=g.edges[g.index[&(0,0)]].iter().map(|&(k,_)|g.pos[k]).collect::<Vec<_>>();
    assert_eq!(order,[(-1,-1),(-1,0),(-1,1),(0,-1),(0,1),(1,-1),(1,0),(1,1)]);
}
