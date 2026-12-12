// Allied opening fixture. One MCV, no starting army.
#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_scenario_start")
pub fn start_match() -> Unit {
  ignore(@sdk.seat_house())
}

#export_name("on_frame")
pub fn play() -> Unit {
  let frame = @sdk.frame()
  guard frame <= 1 || frame % 16 == 0 else { return }
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.find(house, 0L) is Some(page) else { return }
  let mut base = 0L
  let mut vehicle = 0L
  let mut infantry = 0L
  let mut structures = 0
  for i in 0..<page.count {
    let actor = page.objects[i]
    guard @sdk.get(actor, @sdk.PROP_ON_MAP) == Some(1L) else { continue }
    guard @sdk.get(actor, @sdk.PROP_CATEGORY) is Some(category) else { continue }
    if category == @sdk.CATEGORY_STRUCTURE {
      structures = structures + 1
      if base == 0L { base = actor }
    }
    if category == @sdk.CATEGORY_UNIT { vehicle = actor }
    if category == @sdk.CATEGORY_INFANTRY { infantry = actor }
  }
  if structures == 0 {
    if vehicle != 0L && frame <= 1 { ignore(@sdk.deploy_mcv(house, vehicle)) }
    return
  }
  guard @sdk.get(base, @sdk.PROP_CELL) is Some(origin) else { return }
  if structures < 3 {
    guard @sdk.get(house, @sdk.PROP_FACTORY_BUILDING_TYPE) is Some(current) else { return }
    if current == 0L {
      let code = if structures == 1 { b"GAPOWR" } else { b"GAPILE" }
      if @sdk.technology(code) is Some(product) { ignore(@sdk.queue(house, product)) }
    } else if @sdk.get(house, @sdk.PROP_FACTORY_BUILDING_READY) == Some(1L) {
      ignore(@sdk.place_near(house, current, origin))
    }
    return
  }
  if infantry == 0L {
    if @sdk.get(house, @sdk.PROP_FACTORY_INFANTRY_READY) == Some(1L) {
      ignore(@sdk.take_infantry(house))
      return
    }
    guard @sdk.get(house, @sdk.PROP_FACTORY_INFANTRY_TYPE) == Some(0L) else { return }
    // Exercise independent public rules. Unknown capabilities keep the
    // portable opening used by ordinary VERA20K seats.
    let code = if @sdk.tech_allowed(b"MTNK") == Some(false) {
      b"GGI"
    } else if @sdk.starting_unit(b"ADOG") == Some(true) {
      b"ADOG"
    } else {
      b"E1"
    }
    guard @sdk.tech_allowed(code) != Some(false) else { return }
    if @sdk.technology(code) is Some(product) {
      ignore(@sdk.queue(house, product))
    }
  } else if frame % 1024 == 0 {
    let dx = if @sdk.has_public_string(b"ra-arena/match-info-v1/yr/navalwar") { -5 } else { 5 }
    guard @sdk.get(infantry, @sdk.PROP_CELL) is Some(position) else { return }
    // With a public exploration grid, shorten a step near shore. Avoid
    // treating a missing sample as dry ground. This is not a path proof.
    if @sdk.get(position, @sdk.PROP_REVEALED) == Some(1L) {
      for i in 0..<8 {
        let step = (if dx < 0 { -1 } else { 1 }) * (if i < 4 { 5 - i } else { i - 9 })
        guard @sdk.offset(position, step, 0) is Some(goal) else { continue }
        guard @sdk.get(goal, @sdk.PROP_LAND_TYPE) is Some(land) else { continue }
        if land == 0L || land == 1L || land == 7L {
          ignore(@sdk.move_to(house, infantry, goal))
          return
        }
      }
      return
    }
    guard @sdk.offset(position, dx, 0) is Some(target) else { return }
    ignore(@sdk.move_to(house, infantry, target))
  }
}
