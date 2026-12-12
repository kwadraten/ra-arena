#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_scenario_start")
pub fn start_match() -> Unit { () }

// Only deploy if the three gates give independent answers.
#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.frame() == 0 else { return }
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.starting_unit(b"ADOG") == Some(@sdk.mode_id_is(b"duel")) else { return }
  guard @sdk.tech_allowed(b"MTNK") == Some(!@sdk.mode_id_is(b"navalwar")) else { return }
  guard @sdk.prerequisites_met(b"MTNK") == Some(false) else { return }
  guard @sdk.covers_base_price(house, b"MTNK") == Some(true) else { return }
  guard @sdk.covers_base_price(house, b"CARRIER") == Some(false) else { return }
  guard @sdk.tech_allowed(b"UNKNOWN") is None else { return }
  guard @sdk.find(house, 0L) is Some(page) && page.count == 1 else { return }
  ignore(@sdk.deploy_mcv(house, page.objects[0]))
}
