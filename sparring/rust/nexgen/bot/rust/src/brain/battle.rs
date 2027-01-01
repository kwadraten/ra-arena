use super::*;
use libloading::Library;
use std::ffi::c_void;
type Ptr = *mut c_void;
type V = *const f64;
type I = *const i32;
type Create = unsafe extern "C" fn(i32, i32, V, V, I, I, V, V, f64, i32) -> Ptr;
type Matrix = unsafe extern "C" fn(Ptr, i32, V, V, V, V, V, V, V);
type Slice = unsafe extern "C" fn(
    Ptr,
    *mut f64,
    f64,
    i32,
    V,
    i32,
    V,
    i32,
    *mut f64,
    *mut f64,
    *mut i32,
) -> i32;
type Hp = unsafe extern "C" fn(Ptr, i32) -> V;
type Destroy = unsafe extern "C" fn(Ptr);
pub(super) struct Battle {
    _lib: Library,
    create: Create,
    matrix: Matrix,
    slice: Slice,
    hp: Hp,
    destroy: Destroy,
}
struct Instance<'a>(&'a Battle, Ptr);
impl Drop for Instance<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.destroy)(self.1) }
    }
}
impl Battle {
    pub(super) fn open(game: &Path) -> Result<Self> {
        unsafe {
            let lib = Library::new(
                game.join("../bot/ai/combat/combat_kernel.so")
                    .canonicalize()?,
            )?;
            anyhow::ensure!(
                lib.get::<unsafe extern "C" fn() -> i32>(b"battle_kernel_version")?() == 2,
                "combat kernel version"
            );
            Ok(Self {
                create: *lib.get(b"battle_create")?,
                matrix: *lib.get(b"battle_matrix")?,
                slice: *lib.get(b"battle_slice")?,
                hp: *lib.get(b"battle_hp")?,
                destroy: *lib.get(b"battle_destroy")?,
                _lib: lib,
            })
        }
    }
}

#[path="forecast.rs"] pub(super) mod forecast;
