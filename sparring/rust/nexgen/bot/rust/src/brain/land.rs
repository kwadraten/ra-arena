use super::*;
use std::{cmp::Reverse,collections::BinaryHeap,sync::{Arc,Mutex,OnceLock}};

// UnitFacts works with the sea survey's land labels. Factory exit movement
// has different bridge/transport and endpoint semantics.
struct CellInfo{
    land:bool,bridge:bool,height:i32,mask:u32,tunnel:Option<Pos>,
}
struct Routes{
    native:Option<StaticGraph>,edges:Vec<Vec<(usize,f64)>>
}
type Field=Arc<Vec<f64>>;
pub(super) struct Survey{
    nodes:Vec<CellInfo>,
    graphs:[OnceLock<Routes>;2],
    fields:Mutex<HashMap<(Pos,bool),Field>>,
}
impl Survey{
    pub fn new(map:&NavalMapQuery)->Self{
        let nodes=map.cells.iter().map(|o|CellInfo{
            land:o.land&&!o.bridge,bridge:o.bridge,height:if o.bridge{o.bridge_level}else{o.level},
            mask:o.land_edges,tunnel:o.tunnel.then_some((o.tunnel_x,o.tunnel_y))
        }).collect();
        Self{nodes,graphs:Default::default(),fields:Default::default()}
    }
    fn present(&self,i:usize,repaired:bool)->bool{
        let c=&self.nodes[i];c.land||repaired&&c.bridge
    }
    fn index(&self,nav:&Nav,p:Pos,repaired:bool)->Option<usize>{
        nav.idx.get(&p).map(|&i|i as usize).filter(|&i|self.present(i,repaired))
    }
    fn endpoints(&self,nav:&Nav,p:Pos,repaired:bool)->Vec<(usize,f64)>{
        if let Some(i)=self.index(nav,p,repaired){return vec![(i,0.)]}
        let mut ends=Vec::new();
        for r in 1i32..=3{
            for dx in -r..=r{for dy in -r..=r{
                if dx.abs().max(dy.abs())!=r{continue}
                if let Some(i)=self.index(nav,(p.0+dx,p.1+dy),repaired){
                    ends.push((i,(dx as f64).hypot(dy as f64)));
                }
            }}
            if !ends.is_empty(){break}
        }
        ends
    }
    fn build(&self,nav:&Nav,repaired:bool)->Routes{
        let mut edges=vec![vec![];self.nodes.len()];
        for (i,&(x,y))in nav.cells.iter().enumerate(){
            if !self.present(i,repaired){continue}
            let c=&self.nodes[i];
            for (d,(dx,dy))in DIR.into_iter().enumerate(){
                let Some(j)=self.index(nav,(x+dx,y+dy),repaired)else{continue};
                let b=&self.nodes[j];
                let allowed=if repaired&&(c.bridge||b.bridge){c.height.abs_diff(b.height)<=1}
                    else{c.mask&(1<<d)!=0&&b.mask&(1<<((d+4)%8))!=0};
                if allowed{edges[i].push((j,if dx*dy==0{1.}else{std::f64::consts::SQRT_2}));}
            }
            if let Some(q)=c.tunnel{
                if let Some(j)=self.index(nav,q,repaired){
                    edges[i].push((j,(f64::from(q.0-x)).hypot(f64::from(q.1-y))));
                }
            }
        }
        Routes{native:nav.static_graph(&edges).ok(),edges}
    }
    pub fn field(&self,nav:&Nav,start:Pos,repaired:bool)->Field{
        let key=(start,repaired);
        if let Some(field)=self.fields.lock().unwrap().get(&key){return field.clone()}
        let graph=self.graphs[repaired as usize].get_or_init(||self.build(nav,repaired));
        let initial=self.endpoints(nav,start,repaired);
        let result=Arc::new(graph.native.as_ref().and_then(|g|g.distances(&initial,&[]).ok().map(|r|r.0))
            .unwrap_or_else(||graph.heap(&initial)));
        let mut fields=self.fields.lock().unwrap();
        if fields.len()>=32{fields.clear();}
        fields.insert(key,result.clone());
        result
    }
    pub fn at(&self,nav:&Nav,field:&[f64],end:Pos,repaired:bool)->f64{
        if let Some(i)=self.index(nav,end,repaired){return field[i]}
        self.endpoints(nav,end,repaired).into_iter().map(|(i,d)|field[i]+d).fold(f64::INFINITY,f64::min)
    }
    pub fn distance(&self,nav:&Nav,start:Pos,end:Pos,repaired:bool)->f64{
        self.at(nav,&self.field(nav,start,repaired),end,repaired)
    }
}
impl Routes{
    fn heap(&self,initial:&[(usize,f64)])->Vec<f64>{
        let mut ds=vec![f64::INFINITY;self.edges.len()];let mut queue=BinaryHeap::new();
        for &(i,d)in initial{ds[i]=d;queue.push(Reverse((d.to_bits(),i)));}
        while let Some(Reverse((x,i)))=queue.pop(){
            let d=f64::from_bits(x);if ds[i]!=d{continue}
            for &(j,c)in &self.edges[i]{
                if ds[j]>d+c{ds[j]=d+c;queue.push(Reverse((ds[j].to_bits(),j)));}
            }
        }
        ds
    }
}

#[cfg(test)]
pub(in crate::brain) fn cases()->Option<Vec<serde_json::Value>>{
    let root=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE")?);
    let f=std::fs::File::open(root.join("land.json.gz")).unwrap();
    Some(serde_json::from_reader(flate2::read::GzDecoder::new(f)).unwrap())
}
#[test]
fn capture_distances(){
    use prost::Message;
    use serde_json::from_value as read;
    let Some(data)=cases()else{return};
    let root=std::path::PathBuf::from(std::env::var_os("NX_EVIDENCE").unwrap());
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let mut checks=0;let mut old=0;
    for row in data[0].as_array().unwrap(){
        let name=row[0].as_str().unwrap();
        let file=if name=="bridges"{root.join("bridges.pb")}else{root.join("rooms").join(name).join("map.pb")};
        let q=NavalMapQuery::decode(&*std::fs::read(file).unwrap()).unwrap();
        let nav=Nav::new(&game,&q).unwrap();let survey=Survey::new(&q);
        let points:Vec<Pos>=read(row[1].clone()).unwrap();
        for (flag,start,expected)in read::<Vec<(bool,Pos,Vec<Option<f64>>)>>(row[2].clone()).unwrap(){
            let before=nav.route(start,&[]);
            let field=survey.field(&nav,start,flag);
            let graph=survey.graphs[flag as usize].get().unwrap();
            assert!(graph.native.is_some());
            let slow=graph.heap(&survey.endpoints(&nav,start,flag));
            for (&point,want)in points.iter().zip(expected){
                let wanted=want.unwrap_or(f64::INFINITY);
                let same=|x:f64|x==wanted||(x-wanted).abs()<1e-8;
                if !same(nav.at(&before,point)){old+=1;}
                for got in [survey.at(&nav,&field,point,flag),survey.at(&nav,&slow,point,flag),survey.distance(&nav,start,point,flag)]{
                    assert!(same(got),"{name} {flag} {start:?}->{point:?} {got} want {wanted}");
                }
                checks+=1;
            }
        }
    }
    eprintln!("capture paths {checks} old navigation differed {old}");
    assert_eq!(checks,22948);assert!(old>0);
}

#[test]
fn map24_cache_boundary_native_and_heap(){
    use prost::Message;
    let Some(root)=std::env::var_os("NX_EVIDENCE")else{return};
    let file=std::path::PathBuf::from(root).join("resume24/map24b/0.pb");
    let map=NavalMapQuery::decode(&*std::fs::read(file).unwrap()).unwrap();
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    let nav=Nav::new(&game,&map).unwrap();let survey=Survey::new(&map);
    let keys=map.cells.iter().filter(|c|c.land&&!c.bridge).map(|c|(c.x,c.y)).take(33).collect::<Vec<_>>();
    assert_eq!(keys.len(),33);
    let first=survey.field(&nav,keys[0],false);
    for &k in &keys[..32]{
        let current=survey.field(&nav,k,false);
        let orig=survey.graphs[0].get().unwrap().heap(&survey.endpoints(&nav,k,false));
        assert!(current.iter().zip(orig).all(|(a,b)|*a==b||(*a-b).abs()<1e-7));
    }
    assert_eq!(survey.fields.lock().unwrap().len(),32);
    assert!(Arc::ptr_eq(&first,&survey.field(&nav,keys[0],false)));
    let other=survey.field(&nav,keys[0],true);
    assert_eq!(survey.fields.lock().unwrap().len(),1);
    assert!(!Arc::ptr_eq(&first,&other));
    assert!(!Arc::ptr_eq(&first,&survey.field(&nav,keys[0],false)));
    assert_eq!(survey.fields.lock().unwrap().len(),2);
}
