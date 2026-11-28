using System.Text;
using System.Text.Json;
using Lua;

namespace RaArena;

internal static class TraceSelfTest
{
    internal static async Task RunAsync(string root)
    {
        var log = new LuaWorker.StepLog();
        log.Add([(LuaValue)"startup discarded"]);
        for (int i = 0; i < 256; i++)
        {
            log.Begin();
            log.Add([(LuaValue)new string('x', 5000)]);
            log.Add([(LuaValue)"discarded"]);
            Require(log.End() is [var line] && line.Length == 4095 && log.Truncated, "bounded log step size");
        }
        log.Begin();
        log.Add([(LuaValue)"after match cap"]);
        Require(log.End() is null && log.Truncated, "bounded cumulative log size");
        var unicode = new LuaWorker.StepLog();
        unicode.Begin();
        unicode.Add([(LuaValue)string.Concat(Enumerable.Repeat("🙂", 2000))]);
        Require(unicode.End() is [var text] && BotProtocol.Utf8.GetByteCount(text) == 4092 && unicode.Truncated, "UTF-8 safe truncation");

        string lua = Path.Combine(root, "trace.lua"), alternate = Path.Combine(root, "trace-alt.lua");
        File.WriteAllText(lua, "return function(api) api.log('ERROR example'); print('visible'); if api.tick() == 1 then api.log(string.rep('x', 10000)) end; return api.actions('produce')[1].id end");
        File.WriteAllText(alternate, "return function(api) return nil end");
        var prepared = await PreparedBot.LoadAsync(new("lua", lua), CancellationToken.None);
        var other = await PreparedBot.LoadAsync(new("lua", lua, Hidden: true), CancellationToken.None);
        var scripts = new Dictionary<string, PreparedBot> { ["own"] = prepared, ["spar"] = other,
            ["exe"] = new(new("exe", "not-launched")) };
        var round = new Round(17, 42, 0, ["own", "spar"]);
        var swap = round with { Bots = ["spar", "own"] };
        Require(BotTrace.OwnSeat("own", null, round, 2, scripts) == 0 && BotTrace.OwnSeat("own", "own", swap, 2, scripts) == 1 &&
            BotTrace.OwnSeat("none", "own", round, 2, scripts) is null && BotTrace.OwnSeat("own", "spar", round, 2, scripts) is null &&
            BotTrace.OwnSeat("own", null, swap, 2, scripts) is null &&
            BotTrace.OwnSeat("own", "exe", round with { Bots = ["exe", "own"] }, 2, scripts) is null &&
            BotTrace.OwnSeat("own", "own", swap, 1, scripts) is null, "own seat selection, no hidden/exe or fallback opponent traces");

        var cfg = new ArenaConfig();
        var timing = new TimingSettings("lockstep", 1000, null, 2000, false);
        using var trace = new BotTrace(root, 0, round);
        using var bot = await BotSession.StartAsync(prepared, cfg.WorkerMemoryMb, CancellationToken.None, diagnostics: true);
        trace.Header(round, prepared, bot.ProtocolVersion, cfg, MatchLimits.Resolve(cfg, VeraBackend.LogicFps, null),
            timing, "vera20k", "lockstep", "TEST.MAP", 1, VeraBackend.TickMs);
        string path = Path.Combine(root, trace.RelativePath);
        ReadOnlyMemory<byte>? firstObservation = null;
        for (int n = 0; n < 2; n++)
        {
            var view = new BotView(n, n * 16, [5, 5], [], new(1000 + n * 100, 50, 30), [], [], [],
                [new("wait", "wait"), new($"a{n}_0", "produce", Type: "GAAIRC")], [], []);
            var step = trace.Begin(n, view.Frame)!;
            step.View = view;
            string[] ids = await bot.DecideAsync(view, timing, null, CancellationToken.None, () => step);
            if (n == 0) firstObservation = step.Observation;
            step.Describe(ids);
            step.Resolve(n == 0 ? "admitted" : "invalidated", n == 0 ? null : "fixture");
        }
        Require(trace.Finish(new RoundMetrics().Wrap(new("finished", "p1", "fixture"), 2)), "finish synthetic trace");
        var lines = File.ReadAllLines(path);
        using (var row = JsonDocument.Parse(lines[1]))
        {
            var step = row.RootElement;
            Require(firstObservation is { } sent && sent.Span[^1] == '\n' && sent.Span[..^1]
                .SequenceEqual(BotProtocol.Utf8.GetBytes(step.GetProperty("observation").GetRawText())), "trace preserves the exact observation bytes");
            Require(step.GetProperty("instructions").GetInt64() >= 0 && step.GetProperty("cpuMs").GetDouble() >= 0 &&
                step.GetProperty("log").EnumerateArray().Select(l => l.GetString()).SequenceEqual(["ERROR example", "visible"]), "worker diagnostics");
            foreach (string field in new[] { "wallMs", "serializeMs", "transferMs", "jsonMs", "materializeMs", "luaMs",
                         "replyMs", "gcPauseMs", "gen0", "gen1", "gen2", "jitMs", "jitMethods", "jitIlBytes", "allocatedBytes", "heapBytes" })
                Require(step.GetProperty(field).GetDouble() >= 0, $"nonnegative trace timing {field}");
            Require(step.GetProperty("observationBytes").GetInt32() == firstObservation!.Value.Length - 1 &&
                step.GetProperty("actions").GetInt32() == 2 && step.GetProperty("terrainCells").GetInt32() == 0,
                "trace observation counts");
            if (OperatingSystem.IsWindows()) Require(step.GetProperty("cpuCycles").GetUInt64() > 0, "Windows cycle sample");
            if (bot.WorkerKind == "aot") Require(step.GetProperty("jitMethods").GetInt64() == 0, "AOT compiles no methods on decision path");
        }
        var summary = await Run("summary", root, "--json");
        using (var doc = JsonDocument.Parse(summary.Text))
        {
            var entry = doc.RootElement.EnumerateArray().Single(s => s.GetProperty("round").GetInt32() == 17);
            Require(entry.GetProperty("steps").GetInt32() == 2 && entry.GetProperty("logErrors").GetInt32() == 2 &&
                entry.GetProperty("truncatedSteps").GetInt32() == 1 &&
                entry.GetProperty("economy").GetProperty("credits").GetProperty("mean").GetDouble() == 1050 &&
                entry.GetProperty("orders").GetProperty("produce").GetProperty("admittedRate").GetDouble() == .5, "summary aggregates own orders, economy and log errors");
        }
        Require((await Run("query", path, "--kind", "produce", "--type", "GAAIRC", "--offered")).Text.Contains("Matching steps: 2; types: GAAIRC"), "offered query");
        Require((await Run("query", path, "--kind", "produce", "--rejected")).Text.Contains("Matching steps: 1"), "rejected query");
        Require((await Run("show", path, "--step", "1", "--context", "1", "--full")).Text.Contains("\"observation\""), "show full observation and context");
        var same = await Run("rerun", path, "--bot", lua);
        Require(same.Code == 0 && same.Text.Contains("divergences: 0"), "identical sandbox rerun");
        var different = await Run("rerun", path, "--bot", alternate, "--diff");
        Require(different.Code == 2 && different.Text.Contains("divergences: 2; first divergence: 0"), "detect deliberate divergence");

        Directory.CreateDirectory(Path.Combine(root, "replays"));
        File.WriteAllText(Path.Combine(root, "replays", "round-17.json"), "{}");
        Require((await Run("frame", path, "--step", "1")).Text.Contains("Replay frame: 16 (step 1)"), "viewer frame mapping");

        string journal = string.Join(OperatingSystem.IsWindows() ? "\r\n" : "\n", new[]
        {
            "cmd seq=1: deferred (out queue near full)", "cmd seq=1: dispatched move id=123 -> 10,20",
            "cmd seq=2: native action returned false move id=123 -> 10,20", "",
            "cmd seq=3: dispatched stop id=123 -> 0,0 frame=20 inserted=1",
            "cmd seq=4: deferred (no insertion) frame=21",
            "cmd seq=4: dropped (retry limit) guard id=456 -> 0,0 frame=23 inserted=0",
            "cmd seq=5: rejected sell_wall id=0 -> 10,20 frame=23 inserted=0", "batch ack=5 count=3 frame=23", "",
        });
        File.WriteAllText(Path.Combine(root, "arena-native.log"), journal, new UTF8Encoding(false));
        long offset = 0;
        Require(CncnetBackend.ReadTraceReceipt(root, 1, ref offset) == ("executed", null) &&
            CncnetBackend.ReadTraceReceipt(root, 2, ref offset) == ("invalidated", "native_not_dispatched"), "native bridge dispatch receipts are classified without copying raw diagnostics");
        Require(CncnetBackend.ReadTraceReceipts(root, 3, 5, ref offset) is var receipts &&
            receipts.SequenceEqual(new (string, string?)[] { ("executed", null), ("invalidated", "native_retry_limit"), ("rejected", "engine_validation") }),
            "acknowledged native batch preserves ordered per-sequence receipts and skips deferrals");

        static async Task<(int Code, string Text)> Run(params string[] args)
        {
            using var text = new StringWriter();
            int result = await TraceCommand.RunAsync(args, text, CancellationToken.None);
            return (result, text.ToString());
        }
    }

    private static void Require(bool ok, string message)
    {
        if (!ok) throw new InvalidOperationException("Trace self-test: " + message);
    }
}
