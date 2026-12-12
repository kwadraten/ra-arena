#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_scenario_start")
pub fn start_match() -> Unit {
  ignore(@sdk.seat_house())
}

/// Opening for the single-MCV fixture. Stop trying once a structure exists.
#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.frame() <= 1 else { return }
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.find(house, 0L) is Some(page) else { return }
  let mut vehicle = 0L
  for i in 0..<page.count {
    let actor = page.objects[i]
    guard @sdk.get(actor, @sdk.PROP_CATEGORY) is Some(category) else { continue }
    if category == @sdk.CATEGORY_STRUCTURE { return }
    if category == @sdk.CATEGORY_UNIT { vehicle = actor }
  }
  if vehicle != 0L { ignore(@sdk.deploy_mcv(house, vehicle)) }
}
