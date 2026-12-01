# 对局视频（P4）

`RaArena video` 用已封口的 VERA 回放生成 MP4，无需操作游戏窗口。观战器按导演时间线快进、切换视角并输出 BGRA，Arena 把像素交给 ffmpeg。**裁判主机不绘图，也不读取导演脚本。**

## 快速开始

先按[观战器构建说明](vera-viewer.md)编译 `ra-arena-viewer`，设置 `RA2_DIR` 或传 `--game DIR`。需要能运行隐藏窗口和 wgpu 的环境（不等同于无窗口系统的 CI），以及包含 `libx264`、`libass` 的 ffmpeg。标题字体由系统（Arial 或回退字体）提供；使用中文字幕需安装包含相应字形的字体。

```powershell
dotnet build dotnet/Arena -c Release
$arena = '.\dotnet\Arena\bin\Release\net8.0\RaArena.exe'
& $arena video --replay runs/demo/replays/round-1.json --auto --out highlights.mp4
& $arena video --replay runs/demo/replays/round-1.json --director examples/video-director.json --out match.mp4 `
    --resolution 1920x1080 --fps 30 --crf 20 --audio none --raw-hash
```

`--auto` / `--director` 二选一。默认 1280×720、30 fps、CRF 20、无声；支持 `--resolution WxH`（偶数，宽 320–4096、高 240–4096，仍受 GPU 限制）、`--fps 1..60`、`--crf 0..51`、`--viewer FILE`、`--ffmpeg FILE`。默认从 `target/fast` 或 `third_party/vera20k/target/fast` 找 viewer，从 PATH 找 ffmpeg。输出必须是尚不存在的 `.mp4`；只在编码成功后发布成品。Windows 使用同用户单向命名管道传图，其他平台用临时目录的一张可复用 BGRA 文件（未实测）；都不会写出整段原始视频。

## 导演 JSON v1

```json
{
  "version": 1,
  "titleCard": { "seconds": 3 },
  "segments": [
    {
      "startFrame": 0, "endFrame": 180, "view": "observer",
      "camera": { "cell": [96, 100], "zoom": 0.9 },
      "sidebar": false, "info": true, "caption": "开局", "speed": 1
    },
    {
      "startFrame": 450, "endFrame": 900, "view": "p1",
      "camera": { "from": [96, 100], "to": [108, 117], "easing": "smoothstep", "zoom": 1.15 },
      "sidebar": true, "speed": 2
    },
    {
      "startFrame": 1500, "endFrame": 1950, "view": "p2",
      "camera": { "followUnit": 4294967297, "zoom": 1.4 }, "speed": 4
    }
  ],
  "endCard": { "seconds": 3, "subtitle": "回放结束" }
}
```

- `segments` 读取后按 `startFrame` 排序，各段必须不重叠。`startFrame` 含、`endFrame` 不含（可填回放最后帧号 + 1）。空档使用硬切。帧号与 bot 决策步号的换算见 [Trace 对齐说明](trace.md#cli)。
- `view`：`observer`（默认）、`p1`、`p2`；锁定视角时用 `own` 或对应 `p1`/`p2`。脚本席位包括引擎内置 AI，但 VERA 不维护它的完整玩家迷雾观测，取该席画面可能大部分是黑的。
- `camera` 三选一：`cell` 固定格、`followUnit` 实体稳定 ID（不是 BotView 的 `uN` 别名；可从 observer 的 `video_probe` 回执获取）、`from` + `to` 两格之间平移。跟随对象在本段起点必须存活；之后消失时回到开局镜头。平移支持 `linear` 或默认 `smoothstep`，按输出帧对世界坐标插值；`zoom` 为 0.5–4，默认 1，实际镜头仍受地图边界限制。省略镜头时回到开局位置。示例格子及实体 ID 需替换成目标回放中的值。
- `sidebar` 默认关闭；`info` 默认显示双方名字、当前画面对应的游戏计时和已记录的**终局**分数（若双方都有分数）；不是逐帧战斗积分。`caption`、卡片 `title` / `subtitle` 可以是普通文字（最多 160 字符，可用 `\n` 换行）。卡片省略则不绘制；每张 `seconds` 为 1–15，默认 3。未自定义时，片头显示对手、地图、赛果，片尾显示赛果和游戏时间。独立 `video` 无终局记录时不猜赢家；由 `run` 调用时用裁判实际赛果。
- `speed` 为 1、2 或 4，默认 1。每段第 `i` 个画面采样 `startFrame + floor(i × tick_hz × speed / fps)`，不受墙钟影响；漏过的模拟帧仍推进并校验。所有片段只向前播放，省去重载及关键帧缓存。绘制后仍校验到回放末帧；源回放出错不会发布 MP4。

## 自动导演

长局输出 60 秒：头尾卡各 3 秒，中间按前、中前、中后、结尾依次取 10、14、14、16 秒。原对局至少 108 秒时以 2× 播放，否则按 1×；不足 54 秒时直接播放整局。最后一张战场画面使用回放末帧。开局以 P1 出生格拍基地发展；之后每秒比较相邻的只读实体快照，按 12×12 格分桶统计掉血和消失（包括出售、部署或进入载具等）。镜头切到权重最大桶的加权中心，无变化时保留原镜头。取样窗口优先涵盖开局和终局。

## 随赛后导出与隐私

```powershell
& $arena run --config examples/cpp-vs-brutal.json --out runs/demo --video auto
& $arena run --config examples/cpp-vs-brutal.json --out runs/own --video auto --video-view own --video-bot contestant
& $arena video --replay runs/demo/replays/round-1.json --auto --lock-seat 1 --out own.mp4
```

`run --video auto|none|FILE`（默认 `none`）在每轮判分后导出 `videos/round-N.mp4`。`results.jsonl` 的 `video` 为相对路径，未生成时为 `null`。不支持的后端、无完整回放（如提前弃权）、导演错误、缺少工具或编码失败只写诊断，不改变胜负、计分或比赛退出规则。`run` 也接受上述编码选项，用 `--vera-viewer` 指定 viewer。

**发给 agent 时用 `--video-view own` 并明确 `--video-bot NAME`。** 它跟随 bot 换边；不指定名称时先用有效 `traceBot`，否则仅在整个配置恰有一个公开 C++ bot 时自动选它。找不到具名的本局公开席位就不导出，绝不退回另一方或观察者。单次命令 `--lock-seat 1|2` 则由调用者明确指定席位。viewer 自身拒绝换视角、观察者活动探测和实体跟随；锁定自动镜头固定在自己出生点，省略分数，不展示落败后的原版全图，战场部分输出黑帧。正常游戏合法揭开的视野仍可见。自定义字幕和手动镜头由出片者审查，不要编码隐藏位置或对手信息。**只分发审查后的 MP4，不分发回放、运行目录或 viewer 控制权限；这不是沙箱。**

## 确定性、性能与限制

- `--raw-hash` 输出写给 ffmpeg 的完整 BGRA 字节流 SHA-256（包含片头片尾黑底，不含 ffmpeg 合成的文字）。同一机器、驱动、GPU、素材、配置和导演可比较此哈希。若要比较字幕与编码后的画面，用 `ffmpeg -i match.mp4 -f framemd5 -`；不要依赖容器字节一致。
- 命令输出端到端墙钟、累计向前步进时间、最大单次步进耗时及 capture fps（GPU 绘制、读回、帧传输；步进和 ffmpeg 编码单独计）。`--raw-hash` 另有 CPU 成本。切过的模拟帧仍然消耗模拟时间。
- 只支持 Arena VERA 已封口回放。`--audio none` 是唯一支持的选项：VERA 的诊断 PCM 工具面向观测捕获，控制模式关闭音频。后续需让 SFX 混音和视角服从导演采样时钟，并处理切点／倍速／私有听觉，而不是采集系统声音。
- 可运行 `RaArena self-test-video`，不需要零售素材、GPU 或 ffmpeg。
