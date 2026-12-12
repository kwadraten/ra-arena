// Synthetic fixture probe. Deploy only when every expected query succeeds.
fn matches_fixture(house : Int64) -> Bool {
  if @sdk.objective_state_is(b"available") {
    let first = @sdk.frame() == 0
    let kind = if first { b"phase_transition" } else { b"hold" }
    let stage = if first { 1 } else { 2 }
    let deadline = if first { 16 } else { 64 }
    return @sdk.same_bytes(@sdk.objective_kind(0), kind) &&
      @sdk.objective_stage(0) == Some(stage) &&
      @sdk.objective_deadline_frame(0) == Some(deadline)
  }
  let allowed = @sdk.tech_allowed(b"MTNK")
  let met = @sdk.prerequisites_met(b"MTNK")
  let affordable = @sdk.covers_base_price(house, b"MTNK")
  if @sdk.mode_id_is(b"custom") {
    return @sdk.objective_state_is(b"unknown") &&
      allowed is None && met is None && affordable is None
  }
  let battle = @sdk.mode_id_is(b"battle")
  let duel = @sdk.mode_id_is(b"duel")
  let naval = @sdk.mode_id_is(b"navalwar")
  (battle || duel || naval) && @sdk.objective_state_is(b"none") &&
    allowed == Some(!naval) && met == Some(false) &&
    affordable == Some(!battle) && @sdk.starting_unit(b"ADOG") == Some(duel)
}

#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_scenario_start")
pub fn start_match() -> Unit { () }

#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.seat_house() is Some(house) && matches_fixture(house) else { return }
  guard @sdk.find(house, 0L) is Some(page) && page.count == 1 else { return }
  ignore(@sdk.deploy_mcv(house, page.objects[0]))
}
