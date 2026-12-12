#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_scenario_start")
pub fn start_match() -> Unit { () }

fn bit(value : Bool, flag : Int) -> Int {
  if value { flag } else { 0 }
}

fn query() -> Int64 {
  guard @sdk.find(0L, 0L) is Some(objects) else { abort("objects") }
  guard @sdk.read_page(objects, @sdk.PROP_HEALTH_PERCENT) is Some(bars) else { abort("health") }
  guard bars[0] == 60L && (objects.count == 1 || bars[1] == 55L) else { abort("wrong public bar") }
  guard @sdk.revision() is Some(revision) else { abort("revision") }
  let tank = @sdk.tech_allowed(b"MTNK")
  let x = revision +
    bit(@sdk.mode_id_is(b"navalwar"), 8) +
    bit(@sdk.current_mcv_redeploy() == Some(true), 16) +
    bit(tank == Some(true), 32) + bit(tank == Some(false), 64) +
    bit(@sdk.tech_allowed(b"ADOG") == Some(true), 128) +
    bit(objects.count == 2, 256)
  guard @sdk.cell(12, 9) is Some(point) else { abort("cell") }
  let sample = match @sdk.cell_sample(12, 9) {
    None => 0
    Some(tile) =>
      bit(tile.visible == Some(true), 2) + bit(tile.visible == Some(false), 4) +
      bit(tile.live_kind == Some(5), 8) + bit(tile.gems_marked, 16) +
      bit(@sdk.same_bytes(tile.object_name, b"TREE"), 32) +
      bit(@sdk.same_bytes(tile.overlay_name, b"BRIDGE"), 64) +
      bit(tile.live_kind is Some(_), 256)
  }
  let y = sample + bit(@sdk.get(point, @sdk.PROP_LAND_TYPE) == Some(2L), 1) +
    bit(@sdk.effective_frame() == Some(@sdk.frame()), 128)
  guard @sdk.cell(x, y) is Some(result) else { abort("result") }
  result
}

#export_name("on_frame")
pub fn play() -> Unit {
  let frame = @sdk.frame()
  guard @sdk.seat_house() is Some(house) else { abort("house") }
  guard @sdk.get(house, @sdk.PROP_MONEY) is Some(count) else { abort("money") }
  let result = query()
  for _ in 1..<count.to_int() {
    if query() != result { abort("unstable read") }
  }
  guard @sdk.frame() == frame else { abort("frame advanced") }
  guard @sdk.find(house, 0L) is Some(own) else { abort("own") }
  ignore(@sdk.move_to(house, own.objects[0], result))
}
