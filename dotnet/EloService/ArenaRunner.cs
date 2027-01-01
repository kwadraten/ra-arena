using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using RaArena;

namespace RaArenaElo;

public sealed class ArenaRunner
{
    internal static int[]? IceStarts(string map, int seats, int seed)
    {
        if (seats != 2 || Path.GetFileName(map).ToLowerInvariant() is not ("ice" or "xmp32s8.map"))
            return null;
        return LadderMaps.Starts("XMP32S8.MAP", seed);
    }

    internal static void CheckStarts(JsonElement result, int[] expected)
    {
        if (!result.TryGetProperty("waypoints", out var points) || points.ValueKind != JsonValueKind.Object ||
            points.EnumerateObject().Count() != 2 ||
            !points.TryGetProperty("p1", out var first) || first.GetInt32() != expected[0] ||
            !points.TryGetProperty("p2", out var second) || second.GetInt32() != expected[1])
            throw new InvalidDataException($"Expected waypoints [{expected[0]}, {expected[1]}]");
    }

    private readonly EloConfig _config;
    private readonly string _workRoot;
    private readonly Random _rng = new();
    private readonly ConcurrentDictionary<string, int> _mapCapacityCache = new(StringComparer.Ordinal);

    public ArenaRunner(EloConfig config, string workRoot)
    {
        var clock = CompetitionLimits.Clock;
        if (config.BotMs != clock.BotCpuMs || config.BotWallMs != clock.BotWallMs ||
            config.IntervalFrames != CompetitionLimits.IntervalFrames || config.WorkerMemoryMb != CompetitionLimits.WorkerMemoryMb)
            throw new InvalidOperationException($"Ranked Elo requires botMs={clock.BotCpuMs}, botWallMs={clock.BotWallMs}, intervalFrames={CompetitionLimits.IntervalFrames} and workerMemoryMb={CompetitionLimits.WorkerMemoryMb}. Remove resource overrides to use the competition limits.");
        if (config.LongTermLadder) LadderMaps.Validate(config);
        _config = config;
        _workRoot = Path.GetFullPath(workRoot);
    }

    internal static void CheckLimits(JsonElement manifest, int frames, int externalSeats)
    {
        int wall = CompetitionLimits.Clock.VeraMatchSeconds(frames, externalSeats);
        if (!manifest.TryGetProperty("settings", out var settings) ||
            !settings.TryGetProperty("maxFrames", out var max) || max.GetInt32() != frames ||
            !settings.TryGetProperty("matchSeconds", out var match) || match.GetInt32() != wall ||
            !settings.TryGetProperty("loadSeconds", out var load) || load.GetInt32() != CompetitionLimits.LoadSeconds ||
            !manifest.TryGetProperty("matchLimits", out var limits) ||
            !limits.TryGetProperty("engineFps", out var fps) || fps.GetInt32() != TimingSettings.VeraFps ||
            !limits.TryGetProperty("maxFrames", out max) || max.GetInt32() != frames ||
            !limits.TryGetProperty("matchSeconds", out match) || match.GetInt32() != wall ||
            !settings.TryGetProperty("intervalFrames", out var interval) || interval.GetInt32() != CompetitionLimits.IntervalFrames ||
            !settings.TryGetProperty("workerMemoryMb", out var memory) || memory.GetInt32() != CompetitionLimits.WorkerMemoryMb ||
            !settings.TryGetProperty("botMs", out var step) || step.GetInt32() != CompetitionLimits.Clock.BotCpuMs ||
            !manifest.TryGetProperty("timing", out var timing) ||
            timing.Deserialize<TimingSettings>(EloJson.Options) != CompetitionLimits.Clock)
            throw new InvalidDataException("Arena did not run with the competition limits");
    }

    /// <summary>
    /// Discovers the staged C++ bots under <see cref="EloConfig.BotsDir"/>.
    /// Only directories that pass <see cref="CppStaging"/> (bot.json +
    /// schemaVersion 1 win-x64 build.json + matching native bot.exe) qualify;
    /// Source directories and bare executables are explicitly rejected, and
    /// every rejected directory is reported on stderr.
    /// </summary>
    public List<(string Name, string Dir)> DiscoverBots()
    {
        // Opt-in guard: an old config must not be mistaken for official C++
        // staging. Anything but botKind: "cpp" fails loudly before discovery.
        if (!"cpp".Equals(_config.BotKind, StringComparison.Ordinal))
            throw new InvalidOperationException(
                "Official Elo input is staged C++ bots: set \"botKind\": \"cpp\" and point " +
                "\"botsDir\" (default runtime/cpp-bots) at the organizer staging root where each " +
                $"directory carries bot.json, a schemaVersion 1 {CppStaging.Target} build.json and a matching " +
                $"native {CppStaging.ExecutableName}. Source directories and bare executables are not official input.");

        string botsRoot = Path.GetFullPath(_config.BotsDir, _workRoot);
        if (!Directory.Exists(botsRoot))
            return [];

        var allow = _config.BotAllowlist.ToHashSet(StringComparer.OrdinalIgnoreCase);
        var deny = _config.BotDenylist.ToHashSet(StringComparer.OrdinalIgnoreCase);

        var result = new List<(string, string)>();
        foreach (string dir in Directory.EnumerateDirectories(botsRoot))
        {
            string name = Path.GetFileName(dir);
            if (allow.Count > 0 && !allow.Contains(name)) continue;
            if (deny.Contains(name)) continue;
            string full = Path.GetFullPath(dir);
            if (!CppStaging.TryValidate(name, full, out string? rejection))
            {
                Console.Error.WriteLine($"Rejected staged bot '{name}': {rejection}");
                continue;
            }
            result.Add((name, full));
        }
        return result.OrderBy(b => b.Item1, StringComparer.Ordinal).ToList();
    }

    public List<(string Name, string Dir)> SelectLineup(EloState state, List<(string Name, string Dir)> available, int? targetSeatsOverride = null)
    {
        if (available.Count < 2)
            throw new InvalidOperationException(
                $"At least 2 staged C++ bots are required in '{_config.BotsDir}'. " +
                $"Each must carry bot.json, a schemaVersion 1 {CppStaging.Target} build.json, and a matching native {CppStaging.ExecutableName}.");

        if (_config.Mode.Equals("1v1", StringComparison.OrdinalIgnoreCase))
        {
            // Round-robin 1v1 selection: pick the unordered pair with the fewest
            // head-to-head matches, breaking ties by fewest combined total matches,
            // then randomly.
            int bestPairCount = int.MaxValue;
            int bestCombinedMatches = int.MaxValue;
            int bestTie = int.MaxValue;
            (string Name, string Dir) bestA = available[0];
            (string Name, string Dir) bestB = available[1];

            for (int i = 0; i < available.Count; i++)
            {
                int matchesI = state.Bots.TryGetValue(available[i].Name, out var ri) ? ri.Matches : 0;
                for (int j = i + 1; j < available.Count; j++)
                {
                    int matchesJ = state.Bots.TryGetValue(available[j].Name, out var rj) ? rj.Matches : 0;
                    string key = EloState.PairKey(available[i].Name, available[j].Name);
                    int pairCount = state.PairCounts.TryGetValue(key, out int pc) ? pc : 0;
                    int combined = matchesI + matchesJ;
                    int tie = _rng.Next();

                    if (pairCount < bestPairCount ||
                        (pairCount == bestPairCount && combined < bestCombinedMatches) ||
                        (pairCount == bestPairCount && combined == bestCombinedMatches && tie < bestTie))
                    {
                        bestPairCount = pairCount;
                        bestCombinedMatches = combined;
                        bestTie = tie;
                        bestA = available[i];
                        bestB = available[j];
                    }
                }
            }

            return _rng.Next(2) == 0 ? [bestA, bestB] : [bestB, bestA];
        }

        int targetSeats = Math.Max(2, targetSeatsOverride ?? _config.SeatsPerMatch);
        int count = Math.Min(targetSeats, available.Count);
        // Prioritize bots with fewest matches, breaking ties randomly so everyone rotates fairly.
        var ordered = available
            .Select(b => (
                Bot: b,
                Matches: state.Bots.TryGetValue(b.Name, out var r) ? r.Matches : 0,
                Tie: _rng.Next()))
            .OrderBy(x => x.Matches)
            .ThenBy(x => x.Tie)
            .Take(count)
            .Select(x => x.Bot)
            .ToList();

        // Shuffle seat order to randomize starting waypoints.
        for (int i = ordered.Count - 1; i > 0; i--)
        {
            int j = _rng.Next(i + 1);
            (ordered[i], ordered[j]) = (ordered[j], ordered[i]);
        }
        return ordered;
    }

    public (string Map, bool Superweapons, int UnitCount, int StartingCredits) SampleMatchSettings()
    {
        var maps = _config.ResolveMaps();
        var swPool = _config.ResolveSuperweaponsPool();
        var unitPool = _config.ResolveUnitCountPool();
        var creditPool = _config.ResolveStartingCreditsPool();

        string map = maps[_rng.Next(maps.Count)];
        bool superweapons = swPool[_rng.Next(swPool.Count)];
        int unitCount = unitPool[_rng.Next(unitPool.Count)];
        int startingCredits = creditPool[_rng.Next(creditPool.Count)];
        return (map, superweapons, unitCount, startingCredits);
    }

    internal List<List<(string Name, string Dir)>> PlanLineups(EloState state, int count)
    {
        var available = DiscoverBots();
        if (count == 1)
            return [SelectLineup(state, available)];

        // Reserve each lineup in a scheduling copy. Elo and durable counts
        // change only after the corresponding result is recorded.
        var scheduled = new EloState
        {
            PairCounts = new(state.PairCounts, StringComparer.Ordinal),
            Bots = state.Bots.ToDictionary(pair => pair.Key,
                pair => new BotRating { Bot = pair.Key, Matches = pair.Value.Matches },
                StringComparer.Ordinal),
        };
        var lineups = new List<List<(string Name, string Dir)>>(count);
        for (int i = 0; i < count; i++)
        {
            var lineup = SelectLineup(scheduled, available);
            lineups.Add(lineup);
            foreach (var (name, _) in lineup)
            {
                if (!scheduled.Bots.TryGetValue(name, out var bot))
                    scheduled.Bots[name] = bot = new BotRating { Bot = name };
                bot.Matches++;
            }
            if (lineup.Count == 2)
            {
                string pair = EloState.PairKey(lineup[0].Name, lineup[1].Name);
                scheduled.PairCounts[pair] = scheduled.PairCounts.GetValueOrDefault(pair) + 1;
            }
        }
        return lineups;
    }

    public async Task<MatchRecord> RunMatchAsync(
        EloState state,
        EloStorage storage,
        CancellationToken ct,
        List<(string Name, string Dir)>? lineup = null,
        Task? recordingTurn = null)
    {
        var (selectedMap, superweapons, unitCount, startingCredits) = SampleMatchSettings();
        int seatCap = ResolveSeatCount(selectedMap);
        if (lineup is null)
            lineup = SelectLineup(state, DiscoverBots(), seatCap);
        else if (lineup.Count > seatCap)
            lineup = lineup.Take(seatCap).ToList();

        string matchId = $"{DateTimeOffset.UtcNow:yyyyMMddTHHmmss}-{Guid.NewGuid().ToString("N")[..6]}";
        string tmpDir = Path.Combine(storage.DataDir, "tmp", matchId);
        Directory.CreateDirectory(tmpDir);
        string cfgPath = Path.Combine(tmpDir, "match.json");
        string outDir = Path.Combine(tmpDir, "run");

        try
        {
            int seed = _rng.Next(100000, int.MaxValue);
            var botsMap = new Dictionary<string, object>(StringComparer.Ordinal);
            foreach (var (name, dir) in lineup)
                botsMap[name] = new { kind = "cpp", path = dir };

            var starts = _config.LongTermLadder ? LadderMaps.Starts(selectedMap, seed) : IceStarts(selectedMap, lineup.Count, seed);
            var lineupEntries = lineup.Select((seat, index) =>
            {
                int[] sides = CppStaging.ReadSides(seat.Dir);
                int pickedSide = sides[_rng.Next(sides.Length)];
                return new { bot = seat.Name, side = pickedSide, waypoint = starts?[index] };
            }).ToArray();

            string? gameMode = _config.MapModes.TryGetValue(selectedMap, out var boundMode)
                || _config.MapModes.TryGetValue(Path.GetFileName(selectedMap), out boundMode)
                ? boundMode
                : _config.SampleGameMode(_rng);
            var matchCfg = new Dictionary<string, object?>
            {
                ["rules"] = _config.Rules,
                ["map"] = selectedMap,
                ["bots"] = botsMap,
                ["lineup"] = lineupEntries,
                ["side"] = 2,
                ["shortGame"] = _config.ShortGame,
                ["mcvRedeploy"] = _config.McvRedeploy,
                ["shroud"] = _config.Shroud,
                ["fogOfWar"] = _config.FogOfWar,
                ["crates"] = _config.Crates,
                ["unitCount"] = unitCount,
                ["startingCredits"] = startingCredits,
                ["superweapons"] = superweapons,
                ["seed"] = seed,
                ["scenarioSeed"] = seed,
                ["repeats"] = 1,
                ["botMs"] = _config.BotMs,
                ["workerMemoryMb"] = _config.WorkerMemoryMb,
                ["intervalFrames"] = _config.IntervalFrames,
                ["maxGameMinutes"] = _config.MaxGameMinutes,
            };
            if (starts is not null)
                matchCfg["waypoints"] = starts;
            if (gameMode is not null)
                matchCfg["gameMode"] = gameMode;
            if (_config.MaxFrames is { } maxFrames)
                matchCfg["maxFrames"] = maxFrames;
            File.WriteAllText(cfgPath, JsonSerializer.Serialize(matchCfg, EloJson.Options), new UTF8Encoding(false));

            var sw = Stopwatch.StartNew();
            (int exitCode, string stderr) = await InvokeArenaAsync(cfgPath, outDir, ct);
            sw.Stop();

            string resultsPath = Path.Combine(outDir, "results.jsonl");
            if (!File.Exists(resultsPath))
                throw new InvalidOperationException($"Arena exited ({exitCode}) without results.jsonl: {stderr}");

            string? firstLine = File.ReadLines(resultsPath, Encoding.UTF8).FirstOrDefault(l => !string.IsNullOrWhiteSpace(l));
            if (firstLine is null)
                throw new InvalidOperationException("results.jsonl is empty");

            using var doc = JsonDocument.Parse(firstLine);
            var root = doc.RootElement;
            if (starts is not null)
                CheckStarts(root, starts);

            string status = root.TryGetProperty("status", out var st) ? st.GetString() ?? "unknown" : "unknown";
            bool ranked = root.TryGetProperty("ranked", out var rk) && rk.GetBoolean();
            if (ranked)
            {
                using var manifest = JsonDocument.Parse(File.ReadAllBytes(Path.Combine(outDir, "manifest.json")));
                CheckLimits(manifest.RootElement,
                    _config.MaxFrames ?? _config.MaxGameMinutes * 60 * TimingSettings.VeraFps, lineup.Count);
            }
            string? reason = root.TryGetProperty("reason", out var rs) ? rs.GetString() : null;
            string? stateHash = root.TryGetProperty("stateHash", out var sh) ? sh.GetString() : null;
            int gameFrames = root.TryGetProperty("gameTimeFrames", out var gf) ? gf.GetInt32() : 0;
            double gameSeconds = root.TryGetProperty("gameTimeSeconds", out var gs) ? gs.GetDouble() : 0.0;

            var participants = new List<string>();
            if (root.TryGetProperty("bots", out var botsProp))
            {
                foreach (var prop in botsProp.EnumerateObject().OrderBy(p => p.Name, StringComparer.Ordinal))
                {
                    if (prop.Value.GetString() is { } botName)
                        participants.Add(botName);
                }
            }
            if (participants.Count == 0)
                participants.AddRange(lineup.Select(x => x.Name));

            var winnerSet = new HashSet<string>(StringComparer.Ordinal);
            if (root.TryGetProperty("winners", out var winnersProp) && winnersProp.ValueKind == JsonValueKind.Array)
            {
                foreach (var w in winnersProp.EnumerateArray())
                {
                    if (w.GetString() is { } seatKey && botsProp.TryGetProperty(seatKey, out var bVal) && bVal.GetString() is { } bName)
                        winnerSet.Add(bName);
                }
            }
            else if (root.TryGetProperty("winner", out var winnerProp) && winnerProp.ValueKind == JsonValueKind.String)
            {
                string? seatKey = winnerProp.GetString();
                if (seatKey is not null && botsProp.TryGetProperty(seatKey, out var bVal) && bVal.GetString() is { } bName)
                    winnerSet.Add(bName);
            }

            var frames = new List<int>();
            if (root.TryGetProperty("survivalFrames", out var sfProp) && sfProp.ValueKind == JsonValueKind.Array)
            {
                foreach (var f in sfProp.EnumerateArray())
                    frames.Add(f.GetInt32());
            }
            else if (root.TryGetProperty("frames", out var framesProp) && framesProp.ValueKind == JsonValueKind.Array)
            {
                foreach (var f in framesProp.EnumerateArray())
                    frames.Add(f.GetInt32());
            }

            var forfeitedSeats = new HashSet<int>();
            if (root.TryGetProperty("faults", out var faultsProp) && faultsProp.ValueKind == JsonValueKind.Object)
            {
                foreach (var f in faultsProp.EnumerateObject())
                {
                    if (f.Name.StartsWith('p') && int.TryParse(f.Name[1..], out int seatNum) && seatNum >= 1)
                        forfeitedSeats.Add(seatNum - 1);
                }
            }

            var endgameScores = new List<SeatScoreRecord>();
            if (root.TryGetProperty("endgameScores", out var esProp) && esProp.ValueKind == JsonValueKind.Array)
            {
                foreach (var item in esProp.EnumerateArray())
                {
                    var rec = JsonSerializer.Deserialize<SeatScoreRecord>(item.GetRawText(), EloJson.Options);
                    if (rec is not null) endgameScores.Add(rec);
                }
            }

            string? actualGameMode = gameMode;
            string modeCategory = "standard";
            if (root.TryGetProperty("effectiveMode", out var emProp) && emProp.ValueKind == JsonValueKind.Object)
            {
                string? ov = emProp.TryGetProperty("override_file", out var ovProp) ? ovProp.GetString() : null;
                int? mid = emProp.TryGetProperty("id", out var idProp) && idProp.TryGetInt32(out int idVal) ? idVal : null;
                if (!string.IsNullOrWhiteSpace(ov))
                    actualGameMode ??= ov;
                if (mid == 8 || (ov?.Contains("Naval", StringComparison.OrdinalIgnoreCase) ?? false))
                    modeCategory = "naval";
            }
            if (actualGameMode?.Contains("naval", StringComparison.OrdinalIgnoreCase) == true)
                modeCategory = "naval";

            if (recordingTurn is not null)
                await recordingTurn.WaitAsync(ct);
            string rawReplay = Path.Combine(outDir, "replays", "round-1.json");
            var (replayRel, replayBytes) = storage.ArchiveReplayGzip(matchId, rawReplay);

            var eloUpdate = EloCalculator.ApplyMatch(
                state,
                participants,
                winnerSet,
                frames,
                forfeitedSeats,
                status,
                ranked,
                _config.InitialElo,
                _config.KFactor,
                endgameScores.Count > 0 ? endgameScores : null);

            var modeDict = modeCategory == "naval" ? state.NavalBots : state.StandardBots;
            EloCalculator.ApplyMatchToBots(
                modeDict,
                participants,
                winnerSet,
                frames,
                forfeitedSeats,
                status,
                ranked,
                _config.InitialElo,
                _config.KFactor,
                endgameScores.Count > 0 ? endgameScores : null);

            var record = new MatchRecord
            {
                MatchId = matchId,
                Timestamp = DateTimeOffset.UtcNow,
                Mode = _config.Mode,
                GameMode = actualGameMode,
                ModeCategory = modeCategory,
                Map = selectedMap,
                Waypoints = starts,
                Seed = seed,
                ShortGame = _config.ShortGame,
                McvRedeploy = _config.McvRedeploy,
                BuildOffAlly = _config.BuildOffAlly,
                Superweapons = superweapons,
                UnitCount = unitCount,
                StartingCredits = startingCredits,
                Status = status,
                Ranked = ranked,
                Reason = reason,
                StateHash = stateHash,
                GameTimeFrames = gameFrames,
                GameTimeSeconds = Math.Round(gameSeconds, 2),
                WallSeconds = Math.Round(sw.Elapsed.TotalSeconds, 2),
                Participants = participants,
                Winners = winnerSet.OrderBy(x => x, StringComparer.Ordinal).ToList(),
                EndgameScores = endgameScores.Count > 0 ? endgameScores : null,
                EloBefore = eloUpdate.Before,
                EloAfter = eloUpdate.After,
                EloDelta = eloUpdate.Delta,
                ReplayPath = replayRel,
                ReplayBytes = replayBytes,
            };

            if (ranked && !string.Equals(status, "invalid", StringComparison.OrdinalIgnoreCase) && participants.Count == 2)
            {
                string pairKey = EloState.PairKey(participants[0], participants[1]);
                state.PairCounts[pairKey] = (state.PairCounts.TryGetValue(pairKey, out int pc) ? pc : 0) + 1;
            }

            state.TotalMatches++;
            state.MatchesSinceSnapshot++;
            storage.AppendMatch(record);
            storage.SaveState(state);
            return record;
        }
        finally
        {
            try
            {
                if (Directory.Exists(tmpDir))
                    Directory.Delete(tmpDir, recursive: true);
            }
            catch
            {
                // Ignore temp cleanup failures.
            }
        }
    }

    private async Task<(int ExitCode, string Stderr)> InvokeArenaAsync(string cfgPath, string outDir, CancellationToken ct)
    {
        (string exe, string baseArgs) = ResolveArenaCommand();
        var psi = new ProcessStartInfo(exe)
        {
            WorkingDirectory = _workRoot,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        psi.Environment["RAYON_NUM_THREADS"] = _config.RayonThreads.ToString();

        if (!string.IsNullOrEmpty(baseArgs))
        {
            foreach (string arg in baseArgs.Split(' ', StringSplitOptions.RemoveEmptyEntries))
                psi.ArgumentList.Add(arg);
        }

        psi.ArgumentList.Add("run");
        psi.ArgumentList.Add("--mode");
        psi.ArgumentList.Add("headless");
        psi.ArgumentList.Add("--config");
        psi.ArgumentList.Add(cfgPath);
        psi.ArgumentList.Add("--round");
        psi.ArgumentList.Add("1");
        psi.ArgumentList.Add("--trace");
        psi.ArgumentList.Add("none");
        psi.ArgumentList.Add("--bot-wall-ms");
        psi.ArgumentList.Add(_config.BotWallMs.ToString());
        psi.ArgumentList.Add("--out");
        psi.ArgumentList.Add(outDir);
        // Official Elo matches: mark staged C++ bots ranked (Linux x64 cgroups
        // or Win64 VERA headless lockstep, CPU limits, --trace none, no trust bypass).
        psi.ArgumentList.Add("--ranked-cpp");

        using var proc = Process.Start(psi) ?? throw new InvalidOperationException($"Failed to start {exe}");
        Task<string> stdoutTask = proc.StandardOutput.ReadToEndAsync(ct);
        Task<string> stderrTask = proc.StandardError.ReadToEndAsync(ct);

        await proc.WaitForExitAsync(ct);
        string stderr = await stderrTask;
        _ = await stdoutTask;
        return (proc.ExitCode, stderr);
    }

    private (string Exe, string BaseArgs) ResolveArenaCommand()
    {
        if (!string.IsNullOrWhiteSpace(_config.ArenaExe))
            return (Path.GetFullPath(_config.ArenaExe, _workRoot), "");

        string exeName = OperatingSystem.IsWindows() ? "RaArena.exe" : "RaArena";
        string rid = OperatingSystem.IsWindows() ? "win-x64" : "linux-x64";
        string[] candidates =
        [
            Path.Combine(AppContext.BaseDirectory, exeName),
            Path.Combine(_workRoot, "bin", exeName),
            Path.Combine(_workRoot, "dotnet", "Arena", "bin", "Release", "net8.0", rid, exeName),
        ];
        foreach (string c in candidates)
        {
            if (File.Exists(c)) return (c, "");
        }

        string proj = Path.Combine(_workRoot, "dotnet", "Arena", "Arena.csproj");
        if (File.Exists(proj))
            return ("dotnet", $"run --project {proj} -c Release --no-build --");

        throw new FileNotFoundException("Could not locate RaArena executable or dotnet/Arena/Arena.csproj");
    }

    private int ResolveSeatCount(string map)
    {
        int maxSeats = Math.Max(2, _config.SeatsPerMatch);
        if (!_config.MatchMapCapacity || _config.Mode.Equals("1v1", StringComparison.OrdinalIgnoreCase))
            return maxSeats;

        int cap = _mapCapacityCache.GetOrAdd(map, QueryMapCapacity);
        return Math.Clamp(cap, 2, maxSeats);
    }

    private int QueryMapCapacity(string map)
    {
        try
        {
            string vera = Path.Combine(_workRoot, "target", "release", OperatingSystem.IsWindows() ? "ra-arena-vera.exe" : "ra-arena-vera");
            if (!File.Exists(vera))
                return _config.SeatsPerMatch;
            string gameDir = Path.Combine(_workRoot, "runtime", "yr");
            string localCfg = Path.Combine(_workRoot, "arena.local.json");
            if (File.Exists(localCfg))
            {
                using var doc = JsonDocument.Parse(File.ReadAllText(localCfg));
                if (doc.RootElement.TryGetProperty("gameDir", out var gd) && gd.GetString() is { } s && !string.IsNullOrWhiteSpace(s))
                    gameDir = Path.GetFullPath(s, _workRoot);
            }
            var psi = new ProcessStartInfo(vera)
            {
                WorkingDirectory = _workRoot,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                UseShellExecute = false,
            };
            psi.ArgumentList.Add("map-info");
            psi.ArgumentList.Add("--name");
            psi.ArgumentList.Add(map);
            psi.ArgumentList.Add("--ra2-dir");
            psi.ArgumentList.Add(gameDir);
            using var p = Process.Start(psi);
            if (p is null) return _config.SeatsPerMatch;
            string stdout = p.StandardOutput.ReadToEnd();
            p.WaitForExit(5000);
            if (p.ExitCode != 0 || string.IsNullOrWhiteSpace(stdout))
                return _config.SeatsPerMatch;
            using var info = JsonDocument.Parse(stdout);
            if (info.RootElement.TryGetProperty("capacity", out var capProp) && capProp.TryGetInt32(out int cap) && cap >= 2)
                return cap;
            if (info.RootElement.TryGetProperty("maxSeats", out var msProp) && msProp.TryGetInt32(out int ms) && ms >= 2)
                return ms;
        }
        catch
        {
        }
        return _config.SeatsPerMatch;
    }
}
