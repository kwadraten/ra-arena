using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.Versioning;
using System.Text;
using System.Text.Json;

namespace RaArena;

internal sealed record Outcome(string Status, string? Winner, string Reason,
                               Dictionary<string, string>? Faults = null);

internal sealed record RoundObservation(Outcome Result, int Decisions, int[] Frames, int[] OrdersSent,
                                        bool[] MovementSeen, bool[] EconomySeen, int[] TerrainCells,
                                        Dictionary<string, int>[] OrdersByKind,
                                        string[][] SeenBuildingTypes, string[][] SeenUnitTypes,
                                        int[] ProductionSlots, int[] VisibleEnemies, bool NativeBrutalVerified = false);

internal sealed class Score
{
    public required string Bot { get; init; }
    public int Points { get; private set; }
    public int Wins { get; private set; }
    public int Draws { get; private set; }
    public int Losses { get; private set; }
    public int Forfeits { get; private set; }
    public int Invalid { get; private set; }
    public int Timeout { get; private set; }
    public int Matches { get; private set; }

    public void Add(Outcome outcome, int seat)
    {
        Matches++;
        string own = Tournament.Seat(seat);
        switch (outcome.Status)
        {
            case "invalid": Invalid++; break;
            case "timeout": Timeout++; break;
            case "forfeit" when outcome.Faults!.ContainsKey(own):
                Forfeits++;
                Losses++;
                break;
            case "finished" when outcome.Winner is null:
                Draws++;
                Points++;
                break;
            case "finished" or "forfeit" when outcome.Winner == own:
                Wins++;
                Points += 3;
                break;
            case "finished":
                Losses++;
                break;
        }
    }
}

internal static class Tournament
{
    public static string Seat(int i) => i == 0 ? "p1" : "p2";

    public static async Task<int> RunAsync(MatchPlan plan, string mode, string runtime,
                                           string bridge, string mapPath, string output,
                                           CancellationToken ct)
    {
        if (!OperatingSystem.IsWindows())
            throw new PlatformNotSupportedException("Running the native YR engine requires Windows");
        if (Assets.IsWithin(runtime, output) || Directory.Exists(output))
            throw new ArgumentException("--out must be a new directory outside the staged game runtime");
        if (!File.Exists(bridge) || !Path.GetFileName(bridge).Equals("ArenaBridge.dll", StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Build ArenaBridge.dll first (native/build.cmd)");
        var map = MapInput.Read(mapPath, plan.Settings.Waypoints);
        var runtimeHash = Assets.RuntimeHash(runtime);
        var bridgeHash = Assets.FileHash(bridge);
        ct.ThrowIfCancellationRequested();
        using var hidden = WindowsRuntime.OpenDesktop();
        string? visible = mode == "spectate" ? WindowsRuntime.CurrentDesktop() : null;
        if (visible is not null && string.IsNullOrWhiteSpace(visible))
            throw new InvalidOperationException("Spectate requires an interactive Windows desktop");

        Directory.CreateDirectory(output);
        var scripts = CopyScripts(plan, output);
        Assets.WriteJson(Path.Combine(output, "manifest.json"), new
        {
            product = "ra-arena",
            engine = "YR-1.001", runner = "dotnet-lua", lua = "LuaCSharp-0.5.8",
            mode, visibleSeat = visible is null ? null : "p1", plan.Settings, plan.Rounds,
            runtimeSha256 = runtimeHash, bridgeSha256 = bridgeHash, mapSha256 = map.Hash,
            bots = scripts.ToDictionary(p => p.Key, p => Assets.FileHash(p.Value)),
        });
        string[] seats = Enumerable.Range(0, plan.Settings.Skirmish ? 1 : 2)
            .Select(i => Path.Combine(output, "engine", Seat(i))).ToArray();
        Assets.ProvisionSeats(runtime, bridge, seats);
        var scores = scripts.Keys.ToDictionary(name => name, name => new Score { Bot = name });
        if (plan.Settings.Skirmish)
            scores.Add("native-brutal", new Score { Bot = "native-brutal" });
        using var report = new StreamWriter(new FileStream(Path.Combine(output, "results.jsonl"),
            FileMode.CreateNew, FileAccess.Write, FileShare.Read), new UTF8Encoding(false)) { AutoFlush = true };
        Console.WriteLine($"Match output: {output}");
        foreach (var round in plan.Rounds)
        {
            ct.ThrowIfCancellationRequested();
            RoundObservation observed = await RunRoundAsync(plan.Settings, round, scripts, map, seats,
                                                             hidden.Name, visible, ct);
            Outcome outcome = observed.Result;
            report.WriteLine(JsonSerializer.Serialize(new
            {
                round.Id, round.Seed, round.GameId, bots = new { p1 = round.Bots[0], p2 = round.Bots[1] },
                waypoints = new { p1 = round.Waypoint(plan.Settings, 0), p2 = round.Waypoint(plan.Settings, 1) },
                outcome.Status, outcome.Winner, outcome.Reason, outcome.Faults,
                observed.Decisions, observed.Frames, observed.OrdersSent, observed.MovementSeen,
                observed.EconomySeen, observed.TerrainCells,
                observed.OrdersByKind, observed.SeenBuildingTypes, observed.SeenUnitTypes,
                observed.ProductionSlots, observed.VisibleEnemies, observed.NativeBrutalVerified,
            }, Program.Json));
            scores[round.Bots[0]].Add(outcome, 0);
            scores[round.Bots[1]].Add(outcome, 1);
            string winner = outcome.Winner == "p1" ? round.Bots[0] :
                            outcome.Winner == "p2" ? round.Bots[1] : "-";
            Console.WriteLine($"{round.Id}: {round.Bots[0]} vs {round.Bots[1]} -> {outcome.Status} ({winner}) - {outcome.Reason}");
        }
        var ranking = scores.Values.OrderByDescending(s => s.Points).ThenByDescending(s => s.Wins)
            .ThenBy(s => s.Forfeits).ThenBy(s => s.Bot, StringComparer.Ordinal).ToArray();
        Assets.WriteJson(Path.Combine(output, "standings.json"), ranking);
        foreach (var score in ranking)
            Console.WriteLine($"{score.Bot}: {score.Points} pts ({score.Wins}/{score.Draws}/{score.Losses}; " +
                              $"invalid={score.Invalid}, timeout={score.Timeout})");
        if (plan.Settings.Skirmish)
            return scores["native-brutal"].Losses > 0 ? 0 : 2;
        return ranking.All(s => s.Invalid + s.Timeout == s.Matches) ? 2 : 0;
    }

    private static Dictionary<string, string> CopyScripts(MatchPlan plan, string root)
    {
        const int maxScript = 128 * 1024;
        string bots = Path.Combine(root, "bots");
        Directory.CreateDirectory(bots);
        var paths = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var (name, source) in plan.Paths)
        {
            var target = Path.Combine(bots, name + ".lua");
            using var input = File.OpenRead(source);
            if (input.Length is < 1 or > maxScript)
                throw new ArgumentException($"The Lua script for {name} must be 1..{maxScript} bytes");
            var bytes = new byte[(int)input.Length];
            input.ReadExactly(bytes);
            using var copy = new FileStream(target, FileMode.CreateNew, FileAccess.Write);
            copy.Write(bytes);
            paths[name] = target;
        }
        return paths;
    }

    [SupportedOSPlatform("windows")]
    private static async Task<RoundObservation> RunRoundAsync(ArenaConfig cfg, Round round,
        Dictionary<string, string> scripts, MapInput map, string[] roots,
        string hidden, string? visible, CancellationToken ct)
    {
        BotSession?[] workers = new BotSession?[roots.Length];
        GameProcess?[] players = new GameProcess?[roots.Length];
        try
        {
            string?[] boot = await Task.WhenAll(Enumerable.Range(0, roots.Length).Select(StartWorker));
            if (BotForfeit(boot) is { } fail)
                return Empty(fail);
            int[] ports = Assets.ReserveLoopbackPorts();
            for (int i = 0; i < roots.Length; i++)
                Assets.PrepareSeat(roots[i], map, cfg, round, ports, i);
            for (int i = 0; i < roots.Length; i++)
                players[i] = WindowsRuntime.Start(Path.Combine(roots[i], "syringe.exe"), roots[i],
                    [Path.Combine(roots[i], "gamemd.exe"), "--args=-SPAWN",
                     "-i=CnCNet-Spawner.dll", "-i=ArenaBridge.dll"], i == 0 ? visible ?? hidden : hidden);
            return await FightAsync(cfg, roots, players.Select(p => p!).ToArray(),
                                    workers.Select(w => w!).ToArray(), visible is not null, round.Bots[0], ct);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or
                                      InvalidDataException or Win32Exception)
        {
            return Empty(new("invalid", null, e.Message));
        }
        finally
        {
            foreach (var player in players) player?.Dispose();
            foreach (var worker in workers) worker?.Dispose();
        }

        async Task<string?> StartWorker(int seat)
        {
            try
            {
                workers[seat] = await BotSession.StartAsync(scripts[round.Bots[seat]], cfg.WorkerMemoryMb, ct);
                return null;
            }
            catch (BotFault fault) { return fault.Message; }
        }
    }

    private static RoundObservation Empty(Outcome result) =>
        new(result, 0, [0, 0], [0, 0], [false, false], [false, false], [0, 0],
            [new(), new()], [[], []], [[], []], [0, 0], [0, 0]);

    internal static Outcome? BotForfeit(string?[] faults)
    {
        var bad = new Dictionary<string, string>();
        for (int i = 0; i < faults.Length; i++)
            if (faults[i] is { } error) bad[Seat(i)] = error;
        return bad.Count > 0
            ? new("forfeit", bad.Count == 2 ? null : faults[0] is null ? "p1" : "p2",
                  "Lua bot failed", bad)
            : null;
    }

    internal static Outcome? Consensus(Phase? first, Phase? second) => (first, second) switch
    {
        (Phase.Win, Phase.Loss) => new("finished", "p1", "native YR victory"),
        (Phase.Loss, Phase.Win) => new("finished", "p2", "native YR victory"),
        (Phase.Draw, Phase.Draw) => new("finished", null, "native YR draw"),
        (not null, not null) => new("invalid", null, "native clients disagree on the result"),
        _ => null,
    };

    internal static Outcome? SkirmishOutcome(Phase? phase, bool verified) => (phase, verified) switch
    {
        (Phase.Win or Phase.Loss or Phase.Draw, false) => new("invalid", null, "no in-match proof of native Brutal AI"),
        (Phase.Win, true) => new("finished", "p1", "native YR skirmish result"),
        (Phase.Loss, true) => new("finished", "p2", "native YR skirmish result"),
        (Phase.Draw, true) => new("finished", null, "native YR skirmish result"),
        _ => null,
    };

    [SupportedOSPlatform("windows")]
    private static async Task<RoundObservation> FightAsync(ArenaConfig cfg, string[] roots,
        GameProcess[] players, BotSession[] bots, bool show, string botName, CancellationToken ct)
    {
        var clock = Stopwatch.StartNew();
        TimeSpan? started = null, terminal = null, stopped = null;
        int[] frames = [0, 0], sent = [0, 0];
        var lastSeen = new TimeSpan[2];
        var lastSent = new TimeSpan[2];
        var finish = new Phase?[2];
        Dictionary<int, (int, int)>[] prior = [new(), new()];
        Dictionary<int, string>[] aliases = [new(), new()];
        EnemyAliases[] visibleAliases = [new(), new()];
        Dictionary<string, int>[] orderCounts = [new(), new()];
        HashSet<string>[] buildingTypes = [new(), new()], unitTypes = [new(), new()];
        int[] productionSlots = [0, 0], enemies = [0, 0];
        bool[] moved = [false, false], economy = [false, false];
        int[] terrain = [0, 0];
        int lastDecision = -cfg.IntervalFrames, played = 0, first = 0;
        bool sawOrders = false, announced = false, brutal = false;
        while (true)
        {
            ct.ThrowIfCancellationRequested();
            var now = clock.Elapsed;
            var snapshots = roots.Select(NativeView.Read).ToArray();
            for (int i = 0; i < roots.Length; i++)
            {
                if (Directory.EnumerateFiles(roots[i]).Any(p =>
                    Path.GetFileName(p).StartsWith("SYNC", StringComparison.OrdinalIgnoreCase) &&
                    Path.GetExtension(p).Equals(".TXT", StringComparison.OrdinalIgnoreCase)))
                    return Done("invalid", $"{Seat(i)} native desync");
                if (snapshots[i] is not { } view) continue;
                if (view.Frame < frames[i]) return Done("invalid", $"{Seat(i)} engine frame went backward");
                if (view.Frame != frames[i])
                {
                    frames[i] = view.Frame;
                    lastSeen[i] = now;
                }
                if (view.Phase is Phase.Win or Phase.Loss or Phase.Draw)
                {
                    finish[i] = view.Phase;
                    terminal ??= now;
                }
                if (view.Phase != Phase.Playing) continue;
                if (cfg.Skirmish)
                {
                    if (view.Skirmish is null)
                        return Done("invalid", "missing native skirmish proof; rebuild ArenaBridge.dll");
                    if (view.Skirmish is not { Opponents: 1, Hard: 1 })
                        return Done("invalid", $"native skirmish did not confirm exactly one Brutal AI ({view.Skirmish})");
                    if (!brutal)
                        Console.WriteLine("Native YR confirmed one Brutal AI in skirmish.");
                    brutal = true;
                }
                economy[i] |= view.Economy is not null;
                terrain[i] = Math.Max(terrain[i], view.Terrain.Length);
                productionSlots[i] = Math.Max(productionSlots[i], view.Production.Length);
                visibleAliases[i].Refresh(view.Enemies, view.NeutralBuildings);
                enemies[i] = Math.Max(enemies[i], view.Enemies.Length);
                foreach (var unit in view.Units)
                {
                    if (unit.Code is { } code)
                        (unit.Category == "building" ? buildingTypes[i] : unitTypes[i]).Add(code);
                    var position = (unit.X, unit.Y);
                    if (prior[i].TryGetValue(unit.Id, out var previous) && previous != position)
                        moved[i] = true;
                    prior[i][unit.Id] = position;
                }
            }
            int exited = Array.FindIndex(players, p => p.HasExited);
            if (exited != -1 || terminal is not null)
                for (int i = 0; i < roots.Length; i++)
                    if (finish[i] is null && NativeStats.Read(roots[i], i) is { } phase)
                    {
                        finish[i] = phase;
                        terminal ??= now;
                    }
            var result = cfg.Skirmish ? SkirmishOutcome(finish[0], brutal) : Consensus(finish[0], finish[1]);
            if (result is not null)
                return Wrap(result);
            if (exited != -1)
            {
                stopped ??= now;
                if (terminal is null && now - stopped.Value > TimeSpan.FromSeconds(2))
                    return Done("invalid", $"{Seat(exited)} game exited before a result");
            }
            if (terminal is not null)
            {
                if (now - terminal.Value > TimeSpan.FromSeconds(5))
                    return Done("invalid", "only one client confirmed the result");
            }
            else if (exited == -1)
            {
                bool viewed = !show || players[0].TryShowReadOnlyWindow();
                if (show && viewed && !announced)
                {
                    announced = true;
                    Console.WriteLine($"Native YR window: P1 ({botName}), game PID {players[0].GamePid}; input disabled.");
                }
                if (viewed && snapshots.All(s => s is { Phase: Phase.Playing }))
                {
                    if (snapshots.Any(s => s!.SdkVersion < 3))
                        return Done("invalid", "competition rules require native SDK v3 or later; rebuild ArenaBridge.dll");
                    int frame = snapshots.Min(s => s!.Frame);
                    if (started is null)
                    {
                        started = now;
                        first = frame;
                        lastSeen[0] = lastSeen[1] = now;
                    }
                    for (int i = 0; i < roots.Length; i++)
                    {
                        if (now - lastSeen[i] > TimeSpan.FromSeconds(12))
                            return Done("invalid", "native simulation stalled");
                        int ack = snapshots[i]!.Ack;
                        if (ack > sent[i] || ack < sent[i] && now - lastSent[i] > TimeSpan.FromSeconds(4))
                            return Done("invalid", "native mailbox acknowledgment failed");
                    }
                    sawOrders |= snapshots.Any(s => s!.Orders.Length > 0);
                    if (frame - first < cfg.MaxFrames && frame >= lastDecision + cfg.IntervalFrames
                        && snapshots.Select((s, i) => s!.Ack == sent[i]).All(acknowledged => acknowledged))
                    {
                        var orders = await Task.WhenAll(snapshots.Select((s, i) => Decide(i, s!)));
                        if (BotForfeit(orders.Select(o => o.Error).ToArray()) is { } fault)
                            return Wrap(fault);
                        for (int i = 0; i < roots.Length; i++)
                        {
                            if (orders[i].Id == "wait") continue;
                            string id = orders[i].Id!;
                            var n = int.Parse(id.AsSpan(id.IndexOf('_') + 1),
                                              System.Globalization.CultureInfo.InvariantCulture);
                            var order = snapshots[i]!.Orders[n];
                            NativeView.WriteOrder(roots[i], ++sent[i], order);
                            orderCounts[i][order.Kind] = orderCounts[i].GetValueOrDefault(order.Kind) + 1;
                            lastSent[i] = clock.Elapsed;
                        }
                        played++;
                        lastDecision = frame;
                    }
                }
                if (started is null && now > TimeSpan.FromSeconds(cfg.LoadSeconds))
                    return Done("invalid", viewed ? "engine seats never became ready"
                        : "native YR window was not visible or could not be protected from input");
                if (started is { } began && (now - began > TimeSpan.FromSeconds(cfg.MatchSeconds)
                                              || frames.Take(roots.Length).Min() - first >= cfg.MaxFrames))
                    return sawOrders ? Done("timeout", "no native winner")
                        : Done("invalid", "no native legal orders exposed");
            }
            await Task.Delay(40, ct);
        }

        RoundObservation Done(string status, string reason) => Wrap(new(status, null, reason));
        RoundObservation Wrap(Outcome result) => new(result, played, frames, sent, moved, economy,
            terrain, orderCounts, buildingTypes.Select(Sorted).ToArray(), unitTypes.Select(Sorted).ToArray(),
            productionSlots, enemies, brutal);
        static string[] Sorted(HashSet<string> values) => values.Order(StringComparer.Ordinal).ToArray();
        async Task<(string? Id, string? Error)> Decide(int i, NativeView view)
        {
            try
            {
                string id = await bots[i].DecideAsync(
                    view.Filter(played, cfg.Rally, aliases[i], visibleAliases[i]), cfg.BotMs, ct);
                return (id, null);
            }
            catch (BotFault fault) { return (null, fault.Message); }
        }
    }
}
