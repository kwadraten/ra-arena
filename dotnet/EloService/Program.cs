using System.Net.Sockets;
using System.Text;
using System.Text.Json;

namespace RaArenaElo;

internal static class Program
{
    private static async Task<int> Main(string[] args)
    {
        if (args.Contains("--mixed-config") || args.Contains("--ranked-mixed") || args.Contains("--mixed-policy"))
            return await MixedSeason.RunAsync(args);
        if (args.Contains("--self-test"))
            return await RunSelfTestAsync();

        string? configPath = GetArgValue(args, "--config");
        bool serveOnly = args.Contains("--serve-only");
        bool snapshotNow = args.Contains("--snapshot-now");
        bool once = args.Contains("--once");
        string? drainFileArg = GetArgValue(args, "--drain-file");
        string? drainFile = drainFileArg is null ? null : Path.GetFullPath(drainFileArg);
        int? maxMatches = int.TryParse(GetArgValue(args, "--max-matches"), out int mm) ? mm : null;
        if (once && maxMatches is null) maxMatches = 1;

        var config = EloConfig.LoadOrDefault(configPath);
        string workRoot = Directory.GetCurrentDirectory();
        var storage = new EloStorage(Path.GetFullPath(config.DataDir, workRoot));
        var state = storage.LoadState();
        var runner = new ArenaRunner(config, workRoot);

        if (snapshotNow)
        {
            var snap = storage.CreateSnapshot(state, config);
            Console.WriteLine($"Snapshot epoch {snap.Epoch} created at {snap.CreatedAt:O} ({snap.Rankings.Count} bots).");
            return 0;
        }

        using var cts = new CancellationTokenSource();
        Console.CancelKeyPress += (_, e) =>
        {
            e.Cancel = true;
            cts.Cancel();
        };

        using HttpApiServer? http = !string.IsNullOrWhiteSpace(config.HttpPrefix)
            ? StartHttpSafe(config.HttpPrefix!, storage, () => state)
            : null;

        if (serveOnly)
        {
            Console.WriteLine("Running in --serve-only mode. Press Ctrl+C to exit.");
            try { await Task.Delay(Timeout.Infinite, cts.Token); } catch (OperationCanceledException) { }
            return 0;
        }

        int executed = 0;
        int parallel = Math.Max(1, config.ParallelMatches);
        Console.WriteLine($"EloService started: mode={config.Mode}, maps=[{config.MapSummary()}], seats={config.SeatsPerMatch}, parallelMatches={parallel}, dataDir={storage.DataDir}");
        while (!cts.IsCancellationRequested)
        {
            if (drainFile is not null && File.Exists(drainFile))
            {
                Console.WriteLine("Drain requested. All completed matches have been saved.");
                break;
            }
            if (maxMatches is not null && executed >= maxMatches.Value)
                break;

            int batchSize = maxMatches is int limit ? Math.Min(parallel, limit - executed) : parallel;
            List<List<(string Name, string Dir)>> lineups;
            try
            {
                lineups = runner.PlanLineups(state, batchSize);
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"Match error: {ex.Message}");
                if (maxMatches is not null) return 1;
                try { await Task.Delay(TimeSpan.FromSeconds(10), cts.Token); } catch (OperationCanceledException) { break; }
                continue;
            }

            // Run independent simulations concurrently and commit in lineup order.
            // The next recorder stays blocked until the previous snapshot is saved.
            var batch = lineups.Select(lineup =>
            {
                var turn = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                return (turn, match: runner.RunMatchAsync(state, storage, cts.Token, lineup, turn.Task));
            }).ToList();
            bool failed = false;
            foreach (var (turn, match) in batch)
            {
                turn.SetResult();
                try
                {
                    var record = await match;
                    executed++;
                    string winners = record.Winners.Count > 0 ? string.Join(",", record.Winners) : "draw";
                    Console.WriteLine($"[{executed}] {record.MatchId} map={record.Map} sw={record.Superweapons} units={record.UnitCount} credits={record.StartingCredits} status={record.Status} ranked={record.Ranked} winners=[{winners}] wall={record.WallSeconds}s replay={record.ReplayBytes}B");

                    bool dueByCount = config.SnapshotEveryMatches > 0 && state.MatchesSinceSnapshot >= config.SnapshotEveryMatches;
                    bool dueByTime = config.SnapshotIntervalMinutes > 0 &&
                                     (DateTimeOffset.UtcNow - state.LastSnapshotAt).TotalMinutes >= config.SnapshotIntervalMinutes;
                    if (dueByCount || dueByTime || (once && executed == 1))
                    {
                        var snap = storage.CreateSnapshot(state, config);
                        Console.WriteLine($"==> Snapshot epoch {snap.Epoch} saved ({snap.Rankings.Count} bots, periodMatches={snap.PeriodMatchCount})");
                    }
                }
                catch (OperationCanceledException) when (cts.IsCancellationRequested) { }
                catch (Exception ex)
                {
                    failed = true;
                    Console.Error.WriteLine($"Match error: {ex.Message}");
                }
            }
            if (failed)
            {
                if (maxMatches is not null) return 1;
                try { await Task.Delay(TimeSpan.FromSeconds(10), cts.Token); } catch (OperationCanceledException) { break; }
            }
        }

        return 0;
    }

    private static HttpApiServer? StartHttpSafe(string prefix, EloStorage storage, Func<EloState> stateAccessor)
    {
        try
        {
            var server = new HttpApiServer(prefix, storage, stateAccessor);
            server.Start();
            Console.WriteLine($"HTTP API listening on {prefix}");
            return server;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"Warning: HTTP API failed to bind '{prefix}': {ex.Message}");
            return null;
        }
    }

    private static string? GetArgValue(string[] args, string flag)
    {
        for (int i = 0; i < args.Length - 1; i++)
        {
            if (args[i] == flag) return args[i + 1];
        }
        return null;
    }

    private static async Task<int> RunSelfTestAsync()
    {
        string tmp = Path.Combine(Path.GetTempPath(), "ra-elo-selftest-" + Guid.NewGuid().ToString("N")[..8]);
        Directory.CreateDirectory(tmp);
        try
        {
            var storage = new EloStorage(tmp);
            var state = storage.LoadState();
            var cfg = new EloConfig { DataDir = tmp, Mode = "ffa", Map = "plot", SeatsPerMatch = 7 };
            Require(cfg is { BotMs: 800, BotWallMs: 8000, IntervalFrames: 16, WorkerMemoryMb: 256 } &&
                Throws(() => new ArenaRunner(new EloConfig { WorkerMemoryMb = 512 }, tmp)) &&
                Throws(() => new ArenaRunner(new EloConfig { BotMs = 600 }, tmp)) &&
                Throws(() => new ArenaRunner(new EloConfig { IntervalFrames = 8 }, tmp)) &&
                Throws(() => new ArenaRunner(new EloConfig { BotWallMs = 4000 }, tmp)),
                "Elo rejects nonstandard competition limits before launching a round");
            var clock = RaArena.CompetitionLimits.Clock;
            JsonElement Manifest(RaArena.TimingSettings timing, int intervalFrames = 16, int botMs = 800,
                int maxFrames = 60000, int matchSeconds = 7439, int wall = 7439, int workerMemoryMb = 256) =>
                JsonSerializer.SerializeToElement(new
                {
                    timing,
                    settings = new { intervalFrames, botMs, maxFrames, matchSeconds, loadSeconds = 45, workerMemoryMb },
                    matchLimits = new { maxFrames, matchSeconds = wall, engineFps = 45 }
                }, EloJson.Options);
            ArenaRunner.CheckLimits(Manifest(clock), 60000, 2);
            foreach (var m in new[] { Manifest(clock with { BotCpuMs = 600 }), Manifest(clock with { NoCpuLimit = true }),
                Manifest(clock with { BotCpuBankSeconds = 20 }), Manifest(clock with { BotWallMs = 4000 }),
                Manifest(clock with { BotCpuPeakMs = null }), Manifest(clock, 8), Manifest(clock, botMs: 2000),
                Manifest(clock, workerMemoryMb: 128), Manifest(clock, workerMemoryMb: 512),
                Manifest(clock, matchSeconds: 4045), Manifest(clock, wall: 4045), Manifest(clock, maxFrames: 30000) })
            {
                try { ArenaRunner.CheckLimits(m, 60000, 2); }
                catch (InvalidDataException) { continue; }
                throw new InvalidOperationException("Elo accepted mismatched manifest limits");
            }

            // 1. Test 1v1 ELO zero-sum update
            var r1 = EloCalculator.ApplyMatch(
                state,
                ["alpha", "beta"],
                new HashSet<string>(["alpha"], StringComparer.Ordinal),
                [5000, 5000],
                new HashSet<int>(),
                "finished",
                ranked: true,
                initialElo: 1500.0,
                kFactor: 32.0);
            Require(Math.Abs(r1.Delta["alpha"] - 16.0) < 0.01, "1v1 winner expected +16");
            Require(Math.Abs(r1.Delta["beta"] + 16.0) < 0.01, "1v1 loser expected -16");

            // 2. Test 7-player FFA normalized ELO update
            var bots7 = new[] { "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta" };
            var r2 = EloCalculator.ApplyMatch(
                state,
                bots7,
                new HashSet<string>(["gamma"], StringComparer.Ordinal),
                [1500, 2000, 5000, 3000, 2500, 2000, 1500],
                new HashSet<int>(),
                "finished",
                ranked: true,
                initialElo: 1500.0,
                kFactor: 32.0);
            double sumDelta = r2.Delta.Values.Sum();
            Require(Math.Abs(sumDelta) < 0.2, $"7-player FFA ELO should be ~zero-sum, got {sumDelta}");
            Require(r2.Delta["gamma"] > 10.0, "7-player FFA winner should gain significant ELO");

            // 3. Invalid match must not change ELO
            var r3 = EloCalculator.ApplyMatch(
                state,
                ["alpha", "beta"],
                new HashSet<string>(),
                [100, 100],
                new HashSet<int>(),
                "invalid",
                ranked: false,
                initialElo: 1500.0,
                kFactor: 32.0);
            Require(r3.Delta["alpha"] == 0.0 && state.Bots["alpha"].Invalid == 1, "Invalid match must not change ELO");

            // 4. Test GZip replay archiving & snapshot diffing
            string dummyReplay = Path.Combine(tmp, "round-1.json");
            File.WriteAllText(dummyReplay, "{\"frames\":100,\"events\":[]}", Encoding.UTF8);
            var (rel, bytes) = storage.ArchiveReplayGzip("m-001", dummyReplay);
            Require(rel == "replays/m-001.json.gz" && bytes > 0, "Replay gzip archive failed");

            storage.AppendMatch(new MatchRecord
            {
                MatchId = "m-001",
                Timestamp = DateTimeOffset.UtcNow,
                Mode = "ffa",
                Map = "plot",
                Status = "finished",
                Ranked = true,
                Participants = [.. bots7],
                Winners = ["gamma"],
                EloDelta = r2.Delta,
                ReplayPath = rel,
                ReplayBytes = bytes,
            });
            state.TotalMatches = 2;
            state.MatchesSinceSnapshot = 2;

            var snap1 = storage.CreateSnapshot(state, cfg);
            Require(snap1.Epoch == 1 && snap1.Rankings[0].Bot == "gamma", "Epoch 1 top bot should be gamma");
            Require(snap1.Rankings[0].HighlightWinMatchId == "m-001", "Epoch 1 highlight win match missing");

            // Epoch 2 after alpha wins
            var r4 = EloCalculator.ApplyMatch(
                state,
                ["alpha", "gamma"],
                new HashSet<string>(["alpha"], StringComparer.Ordinal),
                [5000, 4000],
                new HashSet<int>(),
                "finished",
                ranked: true,
                initialElo: 1500.0,
                kFactor: 32.0);
            storage.AppendMatch(new MatchRecord
            {
                MatchId = "m-002",
                Timestamp = DateTimeOffset.UtcNow,
                Mode = "1v1",
                Map = "plot",
                Status = "finished",
                Ranked = true,
                Participants = ["alpha", "gamma"],
                Winners = ["alpha"],
                EloDelta = r4.Delta,
                ReplayPath = rel,
                ReplayBytes = bytes,
            });
            state.TotalMatches = 3;
            state.MatchesSinceSnapshot = 1;
            var snap2 = storage.CreateSnapshot(state, cfg);
            var alphaEntry = snap2.Rankings.First(x => x.Bot == "alpha");
            Require(snap2.Epoch == 2 && alphaEntry.RankDelta > 0 && alphaEntry.EloDelta > 0, "Epoch 2 delta tracking failed");

            // 5. Test HTTP API endpoints
            int port = GetFreePort();
            using var server = new HttpApiServer($"http://127.0.0.1:{port}/", storage, () => state);
            server.Start();
            using var http = new HttpClient();
            string latestJson = await http.GetStringAsync($"http://127.0.0.1:{port}/api/standings/latest");
            Require(latestJson.Contains("\"epoch\": 2") || latestJson.Contains("\"epoch\":2"), "HTTP latest snapshot check failed");
            var replayResp = await http.GetAsync($"http://127.0.0.1:{port}/api/replays/m-001");
            Require(replayResp.IsSuccessStatusCode, "HTTP replay download check failed");

            // 6. Staged C++ bot discovery: only a fully validated host-target
            // artifact (bot.json + schemaVersion 1 build.json + matching native
            // executable) may enter the lineup.
            Require(new EloConfig().BotsDir == "runtime/cpp-bots", "Default BotsDir must be runtime/cpp-bots");
            string cppRoot = Path.Combine(tmp, "cpp-bots");
            string target = CppStaging.Target;
            byte[] image = target == "win-x64" ? FakeWinX64Image() : FakeLinuxX64Image();
            string imageSha = Convert.ToHexString(
                System.Security.Cryptography.SHA256.HashData(image)).ToLowerInvariant();
            StageBot(cppRoot, "goodbot", image, imageSha);
            if (target == "win-x64")
            {
                byte[] excessiveStack = (byte[])image.Clone();
                excessiveStack[0xE0] = 1; // 8 MiB + 1 byte in SizeOfStackReserve
                string excessiveStackSha = Convert.ToHexString(
                    System.Security.Cryptography.SHA256.HashData(excessiveStack)).ToLowerInvariant();
                StageBot(cppRoot, "oversized-stack", excessiveStack, excessiveStackSha);
            }
            else
            {
                // Foreign PE image must be rejected on linux-x64 even with matching hash.
                byte[] foreignPe = FakeWinX64Image();
                string foreignSha = Convert.ToHexString(
                    System.Security.Cryptography.SHA256.HashData(foreignPe)).ToLowerInvariant();
                StageBot(cppRoot, "foreign-image", foreignPe, foreignSha);
            }
            // Unbuilt source directories are not official input.
            Directory.CreateDirectory(Path.Combine(cppRoot, "source-bot"));
            File.WriteAllText(Path.Combine(cppRoot, "source-bot", "main.cpp"), "int main() { return 0; }", new UTF8Encoding(false));
            // Bare executables are not official input.
            Directory.CreateDirectory(Path.Combine(cppRoot, "bare-exe"));
            File.WriteAllBytes(Path.Combine(cppRoot, "bare-exe", CppStaging.ExecutableName), image);
            // Receipt hash must match the staged executable.
            StageBot(cppRoot, "bad-hash", image, new string('0', 64));

            // A legacy config (no botKind: "cpp") must never be treated as
            // official C++ staging: it fails loudly instead of running ranked.
            Require(new EloConfig { BotsDir = cppRoot }.BotKind is null &&
                    Throws(() => new ArenaRunner(new EloConfig { BotsDir = cppRoot }, tmp).DiscoverBots()),
                "Config without botKind: cpp must be rejected");

            var discover = new ArenaRunner(new EloConfig { BotsDir = cppRoot, BotKind = "cpp" }, tmp);
            var staged = discover.DiscoverBots();
            Require(staged.Count == 1 && staged[0].Name == "goodbot",
                $"C++ staging must admit only validated bots, got: {string.Join(",", staged.Select(b => b.Name))}");

            // 7. Default 1v1 benchmark config, round-robin pair scheduling, and random map/rule sampling
            var defaults = new EloConfig();
            Require(defaults.Mode == "1v1" && defaults.SeatsPerMatch == 2, "Default mode must be 1v1 with 2 seats");
            Require(defaults.ResolveMaps().SequenceEqual(["ice", "hail-mary", "egypt", "dune"]),
                "Default map pool must be ice, hail-mary, egypt, dune");
            Require(defaults.ShortGame && defaults.McvRedeploy && defaults.BuildOffAlly,
                "Default 1v1 rules must enable shortGame, mcvRedeploy, buildOffAlly");
            Require(defaults.ResolveSuperweaponsPool().SequenceEqual([false, true]) &&
                    defaults.ResolveUnitCountPool().SequenceEqual([0, 10]) &&
                    defaults.ResolveStartingCreditsPool().SequenceEqual([5000, 10000, 20000]),
                "Default 1v1 random rule pools mismatch");

            var rrRunner = new ArenaRunner(new EloConfig { BotKind = "cpp" }, tmp);
            var rrState = new EloState();
            var fourBots = new List<(string Name, string Dir)>
            {
                ("alpha", "d1"), ("beta", "d2"), ("gamma", "d3"), ("delta", "d4")
            };
            var seenPairs = new HashSet<string>(StringComparer.Ordinal);
            for (int k = 0; k < 6; k++)
            {
                var pair = rrRunner.SelectLineup(rrState, fourBots);
                Require(pair.Count == 2 && pair[0].Name != pair[1].Name, "1v1 lineup must pick two distinct bots");
                string pk = EloState.PairKey(pair[0].Name, pair[1].Name);
                seenPairs.Add(pk);
                rrState.PairCounts[pk] = (rrState.PairCounts.TryGetValue(pk, out int pc) ? pc : 0) + 1;
                foreach (var b in pair)
                {
                    if (!rrState.Bots.TryGetValue(b.Name, out var br))
                        rrState.Bots[b.Name] = br = new BotRating { Bot = b.Name };
                    br.Matches++;
                }
            }
            Require(seenPairs.Count == 6, $"4-bot 1v1 round-robin must cover all 6 pairs in 6 matches, got {seenPairs.Count}");

            var seenMaps = new HashSet<string>(StringComparer.Ordinal);
            var seenSw = new HashSet<bool>();
            var seenUnits = new HashSet<int>();
            var seenCredits = new HashSet<int>();
            for (int k = 0; k < 200; k++)
            {
                var sampled = rrRunner.SampleMatchSettings();
                seenMaps.Add(sampled.Map);
                seenSw.Add(sampled.Superweapons);
                seenUnits.Add(sampled.UnitCount);
                seenCredits.Add(sampled.StartingCredits);
            }
            Require(seenMaps.SetEquals(["ice", "hail-mary", "egypt", "dune"]), "Map sampling did not cover all 4 maps");
            Require(seenSw.SetEquals([false, true]), "Superweapons sampling did not cover false/true");
            Require(seenUnits.SetEquals([0, 10]), "UnitCount sampling did not cover 0/10");
            Require(seenCredits.SetEquals([5000, 10000, 20000]), "StartingCredits sampling did not cover 5000/10000/20000");

            var draws = new HashSet<(int, int)>();
            for (int seed = 42; seed < 142; seed++)
            {
                var pair = ArenaRunner.IceStarts("ice", 2, seed)!;
                Require(pair.SequenceEqual(ArenaRunner.IceStarts("XMP32S8.MAP", 2, seed)!),
                    "Ice alias and filename must agree");
                draws.Add((pair[0], pair[1]));
                ArenaRunner.CheckStarts(JsonSerializer.SerializeToElement(new
                    { waypoints = new { p1 = pair[0], p2 = pair[1] } }), pair);
            }
            Require(draws.SetEquals([(0, 6), (6, 0), (1, 3), (3, 1)]), "Ice diagonal draws");
            var ladder = new EloConfig { LongTermLadder = true, Maps = [] };
            foreach (var entry in LadderMaps.Public.Values)
                ladder.MapModes.Add(entry.File, entry.Mode);
            for (int i = 0; i < 4; i++)
            {
                string file = Path.Combine(tmp, $"fixture-{i}.yrm");
                File.WriteAllText(file, "");
                ladder.MapModes.Add(file, i < 2 ? "yr:battle" : "yr:navalwar");
            }
            ladder.Maps.AddRange(ladder.MapModes.Keys);
            LadderMaps.Validate(ladder);
            Require(ladder.PublicMaps().Count() == 4 && !ladder.MapSummary().Contains("fixture"), "Public ladder pool");
            foreach (string map in ladder.Maps)
            {
                string[] expected = map switch
                {
                    "XMP32S8.MAP" => ["06", "60", "13", "31"],
                    "TOUROFEGYPT.MAP" => ["14", "41"],
                    "XTsunami.MAP" or "XMP10S4.MAP" => ["02", "20", "13", "31"],
                    _ => ["01", "10"],
                };
                var pairs = Enumerable.Range(0, 100).Select(seed => string.Concat(LadderMaps.Starts(map, seed)));
                Require(pairs.ToHashSet().SetEquals(expected), "Ladder diagonal draws");
            }
            ladder.MapModes["TOUROFEGYPT.MAP"] = "yr:meatgrind";
            Require(Throws(() => LadderMaps.Validate(ladder)), "Reject mismatched ladder mode");
            Require(ArenaRunner.IceStarts("ice", 4, 42) is null &&
                ArenaRunner.IceStarts("egypt", 2, 42) is null, "Only ice duels use diagonal draws");
            foreach (string invalid in new[] { "{}", """{"waypoints":{"p1":0,"p2":1}}""",
                """{"waypoints":{"p1":6,"p2":0}}""" })
            {
                using var result = JsonDocument.Parse(invalid);
                try { ArenaRunner.CheckStarts(result.RootElement, [0, 6]); }
                catch (InvalidDataException) { continue; }
                throw new Exception("Accepted incorrect ice waypoints");
            }
            Console.WriteLine("EloService self-test PASSED.");
            return 0;
        }
        finally
        {
            try { Directory.Delete(tmp, recursive: true); } catch { }
        }
    }

    /// Minimal fake PE image that satisfies the native win-x64 header gate.
    private static byte[] FakeWinX64Image()
    {
        var bytes = new byte[512];
        bytes[0] = (byte)'M'; bytes[1] = (byte)'Z';
        bytes[60] = 0x80; // e_lfanew
        bytes[0x80] = (byte)'P'; bytes[0x81] = (byte)'E';
        bytes[0x84] = 0x64; bytes[0x85] = 0x86; // COFF machine AMD64
        bytes[0x94] = 0xF0; // SizeOfOptionalHeader
        bytes[0x96] = 0x22; // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE
        bytes[0x98] = 0x0B; bytes[0x99] = 0x02; // PE32+ optional header magic
        bytes[0xE2] = 0x80; // SizeOfStackReserve = 8 MiB
        return bytes;
    }

    /// Minimal fake ELF64 x86-64 image that satisfies the native linux-x64 header gate.
    private static byte[] FakeLinuxX64Image()
    {
        var bytes = new byte[128];
        "\u007fELF\u0002\u0001"u8.CopyTo(bytes);
        bytes[16] = 2;    // ET_EXEC
        bytes[18] = 0x3e; // EM_X86_64
        return bytes;
    }

    private static void StageBot(string root, string name, byte[] image, string binarySha)
    {
        string target = CppStaging.Target;
        string toolchain = target == "win-x64" ? "msvc-self-test" : "g++-13";
        string dir = Path.Combine(root, name);
        Directory.CreateDirectory(dir);
        File.WriteAllBytes(Path.Combine(dir, CppStaging.ExecutableName), image);
        File.WriteAllText(Path.Combine(dir, "bot.json"),
            """{"language":"cpp","sides":[1],"sources":["main.cpp"],"name":"fixture","version":"1.0"}""", new UTF8Encoding(false));
        File.WriteAllText(Path.Combine(dir, "build.json"),
            $$"""{"schemaVersion":1,"target":"{{target}}","sourceSha256":"{{new string('a', 64)}}","binarySha256":"{{binarySha}}","toolchain":"{{toolchain}}"}""",
            new UTF8Encoding(false));
    }

    private static bool Throws(Action action)
    {
        try { action(); return false; }
        catch (InvalidOperationException) { return true; }
    }

    private static int GetFreePort()
    {
        using var listener = new TcpListener(System.Net.IPAddress.Loopback, 0);
        listener.Start();
        return ((System.Net.IPEndPoint)listener.LocalEndpoint).Port;
    }

    private static void Require(bool cond, string msg)
    {
        if (!cond) throw new InvalidOperationException("Self-test failed: " + msg);
    }
}
