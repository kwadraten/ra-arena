// Test-only map gives the construction yard a fast paradrop grant.
#export_name("vera_init")
pub fn load_bot() -> Unit { () }

#export_name("on_frame")
pub fn play() -> Unit {
  guard @sdk.seat_house() is Some(house) else { return }
  guard @sdk.find(house, 0L) is Some(page) else { return }
  if @sdk.frame() <= 1 && page.count == 1 {
    ignore(@sdk.deploy_mcv(house, page.objects[0]))
    return
  }
  if @sdk.frame() >= 256 {
    for i in 0..<page.count {
      let actor = page.objects[i]
      if @sdk.order_offered(@sdk.CMD_UNDEPLOY_BUILDING, actor, 0L, 0L) == Some(true) {
        ignore(@sdk.undeploy_building(house, actor))
        return
      }
    }
    return
  }
  guard @sdk.super_weapon(b"AmericanParaDropSpecial") is Some(sw) else { return }
  guard @sdk.cell(71, 118) is Some(target) else { return }
  guard @sdk.get(target, @sdk.PROP_REVEALED) == Some(0L) else { return }
  guard @sdk.order_offered(@sdk.CMD_LAUNCH_SUPER_WEAPON, 0L, target, sw) == Some(true) else { return }
  ignore(@sdk.launch_super_weapon(house, target, sw))
}
