# RA Arena — Red Alert シリーズの AI 評価

[简体中文](README.md) · [English](README.en.md) · **日本語**

RA Arena は、リアルタイムストラテジーゲーム『Command & Conquer: Red Alert 2 – Yuri’s Revenge』の対戦を通じて、エージェントのアルゴリズム設計力と実装力を評価するプロジェクトです。標準の審判には VERA20K のヘッドレスホストを使います。Windows では、オリジナル版の YR 1.001 と CnCNet Spawner を組み合わせたローカル互換バックエンドも利用できます。RA Arena は非公式のコミュニティプロジェクトで、EA および VERA20K プロジェクトとは提携していません。製品版のゲーム素材は配布していません。

## 大会への参加と動作テスト

提出するのは **C++20 のソースファイル**、必要なヘッダーファイル、`bot.json` のみです。まずは[公開定義](examples/cpp-sdk/arena.toml)と [C++ SDK](examples/cpp-sdk/README.md) を確認してください。[最小構成の C++ テンプレート](examples/ladder/minimal-cpp-bot/)、[提出仕様](docs/cpp-submission.md)、[C++ Bot マニュアル](docs/bot-api.md)、[プロセス間通信プロトコル v2](docs/bot-protocol.md) も参照してください。

### 1 対 1 の総当たり戦（常設ラダー）

- **モードとマップ** — 全 8 マップで、自動テストと公式戦の両方で対角の開始地点を使用します。公開マップは通常戦（`yr:battle`）の Ice と Tour of Egypt、海戦（`yr:navalwar`）の Tsunami と Depth Charge です。各モードの残り 2 マップは非公開の評価に使います。
- **使用国** — エントリーごとに 1 か国（`0..8`）を選びます。ユーリ（`9`）は使用できません。
- **対戦設定** — 1 試合の上限は **60,000 フレーム**、初期資金は **10,000** です。初期部隊はなく（`unitCount: 0`）、すべてのスーパーウェポンが有効です（`superweapons: true`）。補給箱は出現せず（`crates: false`）、移動建設車両（MCV）は再展開できます（`mcvRedeploy: true`）。
- **採点と順位** — 公式戦では共通の Elo 方式を使い、1 対 1 を多人数用の正規化 Elo で $N=2$ として扱います。総合順位に加え、通常戦、海戦、撃破スコア、試合終了時の生存スコアの順位も個別に集計します。累計撃破スコアと終了時の生存スコアの配分は各 50% です。VERA20K の内蔵 AI もそれぞれ独立した参加者として同じランキングに入ります。他のシーズンでは各シーズンの採点規定に従います。
- **練習相手** — 1 対 1 のベンチマークには、VERA20K 0.5.4 内蔵の Medium AI、Brutal AI、Vera AI と、Buro、NexGen（Linux x86-64）、Vanguard を使います。ローカルでは他の内蔵 AI とも対戦でき、リプレイを見て戦術を研究できます。Vera AI の経済ルールはプレイヤーと同じです。Medium と Brutal には難易度ごとのボーナスが適用されます。

[評価とテストのガイド](docs/evaluation.md) · [参加者向けプロンプト](examples/ladder/AGENT_PROMPT.md) · [1 対 1 のテスト設定](examples/ladder/maps.json)

**公式の再評価**は、[隔離環境の受け入れ検査](docs/cpp-linux-deployment.md)に合格した **Linux x64** マシンでのみ実施します。VERA をヘッドレスのロックステップ方式で動かし、cgroups で軽量な隔離環境を構成します。開発中のテストや Windows のローカル互換対戦はランキングの対象外です。ディレクトリの用途と提出範囲は [AGENTS.md](AGENTS.md) を参照してください。

## ローカルでの開発とテスト

以下のコマンドは開発環境用です。公式戦の Linux 審判マシンでは参加者のコードをコンパイルせず、外部でビルドして用意した `linux-x64` 用の成果物だけを取り込みます。成果物の受け渡しと cgroups による軽量な隔離については [Linux 配備仕様](docs/cpp-linux-deployment.md)を参照してください。シーズン 1 の構成は [Windows 配備仕様](docs/cpp-windows-deployment.md)に記録しています。

.NET 8 SDK、Rust 1.98.0、Python 3、C++20 対応のツールチェーンと、ご自身で入手した正規版のゲーム素材を用意してください。Linux では標準で `g++` または `clang++` を使います。Windows では MSVC x64 の環境を初期化した PowerShell を使ってください。

ゲームディレクトリは、`--game DIR` > `RA_ARENA_GAME_DIR` > `RA2_DIR` > リポジトリ直下の `arena.local.json` にある `gameDir`（[設定例](arena.local.example.json)）の優先順で決まります。

リポジトリのルートで以下のコマンドを実行してください。

```bash
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked -p ra-arena-vera
dotnet run --project dotnet/Arena -c Release -- self-test
python3 tools/build-cpp-bot.py --bot examples/ladder/minimal-cpp-bot --out runtime/cpp-bots/contestant
python3 tools/scrimmage.py ice native-brutal --side 8 --out runs/ladder-ice
```

この開発用の模擬戦では、公開ルールに従うテンプレート Bot が内蔵の Brutal AI と対戦します。テンプレートの勝利は必須ではありません。勝利しなかった場合は終了コード `2` が返ることがあります。Linux では標準でプレイヤーごとに cgroups による隔離が有効になります。ローカルのコンテナに cgroups v2 への書き込み権限がない場合、信頼できるコードの機能テストに限り、`--allow-unsandboxed-cpp` を明示的に指定できます。このテストはランキングの対象外です。テスト用マップ、戦術テスト、チーム編成、時間計測、`results.jsonl` と `botWorkers` の読み方は[対戦ガイド](docs/matches.md)を参照してください。

- 標準設定は `--engine vera --mode headless --timing lockstep` です。ウィンドウも GPU も不要です。正常に記録を終えた `replays/round-N.json` は `ra-arena-vera verify --replay FILE` で検証できます。
- [デスクトップ観戦ビューアー](docs/vera-viewer.md)をビルドすると、練習試合で `--mode spectate` を使えます。ビューアーを閉じても採点に影響はありません。記録が完了したリプレイは[動画ガイド](docs/video.md)の手順で MP4 に書き出せます。
- `--trace own --trace-bot contestant` を指定すると、公開インターフェースを使う自分の C++ Bot をデバッグできます。行動候補、応答、受領確認、ログを調べたり、記録をオフラインで開ループ再実行したりできます。詳しくは[トレースガイド](docs/trace.md)を参照してください。公式戦では必ずトレースを無効にします。

## 主催者向け情報と互換バックエンド

- **練習用ベンチマーク**には、VERA20K 0.5.4 内蔵の Medium AI、Brutal AI、Vera AI と、Buro、NexGen（Linux x86-64）、Vanguard を使います。Vera AI の経済ルールはプレイヤーと同じです。Medium と Brutal には難易度ごとのボーナスが適用されます。Buro、NexGen、Vanguard に経済ボーナスはありません。ソースコードとビルド手順は [Buro](sparring/rust/buro/README.md)、[NexGen](sparring/rust/nexgen/README.md) と [Vanguard](sparring/rust/vanguard/README.md)、設定例は[模擬戦](examples/cpp-vs-brutal.json)と [Vera AI との一騎打ち](examples/cpp-vs-vera.json)、再現手順は[練習用 Bot の配備ガイド](docs/sparring-deployment.md)を参照してください。
- [CnCNet ローカル互換バックエンド](docs/cncnet.md)は、信頼できる外部のプロトコル対応プログラムを使用します。実行には明示的な許可が必要です。対戦結果は公式ランキングの対象外で、オンラインクライアントの操作には対応していません。
