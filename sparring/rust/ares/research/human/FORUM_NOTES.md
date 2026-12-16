# 玩家论坛复查中的成立条件

承接 [逐对象检索](OBJECTS.md)。为每个对象另以英文别名配合 XWIS、CnCNet 检索。140 组中 136 组返回网址，许多结果是地图列表、社区平衡补丁和资料页，不能算作 136 份攻略。YDOG、YADOG、GAFWLL、CAHOSP 这轮没有得到论坛链接。以下只列值得单独防误用的讨论。XWIS 限索引文字，原文版权归各作者，未确认转载许可。数值为本机 YR rulesmd.ini 的节级静态核对，不含折扣、免费单位、完整引擎行为或对战收益。

|对象与资料|玩家线索|先核对，再比较|
|---|---|---|
|FV、E1 [YR 对尤里](https://xwis.net/forums/index.php/topic/66321-just-started-out-on-yr-mind-control/page-1)|以大兵配合步兵车给对手早期经济施压|FV 的 Passengers=1、SizeLimit=1，E1 的 Size=1。两名大兵同时搭乘需两车，最低总价 1600。比较一车一人与两组并发并扣除运输时间。切勿把缩略说法解析成一车两人|
|BRUTE、INIT [YR 玩家指南](https://xwis.net/forums/index.php/topic/62084-yr-players-guide/)|狂兽人侦察可加新兵作后备，文中举 Dune Patrol、Blood Feud|BRUTE 单价 500，INIT 200。与另外派工程师争抢同一兵营队列，等候使首井失去则取消。Dune Patrol 不等于 PCOFDUNE|
|GHOST、BFRT、FV [YR 玩家指南](https://xwis.net/forums/index.php/topic/62084-yr-players-guide/)|对伊拉克时让海豹随步兵车或要塞保护队伍|GHOST 要 GAPILE、RADAR，FV 需 GAWEAP，BFRT 还需 GATECH。单海豹成本组合 1600 对 3000。载员格、IFVMode 与 OpenTopped 分别处理。尚无雷达时不可预支该反制|
|GGI、SNIPE [ToE 位置手册](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/page-1)|多人手册常见要塞配重装大兵和狙击车掩护|BFRT 有 5 个乘员位，五名 GGI 连车名义 4000。专属 SNIPE 受 RequiredHouses=British 限制，其他国家不能照抄。减少一名乘员以测试提前到场的机会价值|
|DESO、BORIS、BFRT [ToE 混编](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/page-3)|作者举出要塞载苏军英雄或辐射工兵|DESO 要伊拉克、NAHAND 和 RADAR，BORIS 需 NAHAND 与 NATECH，BuildLimit=1。普通单科技树无法同时生产 BFRT 和这组人员。必须确有跨科技生产或其他合法来源，实际可上车才保留|
|TELE [磁电讨论](https://xwis.net/forums/index.php/topic/101608-how-can-i-use-certain-yuri-units-most-effectively/page-3)|玩家讨论利用牵引后的落点反制牵引者|目标是否合法、是否真的被抬起、预测落点和剩余时间必须逐步核对。没有引擎验证时只记录结束位置和损失，不能把点击计为已改变归属或必然摧毁|
|SPY [ToE 间谍建议](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/page-1)|早期通道较多，伪装选择会暴露意图|人类对不合阵营的伪装起疑，内置 AI 未必同样判断。将早进入与等下一次对方卸矿分开比较。配置只确认可伪装与可渗透，经济对照见 [H07–09](VALIDATION.md)|
|BEAG、ORCA [韩国讨论](https://xwis.net/forums/index.php/topic/140475-how-many-shots-for-harrierblack-eagle/)|帖子整理 YR 黑鹰出动经验，并没有完整验证普通入侵者|BEAG 要 Alliance 与 RADAR，ORCA 另核停机条件。用各自版本的重装填时间、返航和目标实际血量做独立试验。不要把黑鹰经验用于美国空军|
|SHAD [YR 玩家指南](https://xwis.net/forums/index.php/topic/62084-yr-players-guide/)|May Day、Lake Blitzen 等地图可借空运避开地面绕行|SHAD 有 5 个位置，SizeLimit=2，成本 1000。逐个核验载员与目标降落面，若绕行延迟小于装卸代价就走地面。两张示例都不属于四图基准|
|BSUB、YAYARD [海图争议](https://xwis.net/forums/index.php/topic/173367-ra2-book-of-knowledge/page-3)、[反制讨论](https://xwis.net/forums/index.php/topic/101608-how-can-i-use-certain-yuri-units-most-effectively/page-2)|玩家认为尤里海军较早成形，建议及早观察船坞|BSUB 实际需要 YAYARD 和 RADAR，不能只有雷达。D 图须另核水域和船厂位置。I、H、E 三张图 YAYARD 均覆盖至 11，标准科技下应直接过滤。参见[四图卡](OPENINGS.md)|
|YTNK、YAGGUN [ToE 对空经验](https://xwis.net/forums/index.php/topic/151323-official-toe-handbook/)|作者以不同空中目标比较盖特车辆和其他单位|移动跟随和建筑固定覆盖有不同接触窗口。核对当前局 RateDown、WeaponStages 及是否持续交战，再判断先保护矿厂还是跟随部队|
|NATBNK、YAGRND [尤里防守讨论](https://xwis.net/forums/index.php/topic/101608-how-can-i-use-certain-yuri-units-most-effectively/page-2)|玩家强调坦克碉堡与回收厂共同支撑防守|拆成两项消融。对手绕路时比较驻车与机动，回收只统计实际到达并给钱的对象。不能从讨论中的阵营强弱判断直接加固定胜率|

复核时读取本局有效对象节的 Cost、Prerequisite、RequiredHouses、BuildLimit、Passengers、SizeLimit、Size、IFVMode、OpenTopped、Bunkerable。版本偏差可先运行 `python -B sparring/rust/ares/research/human/check_objects.py --rules ini/rulesmd.ini` 做选定字段的烟雾检查。该脚本每对象只查一项，不能代替上述多字段与实际动作验证。
