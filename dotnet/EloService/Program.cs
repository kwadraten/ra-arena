using System.Net.Sockets;
using System.Text;

namespace RaArenaElo;

internal static class Program
{
    private static async Task<int> Main(string[] args)
    {
        if (args.Contains("--self-test"))
            return await RunSelfTestAsync();

        string? configPath = GetArgValue(args, "--config");
        bool serveOnly = args.Contains("--serve-only");
        bool snapshotNow = args.Contains("--snapshot-now");
        bool once = args.Contains("--once");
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
        Console.WriteLine($"EloService started: mode={config.Mode}, map={config.Map}, seats={config.SeatsPerMatch}, dataDir={storage.DataDir}");
        while (!cts.IsCancellationRequested)
        {
            if (maxMatches is not null && executed >= maxMatches.Value)
                break;

            try
            {
                var record = await runner.RunMatchAsync(state, storage, cts.Token);
                executed++;
                string winners = record.Winners.Count > 0 ? string.Join(",", record.Winners) : "draw";
                Console.WriteLine($"[{executed}] {record.MatchId} status={record.Status} ranked={record.Ranked} winners=[{winners}] wall={record.WallSeconds}s replay={record.ReplayBytes}B");

                bool dueByCount = config.SnapshotEveryMatches > 0 && state.MatchesSinceSnapshot >= config.SnapshotEveryMatches;
                bool dueByTime = config.SnapshotIntervalMinutes > 0 &&
                                 (DateTimeOffset.UtcNow - state.LastSnapshotAt).TotalMinutes >= config.SnapshotIntervalMinutes;

                if (dueByCount || dueByTime || (once && executed == 1))
                {
                    var snap = storage.CreateSnapshot(state, config);
                    Console.WriteLine($"==> Snapshot epoch {snap.Epoch} saved ({snap.Rankings.Count} bots, periodMatches={snap.PeriodMatchCount})");
                }
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"Match error: {ex.Message}");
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

            Console.WriteLine("EloService self-test PASSED.");
            return 0;
        }
        finally
        {
            try { Directory.Delete(tmp, recursive: true); } catch { }
        }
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
