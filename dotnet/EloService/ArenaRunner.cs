using System.Diagnostics;
using System.Text;
using System.Text.Json;

namespace RaArenaElo;

public sealed class ArenaRunner
{
    private readonly EloConfig _config;
    private readonly string _workRoot;
    private readonly Random _rng = new();

    public ArenaRunner(EloConfig config, string workRoot)
    {
        _config = config;
        _workRoot = Path.GetFullPath(workRoot);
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
                "directory carries bot.json, a schemaVersion 1 win-x64 build.json and a matching " +
                "native bot.exe. Source directories and bare executables are not official input.");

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

    public List<(string Name, string Dir)> SelectLineup(EloState state, List<(string Name, string Dir)> available)
    {
        int targetSeats = _config.Mode.Equals("1v1", StringComparison.OrdinalIgnoreCase)
            ? 2
            : Math.Max(2, _config.SeatsPerMatch);

        if (available.Count < 2)
            throw new InvalidOperationException(
                $"At least 2 staged C++ bots are required in '{_config.BotsDir}'. " +
                "Each must carry bot.json, a schemaVersion 1 win-x64 build.json, and a matching native bot.exe.");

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

    public async Task<MatchRecord> RunMatchAsync(
        EloState state,
        EloStorage storage,
        CancellationToken ct)
    {
        var available = DiscoverBots();
        var lineup = SelectLineup(state, available);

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

            var matchCfg = new Dictionary<string, object?>
            {
                ["rules"] = _config.Rules,
                ["map"] = _config.Map,
                ["bots"] = botsMap,
                ["lineup"] = lineup.Select(seat => new { bot = seat.Name }).ToArray(),
                ["side"] = 2,
                ["unitCount"] = 0,
                ["startingCredits"] = _config.StartingCredits,
                ["superweapons"] = false,
                ["seed"] = seed,
                ["scenarioSeed"] = seed,
                ["repeats"] = 1,
                ["botMs"] = _config.BotMs,
                ["workerMemoryMb"] = _config.WorkerMemoryMb,
                ["intervalFrames"] = _config.IntervalFrames,
                ["maxGameMinutes"] = _config.MaxGameMinutes,
            };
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

            string status = root.TryGetProperty("status", out var st) ? st.GetString() ?? "unknown" : "unknown";
            bool ranked = root.TryGetProperty("ranked", out var rk) && rk.GetBoolean();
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
            if (root.TryGetProperty("frames", out var framesProp) && framesProp.ValueKind == JsonValueKind.Array)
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

            var eloUpdate = EloCalculator.ApplyMatch(
                state,
                participants,
                winnerSet,
                frames,
                forfeitedSeats,
                status,
                ranked,
                _config.InitialElo,
                _config.KFactor);

            string rawReplay = Path.Combine(outDir, "replays", "round-1.json");
            var (replayRel, replayBytes) = storage.ArchiveReplayGzip(matchId, rawReplay);

            var record = new MatchRecord
            {
                MatchId = matchId,
                Timestamp = DateTimeOffset.UtcNow,
                Mode = _config.Mode,
                Map = _config.Map,
                Seed = seed,
                Status = status,
                Ranked = ranked,
                Reason = reason,
                StateHash = stateHash,
                GameTimeFrames = gameFrames,
                GameTimeSeconds = Math.Round(gameSeconds, 2),
                WallSeconds = Math.Round(sw.Elapsed.TotalSeconds, 2),
                Participants = participants,
                Winners = winnerSet.OrderBy(x => x, StringComparer.Ordinal).ToList(),
                EloBefore = eloUpdate.Before,
                EloAfter = eloUpdate.After,
                EloDelta = eloUpdate.Delta,
                ReplayPath = replayRel,
                ReplayBytes = replayBytes,
            };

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
        // Official Elo matches: mark staged C++ bots ranked (Win64 VERA headless
        // lockstep, CPU limits, --trace none, no trust bypass).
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
        string[] candidates =
        [
            Path.Combine(AppContext.BaseDirectory, exeName),
            Path.Combine(_workRoot, "bin", exeName),
            Path.Combine(_workRoot, "dotnet", "Arena", "bin", "Release", "net8.0", "win-x64", exeName),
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
}
