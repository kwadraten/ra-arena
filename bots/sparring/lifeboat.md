# 保船厂、藏备用基地车

[CnCNet 海战讨论](https://forums.cncnet.org/topic/7441-naval-units-revamp/) 与[盟军单位资料](https://www.cnclabs.com/redalert2/allies/units.aspx)提供背景。原真人 B2 房关闭了收基地车；因此脚本走的是建造厂正常开局、工厂加维修厂再造备用 MCV 的路线。船厂需要能合法放下的水面，而不仅是侧栏里有造船厂选项。若一直无法放置，会取消已就绪的建筑并恢复发育。

脚本尝试在岸边让备用 MCV 登上登陆艇，然后驶离陆上威胁，原基地丢失后尝试重建。登陆艇能被发现和击沉；它没有强制和棋的能力。`lifeboat-{phases,shore,stall,drymap}.json` 检查有候选与无候选时的选择，不能代替实战验证。

主机侧的实据（engines/vera 源码与海岸夹具 trace）：

- `board` 候选没有距离门槛；唯一的开关是运输载具必须处于静止——乘客点击动作对运动中的非建筑载具回答 NoEnter。装载是否可行走由 Enter 使命的原生寻路负责，不需要脚本把 MCV 一步一步贴近船。
- 但 Enter 使命会在第一次 CAN_DOCK 握手时被打破：运输船与乘客必须处在同一移动区域（水面上的船与岸上人不同区，使命当场作废）。所以气垫船必须先**冲滩停在 MCV 旁的陆地上**，board 才有意义；水上漂浮的船只会让 MCV 冻在岸边。握手只发一次，然后彻底静默：重发 board 会重置 Enter 使命，重发 stop 会改写船的使命状态，任何一边都会破坏对接（proof3 里两者隔着一格互相看了 3700 帧）。装载在乘客踏上船格的 per-cell 到达处理中完成。
- `stop` 是参数化能力，主机从不把它枚举行作候选；必须用 `api.order('stop', id)` 构造。它的校验只看能力，不可能失败。
- 整批订单原子校验：任何一条命令非法，本席立即判负。直接坐标 `move` 只在能证明可进入的格子使用（气垫船＝可见且无单位占据的水格）；踩在别人占据的格子上的直接移动曾使整批被拒（`runs/human-meta-coast-lifeboat-proof`）。长途接驳用 `api.order('move', id, targetId)`（move_target），引擎自己在对象旁解算可进入格，校验不会失败。
- `enter`（参数化）只对建筑生效，不用于登船。
- 登船成功的判据：乘客从本方单位列表消失（主机 in_world 排除舱内乘员）、运输船存活、且 `unload` 候选开始出现（货舱非空的主机侧证明）。`Size`/`SizeLimit` 不是门槛：零售规则 AMCV Size=6、LCRF SizeLimit=6/Passengers=12，实际装载已证实。

`runs/human-meta-coast-lifeboat-proof4`（10000 帧对 idle 全程无违规）的完整证据链：5664 帧唯一一次 board 获准 → 5776–5824 帧备用 AMCV u19 从单位列表消失、LCRF u7 满血存活 → 5824 帧起 ferry 持续出现 unload 候选 → ferry 载客从滩头 (79,103) 经外海航行至 (57,113) 水格（terrain kind 2）并停泊，全程未卸载。

`--cases lifeboat --trace own --observe opponent` 使用《Isle of Oades》。在 `runs/human-meta-coast/` 的旧版录像中能看到一开始排了船厂，但两局均无落地、登船或海上撤离；该版本的两负不能算作对手成功识破藏船。旧实现每个决策步重发小步 move，登陆艇永远在运动中，于是 board 候选始终不出现（最近间距 7.81，隔着坡沿）；CMIN 在开局静止的登陆艇旁确实拿到过 board 候选，证明机制本身可用。
