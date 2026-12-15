using System.Text;
using System.Text.Json;

namespace RaArena;

internal static class TraceSelfTest
{
    internal static async Task RunAsync(string root)
    {
        var spec = SelfTestBot.Spec("trace");
        var prepared = await PreparedBot.LoadAsync(spec, CancellationToken.None);
        var scripts = new Dictionary<string, PreparedBot>
        {
            ["own"] = new(new("cpp", "not-launched")),
            ["spar"] = new(new("cpp", "not-launched", Hidden: true)),
            ["exe"] = prepared,
        };
        var round = new Round(17, 42, 0, ["own", "spar"]);
        var swap = round with { Bots = ["spar", "own"] };
        Require(BotTrace.OwnSeat("compact", null, round, 2, scripts) == 0 &&
            BotTrace.OwnSeat("compact", "spar", round, 2, scripts) == null &&
            BotTrace.OwnSeat("own", null, round, 2, scripts) == 0 && BotTrace.OwnSeat("own", "own", swap, 2, scripts) == 1 &&
            BotTrace.OwnSeat("none", "own", round, 2, scripts) is null && BotTrace.OwnSeat("own", "spar", round, 2, scripts) is null &&
            BotTrace.OwnSeat("own", null, swap, 2, scripts) is null &&
            BotTrace.OwnSeat("own", "exe", round with { Bots = ["exe", "own"] }, 2, scripts) is null &&
            BotTrace.OwnSeat("own", "own", swap, 1, scripts) is null, "own seat selection, no hidden/exe or fallback opponent traces");

        var cfg = new ArenaConfig();
        var timing = new TimingSettings("lockstep", 1000, null, 2000, false);
        using var trace = new BotTrace(root, 0, round);
        // Invoke the common wire capture directly on synthetic input; normal
        // round routing above must continue to exclude trusted executables.
        using var bot = await BotSession.StartAsync(prepared, cfg.WorkerMemoryMb, CancellationToken.None);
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
            Require(step.GetProperty("reply")[0].GetString() == "a0_0" &&
                step.GetProperty("log").EnumerateArray().Select(l => l.GetString()).SequenceEqual(["ERROR example", "visible"]), "v2 action array and log");
            foreach (string field in new[] { "wallMs", "serializeMs", "cpuMs" })
                Require(step.GetProperty(field).GetDouble() >= 0, $"nonnegative trace timing {field}");
            Require(step.GetProperty("observationBytes").GetInt32() == firstObservation!.Value.Length - 1 &&
                step.GetProperty("actions").GetInt32() == 2 && step.GetProperty("terrainCells").GetInt32() == 0,
                "trace observation counts");
            if (OperatingSystem.IsWindows()) Require(step.GetProperty("cpuCycles").GetUInt64() > 0, "Windows cycle sample");
        }
        var summary = await Run("summary", root, "--json");
        using (var doc = JsonDocument.Parse(summary.Text))
        {
            var entry = doc.RootElement.EnumerateArray().Single(s => s.GetProperty("round").GetInt32() == 17);
            Require(entry.GetProperty("steps").GetInt32() == 2 && entry.GetProperty("logErrors").GetInt32() == 2 &&
                entry.GetProperty("economy").GetProperty("credits").GetProperty("mean").GetDouble() == 1050 &&
                entry.GetProperty("orders").GetProperty("produce").GetProperty("admittedRate").GetDouble() == .5, "summary aggregates own orders, economy and log errors");
        }
        Require((await Run("query", path, "--kind", "produce", "--type", "GAAIRC", "--offered")).Text.Contains("Matching steps: 2; types: GAAIRC"), "offered query");
        Require((await Run("query", path, "--kind", "produce", "--rejected")).Text.Contains("Matching steps: 1"), "rejected query");
        Require((await Run("show", path, "--step", "1", "--context", "1", "--full")).Text.Contains("\"observation\""), "show full observation and context");
        var same = await Rerun(spec);
        Require(same.Code == 0 && same.Text.Contains("divergences: 0"), "identical v2 rerun");
        var different = await Rerun(SelfTestBot.Spec("wait"), "--diff");
        Require(different.Code == 2 && different.Text.Contains("divergences: 2; first divergence: 0"), "detect deliberate divergence");
        await CheckTimingAsync(root);

        Task<(int Code, string Text)> Rerun(BotSpec candidate, params string[] flags) =>
            Run(["rerun", path, "--bot", JsonSerializer.Serialize(new { kind = candidate.Kind, path = candidate.Path, args = candidate.Args }),
                "--allow-exe-bots", .. flags]);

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

    private static async Task CheckTimingAsync(string root)
    {
        var cfg = new ArenaConfig();
        var timing = new TimingSettings("lockstep", 1000, null, 30, false, 30, 5000);
        var round = new Round(18, 42, 0, ["own", "spar"]);
        var prepared = await PreparedBot.LoadAsync(SelfTestBot.Spec("slow-move"), CancellationToken.None);
        using var trace = new BotTrace(root, 0, round);
        using var bot = await BotSession.StartAsync(prepared, cfg.WorkerMemoryMb, CancellationToken.None);
        trace.Header(round, prepared, bot.ProtocolVersion, cfg, MatchLimits.Resolve(cfg, VeraBackend.LogicFps, null),
            timing, "vera20k", "lockstep", "TEST.MAP", 1, VeraBackend.TickMs);
        for (int n = 0; n < 2; n++)
        {
            var view = new BotView(n, n * 16, [5, 5], [new("u1", 5, 5, "vehicle", "MTNK", 100)], null, [], [], [],
                [new("wait", "wait"), new($"a{n}_0", "move", "u1", 6, 5)], [], []);
            var step = trace.Begin(n, view.Frame)!;
            step.View = view;
            string[] ids = await bot.DecideAsync(view, n == 0 ? timing : timing with { Mode = "realtime" },
                n == 0 ? null : TimeSpan.FromMilliseconds(10), CancellationToken.None, () => step);
            if (n == 0)
            {
                Require(ids is ["a0_0"], "soft stall preserves the on-time lockstep submission");
                step.Describe(ids);
                step.Resolve("rejected", "engine_validation");
            }
            else
            {
                Require(ids.Length == 0, "realtime miss returns WAIT");
                await bot.DrainAsync(CancellationToken.None);
            }
        }
        Require(trace.Finish(new RoundMetrics().Wrap(new("finished", "p1", "fixture"), 2)), "finish synthetic timing trace");
        var lines = File.ReadAllLines(Path.Combine(root, trace.RelativePath));
        using var stall = JsonDocument.Parse(lines[1]);
        using var late = JsonDocument.Parse(lines[2]);
        Require(stall.RootElement.GetProperty("timingEvent").GetString() == "platform_stall" &&
            stall.RootElement.GetProperty("outcomes")[0].GetProperty("reason").GetString() == "engine_validation",
            "soft stall and engine rejection retain separate trace facts");
        Require(late.RootElement.GetProperty("late").GetBoolean() && late.RootElement.GetProperty("reply")[0].GetString() == "a1_0" &&
            late.RootElement.GetProperty("outcomes")[0].GetProperty("reason").GetString() == "decision_deadline",
            "late valid v2 reply is traced without submission");
    }

    private static void Require(bool ok, string message)
    {
        if (!ok) throw new InvalidOperationException("Trace self-test: " + message);
    }
}
