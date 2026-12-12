// Generated from VERA20K wasm-ext and protocol/profiles/wasm.toml. Do not edit.
pub const OBJECTIVE_DEADLINE_STRING : Int = 4096
pub const FACTORY_BUILDING : Int = 0
pub const FACTORY_DEFENSE : Int = 1
pub const FACTORY_INFANTRY : Int = 2
pub const FACTORY_VEHICLE : Int = 3
pub const FACTORY_NAVAL : Int = 4
pub const FACTORY_AIRCRAFT : Int = 5
pub const NAME_STRING : Int = 18
pub const NAME_TECHNO_TYPE : Int = 0
pub const NAME_PROPERTY : Int = 19
pub const REF_GLOBAL : Int64 = 1125899906842624L
pub const REF_CELL : Int64 = 562949953421312L
pub const REF_TYPE : Int64 = 281474976710656L
pub const REF_HOUSE : Int64 = 140737488355328L
pub const CMD_MOVE : Int = 0
pub const CMD_STOP : Int = 2
pub const CMD_ATTACK : Int = 3
pub const CMD_ATTACK_MOVE : Int = 4
pub const CMD_DEPLOY_MCV : Int = 6
pub const CMD_QUEUE_PRODUCTION : Int = 9
pub const CMD_PLACE_READY_BUILDING : Int = 12
pub const CMD_TAKE_PRODUCT : Int = 27
pub const PROP_TYPE : Int = 0
pub const PROP_OWNER : Int = 1
pub const PROP_CATEGORY : Int = 2
pub const PROP_CELL : Int = 9
pub const PROP_LAND_TYPE : Int = 11
pub const PROP_MONEY : Int = 82
pub const PROP_POWER_OUTPUT : Int = 83
pub const PROP_POWER_DRAIN : Int = 84
pub const PROP_IS_DEFEATED : Int = 87
pub const PROP_REVEALED : Int = 96
pub const PROP_PLACEABLE : Int = 97
pub const PROP_COST : Int = 116
pub const PROP_POWER : Int = 124
pub const PROP_FRAME : Int = 132
pub const PROP_GAME_MODE : Int = 134
pub const PROP_FACTORY_BUILDING_TYPE : Int = 189
pub const PROP_FACTORY_BUILDING_READY : Int = 191
pub const PROP_FACTORY_INFANTRY_TYPE : Int = 197
pub const PROP_FACTORY_INFANTRY_READY : Int = 199
pub const PROP_ON_MAP : Int = 239
pub const PROP_SEAT_HOUSE : Int = 240
pub const CATEGORY_INFANTRY : Int64 = 0L
pub const CATEGORY_UNIT : Int64 = 1L
pub const CATEGORY_AIRCRAFT : Int64 = 2L
pub const CATEGORY_STRUCTURE : Int64 = 3L
pub const STATUS_OK : Int = 0
pub const STATUS_GONE : Int = 1
pub const STATUS_NOT_FOUND : Int = 2
pub const STATUS_REFUSED : Int = 3
pub const STATUS_UNSUPPORTED : Int = 4
pub const SCOPE_OBJECTS : Int = 0
pub const SCOPE_HOUSES : Int = 1
pub const SCOPE_CELLS : Int = 2
extern "wasm" fn raw_frame() -> Int = "vera:sim@1.0" "frame"
#unsafe_skip_stub_check
#borrow(a2)
extern "wasm" fn raw_get(a0 : Int64, a1 : Int, a2 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "get"
#unsafe_skip_stub_check
#borrow(a0, a2, a4, a5)
extern "wasm" fn raw_get_many(a0 : FixedArray[Int64], a1 : Int, a2 : FixedArray[Int], a3 : Int, a4 : FixedArray[Int64], a5 : FixedArray[Int]) -> Int = "vera:sim@1.0" "get_many"
#unsafe_skip_stub_check
#borrow(a0, a2, a4)
extern "wasm" fn raw_find(a0 : FixedArray[Int64], a1 : Int, a2 : FixedArray[Int64], a3 : Int, a4 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "find"
#unsafe_skip_stub_check
#borrow(a1)
extern "wasm" fn raw_order(a0 : Int64, a1 : FixedArray[Int64], a2 : Int) -> Int = "vera:sim@1.0" "order"
#unsafe_skip_stub_check
#borrow(a1, a3)
extern "wasm" fn raw_lookup(a0 : Int, a1 : Bytes, a2 : Int, a3 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "lookup"
#unsafe_skip_stub_check
#borrow(a2, a4)
extern "wasm" fn raw_name_of(a0 : Int, a1 : Int, a2 : Bytes, a3 : Int, a4 : FixedArray[Int64]) -> Int = "vera:sim@1.0" "name_of"
