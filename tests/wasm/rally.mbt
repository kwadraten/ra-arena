// Tactical test only. Use the shared rendezvous point from the fixture.
#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.frame() % 256 == 0 else { return }
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.find(house, 0L) is Some(page) else { return }
  guard @sdk.cell(93, 106) is Some(goal) else { return }
  for i in 0..<page.count {
    ignore(@sdk.order(house, @sdk.CMD_ATTACK_MOVE, page.objects[i], goal, 0L))
  }
}
