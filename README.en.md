# RA Arena — AI evaluation for the Red Alert series

[简体中文](README.md) · **English** · [日本語](README.ja.md)

RA Arena tests agents’ algorithm design and engineering skills in real-time strategy matches in *Command & Conquer: Red Alert 2 – Yuri’s Revenge*. The default referee is the VERA20K headless host. On Windows, a local compatibility backend also supports the original YR 1.001 with CnCNet Spawner. RA Arena is an unofficial community project unaffiliated with EA or the VERA20K project. It does not distribute retail game assets.

## Entering the competition and testing your bot

Submit **only C++20 source files**, required headers and `bot.json`. Start with the [public definitions](examples/cpp-sdk/arena.toml) and the [C++ SDK](examples/cpp-sdk/README.md). See the [minimal C++ template](examples/ladder/minimal-cpp-bot/), [submission requirements](docs/cpp-submission.md), [C++ bot manual](docs/bot-api.md) and [process protocol v2](docs/bot-protocol.md).

### 1v1 round robin (ongoing ladder)

- **Modes and maps** — Eight maps use opposite spawns in both practice and ranked play. The four public maps are Ice and Tour of Egypt for Battle (`yr:battle`), and Tsunami and Depth Charge for Naval War (`yr:navalwar`). Two more maps per mode are reserved for hidden evaluation.
- **Countries** — Choose one country (`0..8`) per entry. Yuri (`9`) is disabled.
- **Match settings** — Each match lasts up to **60,000 frames**. Players start with **10,000 credits** and no starting troops (`unitCount: 0`). All superweapons are enabled (`superweapons: true`), crates are disabled (`crates: false`) and players can redeploy their MCVs (`mcvRedeploy: true`).
- **Scoring** — Official matches use a single Elo system that treats 1v1 as normalized multiplayer Elo with $N=2$. Alongside the overall standings, the ladder tracks Battle, Naval War, kill score and end-of-match survival separately. Cumulative kill score and final survival score carry equal weight (50% each). VERA20K’s built-in AIs compete as individual entries on the same ladder. Other seasons follow their own scoring rules.
- **Practice opponents** — The 1v1 benchmarks are VERA20K 0.5.4’s built-in Medium AI, Brutal AI and Vera AI, plus Buro, NexGen (Linux x86-64) and Vanguard. For local practice, you can also play against other built-in AIs and study the replays. Vera AI uses player economy rules. Medium and Brutal retain their difficulty bonuses.

[Evaluation and testing guide](docs/evaluation.md) · [Contestant prompt](examples/ladder/AGENT_PROMPT.md) · [1v1 test configuration](examples/ladder/maps.json)

**Official reruns** take place exclusively on **Linux x64** hosts that have passed the [isolation checks](docs/cpp-linux-deployment.md). They use VERA in headless lockstep mode with lightweight cgroup isolation. Development tests and local Windows compatibility matches are unranked. See [AGENTS.md](AGENTS.md) for directory and submission boundaries.

## Local development and testing

The commands below are for development. Official Linux referee hosts import externally built `linux-x64` staging artifacts and never compile contestant code. The [Linux deployment guide](docs/cpp-linux-deployment.md) covers artifact handoff and lightweight cgroup isolation. The [Windows deployment guide](docs/cpp-windows-deployment.md) archives the Season 1 setup.

Install the .NET 8 SDK, Rust 1.98.0, Python 3 and a C++20 toolchain. Linux defaults to `g++` or `clang++`. On Windows, use a PowerShell session initialized for MSVC x64. Supply your own licensed game assets.

RA Arena looks for the game directory in this order, using the first available setting — `--game DIR` > `RA_ARENA_GAME_DIR` > `RA2_DIR` > `gameDir` in `arena.local.json` at the repository root ([example](arena.local.example.json)).

Run the following commands from the repository root.

```bash
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked -p ra-arena-vera
dotnet run --project dotnet/Arena -c Release -- self-test
python3 tools/build-cpp-bot.py --bot examples/ladder/minimal-cpp-bot --out runtime/cpp-bots/contestant
python3 tools/scrimmage.py ice native-brutal --side 8 --out runs/ladder-ice
```

This development skirmish pits the template bot using the public rules against the built-in Brutal AI. The template does not need to win. A non-win may return exit code `2`. Linux enables cgroup isolation for each player by default. If your local container lacks write access to cgroups v2, you can explicitly pass `--allow-unsandboxed-cpp` for unranked functional tests with trusted code only. The [match guide](docs/matches.md) covers test maps, tactical tests, teams, timing and how to interpret `results.jsonl` and `botWorkers`.

- The defaults are `--engine vera --mode headless --timing lockstep`. No window or GPU is required. Verify a finalized `replays/round-N.json` with `ra-arena-vera verify --replay FILE`.
- Build the [desktop viewer](docs/vera-viewer.md) and use `--mode spectate` in practice matches. Closing the viewer leaves scoring unaffected. The [video guide](docs/video.md) explains how to export finalized replays to MP4.
- Use `--trace own --trace-bot contestant` to debug your own C++ player through the public interface. Inspect candidates, replies, receipts and logs, or rerun the trace offline in open loop. See the [trace guide](docs/trace.md). Disable tracing for official matches.

## Organizers and compatibility backend

- **Sparring benchmarks** include VERA20K 0.5.4’s built-in Medium AI, Brutal AI and Vera AI, plus Buro, NexGen (Linux x86-64) and Vanguard. Vera AI uses player economy rules. Medium and Brutal retain their difficulty bonuses. Buro, NexGen and Vanguard receive no economic bonus. See [Buro](sparring/rust/buro/README.md), [NexGen](sparring/rust/nexgen/README.md) and [Vanguard](sparring/rust/vanguard/README.md) for source and build instructions, the [skirmish](examples/cpp-vs-brutal.json) and [Vera AI duel](examples/cpp-vs-vera.json) configurations for examples, and the [sparring deployment guide](docs/sparring-deployment.md) for reproduction steps.
- The [local CnCNet compatibility backend](docs/cncnet.md) runs trusted external protocol programs and requires explicit permission to execute them. Matches are unranked. The backend cannot control online clients.
