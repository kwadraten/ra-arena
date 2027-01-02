# RA Arena 内部 VR1 v6 速查

由 [VR1 定义](../transport/vr1.toml)和[动作定义](../actions.toml)生成。请勿手改。

字段按制表符分隔。扩展列按协商结果发送。语义和适用条件见[主机说明](../../docs/vera-protocol.md)。

## 观测

| 行 | 固定字段 | 扩展 |
| --- | --- | --- |
| `u` | id x y | — |
| `o` | id x y category code hp max | mode cargo garrison transport state combat veterancy |
| `p` | credits output drain | — |
| `t` | x y kind | marks |
| `r` | x y | — |
| `D` | status | — |
| `I` | row | — |
| `q` | category code progress state queued | — |
| `L` | id x y category code health owner rank mode cargo occupants capacity | — |
| `M` | — | — |
| `m` | y x cells | — |
| `e` | id x y category code health | garrison owner_field |
| `n` | id x y category code health | garrison owner_field |
| `P` | name country kind state own | — |
| `a` | kind id a b | ty category |
| `c` | id names | — |
| `w` | code shape | — |
| `J` | px py pz | — |
| `S` | house sw seconds | — |
| `W` | code state frames | — |

## 每席观测上限

| 预算 | 上限 |
| --- | ---: |
| `bytes` | 1048576 |
| `own` | 1024 |
| `terrain` | 4096 |
| `contact` | 512 |
| `production` | 1024 |
| `order` | 1800 |
| `target` | 384 |
| `transport` | 64 |
| `place` | 128 |
| `force_cell` | 256 |
| `ally` | 1024 |

## 控制器回复

单行最多 16384 字节。指令主体按 `kind subject arg1 arg2` 排列，需要时追加扩展。

| 内部名称 | 授权来源 | 参数形状 | 扩展 |
| --- | --- | --- | --- |
| `move` | `a` / `c` | `cell` | — |
| `attack_move` | `a` / `c` | `cell` | — |
| `march` | `c` | `cell` | — |
| `attack_march` | `c` | `cell` | — |
| `march_path` | `c` | `cell` | 追加 1–5 组 x y |
| `attack_march_path` | `c` | `cell` | 追加 1–5 组 x y |
| `harvest` | `a` | `cell` | — |
| `force_attack` | `a` | `cell` | — |
| `attack` | `a` | `object` | — |
| `force_attack_target` | `a` | `object` | — |
| `capture` | `a` | `object` | — |
| `infiltrate` | `a` | `object` | — |
| `engineer_repair` | `a` | `object` | — |
| `disguise` | `a` | `object` | — |
| `board` | `a` / `c` | `object` | — |
| `repair_vehicle` | `a` | `object` | — |
| `stop` | `c` | `self` | — |
| `scatter` | `c` | `self` | — |
| `guard` | `c` | `self` | — |
| `guard_cell` | `c` | `cell` | — |
| `guard_target` | `c` | `object` | — |
| `fire_ground` | `c` | `cell` | — |
| `turret_fire` | `c` | `cell` | — |
| `set_rally` | `c` | `cell` | — |
| `primary_factory` | `c` | `self` | — |
| `enter` | `c` | `object` | — |
| `garrison` | `c` | `object` | — |
| `plant_c4` | `c` | `object` | — |
| `move_target` | `c` | `object` | — |
| `attack_move_target` | `c` | `object` | — |
| `sell_wall` | `a` | `world_cell` | — |
| `detonate` | `a` | `world_target` | — |
| `recycle` | `c` | `object` | — |
| `superweapon` | `w` | `special` | type |
| `power_toggle` | `c` | `self` | — |
| `set_archive` | `c` | `object` | — |
| `deploy` | `a` | `self` | — |
| `unload` | `a` | `self` | — |
| `repair` | `a` | `self` | — |
| `stop_repair` | `a` | `self` | — |
| `surrender` | `a` | `house` | — |
| `undeploy` | `a` | `self` | — |
| `sell` | `a` | `self` | — |
| `produce` | `a` | `product` | type category |
| `hold` | `a` | `product` | type category |
| `resume` | `a` | `product` | type category |
| `cancel` | `a` | `product` | type category |
| `place` | `a` | `placement` | type category |
