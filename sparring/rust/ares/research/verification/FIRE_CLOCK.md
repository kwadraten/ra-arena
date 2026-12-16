# 静止单源扣血时钟

该实验只使用进攻席提交的攻击和本席可见血量。禁止把对手脚本、隐藏状态、比赛后判读结果或其他场次学到的参数交给实局模型。出生点、初始朝向和不可付费维修的建筑均为合成干预，不能计入原版胜率。

## 观测与预测

每 16 个模拟帧采样。Ares 只在普通、单发、可辨识、有效射程内的公开 attack 提交后跟踪同一己方单位和同一敌方目标。站位、所属、可见性、等级、重复目标、附近额外攻击来源、弹体、维修和中途换令均可能否决一个窗口。重放时须区分提交、自动续射、实测扣血和推定单发。目标消失或接触中断不提供击杀证据。

按敌方血量向下取整到五个百分点，满血 H、档位 p 对应整数区间

    L=max(1,ceil(H*p/100))
    U=min(H,ceil(H*(p+5)/100)-1)
    loss=[max(0,L_before-U_after), U_before-L_after]

用点估计到这个闭区间的最短距离作为绝对误差下界。零误差只表示兼容。旧 calibration.forecast 仍是上界，审计中的即时开火点模型是独立对照。

Calibration::estimate 在 observe 后调用，仅针对普通地面单位、固定建筑、可分辨的单发机制。用规则摘要、来源和目标类型、等级、装甲后伤害、射程、冷却、占地、弹道、炮塔、维修参数和每两格距离分桶。相同规则只在本局共用最多 64 桶，每次最多 8 个跟踪项，不保留历史目标标识作为命令。

- 完整 64 帧内恰好一次可兼容的可见下降且同一目标仍在，才可在末次观测当帧推测下一次扣血。若上次降档距当前 a 帧，间隔 R，延迟区间为 [R-a-16,R-a]，中点 R-a-8。仅当 R-a 至少 16 时使用。每次再次下令都需要重验，下一帧不保留旧相位。
- 满血开窗且只有一次降档才可更新首发经验分布。无降档记右删失，不能当即刻命中或未命中。至少两个完整样本，分布跨度不超过 32 帧，没有删失才取中位档中点。样本不足时只返回评估窗 [0,64] 和空点估计，这个上限不保证命中。
- 条件不足时整个估计为 None。estimated delay 已含弹道与采样误差，不得再叠加完整飞行时间，不修改武器伤害或射速。首次观测、弹道相位与实际开火帧不等价。低血、移动、火力密集或自动维修时尤其需要保留不确定性。
- diagnostics.clock.predictions 的顺序为来源、目标、区间下界、上界、点估计或 null、支持样本数、是否沿用续射相位。completed 只说明完整跟踪通过，ready 才是允许首发点估计的桶数。

## 重复验证

从 Ares 工作区运行，使用同一份带规则配置的 ares-bot.exe，两个同版裁判文件和全新的 runs 后缀。脚本会拒绝文件名不符、快照哈希不同或任务不匹配的样本。

```powershell
$tag = "-clock-study"
$cases = python -B -c "import sys;sys.path.insert(0,'research/verification');from calibration_fixture import CALIBRATION;print(*CALIBRATION,sep=chr(10))"
foreach ($case in $cases) {
    python -B research/verification/league.py --fixture $case --side 0 --enemy-side 6 --entry direct --mode yr:battle --opponent script --seed 42 --frames 320 --no-shroud --record-economy --ablate fronts --out "../../../runs/ares-$case$tag" --bot ../../../runtime/ares/target/fast/ares-bot.exe --judge ../../../runtime/ares/judge-fire/RaArena.exe --host ../../../runtime/ares/judge-fire/ra-arena-vera.exe
    if ($LASTEXITCODE -ne 0) { throw "fixture failed" }
}
python -B research/verification/check_fire_clock.py ../../../runs --suffix=$tag
python -B -m unittest discover -s research/verification
cargo test --locked --offline -p ares-bot --bin ares-bot calibration::
```

使用本机原版 MTNK 与 NAHAND 的射击关系，105mm 基础 65，AP 对 steel 为 45%，规则核取整得 29，ROF 为 60，目标满血 500。实验地图仅覆盖目标 ClickRepairable，并用事件转属，关闭 fronts 以减少开局回撤。更改这些基础规则时另建审计配置，不复用固定的 29 或 60。

fit 仅用于离线估计首次扣血中点，test 执行主留出，oblique 是独立斜向留出，用于复核在主留出上探索过的续射假设。先冻结参数及口径，后再运行未用过的初始条件。禁止用拟合样本修改留出集。每条完整 64 帧记录有四个相关观测点，按对局和开窗数量报告覆盖率。actual 只用发令时已写入的在线点预测，和同一子集的 immediate 比。用不同规则、地图、真实有雾长局另做外部检验。不可把此实验推广为所有射击的统一时钟。
