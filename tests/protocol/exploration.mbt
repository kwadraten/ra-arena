#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_scenario_start")
pub fn start_match() -> Unit { () }

#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.find(house, 0L) is Some(own) && own.count >= 1 else { return }
  if @sdk.frame() == 806 || @sdk.frame() == 807 {
    if @sdk.frame() == 806 {
      guard @sdk.deploy_mcv(house, own.objects[0]) else { return }
    }
    let status = @sdk.order(house, @sdk.CMD_STOP, own.objects[0], 0L, 0L)
    let expected = if @sdk.frame() == 806 { @sdk.STATUS_REFUSED } else { @sdk.STATUS_OK }
    if status != expected { abort("unexpected batch status") }
    return
  }
  if @sdk.frame() >= 800 && @sdk.frame() <= 805 {
    if @sdk.frame() == 805 {
      guard @sdk.mode_id() is None && @sdk.mode_domain() is None &&
        @sdk.role() is None && @sdk.game_mode_class() is None else { return }
    } else {
      let expected = match @sdk.frame() {
        800 => b"navalwar"
        801 => b"duel"
        802 => b"megawealth"
        803 => b"landrush"
        _ => b"future.mode"
      }
      guard @sdk.same_bytes(@sdk.game_mode_class(), b"ManBattle") &&
        @sdk.same_bytes(@sdk.mode_mode_class(), b"ManBattle") &&
        @sdk.same_bytes(@sdk.mode_id(), expected) &&
        @sdk.same_bytes(@sdk.mode_domain(), b"example") &&
        @sdk.same_bytes(@sdk.role(), b"competitor") else { return }
    }
    ignore(@sdk.deploy_mcv(house, own.objects[0]))
    return
  }
  if @sdk.has_public_string(b"ra-arena/match-info-v1/role/competitor") {
    guard @sdk.competitor_seats() == Some(2) && @sdk.map_width() == Some(42) else { return }
    guard @sdk.map_coordinates_is(b"rx-ry") && @sdk.map_theater_is(b"SNOW") else { return }
    guard @sdk.initial_starting_credits() == Some(10000) && @sdk.current_unit_count() == Some(0) else { return }
    guard @sdk.initial_mcv_redeploy() == Some(false) && @sdk.current_mcv_redeploy() == Some(@sdk.frame() > 0) else { return }
    guard @sdk.effective_frame() == Some(@sdk.frame()) else { return }
    if @sdk.has_public_string(b"ra-arena/match-info-v1/objectives/unknown") {
      guard @sdk.rule_build_frames(b"MTNK") is None && @sdk.rule_factories_count(b"MTNK") is None else { return }
      guard @sdk.mode_original_row() is None else { return }
      guard @sdk.prerequisites_met(b"MTNK") is None else { return }
      guard @sdk.covers_base_price(house, b"MTNK") is None else { return }
    } else {
      guard @sdk.mode_original_row() is Some(_) && @sdk.rules_state_is(b"partial") else { return }
      guard @sdk.rule_build_frames(b"MTNK") == Some(420) && @sdk.rule_build_limit(b"MTNK") == Some(-2) else { return }
      guard @sdk.rule_factories_count(b"MTNK") == Some(1) && @sdk.same_bytes(@sdk.rule_factories_at(b"MTNK", 0), b"vehicle") else { return }
      guard @sdk.same_bytes(@sdk.rule_prerequisites_at(b"MTNK", 0), b"POWER") && @sdk.rule_prerequisites_at(b"MTNK", 1) is None else { return }
      guard @sdk.rule_capabilities_count(b"MTNK") == Some(0) else { return }
      let battle = @sdk.has_public_string(b"ra-arena/match-info-v1/yr/battle")
      guard @sdk.covers_base_price(house, b"MTNK") == Some(!battle) else { return }
      guard @sdk.prerequisites_met(b"MTNK") == Some(false) else { return }
      guard @sdk.prerequisites_met(b"E1") == Some(@sdk.frame() > 0) else { return }
    }
    ignore(@sdk.deploy_mcv(house, own.objects[0]))
    return
  }
  if @sdk.has_public_string(b"ra-arena/match-info-v1/role/defender") {
    guard @sdk.objective_state_is(b"available") && @sdk.mode_domain_is(b"yr") && @sdk.mode_id_is(b"battle") else { return }
    guard @sdk.same_bytes(@sdk.objective_source(0), b"arena") && @sdk.same_bytes(@sdk.objective_status(0), b"active") else { return }
    guard @sdk.objective_deadline_frame(0) == @sdk.deadline_frame() && @sdk.objective_id(9) is None else { return }
    if @sdk.objective_kind_is(b"any") {
      guard @sdk.same_bytes(@sdk.objective_id(1), b"s1g1") && @sdk.same_bytes(@sdk.objective_public_target(2), b"site1") else { return }
      guard @sdk.objective_stage(0) == Some(1) else { return }
      guard @sdk.goal_kind_is(0, b"score") && @sdk.goal_points(0) == Some(150) else { return }
      guard @sdk.goal_target_is(1, b"site1") && @sdk.goal_kind_is(1, b"capture") else { return }
      guard @sdk.goal_points(1) is None && @sdk.deadline_frame() == Some(16) else { return }
    } else if @sdk.frame() == 0 {
      guard @sdk.objective_kind_is(b"phase_transition") && @sdk.deadline_frame() == Some(16) else { return }
    } else {
      guard @sdk.objective_kind_is(b"hold") && @sdk.deadline_frame() == Some(64) else { return }
      guard @sdk.objective_stage(0) == Some(2) && @sdk.objective_id(1) is None else { return }
      guard !@sdk.objective_kind_is(b"phase_transition") && @sdk.goal_points(0) is None else { return }
    }
    ignore(@sdk.deploy_mcv(house, own.objects[0]))
    return
  }
  guard @sdk.current_mcv_redeploy() is None && @sdk.map_width() is None else { return }
  if @sdk.frame() >= 672 {
    guard @sdk.cell_sample(511, 511) is Some(tile) else { return }
    guard @sdk.cell_sample(512, 0) is None && @sdk.cell_sample(510, 511) is None else { return }
    if @sdk.frame() == 672 {
      guard tile.visible == Some(true) && tile.live_kind == Some(5) && tile.gems_marked else { return }
      guard @sdk.same_bytes(tile.object_name, b"TREE") && @sdk.same_bytes(tile.overlay_name, b"BRIDGE") else { return }
      guard @sdk.cell_sample(1, 1) is Some(lit) && lit.visible == Some(true) && lit.live_kind is None else { return }
    } else {
      guard tile.visible == Some(false) && tile.live_kind is None && !tile.gems_marked else { return }
      guard tile.object_name is None && tile.overlay_name is None else { return }
    }
    ignore(@sdk.deploy_mcv(house, own.objects[0]))
    return
  }
  if @sdk.frame() == 656 {
    guard @sdk.random_between(1, 0) is None && @sdk.random_between(-7, -7) == Some(-7) else { return }
    guard @sdk.random_between(-2, 2) is Some(n) && n >= -2 && n <= 2 else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_DEFENSE_READY) == Some(1L) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_BUILDING_TYPE) == Some(0L) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_INFANTRY_QUEUED) == Some(6L) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_VEHICLE_PROGRESS) == Some(37L) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_VEHICLE_READY) == Some(0L) else { return }
    guard @sdk.technology(b"DEST") is Some(ship) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_NAVAL_TYPE) == Some(ship) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_AIRCRAFT_QUEUED) == Some(2L) else { return }
    guard @sdk.get(house, @sdk.PROP_FACTORY_AIRCRAFT_TYPE) == Some(0L) else { return }
    ignore(@sdk.deploy_mcv(house, own.objects[0]))
    return
  }
  if @sdk.frame() == 640 {
    guard @sdk.survey_water(2,5,3,1,2,5,4,5) is Some(a) && a.connected == Some(true) else { return }
    guard @sdk.survey_water(6,5,3,1,6,5,8,5) is Some(b) && b.connected == Some(false) else { return }
    guard @sdk.survey_water(10,5,3,1,10,5,12,5) is Some(c) && c.connected is None && c.sampled == 2 else { return }
    guard @sdk.survey_water(6,5,3,2,6,5,8,5) is Some(d) && d.connected == Some(true) && d.water == 5 else { return }
    guard @sdk.survey_water(0,0,512,512,0,0,1,1) is None else { return }
    ignore(@sdk.deploy_mcv(house, own.objects[0]))
    return
  }
  guard @sdk.known_land(house, 2, 0L) is Some(water) else { return }
  guard water.count == 32 && water.next != 0L else { return }
  guard @sdk.read_page(water, @sdk.PROP_LAND_TYPE) is Some(kinds) else { return }
  for i in 0..<water.count {
    if kinds[i] != 2L || @sdk.get(water.objects[i], @sdk.PROP_LAND_TYPE) != Some(kinds[i]) { return }
  }
  guard @sdk.known_land(house, 2, water.next) is Some(tail) else { return }
  guard tail.count == 1 && tail.next == 0L && Some(tail.objects[0]) == @sdk.cell(36, 5) else { return }
  guard @sdk.cell(35, 5) is Some(unknown) else { return }
  guard @sdk.get(unknown, @sdk.PROP_LAND_TYPE) is None else { return }
  ignore(@sdk.deploy_mcv(house, own.objects[0]))
}
