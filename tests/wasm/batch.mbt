// Submit one valid order followed by a group of two. The host must
// count three units even though the module makes only two calls.
#unsafe_skip_stub_check
#borrow(data)
extern "wasm" fn group_order(house : Int64, data : FixedArray[Int64], size : Int) -> Int = "vera:sim@1.0" "order"

#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.frame() == 0 else { return }
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.find(house, 0L) is Some(page) && page.count >= 3 else { return }
  guard @sdk.cell(93, 106) is Some(goal) else { return }
  let cmd = @sdk.CMD_ATTACK_MOVE
  guard @sdk.order(house, cmd, page.objects[0], goal, 0L) == @sdk.STATUS_OK else { return }
  let data : FixedArray[Int64] = [
    cmd.to_int64() | (2L << 32), goal, 0L, page.objects[1], page.objects[2],
  ]
  ignore(group_order(house, data, 40))
}
