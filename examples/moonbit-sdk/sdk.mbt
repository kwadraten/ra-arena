// Generated from tools/protocol-codegen/sdk.mbt.in and the VERA20K ABI. Do not edit.
/// A failed read returns None, including a stale reference after loss of sight.
pub fn get(obj : Int64, property : Int) -> Int64? {
  let out : FixedArray[Int64] = [0L]
  if raw_get(obj, property, out) == STATUS_OK { Some(out[0]) } else { None }
}

pub fn seat_house() -> Int64? {
  match get(REF_GLOBAL, PROP_SEAT_HOUSE) {
    Some(house) if house != 0L => Some(house)
    _ => None
  }
}

pub fn frame() -> Int {
  raw_frame()
}

/// Inclusive bounds. Invalid input does not advance the random stream.
pub fn random_between(lo : Int, hi : Int) -> Int? {
  guard lo <= hi else { return None }
  let out : FixedArray[Int] = [0]
  if raw_random(lo, hi, out) == STATUS_OK { Some(out[0]) } else { None }
}

pub(all) struct Page {
  objects : FixedArray[Int64]
  count : Int
  next : Int64
}

/// Query the host's ABI, independent of current offers.
pub fn has_kind(table : Int, id : Int) -> Bool {
  raw_has_kind(table, id) != 0
}

pub fn log_line(text : Bytes) -> Unit {
  raw_log(text, text.length())
}

/// Page through own objects. Cursor zero ends a scan.
pub fn find(house : Int64, after : Int64) -> Page? {
  read_scope(house, house, SCOPE_OBJECTS, after)
}

/// Includes only contacts in the current public view.
pub fn find_visible(house : Int64, after : Int64) -> Page? {
  read_scope(house, 0L, SCOPE_OBJECTS, after)
}

pub fn find_players(house : Int64, after : Int64) -> Page? {
  read_scope(house, 0L, SCOPE_HOUSES, after)
}

pub fn find_types(house : Int64, after : Int64) -> Page? {
  read_scope(house, 0L, SCOPE_TYPES, after)
}

pub fn find_supers(house : Int64, after : Int64) -> Page? {
  read_scope(house, house, SCOPE_SUPER_WEAPONS, after)
}

fn read_scope(house : Int64, owner : Int64, scope : Int, after : Int64) -> Page? {
  let query : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  query[0] = scope.to_int64()
  if scope == SCOPE_TYPES { query[3] = REF_TYPE | 4294967295L }
  query[4] = owner
  query[5] = house
  query[6] = after
  page_from(query)
}

/// One equality clause, always evaluated from this seat.
pub fn find_equal(house : Int64, scope : Int, property : Int, value : Int64, after : Int64) -> Page? {
  guard scope >= 0 && scope <= 8 && property >= 0 && property <= 240 else { return None }
  let query : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 1L, 0L, 0L]
  query[0] = scope.to_int64()
  if scope == SCOPE_TYPES { query[3] = REF_TYPE | 4294967295L }
  query[5] = house
  query[6] = after
  query[8] = property.to_int64() << 32
  query[9] = value
  page_from(query)
}

/// A rectangle of visible objects or explored cells, in whole cells.
pub fn find_rect(house : Int64, scope : Int, origin : Int64, width : Int, height : Int, after : Int64) -> Page? {
  guard (scope == SCOPE_OBJECTS || scope == SCOPE_CELLS) && width >= 0 && height >= 0 else { return None }
  let query : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  query[0] = scope.to_int64() | (2L << 32)
  query[1] = origin
  query[2] = width.to_int64() | (height.to_int64() << 32)
  query[5] = house
  query[6] = after
  page_from(query)
}

/// Explored cells within a radius in leptons (256 per cell).
pub fn known_circle(house : Int64, origin : Int64, radius : Int, after : Int64) -> Page? {
  guard radius >= 0 else { return None }
  let query : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  query[0] = SCOPE_CELLS.to_int64() | (1L << 32)
  query[1] = origin
  query[2] = radius.to_int64()
  query[5] = house
  query[6] = after
  page_from(query)
}

fn page_from(query : FixedArray[Int64]) -> Page? {
  guard query[6] >= 0L else { return None }
  let out : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  let result : FixedArray[Int64] = [0L, 0L]
  guard raw_find(query, query.length() * 8, out, 32, result) == STATUS_OK else { return None }
  let count = result[0].to_int()
  guard count >= 0 && count <= out.length() else { return None }
  Some({ objects: out, count, next: result[1] })
}

pub fn cell(x : Int, y : Int) -> Int64? {
  guard x >= 0 && y >= 0 && x <= 65535 && y <= 65535 else { return None }
  Some(REF_CELL | (x.to_int64() << 16) | y.to_int64())
}

/// Submit one unit command, or a production command with no actor.
pub fn order(house : Int64, kind : Int, actor : Int64, target : Int64, value : Int64) -> Int {
  let count = if actor == 0L { 0 } else { 1 }
  let data : FixedArray[Int64] = [0L, 0L, 0L, 0L]
  data[0] = kind.to_int64() | (count.to_int64() << 32)
  data[1] = target
  data[2] = value
  data[3] = actor
  raw_order(house, data, 24 + count * 8)
}

fn decimal_id(value : Int64) -> Bytes {
  let last = Bytes::make(1, (48 + (value % 10L).to_int()).to_byte())
  if value < 10L { last } else { decimal_id(value / 10L) + last }
}

/// Read-only check against the current public candidates and batch reservations.
/// This does not predict simulation effects or expose hidden targets.
pub fn order_offered(kind : Int, actor : Int64, target : Int64, value : Int64) -> Bool? {
  guard has_public_string(b"ra-arena/order-v1") else { return None }
  guard kind >= 0 && actor >= 0L && target >= 0L && value >= 0L else { return Some(false) }
  let query = b"ra-arena/order-v1/" + decimal_id(kind.to_int64()) + b"/" +
    decimal_id(actor) + b"/" + decimal_id(target) + b"/" + decimal_id(value)
  Some(has_public_string(query))
}

/// None on a host without Arena action offers.
pub fn deploy_offered(actor : Int64) -> Bool? {
  guard has_public_string(b"ra-arena/offers-v1") else { return None }
  Some(actor > 0L && has_public_string(b"ra-arena/offers-v1/deploy/" + decimal_id(actor)))
}

pub fn deploy_mcv(house : Int64, actor : Int64) -> Bool {
  guard deploy_offered(actor) != Some(false) else { return false }
  order(house, CMD_DEPLOY_MCV, actor, 0L, 0L) == STATUS_OK
}

pub fn country(code : Bytes) -> Int64? {
  let out : FixedArray[Int64] = [0L]
  guard raw_lookup(NAME_COUNTRY, code, code.length(), out) == STATUS_OK else { return None }
  Some(REF_COUNTRY_TYPE | out[0])
}

/// Resolve a superweapon type in its own namespace. Use the current grant.
pub fn super_weapon(code : Bytes) -> Int64? {
  let out : FixedArray[Int64] = [0L]
  guard raw_lookup(NAME_SUPER_WEAPON, code, code.length(), out) == STATUS_OK else { return None }
  Some(REF_SUPER_TYPE | out[0])
}

/// 0 = no current offer, 1 = cell, 2 = no target. None on an older host.
pub fn super_target(grant : Int64) -> Int? {
  super_field(grant, 0)
}

pub fn super_remaining(grant : Int64) -> Int? {
  super_field(grant, 1)
}

fn super_field(grant : Int64, field : Int) -> Int? {
  guard (grant >> 16) == (REF_SUPER >> 16) else { return None }
  room_number(SUPER_BASE + (grant & 65535L).to_int() * SUPER_STRIDE + field, b"ra-arena/super-v1/")
}

pub fn guard_area(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_GUARD, actor, target, 0L) == STATUS_OK
}

/// Resolve a technology already known to this seat.
pub fn technology(code : Bytes) -> Int64? {
  let out : FixedArray[Int64] = [0L]
  guard raw_lookup(NAME_TECHNO_TYPE, code, code.length(), out) == STATUS_OK else { return None }
  Some(REF_TYPE | out[0])
}

/// A lookup miss does not establish a different game mode.
pub fn has_public_string(name : Bytes) -> Bool {
  let out : FixedArray[Int64] = [0L]
  raw_lookup(NAME_STRING, name, name.length(), out) == STATUS_OK
}

/// Static tech gate only. A missing public record is unknown.
pub fn tech_allowed(code : Bytes) -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/allowed/" + code) { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/banned/" + code) { return Some(false) }
  None
}

/// Initial roster eligibility is independent of production.
pub fn starting_unit(code : Bytes) -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/starter/" + code) { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/nonstarter/" + code) { return Some(false) }
  None
}

pub fn queue(house : Int64, product : Int64) -> Bool {
  order(house, CMD_QUEUE_PRODUCTION, 0L, 0L, product) == STATUS_OK
}

pub fn move_to(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_MOVE, actor, target, 0L) == STATUS_OK
}

pub fn offset(origin : Int64, dx : Int, dy : Int) -> Int64? {
  guard (origin >> 32) == (REF_CELL >> 32) else { return None }
  cell(((origin >> 16) & 65535L).to_int() + dx, (origin & 65535L).to_int() + dy)
}

/// Public building type. Placement requires a ready product. Radius in leptons. Continue with page.next until zero.
pub fn find_placeable(house : Int64, product : Int64, origin : Int64, radius : Int, after : Int64) -> Page? {
  guard radius >= 0 && product != 0L else { return None }
  placement_page(house, product, origin, 1L, radius.to_int64(), after)
}

fn placement_page(house : Int64, product : Int64, origin : Int64, area : Int64, size : Int64, after : Int64) -> Page? {
  let query : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 1L, 0L, 1L]
  query[0] = SCOPE_CELLS.to_int64() | (area << 32)
  query[1] = origin
  query[2] = size
  query[3] = product
  query[5] = house
  query[6] = after
  query[8] = PROP_PLACEABLE.to_int64() << 32
  query[9] = 1L
  page_from(query)
}

/// Request a placeable cell in a bounded square around a known building.
pub fn place_near(house : Int64, product : Int64, origin : Int64) -> Bool {
  guard offset(origin, -6, -6) is Some(start) else { return false }
  let mut after = 0L
  while true {
    guard placement_page(house, product, start, 2L, 15L | (15L << 32), after) is Some(page) else { return false }
    if page.count > 0 {
      return order(house, CMD_PLACE_READY_BUILDING, 0L, page.objects[0], product) == STATUS_OK
    }
    if page.next <= after { return false }
    after = page.next
  }
  false
}

/// Native computer seats explicitly collect the finished unit.
pub fn take_infantry(house : Int64) -> Bool {
  order(house, CMD_TAKE_PRODUCT, 0L, 0L, FACTORY_INFANTRY.to_int64()) == STATUS_OK
}

/// The caller owns the output buffer. Only the first returned bytes are valid.
pub fn read_name(kind : Int, id : Int, out : Bytes) -> Int? {
  let written : FixedArray[Int64] = [0L]
  guard raw_name_of(kind, id, out, out.length(), written) == STATUS_OK else { return None }
  let size = written[0].to_int()
  if size < 0 || size > out.length() { None } else { Some(size) }
}

/// Current visible x, y, z (decimal integers separated by tabs). Stop at None.
pub fn visible_projectile(index : Int, out : Bytes) -> Int? {
  guard index >= 0 && index < 8192 else { return None }
  read_name(NAME_STRING, VISUAL_PROJECTILE + index, out)
}

/// Previous submission tick, index, status, reason, event and event reason, separated by tabs.
pub fn order_result(index : Int, out : Bytes) -> Int? {
  guard index >= 0 && index < 129 else { return None }
  read_name(NAME_STRING, VISUAL_RECEIPT + index, out)
}

/// 0 no deck, 1 structural bridge, 2 standing ordinary bridge.
pub fn bridge_deck(x : Int, y : Int) -> Int? {
  guard x >= 0 && y >= 0 && x < GRID_SIDE && y < GRID_SIDE else { return None }
  room_number(VISUAL_DECK + y * GRID_SIDE + x, b"ra-arena/deck-v1/")
}

/// Current decision only. Missing data must not be treated as zero.
pub fn terrain_status() -> Int? {
  room_number(VISUAL_SURVEY, b"ra-arena/survey-v1/")
}

pub fn site_flags(x : Int, y : Int) -> Int? {
  guard x >= 0 && y >= 0 && x < GRID_SIDE && y < GRID_SIDE else { return None }
  room_number(VISUAL_SITE + y * GRID_SIDE + x, b"ra-arena/site-v1/")
}

pub fn deck_zone(x : Int, y : Int) -> Int? {
  guard x >= 0 && y >= 0 && x < GRID_SIDE && y < GRID_SIDE else { return None }
  room_number(VISUAL_DECKZONE + y * GRID_SIDE + x, b"ra-arena/site-v1/")
}

/// Alternating cell key and flags, until None.
pub fn obstacle_at(index : Int) -> Int? {
  guard index >= 0 && index < 8192 else { return None }
  room_number(VISUAL_OBSTACLE + index, b"ra-arena/obstacle-v1/")
}

pub fn slope(x : Int, y : Int) -> Int? {
  guard site_flags(x, y) is Some(bits) else { return None }
  Some(bits & 255)
}

pub fn build_blocked(x : Int, y : Int) -> Bool? {
  guard site_flags(x, y) is Some(bits) else { return None }
  Some((bits & 0x30cff) != 0 || (bits & 256) == 0)
}

/// Current HUD player, type, displayed seconds, separated by tabs.
pub fn enemy_timer(index : Int, out : Bytes) -> Int? {
  guard index >= 0 && index < 1024 else { return None }
  read_name(NAME_STRING, VISUAL_TIMER + index, out)
}

/// Fetch a single property for every reference on a page. A failed
/// element invalidates the batch, since zero can be a real value.
/// Only the first page.count entries are valid. Explicit buffers avoid
/// SIMD instructions emitted by some MoonBit array initializers.
pub fn read_page(page : Page, property : Int) -> FixedArray[Int64]? {
  guard page.count > 0 && page.count <= 32 && page.count <= page.objects.length() else { return None }
  let props : FixedArray[Int] = [property]
  let count : FixedArray[Int] = [0]
  let out : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  guard raw_get_many(page.objects, page.count, props, 1, out, count) == STATUS_OK else { return None }
  if count[0] == page.count { Some(out) } else { None }
}

/// Arena only. Return known cells of a base land kind, e.g. water (2).
/// Follow next even if the scan limit produced an empty page.
pub fn known_land(house : Int64, kind : Int, after : Int64) -> Page? {
  guard kind >= 0 && kind <= 11 else { return None }
  find_equal(house, SCOPE_CELLS, PROP_LAND_TYPE, kind.to_int64(), after)
}

/// The active objective may describe a phase transition or a terminal deadline.
pub fn objective_kind_is(kind : Bytes) -> Bool {
  has_public_string(b"ra-arena/match-info-v1/objective/" + kind)
}

pub fn deadline_frame() -> Int? {
  guard has_public_string(b"ra-arena/match-info-v1/objectives/available") else { return None }
  let digits = Bytes::make(10, b'\x00')
  guard read_name(NAME_STRING, OBJECTIVE_DEADLINE_STRING, digits) is Some(n) && n > 0 && n <= 9 else { return None }
  let mut frame = 0
  for i in 0..<n {
    let digit = digits[i].to_int() - 48
    guard digit >= 0 && digit <= 9 else { return None }
    frame = frame * 10 + digit
  }
  Some(frame)
}

/// Only the stock list has live prerequisite information.
pub fn prerequisites_met(code : Bytes) -> Bool? {
  if has_public_string(b"ra-arena/match-info-v1/prerequisites/met/" + code) { return Some(true) }
  if has_public_string(b"ra-arena/match-info-v1/prerequisites/missing/" + code) { return Some(false) }
  None
}

/// Compare the current balance with the public base cost, ignoring discounts.
pub fn covers_base_price(house : Int64, code : Bytes) -> Bool? {
  guard technology(code) is Some(product) else { return None }
  guard get(product, PROP_COST) is Some(cost) else { return None }
  guard get(house, PROP_MONEY) is Some(credits) else { return None }
  Some(credits >= cost)
}

/// A foreign host may use the same numeric string slot for unrelated text.
fn room_number(slot : Int, prefix : Bytes) -> Int? {
  let text = Bytes::make(96, b'\x00')
  guard read_name(NAME_STRING, slot, text) is Some(n) && n > prefix.length() else { return None }
  for i in 0..<prefix.length() {
    if text[i] != prefix[i] { return None }
  }
  let negative = text[prefix.length()] == b'-'
  let start = prefix.length() + (if negative { 1 } else { 0 })
  guard start < n else { return None }
  let mut value = 0L
  for i in start..<n {
    let digit = text[i].to_int() - 48
    guard digit >= 0 && digit <= 9 else { return None }
    value = value * 10L + digit.to_int64()
    guard value <= 2147483648L else { return None }
  }
  if negative { Some((-value).to_int()) } else if value < 2147483648L { Some(value.to_int()) } else { None }
}

/// A stage has at most eight leaves. Indices are zero-based within the active group.
fn stage_path(index : Int) -> Bytes {
  b"ra-arena/match-info-v1/goal/" + Bytes::make(1, (48 + index).to_byte())
}

pub fn goal_kind_is(index : Int, kind : Bytes) -> Bool {
  guard index >= 0 && index < 8 else { return false }
  has_public_string(stage_path(index) + b"/kind/" + kind)
}

pub fn goal_target_is(index : Int, target : Bytes) -> Bool {
  guard index >= 0 && index < 8 else { return false }
  has_public_string(stage_path(index) + b"/target/" + target)
}

pub fn goal_points(index : Int) -> Int? {
  guard goal_kind_is(index, b"score") else { return None }
  room_number(OBJECTIVE_DEADLINE_STRING + 42 + index * 3, stage_path(index) + b"/target/")
}

pub(all) struct WaterSurvey {
  sampled : Int
  water : Int
  connected : Bool?
}

fn water_route(cells : UninitializedArray[Byte], width : Int, start : Int, goal : Int, unknown : Bool) -> Bool {
  let size = cells.length()
  let seen : UninitializedArray[Byte] = UninitializedArray::make(size)
  for i in 0..<size { seen[i] = b'\x00' }
  let queue : UninitializedArray[Int] = UninitializedArray::make(size)
  let mut count = 0
  fn add(i : Int) -> Unit {
    if seen[i] != b'\x00' || !(cells[i] == b'w' || (unknown && cells[i] == b'?')) { return }
    seen[i] = b'y'
    queue[count] = i
    count = count + 1
  }
  add(start)
  let mut n = 0
  while n < count {
    let i = queue[n]
    if i == goal { return true }
    if i % width > 0 { add(i - 1) }
    if i % width + 1 < width { add(i + 1) }
    if i >= width { add(i - width) }
    if i + width < size { add(i + width) }
    n = n + 1
  }
  false
}

/// Only the named rectangle is considered. Unknown samples are never treated as proof.
pub fn survey_water(x : Int, y : Int, width : Int, height : Int,
                    ax : Int, ay : Int, bx : Int, by : Int) -> WaterSurvey? {
  guard x >= 0 && y >= 0 && x < 512 && y < 512 && width > 0 && height > 0 &&
    width <= 512 - x && height <= 512 - y && width * height <= 4096 else { return None }
  guard ax >= x && ax < x + width && ay >= y && ay < y + height &&
    bx >= x && bx < x + width && by >= y && by < y + height else { return None }
  let cells : UninitializedArray[Byte] = UninitializedArray::make(width * height)
  let mut sampled = 0
  let mut water = 0
  for i in 0..<(width * height) {
    cells[i] = b'?'
    guard cell(x + i % width, y + i / width) is Some(point) else { return None }
    guard get(point, PROP_REVEALED) is Some(explored) else { return None }
    if explored == 0L { continue }
    guard get(point, PROP_LAND_TYPE) is Some(land) else { return None }
    sampled = sampled + 1
    if land == 2L {
      water = water + 1
      cells[i] = b'w'
    } else {
      cells[i] = b'l'
    }
  }
  let start = (ay - y) * width + ax - x
  let goal = (by - y) * width + bx - x
  let connected = if water_route(cells, width, start, goal, false) {
    Some(true)
  } else if water_route(cells, width, start, goal, true) {
    None
  } else {
    Some(false)
  }
  Some({ sampled, water, connected })
}

fn rule_slot(code : Bytes, offset : Int) -> Int? {
  guard technology(code) is Some(product) else { return None }
  let handle = product - REF_TYPE
  guard handle > 0L && handle < ((2147483647 - RULE_BASE) / RULE_STRIDE).to_int64() else { return None }
  Some(RULE_BASE + handle.to_int() * RULE_STRIDE + offset)
}

fn rule_number(code : Bytes, offset : Int) -> Int? {
  guard rule_slot(code, offset) is Some(slot) else { return None }
  room_number(slot, b"ra-arena/type-v1/" + code + b"/")
}

fn rule_integer_at(code : Bytes, offset : Int, index : Int) -> Int? {
  guard index >= 0 && index < 65536 && rule_number(code, offset) is Some(count) && index < count else { return None }
  if offset == RULE_FOUNDATION {
    guard technology(code) is Some(product) else { return None }
    let handle = product - REF_TYPE
    guard handle > 0L && handle <= 15999L else { return None }
    room_number(VISUAL_FOUNDATION + handle.to_int() * 65536 + index, b"ra-arena/type-v1/" + code + b"/")
  } else {
    rule_number(code, offset + 1 + index)
  }
}

fn rule_element(code : Bytes, offset : Int, index : Int) -> Bytes? {
  guard index >= 0 && index < RULE_STRIDE && rule_number(code, offset) is Some(count) && index < count else { return None }
  guard rule_slot(code, offset + 1 + index) is Some(slot) else { return None }
  named_bytes(slot, b"ra-arena/type-v1/" + code + b"/")
}

fn named_bytes(slot : Int, prefix : Bytes) -> Bytes? {
  let text = Bytes::make(256, b'\x00')
  guard read_name(NAME_STRING, slot, text) is Some(n) && n > prefix.length() else { return None }
  for i in 0..<prefix.length() {
    if text[i] != prefix[i] { return None }
  }
  Some(Bytes::makei(n - prefix.length(), fn(i) { text[prefix.length() + i] }))
}

/// Compare optional ABI bytes without enabling SIMD.
pub fn same_bytes(value : Bytes?, expected : Bytes) -> Bool {
  guard value is Some(bytes) && bytes.length() == expected.length() else { return false }
  for i in 0..<bytes.length() {
    if bytes[i] != expected[i] { return false }
  }
  true
}

/// Current sight is independent of the presence of a dynamic terrain sample.
pub(all) struct CellSample {
  visible : Bool?
  live_kind : Int?
  gems_marked : Bool
  object_name : Bytes?
  overlay_name : Bytes?
}

pub fn cell_sample(x : Int, y : Int) -> CellSample? {
  guard x >= 0 && y >= 0 && x < GRID_SIDE && y < GRID_SIDE else { return None }
  guard has_public_string(b"ra-arena/cell-v1") else { return None }
  let slot = GRID_BASE + (y * GRID_SIDE + x) * GRID_STRIDE
  let prefix = b"ra-arena/cell-v1/"
  guard room_number(slot, prefix) is Some(bits) && bits > 0 && bits < 128 else { return None }
  let visible = if (bits & GRID_EXPLORED) == 0 { None } else { Some((bits & GRID_VISIBLE) != 0) }
  let sample = bits & 15
  guard sample <= 12 else { return None }
  Some({
    visible,
    live_kind: if sample == 0 { None } else { Some(sample - 1) },
    gems_marked: (bits & GRID_GEMS) != 0,
    object_name: if sample == 0 { None } else { named_bytes(slot + 1, prefix) },
    overlay_name: if sample == 0 { None } else { named_bytes(slot + 2, prefix) },
  })
}

/// Published seat role. An unrecognized or absent extension stays unknown.
pub fn role() -> Bytes? {
  named_bytes(OBJECTIVE_DEADLINE_STRING + 1, b"ra-arena/match-info-v1/role/")
}

/// Standard VERA mode class. This cannot identify the multiplayer mode.
pub fn game_mode_class() -> Bytes? {
  guard get(REF_GLOBAL, PROP_GAME_MODE) is Some(id) && id > 0L && id <= 2147483647L else { return None }
  named_bytes(id.to_int(), b"")
}

/// Target Cell, value None.
pub fn attack_move(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_ATTACK_MOVE, actor, target, 0L) == STATUS_OK
}

/// Target Object, value None.
pub fn attack(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_ATTACK, actor, target, 0L) == STATUS_OK
}

/// Target None, value None.
pub fn stop(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_STOP, actor, 0L, 0L) == STATUS_OK
}

/// Target None, value Techno.
pub fn queue_production(house : Int64, value : Int64) -> Bool {
  order(house, CMD_QUEUE_PRODUCTION, 0L, 0L, value) == STATUS_OK
}

/// Target Cell, value Building.
pub fn place_ready_building(house : Int64, target : Int64, value : Int64) -> Bool {
  order(house, CMD_PLACE_READY_BUILDING, 0L, target, value) == STATUS_OK
}

/// Target None, value FactoryKind.
pub fn take_product(house : Int64, value : Int64) -> Bool {
  order(house, CMD_TAKE_PRODUCT, 0L, 0L, value) == STATUS_OK
}

/// Target Object, value None.
pub fn move_to_object(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_MOVE_TO_OBJECT, actor, target, 0L) == STATUS_OK
}

/// Target Any, value None.
pub fn guard_target(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_GUARD, actor, target, 0L) == STATUS_OK
}

/// Target None, value None.
pub fn undeploy_building(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_UNDEPLOY_BUILDING, actor, 0L, 0L) == STATUS_OK
}

/// Target Cell, value None.
pub fn set_rally(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_SET_RALLY, actor, target, 0L) == STATUS_OK
}

/// Target None, value Techno.
pub fn suspend_production(house : Int64, value : Int64) -> Bool {
  order(house, CMD_SUSPEND_PRODUCTION, 0L, 0L, value) == STATUS_OK
}

/// Target None, value Techno.
pub fn cancel_production_by_type(house : Int64, value : Int64) -> Bool {
  order(house, CMD_CANCEL_PRODUCTION_BY_TYPE, 0L, 0L, value) == STATUS_OK
}

/// Target None, value None.
pub fn sell_building(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_SELL_BUILDING, actor, 0L, 0L) == STATUS_OK
}

/// Target None, value None.
pub fn toggle_repair(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_TOGGLE_REPAIR, actor, 0L, 0L) == STATUS_OK
}

/// Target None, value None.
pub fn unload_passengers(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_UNLOAD_PASSENGERS, actor, 0L, 0L) == STATUS_OK
}

/// Target Object, value None.
pub fn capture_building(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_CAPTURE_BUILDING, actor, target, 0L) == STATUS_OK
}

/// Target Object, value None.
pub fn plant_c4(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_PLANT_C4, actor, target, 0L) == STATUS_OK
}

/// Target Cell, value SuperWeapon.
pub fn launch_super_weapon(house : Int64, target : Int64, value : Int64) -> Bool {
  order(house, CMD_LAUNCH_SUPER_WEAPON, 0L, target, value) == STATUS_OK
}

/// Target None, value None.
pub fn toggle_infantry_deploy(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_TOGGLE_INFANTRY_DEPLOY, actor, 0L, 0L) == STATUS_OK
}

/// Target Cell, value None.
pub fn force_attack_cell(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_FORCE_ATTACK_CELL, actor, target, 0L) == STATUS_OK
}

/// Target Cell, value None.
pub fn sell_wall_at_cell(house : Int64, target : Int64) -> Bool {
  order(house, CMD_SELL_WALL_AT_CELL, 0L, target, 0L) == STATUS_OK
}

/// Target None, value None.
pub fn scatter(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_SCATTER, actor, 0L, 0L) == STATUS_OK
}

/// Target None, value None.
pub fn toggle_primary_factory(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_TOGGLE_PRIMARY_FACTORY, actor, 0L, 0L) == STATUS_OK
}

/// Target Object, value None.
pub fn enter(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_ENTER, actor, target, 0L) == STATUS_OK
}

/// Target Cell, value None.
pub fn harvest(house : Int64, actor : Int64, target : Int64) -> Bool {
  order(house, CMD_HARVEST, actor, target, 0L) == STATUS_OK
}
