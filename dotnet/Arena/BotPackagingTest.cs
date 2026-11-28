using System.Text.Json;

namespace RaArena;

internal static class BotPackagingTest
{
    private static readonly CancellationToken Ct = CancellationToken.None;

    public static async Task RunAsync(string temp, BotView[] observations, Action<bool, string> require)
    {
        var stub = SealCommand.HostStub;
        bool hasStub = File.Exists(stub);
        bool hasAotWorker = BotSession.AotWorkerPath() is not null;
        if (!hasAotWorker) Console.WriteLine("Self-test: skipping stdin Native AOT equivalence (publish dotnet/LuaBotWorker; see docs/lua.md).");
        if (!hasStub) Console.WriteLine("Self-test: skipping sealed executable equivalence (publish dotnet/SealedBot; see docs/sparring-deployment.md).");
        string suffix = OperatingSystem.IsWindows() ? ".exe" : "";
        foreach (string source in new[] { "bots/iron.lua", "bots/rush.lua", "bots/economy.lua", "tests/bots/multifile" })
        {
            var path = Path.GetFullPath(source);
            string name = Path.GetFileNameWithoutExtension(source);
            var payload = BotSource.Load(path);
            var variants = new List<BotSpec> { new("lua", path) };
            if (hasStub)
            {
                string exe = Path.Combine(temp, "sealed-" + name + suffix);
                SealCommand.Seal(payload, exe, stub);
                variants.Add(new("exe", exe));
            }
            if (payload.DirectoryBot)
            {
                string packed = Path.Combine(temp, "packed.lua");
                BotSource.Pack(payload, packed);
                variants.Add(new("lua", packed));
            }
            string[] expected = await TraceAsync(variants[0], observations, worker: "jit");
            require(expected.Any(id => id != "wait"), $"nontrivial decision trace for {name}");
            if (hasAotWorker)
            {
                require((await TraceAsync(variants[0], observations, worker: "aot")).SequenceEqual(expected),
                    $"stdin AOT decision equivalence for {name}");
                require((await TraceAsync(variants[0] with { Hidden = true }, observations, worker: "aot")).SequenceEqual(expected),
                    $"hidden stdin AOT decision equivalence for {name}");
            }
            foreach (var variant in variants.Skip(1))
                require((await TraceAsync(variant, observations)).SequenceEqual(expected), $"decision equivalence for {name} / {variant.Path}");
            Console.WriteLine($"Self-test: {name} JIT{(hasAotWorker ? "/AOT/hidden-AOT" : "")}{(hasStub ? "/sealed" : "")}{(payload.DirectoryBot ? "/pack" : "")}: {string.Join(' ', expected)}");
        }

        string hidden = Path.Combine(temp, "sparring-source-private.lua");
        File.WriteAllText(hidden, "return function(api) print('CLASSIFIED_STDERR'); error('CLASSIFIED_RUNTIME') end");
        await ExpectFaultAsync(new("lua", hidden, Hidden: true), "runtime_error", observations[0], require);
        await ExpectFaultAsync(new("exe", Path.Combine(temp, "missing" + suffix)), "crashed", null, require);
        byte[] tampered = SealedPayload.Seal(BotSource.Load(hidden));
        tampered[^1] ^= 1;
        bool invalidTag = false;
        try { _ = SealedPayload.Open(tampered); }
        catch (System.Security.Cryptography.CryptographicException) { invalidTag = true; }
        require(invalidTag, "modified executable payload fails AES-GCM tag verification");
        if (hasStub)
        {
            string redactedExe = Path.Combine(temp, "error-bot" + suffix);
            SealCommand.Seal(BotSource.Load(hidden), redactedExe, stub);
            await ExpectFaultAsync(new("exe", redactedExe), "runtime_error", observations[0], require);
        }

        string cycle = Directory.CreateDirectory(Path.Combine(temp, "cycle")).FullName;
        File.WriteAllText(Path.Combine(cycle, "main.lua"), "return require('loop')");
        File.WriteAllText(Path.Combine(cycle, "loop.lua"), "return require('main')");
        string packedCycle = Path.Combine(temp, "cycle.lua");
        BotSource.Pack(BotSource.Load(cycle), packedCycle);
        foreach (string path in new[] { cycle, packedCycle })
        {
            var fault = await CaptureFaultAsync(new("lua", path), null);
            require(fault is { Category: "runtime_error" } && fault.Message.Contains("cyclic module dependency"), "require rejects cycles in directory and packed bots");
        }
        File.WriteAllText(Path.Combine(cycle, "main.lua"), "return function() pcall(require, 'loop'); return 'wait' end");
        File.WriteAllText(Path.Combine(cycle, "loop.lua"), "while true do end");
        await ExpectFaultAsync(new("lua", cycle, Hidden: true), "cpu_limit", observations[0], require);

        string metadata = Directory.CreateDirectory(Path.Combine(temp, "metadata")).FullName;
        File.WriteAllText(Path.Combine(metadata, "other.lua"), "return function() return 'wait' end");
        File.WriteAllText(Path.Combine(metadata, "main.lua"), "error('config entry should take precedence')");
        File.WriteAllText(Path.Combine(metadata, "bot.json"), """{"name":"fixture","version":"1.0","entry":"main.lua","sdk":5}""");
        var loaded = await PreparedBot.LoadAsync(new("lua", metadata, Entry: "other.lua"), Ct);
        require(loaded is { DisplayName: "fixture", Version: "1.0", LoadFault: null } && loaded.PublicSources?.Entry == "other.lua",
            "bot.json metadata and config entry precedence");
        await ExpectFaultAsync(new("lua", metadata, Entry: "Other.lua", Hidden: true), "protocol_error", null, require);
        File.WriteAllText(Path.Combine(metadata, "bot.json"), """{"entry":"other.lua","sdk":999}""");
        await ExpectFaultAsync(new("lua", metadata, Hidden: true), "protocol_error", null, require);
        File.Delete(Path.Combine(metadata, "bot.json"));
        File.WriteAllBytes(Path.Combine(metadata, "oversize.lua"), new byte[BotPayload.FileBytes + 1]);
        await ExpectFaultAsync(new("lua", metadata, Hidden: true), "protocol_error", null, require);

        string config = Path.Combine(temp, "bot-kinds.json");
        var external = Fixture("valid");
        var entries = new Dictionary<string, object>
        {
            ["open"] = Path.GetFullPath("bots/rush.lua"),
            ["hidden"] = new { kind = "lua", path = hidden, hidden = true },
            ["native"] = new { kind = "exe", path = external.Path, args = external.Args },
        };
        File.WriteAllText(config, JsonSerializer.Serialize(new { bots = entries }));
        bool rejected = false;
        try { _ = MatchPlan.Load(config, null); }
        catch (ArgumentException e) when (e.Message.Contains("trustedBots")) { rejected = true; }
        require(rejected, "executable bot configuration requires explicit trust");
        var plan = MatchPlan.Load(config, null, allowExe: true);
        require(plan.Settings.Bots is null, "no bot paths or args in manifest settings");
        string output = Path.Combine(temp, "snapshot");
        var prepared = await Tournament.PrepareBotsAsync(plan, output, Ct);
        require(prepared.Values.All(b => b.Sha256 is { Length: 64 }) && Directory.GetFiles(Path.Combine(output, "bots"), "*", SearchOption.AllDirectories)
            .Select(Path.GetFileName).SequenceEqual(["open.lua"]), "manifest hashes and output include no hidden strategy files");

        require((await TraceAsync(plan.Bots["native"], observations)).All(id => id == "wait"), "independent executable protocol and args");
        await ExpectFaultAsync(Fixture("version"), "protocol_error", null, require);
        await ExpectFaultAsync(Fixture("size"), "protocol_error", observations[0], require);
        await ExpectFaultAsync(Fixture("future"), "protocol_error", observations[0], require);
        require((await TraceAsync(Fixture("v2-empty"), observations)).All(id => id == "wait"), "executable v2 actionIds activated");
        require((await TraceAsync(Fixture("v2-log"), observations)).All(id => id == "wait"), "v2 executable logging is accepted and discarded");
        await ExpectFaultAsync(Fixture("v1-log"), "protocol_error", observations[0], require);
        using (var session = await BotSession.StartAsync(await PreparedBot.LoadAsync(Fixture("v2-log"), Ct), 256, Ct, diagnostics: true))
        {
            var step = new TraceStep(observations[0].Tick, observations[0].Frame);
            await session.DecideOrdersAsync(observations[0], 1500, Ct, step);
            require(step.Observation is null && step.Log.Length == 0, "exe cannot enable raw observation/log capture");
        }
        await ExpectFaultAsync(Fixture("v2-both"), "protocol_error", observations[0], require);
        await ExpectFaultAsync(Fixture("v2-over"), "invalid_action", observations[0], require);
        await ExpectFaultAsync(Fixture("stale"), "invalid_action", observations[0], require);
        await ExpectFaultAsync(Fixture("exit"), "crashed", observations[0], require);
        await ExpectFaultAsync(Fixture("error"), "runtime_error", observations[0], require);
        await ExpectFaultAsync(Fixture("timeout"), "timeout", observations[0], require);

        var soft = new TimingSettings("lockstep", 400, null, 600, false, 600, 2500);
        using (var delayed = await BotSession.StartAsync(await PreparedBot.LoadAsync(Fixture("stall"), Ct), 256, Ct))
        {
            require((await delayed.DecideAsync(observations[0], soft, null, Ct)).Length == 0 &&
                delayed.PlatformStalls == 1 && !delayed.HardPlatformStall, "CPU-compliant reply survives a 600 ms wall stall");
            await delayed.DecideAsync(observations[1], soft, null, Ct);
            require(delayed.PlatformStalls == 2, "next decision uses the same worker after a soft stall");
        }
        var hard = soft with { BotWallMs = 50, BotFirstWallMs = 75, BotHardWallMs = 250 };
        using (var blocked = await BotSession.StartAsync(await PreparedBot.LoadAsync(Fixture("timeout"), Ct), 256, Ct))
        {
            BotFault? fault = null;
            try { await blocked.DecideAsync(observations[0], hard, null, Ct); }
            catch (BotFault e) { fault = e; }
            require(fault?.Category == "platform_stall" && blocked.PlatformStalls == 1 && blocked.HardPlatformStall,
                "hard wall releases a blocked worker as a platform stall");
        }
        using (var blocked = await BotSession.StartAsync(await PreparedBot.LoadAsync(Fixture("timeout"), Ct), 256, Ct))
        {
            var deadline = TimeSpan.FromMilliseconds(10);
            require((await blocked.DecideAsync(observations[0], hard with { Mode = "realtime" }, deadline, Ct)).Length == 0,
                "realtime miss returns WAIT");
            await blocked.DrainAsync(Ct);
            require((await blocked.DecideAsync(observations[1], hard, deadline, Ct)).Length == 0 && blocked.PlatformStalls == 0,
                "late hard timeout leaves subsequent realtime decisions as WAIT");
        }
    }

    private static BotSpec Fixture(string scenario)
    {
        string exe = Environment.ProcessPath!;
        string[] args = ["--self-test-bot", scenario];
        if (Path.GetFileNameWithoutExtension(exe).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
            args = [typeof(Program).Assembly.Location, .. args];
        return new("exe", exe, Args: args);
    }

    internal static async Task<int> RunFixtureAsync(string scenario)
    {
        if (await Console.In.ReadLineAsync() != "BOOT") return 2;
        Console.WriteLine(JsonSerializer.Serialize(new { type = "ready", protocolVersion = scenario == "version" ? 0 :
            scenario.StartsWith("v2-", StringComparison.Ordinal) ? 2 : 1 }));
        while (await Console.In.ReadLineAsync() is { } line)
        {
            using var observation = JsonDocument.Parse(line);
            int tick = observation.RootElement.GetProperty("tick").GetInt32();
            switch (scenario)
            {
                case "exit": return 11;
                case "timeout": await Task.Delay(Timeout.Infinite); break;
                case "stall":
                    await Task.Delay(680);
                    Console.WriteLine(JsonSerializer.Serialize(new { type = "act", tick, actionId = "wait" }));
                    break;
                case "size": Console.Write(new string('x', 8192)); Console.Out.Flush(); await Task.Delay(Timeout.Infinite); break;
                case "future": Console.WriteLine($$"""{"type":"act","tick":{{tick}},"actionIds":["wait"]}"""); break;
                case "v2-empty": Console.WriteLine($$"""{"type":"act","tick":{{tick}},"actionIds":[]}"""); break;
                case "v2-log" or "v1-log": Console.WriteLine($$"""{"type":"act","tick":{{tick}},"actionId":"wait","log":["PRIVATE_EXE_LOG"]}"""); break;
                case "v2-both": Console.WriteLine($$"""{"type":"act","tick":{{tick}},"actionIds":[],"actionId":null}"""); break;
                case "v2-over": Console.WriteLine($$"""{"type":"act","tick":{{tick}},"actionIds":["x","y"]}"""); break;
                case "error":
                    Console.Error.WriteLine("CLASSIFIED_STDERR: private.lua:17");
                    Console.WriteLine("""{"type":"error","message":"CLASSIFIED_RUNTIME: private.lua:17"}""");
                    return 2;
                default:
                    Console.WriteLine(JsonSerializer.Serialize(new { type = "act", tick = scenario == "stale" ? tick - 1 : tick, actionId = "wait" }));
                    break;
            }
        }
        return 0;
    }

    private static async Task<string[]> TraceAsync(BotSpec spec, BotView[] observations, string worker = "auto")
    {
        using var session = await BotSession.StartAsync(await PreparedBot.LoadAsync(spec, Ct), 256, Ct, worker: worker);
        var trace = new List<string>();
        foreach (var view in observations) trace.Add(await session.DecideAsync(view, 1500, Ct));
        return trace.ToArray();
    }

    private static async Task<BotFault?> CaptureFaultAsync(BotSpec spec, BotView? view)
    {
        try
        {
            using var session = await BotSession.StartAsync(await PreparedBot.LoadAsync(spec, Ct), 256, Ct);
            if (view is not null) await session.DecideAsync(view, 1500, Ct);
            return null;
        }
        catch (BotFault fault) { return fault; }
    }

    private static async Task ExpectFaultAsync(BotSpec spec, string category, BotView? view, Action<bool, string> require)
    {
        var fault = await CaptureFaultAsync(spec, view);
        require(fault?.Category == category && fault.Message == category, $"redacted {spec.Kind} fault ({category}, got {fault?.Message})");
    }
}
