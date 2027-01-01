use crate::wire::commands::NavalMapQuery;
use anyhow::{ensure, Result};
use libloading::Library;
use std::{collections::HashMap, ffi::c_void, path::Path};
pub type Pos = (i32, i32);
pub fn dist(a: Pos, b: Pos) -> i32 {
    (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)
}
pub const DIR: [Pos; 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];
type Graph = *mut c_void;
type Trace =
    unsafe extern "C" fn(*const i64, i32, i32, i32, i32, i32, i32, i32, i32, i32, i32) -> i32;
type Create = unsafe extern "C" fn(i32, *const i32, *const i32, *const f64, i32) -> Graph;
type Destroy = unsafe extern "C" fn(Graph);
type Distances = unsafe extern "C" fn(
    Graph,
    *const i32,
    *const f64,
    i32,
    *const i32,
    i32,
    *mut f64,
    *mut i32,
    i32,
) -> i32;
pub struct Nav {
    _path: std::sync::Arc<Library>,
    _terrain: Library,
    graph: Graph,
    destroy: Destroy,
    distances: Distances,
    trace: Trace,
    pub idx: HashMap<Pos, i32>,
    pub cells: Vec<Pos>,
    pub water: Vec<bool>,
    pub land: Vec<bool>,
    pub adjacency: Vec<Vec<i32>>,
    grid: Vec<[i64; 5]>,
    offset: Pos,
    w: i32,
    h: i32,
}
// path_graph_distances_masked uses an immutable graph and caller-local storage.
unsafe impl Sync for Nav {}
// SAFETY: path_kernel.cpp:18,310-326 owns its vector data by value. Creation
// copies the inputs and destroy only deletes that graph. There is no thread
// affinity; the owning Library remains loaded until after Nav::drop.
unsafe impl Send for Nav {}
impl Drop for Nav {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.graph) }
    }
}
impl Nav {
    pub fn new(game: &Path, map: &NavalMapQuery) -> Result<Self> {
        let dir = game.join("../bot/ai/combat").canonicalize()?;
        let (path, terrain, create, destroy, distances, trace) = unsafe {
            let p = Library::new(dir.join("path_kernel.so"))?;
            let t = Library::new(dir.join("terrain_kernel.so"))?;
            ensure!(
                p.get::<unsafe extern "C" fn() -> i32>(b"path_kernel_version")?() == 21,
                "unsupported path kernel"
            );
            let create = *p.get::<Create>(b"path_graph_create")?;
            let destroy = *p.get::<Destroy>(b"path_graph_destroy")?;
            let distances = *p.get::<Distances>(b"path_graph_distances_masked")?;
            let trace = *t.get::<Trace>(b"combat_terrain_trace")?;
            (p, t, create, destroy, distances, trace)
        };
        let cells: Vec<_> = map.cells.iter().map(|c| (c.x, c.y)).collect();
        let idx: HashMap<_, _> = cells
            .iter()
            .enumerate()
            .map(|(i, &p)| (p, i as i32))
            .collect();
        ensure!(map.width<=1024 && map.height<=1024 && cells.len()<=1024*1024,"map dimensions");
        // Trace the published cells. An offset or cropped map need not
        // start at zero, and a snapshot can omit the nominal dimensions.
        let first=cells.first().copied().unwrap_or_default();
        let (mut left,mut top)=first;
        let (mut right,mut bottom)=first;
        for &(x,y) in &cells {
            left=left.min(x);top=top.min(y);
            right=right.max(x);bottom=bottom.max(y);
        }
        let width=i64::from(right)-i64::from(left)+1;
        let height=i64::from(bottom)-i64::from(top)+1;
        ensure!(width<=2048 && height<=2048 && left>-(1<<30) && top>-(1<<30)
            && right<(1<<30) && bottom<(1<<30),"terrain bounds");
        let (w,h)=(width as i32,height as i32);
        let mut grid = vec![[0i64; 5]; (w * h) as usize];
        let (mut off, mut dest, mut cost) = (vec![0], vec![], vec![]);
        let mut adjacency = vec![];
        let land: Vec<_> = map
            .cells
            .iter()
            .map(|c| c.land || c.bridge_passable || c.tunnel)
            .collect();
        let water = map.cells.iter().map(|c| c.water).collect();
        for c in &map.cells {
            let edges = if c.bridge_passable {
                c.bridge_land_edges | c.land_edges
            } else {
                c.land_edges
            };
            grid[((c.y-top)*w + (c.x-left)) as usize] = [
                1,
                c.level as i64,
                c.bridge as i64,
                c.bridge_level as i64,
                ((c.land_edges | c.transport_edges)&255) as i64,
            ];
            let begin = dest.len();
            for (j, &(dx, dy)) in DIR.iter().enumerate() {
                if edges & (1 << j) == 0 {
                    continue;
                }
                if let Some(&id) = idx.get(&(c.x + dx, c.y + dy)) {
                    if land[id as usize] {
                        dest.push(id);
                        cost.push(if j % 2 == 0 {
                            1.
                        } else {
                            std::f64::consts::SQRT_2
                        });
                    }
                }
            }
            if c.tunnel {
                if let Some(&id) = idx.get(&(c.tunnel_x, c.tunnel_y)) {
                    dest.push(id);
                    cost.push((dist((c.x, c.y), (c.tunnel_x, c.tunnel_y)) as f64).sqrt());
                }
            }
            off.push(dest.len() as i32);
            adjacency.push(dest[begin..].to_vec());
        }
        let graph = unsafe {
            create(
                cells.len() as i32,
                off.as_ptr(),
                dest.as_ptr(),
                cost.as_ptr(),
                dest.len() as i32,
            )
        };
        ensure!(!graph.is_null(), "graph creation");
        Ok(Self {
            _path: std::sync::Arc::new(path),
            _terrain: terrain,
            graph,
            destroy,
            distances,
            trace,
            idx,
            cells,
            land,
            water,
            adjacency,
            grid,
            offset:(left,top),
            w,
            h,
        })
    }
    pub fn route(&self, start: Pos, blocked: &[i32]) -> Vec<f64> {
        self.routes(&[start], blocked)
    }
    pub fn routes(&self, starts: &[Pos], blocked: &[i32]) -> Vec<f64> {
        let n = self.cells.len();
        let mut costs = vec![f64::INFINITY; n];
        let mut order = vec![0; n];
        let ids: Vec<_> = starts
            .iter()
            .filter_map(|p| self.idx.get(p).copied())
            .collect();
        if !ids.is_empty() {
            let base = vec![0.0; ids.len()];
            let ret = unsafe {
                (self.distances)(
                    self.graph,
                    ids.as_ptr(),
                    base.as_ptr(),
                    ids.len() as i32,
                    blocked.as_ptr(),
                    blocked.len() as i32,
                    costs.as_mut_ptr(),
                    order.as_mut_ptr(),
                    n as i32,
                )
            };
            if ret < 0 {
                costs.fill(f64::INFINITY)
            }
        }
        costs
    }
    pub fn at(&self, field: &[f64], p: Pos) -> f64 {
        self.idx
            .get(&p)
            .and_then(|&i| field.get(i as usize))
            .copied()
            .unwrap_or(f64::INFINITY)
    }
    pub fn valid(&self, p: Pos, sea: bool) -> bool {
        self.idx.get(&p).is_some_and(|&i| {
            if sea {
                self.water[i as usize]
            } else {
                self.land[i as usize]
            }
        })
    }
    pub fn level(&self,p:Pos)->Option<i64>{
        let p=(p.0.checked_sub(self.offset.0)?,p.1.checked_sub(self.offset.1)?);
        if p.0<0||p.1<0||p.0>=self.w||p.1>=self.h{return None}
        let cell=&self.grid[(p.1*self.w+p.0)as usize];
        (cell[0]!=0).then_some(cell[1])
    }
    pub fn cliff(&self, a: Pos, b: Pos, aa: bool, bb: bool) -> bool {
        self.effect(a,b,aa,bb)&1 != 0
    }
    pub fn effect(&self, a: Pos, b: Pos, aa: bool, bb: bool) -> i32 {
        unsafe {
            (self.trace)(
                self.grid.as_ptr() as _,
                self.w,
                self.h,
                self.offset.0,
                self.offset.1,
                a.0,
                a.1,
                aa as _,
                b.0,
                b.1,
                bb as _,
            ).max(0)
        }
    }
}

// Alternate graphs must not share the vehicle edge table. The same DLL
// accepts the reciprocal guard masks and the economic land topology.
type Capped = unsafe extern "C" fn(Graph,i32,i32,i32,*mut f64)->i32;
pub(crate) struct StaticGraph{
    _path:std::sync::Arc<Library>,
    graph:Graph,n:usize,drop_graph:Destroy,masked:Distances,point:Capped,
}
// SAFETY: path_kernel.cpp 310-415 copies the CSR arrays at creation. The
// handle is immutable, the queues are local and its owner outlives every read.
unsafe impl Sync for StaticGraph{}
unsafe impl Send for StaticGraph{}
impl Drop for StaticGraph{
    fn drop(&mut self){unsafe{(self.drop_graph)(self.graph)}}
}
impl Nav{
    pub(crate) fn static_graph(&self,edges:&[Vec<(usize,f64)>])->Result<StaticGraph>{
        ensure!(!edges.is_empty()&&edges.len()<=i32::MAX as usize,"graph size");
        let(mut offsets,mut target,mut weights)=(vec![0],vec![],vec![]);
        for row in edges{
            for &(q,w)in row{
                ensure!(q<edges.len()&&w.is_finite()&&w>=0.,"invalid graph edge");
                target.push(q as i32);weights.push(w);
            }
            offsets.push(i32::try_from(target.len())?);
        }
        let (graph,point)=unsafe{
            let create=*self._path.get::<Create>(b"path_graph_create")?;
            let cap=*self._path.get::<Capped>(b"path_graph_distance_capped")?;
            (create(edges.len()as i32,offsets.as_ptr(),target.as_ptr(),weights.as_ptr(),target.len()as i32),cap)
        };
        ensure!(!graph.is_null(),"static graph allocation");
        Ok(StaticGraph{_path:self._path.clone(),graph,n:edges.len(),drop_graph:self.destroy,masked:self.distances,point})
    }
}
impl StaticGraph{
    pub fn distances(&self,initial:&[(usize,f64)],blocked:&[i32])->Result<(Vec<f64>,Vec<i32>)>{
        let mut result=vec![f64::INFINITY;self.n];
        if initial.is_empty(){return Ok((result,vec![]))}
        let valid=|i:i32|(i as usize)<self.n;
        ensure!(initial.iter().all(|&(i,x)|i<self.n&&x.is_finite()&&x>=0.)&&blocked.iter().copied().all(valid),"invalid node");
        let (ids,cost):(Vec<_>,Vec<_>)=initial.iter().map(|&(i,x)|(i as i32,x)).unzip();
        let mut order=vec![0;self.n];
        let count=unsafe{(self.masked)(self.graph,ids.as_ptr(),cost.as_ptr(),i32::try_from(ids.len())?,
            blocked.as_ptr(),i32::try_from(blocked.len())?,result.as_mut_ptr(),order.as_mut_ptr(),self.n as i32)};
        ensure!((count as usize)<=self.n,"static graph route failure");
        order.truncate(count as usize);
        Ok((result,order))
    }
    pub fn capped(&self,a:usize,b:usize,cap:i32)->Result<f64>{
        ensure!(a<self.n&&b<self.n,"unknown land vertex");
        let mut d=0.;
        let status=unsafe{(self.point)(self.graph,a as i32,b as i32,cap.clamp(-1,self.n as i32),&mut d)};
        ensure!(status>=0,"static capped route failure");
        Ok(if status>0{d}else{f64::INFINITY})
    }
}

#[cfg(test)]
#[test]
fn terrain_uses_cell_extents_when_origin_or_dimensions_are_missing() {
    use crate::wire::commands::NavalTerrainCell;
    let game=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../YURI");
    for start in [-1,0,12] {
        let mut map=NavalMapQuery::default();
        for dx in 0..2 {
            map.cells.push(NavalTerrainCell{x:start+dx,level:2*dx,bridge_level:2*dx,land:true,..Default::default()});
        }
        let nav=Nav::new(&game,&map).unwrap();
        assert_eq!(nav.level((start,0)),Some(0));
        assert_eq!(nav.level((start+1,0)),Some(2));
        assert_eq!(nav.level((start-1,0)),None);
        assert_eq!(nav.effect((start,0),(start+1,0),false,false),5);
        assert_eq!(nav.effect((start+1,0),(start+1,0),false,false),4);
    }
}
