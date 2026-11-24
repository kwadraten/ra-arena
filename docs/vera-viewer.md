# RA Arena 观战器（P2a）

`ra-arena-viewer` 是改造的桌面客户端：**Modified build, based on VERA20K**。请自备与主机相同的零售《尤里的复仇》素材及地图；项目不分发 EA 数据。使用仓库锁定的 Rust 1.98.0，从项目根目录构建：

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
cargo build --release --locked -p ra-arena-vera
cargo build --manifest-path third_party/vera20k/Cargo.toml --locked --profile fast -p vera20k --features arena --bin ra-arena-viewer
```

以上设置统一了产物目录。未设置 `CARGO_TARGET_DIR` 时，主机在 `target/release`，观战器在 `third_party/vera20k/target/fast`。以下示例假设各终端已将 `$env:RA2_DIR` 设为零售安装目录。

## 实时观战

先在一个终端启动主机，输出文件须不存在：

```powershell
.\target\release\ra-arena-vera run --config examples/vera-match.json --replay-out match.json --controller builtin:rush --controller builtin:economy --live-out match.jsonl --live-pace realtime
```

等 `match.jsonl` 创建后，在另一个终端启动：

```powershell
.\target\fast\ra-arena-viewer --arena-follow match.jsonl --ra2-dir "$env:RA2_DIR"
```

从帧 0 播放，以记录中的帧率（默认 45 Hz）前进，不跳帧追赶。暂时没有新帧时显示 **Waiting for host…**，镜头和视角仍可操作。收到封口并核对末态后停在最后画面；收到主机错误、管道断开或哈希不符时停止并显示错误。若文件写入者被强制终止而未写错误记录，观战器无法把 EOF 与暂时缺帧区分，此时用 `Esc` 退出。文件与管道细节见[协议](vera-protocol.md#实时回放流p2a)。

## 已完成回放

```powershell
.\target\fast\ra-arena-viewer --arena-replay match.json --ra2-dir "$env:RA2_DIR"
.\target\release\ra-arena-vera verify --replay match.json
```

自定义地图需能从零售安装目录找到，或与回放放在同一目录（也会查找上一级）。JSONL 文件不因封口变成普通 JSON；用 `--arena-follow` 重看 JSONL，用 `--arena-replay` 打开 `--replay-out` 的完整回放。

可用 `--arena-replay` 的 `--replay-capture <绝对路径.png>` 诊断末帧。路径须在源码仓库外且文件（包括同名 `.json`）均不存在。观战器用隐藏窗口和 GPU 渲染，写出 1280×960 PNG 与同名 JSON 哈希校验回执后退出。不支持指定任意帧，也不保证不同 GPU 上的 PNG 字节一致。

## 操作及限制

| 操作 | 按键 |
| --- | --- |
| 切换视角 | `Tab`：观察者 → P1 → P2 → 观察者；`0` 直接看全图，`1`/`2` 直接看对应席位的迷雾视角 |
| 移动镜头 | 方向键、在战场右键拖动、在可用的小地图上点击 |
| 缩放 | 滚轮；中键恢复视距 |
| 退出 | `Esc` 或关闭窗口 |

切换只改变显示，不改命令归属、局内房屋控制或帧哈希。观战器不选中单位，也不能给任何席位下令。P2a 不提供跳转、任意帧离屏渲染或 JSON 控制；这些属于 P2b。
