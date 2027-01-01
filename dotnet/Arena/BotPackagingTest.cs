using System.Text.Json;

namespace RaArena;

internal static class BotPackagingTest
{
    private static readonly CancellationToken Ct = CancellationToken.None;

    public static async Task RunAsync(string temp, BotView first, BotView second, Action<bool, string> require)
    {
        string config = Path.Combine(temp, "bot-kinds.json");
        var external = SelfTestBot.Spec("wait-log");
        var entries = new Dictionary<string, object>
        {
            ["open"] = new { kind = "exe", path = external.Path, args = external.Args },
            ["hidden"] = new { kind = "exe", path = external.Path, args = external.Args, hidden = true },
        };
        File.WriteAllText(config, JsonSerializer.Serialize(new { bots = entries }));
        bool rejected = false;
        try { _ = MatchPlan.Load(config, null); }
        catch (ArgumentException e) when (e.Message.Contains("trustedBots", StringComparison.Ordinal)) { rejected = true; }
        require(rejected, "executable bot configuration requires explicit trust");
        var plan = MatchPlan.Load(config, null, allowExe: true);
        require(plan.Settings.Bots is null, "no bot paths or args in manifest settings");
        var prepared = await Tournament.PrepareBotsAsync(plan, Ct);
        require(prepared.Values.All(b => b is { Sha256.Length: 64, LoadFault: null }),
            "trusted executables are fingerprinted");
        foreach (var bot in prepared.Values)
        {
            using var session = await BotSession.StartAsync(bot, 256, Ct);
            require(session.ProtocolVersion == 2 && bot is { DisplayName: "fixture", Version: "1.0" } &&
                (await session.DecideOrdersAsync(first, 2000, Ct)).Length == 0 &&
                (await session.DecideOrdersAsync(second, 2000, Ct)).Length == 0,
                "v2 executable args, metadata and visible/hidden WAIT equivalence");
        }

        string missing = Path.Combine(temp, OperatingSystem.IsWindows() ? "missing.exe" : "missing");
        await ExpectOutcomeAsync(new BotSpec("exe", missing), "crashed", null, require);
        await ExpectOutcomeAsync(external with { Sha256 = new string('0', 64) }, "protocol_error", null, require);
        await ExpectOutcomeAsync(SelfTestBot.Spec("old-version"), "protocol_error", null, require);
        foreach (var (scenario, category) in new[]
        {
            ("size", "protocol_error"), ("both", "protocol_error"), ("non-array", "protocol_error"), ("bad-log", "protocol_error"),
            ("too-many", "refused"), ("stale", "refused"), ("exit", "crashed"), ("error", "runtime_error"), ("timeout", "timeout"),
        }) await ExpectOutcomeAsync(SelfTestBot.Spec(scenario), category, first, require);
        await ExpectOutcomeAsync(SelfTestBot.Spec("error") with { Hidden = true }, "runtime_error", first, require);
        await ExpectOutcomeAsync(SelfTestBot.Spec("ids", "hidden-target"), "refused", first, require);
        await ExpectOutcomeAsync(SelfTestBot.Spec("ids", $"a{first.Tick - 1}_0"), "refused", first, require);
        using (var session = await Start("single-wait"))
            require((await session.DecideOrdersAsync(first, 2000, Ct)).Length == 0, "v2 single WAIT remains accepted");

        var soft = new TimingSettings("lockstep", 400, null, 600, false, 600, 2500);
        var profile = new PipelineProfile();
        using (var delayed = await Start("stall", FormattableString.Invariant($"{first.Frame}"), FormattableString.Invariant($"{second.Frame}")))
        {
            delayed.Profile = profile;
            require((await delayed.DecideAsync(first, soft, null, Ct)).Length == 0 &&
                delayed.PlatformStalls == 1 && !delayed.HardPlatformStall, "CPU-compliant replies survive a 600 ms wall stall");
            await delayed.DecideAsync(second, soft, null, Ct);
            require(delayed.PlatformStalls == 2, "next decision uses the same worker after a soft stall");
        }
        var hard = soft with { BotWallMs = 50, BotFirstWallMs = 75, BotHardWallMs = 250 };
        using (var blocked = await Start("timeout"))
        {
            BotFault? fault = null;
            try { await blocked.DecideAsync(first, hard, null, Ct); }
            catch (BotFault e) { fault = e; }
            require(fault?.Category == "platform_stall" && blocked.PlatformStalls == 1 && blocked.HardPlatformStall,
                "hard wall releases a blocked worker as a platform stall");
        }
        using (var blocked = await Start("timeout"))
        {
            var deadline = TimeSpan.FromMilliseconds(10);
            require((await blocked.DecideAsync(first, hard with { Mode = "realtime" }, deadline, Ct)).Length == 0,
                "realtime miss returns WAIT");
            await blocked.DrainAsync(Ct);
            require((await blocked.DecideAsync(second, hard, deadline, Ct)).Length == 0 && blocked.PlatformStalls == 0,
                "late hard timeout leaves subsequent realtime decisions as WAIT");
        }
        using (var busy = await Start("cpu-spin"))
        {
            busy.Profile = profile;
            busy.Seat = 1;
            BotFault? fault = null;
            try { await busy.DecideAsync(first, soft with { BotCpuMs = 20 }, null, Ct); }
            catch (BotFault e) { fault = e; }
            require(fault?.Category == "cpu_limit" && busy.PlatformStalls == 0, "spinning child exceeds measured CPU budget before wall stall");
        }
        var signal = Path.Combine(temp, "begin-work");
        using (var early = await Start("between", signal))
        {
            File.WriteAllText(signal, "");
            require(SpinWait.SpinUntil(() => File.Exists(signal + ".done"), 15000), "pre-request work completed");
            BotFault? fault = null;
            try { await early.DecideAsync(first, soft with { BotCpuMs = 120 }, null, Ct); }
            catch (BotFault e) { fault = e; }
            require(fault?.Category == "cpu_limit" && early.PlatformStalls == 0,
                "trusted sparring workers also pay for CPU between ready and the first observation");
        }
        profile.Write(temp, 1, 2);
        using var report = JsonDocument.Parse(File.ReadAllBytes(Path.Combine(temp, "pipeline-1.json")));
        var costs = report.RootElement.GetProperty("decisionCpuMs");
        require(costs.GetProperty("p1").GetArrayLength() == 2 &&
            costs.GetProperty("p1").EnumerateArray().All(t => t.GetDouble() <= soft.BotCpuMs) &&
            costs.GetProperty("p2").GetArrayLength() == 1 && costs.GetProperty("p2")[0].GetDouble() > 20,
            "one measured CPU sample per decision including interrupted workers, excluding wall stalls");
    }

    internal static async Task<BotSession> Start(string scenario, params string[] args) =>
        await BotSession.StartAsync(await PreparedBot.LoadAsync(SelfTestBot.Spec(scenario, args), Ct), 256, Ct);

    internal static Task ExpectOutcomeAsync(string scenario, string category, BotView view, Action<bool, string> require, params string[] args) =>
        ExpectOutcomeAsync(SelfTestBot.Spec(scenario, args), category, view, require);

    private static async Task ExpectOutcomeAsync(BotSpec spec, string category, BotView? view, Action<bool, string> require)
    {
        BotFault? fault = null;
        try
        {
            using var session = await BotSession.StartAsync(await PreparedBot.LoadAsync(spec, Ct), 256, Ct);
            if (view is not null) await session.DecideOrdersAsync(view, spec.Args?.Contains("timeout") == true ? 250 : 2000, Ct);
            if (category == "refused")
            {
                require(session.Results.Any(r => r.Status == "refused" && r.Reason is not null), "missing refusal");
                return;
            }
        }
        catch (BotFault e) { fault = e; }
        require(category != "refused" && fault?.Category == category && fault.Message == category,
            $"redacted executable fault ({spec.Args?.LastOrDefault() ?? spec.Path}: expected {category}, got {fault?.Category}: {fault?.Message})");
    }
}
