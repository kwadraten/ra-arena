use super::*;
use std::{cell::{Cell,RefCell},ffi::c_void};
use crate::brain::{battle::Slice,directions::tests::replay_setup};

thread_local!{
    static INVOKE:Cell<Option<Slice>>=const{Cell::new(None)};
    static COUNTS:Cell<[u64;4]>=const{Cell::new([0;4])};
    static FAULT:Cell<i32>=const{Cell::new(0)};
    static TRACE:RefCell<Vec<Value>>=const{RefCell::new(Vec::new())};
}
// Observe actual consumption at the existing native boundary, without
// substituting generated HP, random values or stopping decisions.
unsafe extern "C" fn observe(handle:*mut c_void,clock:*mut f64,end:f64,n:i32,
    a:*const f64,na:i32,b:*const f64,nb:i32,s:*mut f64,t:*mut f64,used:*mut i32)->i32{
    match FAULT.with(Cell::get){
        1=>return -1,
        2=>return 0,
        3=>unsafe{*used=na+1;*used.add(2)=1;return 1},
        _=>{}
    }
    let Some(real)=INVOKE.with(Cell::get)else{return -7};
    let before=unsafe{(*clock).to_bits()};
    let rc=unsafe{real(handle,clock,end,n,a,na,b,nb,s,t,used)};
    if rc>=0 {
        let counts=unsafe{[*used,*used.add(1),*used.add(2)]};
        if (0..=na).contains(&counts[0]) && (0..=nb).contains(&counts[1]){
            let bits=|p:*const f64,k:i32|unsafe{std::slice::from_raw_parts(p,k as usize)}
                .iter().map(|x|x.to_bits()).collect::<Vec<_>>();
            let after=unsafe{(*clock).to_bits()};
            TRACE.with_borrow_mut(|v|v.push(json!([before,after,end.to_bits(),n,na,nb,counts,rc,
                bits(a,counts[0]),bits(b,counts[1])])));
        }
    }
    COUNTS.with(|x|{
        let mut value=x.get();value[3]+=1;
        for (k,v)in value[..3].iter_mut().enumerate(){*v+=unsafe{*used.add(k)}.max(0)as u64;}
        x.set(value);
    });
    rc
}
#[test]
fn reduction_preserves_inner_sign_and_outer_identity(){
    for n in [0,1,7,8,15,16,127,128,129,257,4096]{
        let v=vec![-0.0;n];
        assert_eq!(pair_sum(&v).to_bits(),(-0.0_f64).to_bits());
        assert_eq!(numpy_sum(&v).to_bits(),0);
    }
    for v in [f64::from_bits(1),-f64::from_bits(1),f64::INFINITY,f64::NEG_INFINITY] {
        assert_eq!(numpy_sum(&[v]).to_bits(),v.to_bits());
    }
    assert!(numpy_sum(&[f64::INFINITY,f64::NEG_INFINITY]).is_nan());
    assert_eq!(numpy_sum(&[1e20,1.,-1e20,1.,0.,0.,0.,0.]).to_bits(),0);
}
#[test]
fn ordinary_salvo_bits_and_slice_end(){
    let Some((mut w,path))=replay_setup()else{return};
    let dir=path.parent().unwrap().join("resume24/slice24a");
    let data:Value=serde_json::from_slice(&std::fs::read(dir.join("cases.json")).unwrap()).unwrap();
    let bytes=std::fs::read(dir.join("matrix.bin")).unwrap();
    let read=|at:&Value,len:usize|{
        let pos=at.as_u64().unwrap()as usize;
        bytes[pos..pos+8*len].chunks_exact(8).map(|b|f64::from_le_bytes(b.try_into().unwrap())).collect::<Vec<_>>()
    };
    let obj=Object{pointer_self:1,pointer_technotypeclass:w.ids["HTNK"],object_type:1,on_map:true,
        health:100,combat_telemetry_version:1,firepower_multiplier:1.,armor_multiplier:1.,..Default::default()};
    let template=w.profile(&obj).unwrap();
    let mut cases=vec![];let mut reductions=vec![];let mut errors=vec![];
    let mut metrics=vec![];let mut volume=0;let mut traces=vec![];
    let original=w.battle.slice;
    INVOKE.with(|t|t.set(Some(original)));w.battle.slice=observe;
    for (i,r)in data["cases"].as_array().unwrap().iter().enumerate(){
        let scenario=r["scenario"].as_u64().unwrap()as usize;
        let hp:[Vec<f64>;2]=serde_json::from_value(r["hp"].clone()).unwrap();
        let sizes=hp.each_ref().map(|side|side.len());
        let forces=std::array::from_fn(|k:usize|{
            let units=(0..sizes[k]).map(|j|{
                let mut p=(*template).clone();
                p.receive=r["weights"][k][j].as_f64().unwrap();p.weapons.clear();
                p.reg=["A","B","C"][r["regs"][k][j].as_u64().unwrap()as usize].to_owned();
                Unit{obj:&obj,p:Arc::new(p),max:hp[k][j],cost:1.}
            }).collect();
            Force{missing:vec![],units,passive:false,seed:r["seeds"][k].as_u64().unwrap()}
        });
        let n=sizes[0]*sizes[1];
        let opening=r["opening"].as_f64().map(|frames|Opening{frames,..Default::default()});
        let tables=std::array::from_fn(|k:usize|{
            let arr=|j:usize|read(&r["offsets"][k][j],n);
            Table{hp:hp[k].clone(),values:std::array::from_fn(arr),
                names:serde_json::from_value(r["regs"][k].clone()).unwrap(),
                arrival:if opening.is_some(){arr(5)}else{vec![]},aim:if opening.is_some(){arr(6)}else{vec![]},
                ..Default::default()}
        });
        Arc::get_mut(&mut w.catalog).unwrap().settings.max_frames=r["maximum"].as_i64().unwrap()as i32;
        let duel=Duel{forces,tables,opening,special:false,staged:false,terrain:true};
        if i==0{
            for code in 1..=3{
                FAULT.with(|t|t.set(code));
                let e=duel.simulate(&w,scenario).unwrap_err();
                assert!(e.to_string().contains(if code==3{"native draw count"}else{"invalid native slice"}));
            }
            FAULT.with(|t|t.set(0));
        }
        COUNTS.with(|t|t.set([0;4]));
        TRACE.with_borrow_mut(Vec::clear);
        let run=duel.simulate(&w,scenario).unwrap();
        let consumed=COUNTS.with(Cell::get);
        let trace=TRACE.with_borrow_mut(std::mem::take);
        assert_eq!(trace.len(),consumed[3] as usize);
        let mut clock=json!(0);
        for (j,row) in trace.iter().enumerate(){
            assert_eq!(row[0],clock);
            assert_eq!(row[2],(w.catalog.settings.max_frames as f64).to_bits());
            assert_eq!(row[3],16);
            assert!(row[6][2].as_u64().unwrap()<=16);
            assert_eq!(row[7],if j+1==trace.len(){run.state}else{0});
            clock=row[1].clone();
        }
        traces.push(trace);
        assert_eq!(consumed[2],run.steps as u64);metrics.push(consumed);
        let out=json!({"status":(["","完成","无法继续有效交战","推演时限"][run.state as usize]),
            "steps":run.steps,"yields":run.steps-usize::from(matches!(run.state,1|2)),
            "hp":run.hp.map(|v|v.into_iter().map(f64::to_bits).collect::<Vec<_>>())});
        volume+=sizes.iter().sum::<usize>();
        if out!=r["out"]{
            if errors.len()<5{eprintln!("salvo {i} steps {} expected {} status {} vs {}",run.steps,r["out"]["steps"],out["status"],r["out"]["status"]);}
            errors.push(i);
        }
        cases.push(out);
    }
    w.battle.slice=original;INVOKE.with(|t|t.set(None));
    let mut sum_errors=vec![];
    let sums=unsafe{*w.battle._lib.get::<unsafe extern "C" fn(*const f64,i32,i32,*mut f64)->i32>(b"battle_row_sums").unwrap()};
    for row in data["reductions"].as_array().unwrap(){
        let n=row["rows"].as_u64().unwrap()as usize;let m=row["cols"].as_u64().unwrap()as usize;
        let values=read(&row["offset"],n*m);
        let mut result=vec![0f64;n];
        let ready=unsafe{sums(values.as_ptr(),n as i32,m as i32,result.as_mut_ptr())};
        let answer=json!({"bits":result.iter().map(|v|v.to_bits()).collect::<Vec<_>>(),"ready":ready});
        assert_eq!(answer,row["out"]);
        for (j,a)in values.chunks_exact(m).enumerate(){
            let rust=numpy_sum(a);
            if rust.to_bits()!=result[j].to_bits(){sum_errors.push((m,j,rust,result[j]));}
        }
        reductions.push(answer);
    }
    if let Some(path)=std::env::var_os("NX_SALVO_RESULTS"){
        let f=std::fs::File::create_new(path).unwrap();
        serde_json::to_writer(std::io::BufWriter::new(f),&json!({"cases":cases,"reductions":reductions,
            "usage":metrics,"sum_differences":sum_errors,"slices":traces})).unwrap();
    }
    eprintln!("salvos {} hp {volume} sums {} errors {errors:?} reductions {} {:?}",cases.len(),reductions.len(),sum_errors.len(),sum_errors.iter().take(4).collect::<Vec<_>>());
    assert!(metrics.iter().any(|v|v[0]>4096&&v[1]>4096));
    assert!(errors.is_empty()&&sum_errors.is_empty());assert_eq!((cases.len(),reductions.len(),volume),(144,34,5261));
}

#[test]
fn wide_salvo_preserves_the_target_at_the_reduction_boundary(){
    let Some((mut w,_))=replay_setup()else{return};
    Arc::get_mut(&mut w.catalog).unwrap().settings.max_frames=0;
    let obj=Object{pointer_self:1,pointer_technotypeclass:w.ids["HTNK"],object_type:1,on_map:true,
        health:300,combat_telemetry_version:1,firepower_multiplier:1.,armor_multiplier:1.,..Default::default()};
    let mut profile=(*w.profile(&obj).unwrap()).clone();profile.receive=1.;let p=Arc::new(profile);
    // Reference NumPy 1.26.4, PCG64 seed 2 xor 11. A full pairwise tree
    // puts the draw one ULP below the first cumulative weight at width 8193.
    for (n,hit) in [(4096,0),(4097,0),(8192,0),(8193,1),(8194,1),(16385,7130)]{
        for side in 0..2{
            let sizes=if side==0{[1,n]}else{[n,1]};
            let forces=std::array::from_fn(|i|{
                let units=(0..sizes[i]).map(|_|Unit{obj:&obj,p:p.clone(),max:300.,cost:1.}).collect();
                Force{missing:vec![],units,passive:false,seed:2}
            });
            let tables=std::array::from_fn(|i|{
                let mut base=vec![0.;n];
                if i==side{base.fill(1.1);base[0]=60438.85561216264;}
                Table{hp:vec![300.;sizes[i]],names:vec![0;sizes[i]],
                      values:[vec![19.;n],vec![12.;n],vec![0.;n],vec![0.;n],base],..Default::default()}
            });
            let duel=Duel{forces,tables,opening:None,special:false,staged:false,terrain:true};
            let run=duel.simulate(&w,0).unwrap();
            assert_eq!((run.steps,run.state),(1,3));
            assert_eq!(run.hp[side],[300.]);
            for (j,&hp) in run.hp[1-side].iter().enumerate(){
                assert_eq!(hp,if j==hit{281.}else{300.},"width {n}, side {side}, index {j}");
            }
        }
    }
}
