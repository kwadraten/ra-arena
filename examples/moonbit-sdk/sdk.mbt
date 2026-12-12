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

pub(all) struct Page {
  objects : FixedArray[Int64]
  count : Int
  next : Int64
}

/// Page through the visible objects of one house. Cursor zero ends a scan.
pub fn find(house : Int64, after : Int64) -> Page? {
  let query : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  query[0] = SCOPE_OBJECTS.to_int64()
  query[4] = house
  query[5] = house
  query[6] = after
  let out : FixedArray[Int64] = [0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L, 0L]
  let result : FixedArray[Int64] = [0L, 0L]
  guard raw_find(query, 64, out, 32, result) == STATUS_OK else { return None }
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

pub fn deploy_mcv(house : Int64, actor : Int64) -> Bool {
  order(house, CMD_DEPLOY_MCV, actor, 0L, 0L) == STATUS_OK
}
