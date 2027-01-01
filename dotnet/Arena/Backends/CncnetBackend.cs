using System.Diagnostics;
using System.Runtime.Versioning;
using static RaArena.Tournament;

namespace RaArena;

internal sealed class CncnetBackend(string mode, string runtime, string bridge, string mapPath,
    string? mapReader = null, MapCatalog? catalog = null) : IEngineBackend
{
    private IDisposable? _desktop;
    private string? _hidden, _visible;
    private string[] _seats = [];
    private MapInput? _map;
    public string Engine => "YR-1.001";
    public MatchLimits Limits(ArenaConfig cfg, TimingSettings? timing = null, int externalSeats = 0) =>
        MatchLimits.Resolve(cfg, LogicFps(cfg.GameSpeed, cfg.Skirmish), cfg.GameSpeed);

    // Retail multiplayer PreCalcFrameRate table: VERA's src/net/lockstep.rs,
    // speed_frame_budget; Phobos Hooks.Timers.cpp also documents the skirmish differences.
    // Skirmish speed 0 is uncapped: normalize game time to the fastest fixed rate.
    internal static int LogicFps(int speed, bool skirmish) => speed switch
    {
        0 => 60, 1 => skirmish ? 60 : 45, 2 => 30, 3 => 20, 4 => 15, 5 => 12, 6 => 10,
        _ => throw new ArgumentOutOfRangeException(nameof(speed)),
    };
    public string TraceMap => Path.GetFileName(mapPath);
    public string EffectiveTiming(string requested) => "realtime";
    private static int BotSeats(ArenaConfig cfg) => cfg.Skirmish ? 1 : 2;

    public async Task PrepareAsync(ArenaConfig cfg, string output, Dictionary<string, object?> manifest, CancellationToken ct)
    {
        if (!OperatingSystem.IsWindows())
            throw new PlatformNotSupportedException("Running the native YR engine requires Windows");
        if (Assets.IsWithin(runtime, output) || Directory.Exists(output))
            throw new ArgumentException("--out must be a new directory outside the staged game runtime");
        if (!File.Exists(bridge) || !Path.GetFileName(bridge).Equals("ArenaBridge.dll", StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Build ArenaBridge.dll first (engines/cncnet/build.cmd)");
        manifest["runtimeSha256"] = Assets.RuntimeHash(runtime);
        if (mapReader is null)
        {
            _map = MapInput.Read(mapPath, cfg.Waypoints);
            if (catalog is not null && _map.Hash != catalog.CommunitySha256)
                throw new InvalidDataException("Community map changed while preparing the match");
        }
        else
        {
            var scratch = Directory.CreateTempSubdirectory("ra-arena-map-");
            string extracted = Path.Combine(scratch.FullName, mapPath);
            try
            {
                string hash = await RetailMap.ResolveAsync(mapReader, runtime, mapPath, extracted, ct);
                _map = MapInput.Read(extracted, cfg.Waypoints);
                if (_map.Hash != hash) throw new InvalidDataException("Retail map extraction hash mismatch");
            }
            finally
            {
                File.Delete(extracted);
                scratch.Delete();
            }
        }
        manifest["map"] = mapPath;
        if (catalog is not null) manifest["mapAlias"] = catalog.Alias;
        manifest["maxOrdersPerStep"] = cfg.MaxOrdersPerStep;
        if (cfg.MaxOrdersPerStep > 16 && cfg.IntervalFrames < 24)
            Console.Error.WriteLine("Native YR: intervalFrames >= 24 (preferably 32) is recommended for large order batches.");
        if (cfg.AllowPowerToggle || cfg.AllowPaidSuperweapons)
            throw new ArgumentException("Native stock YR does not support Ares power toggles or paid superweapons.");
        manifest["bridgeSha256"] = Assets.FileHash(bridge);
        manifest["mapSha256"] = _map.Hash;
        ct.ThrowIfCancellationRequested();
        var hidden = WindowsRuntime.OpenDesktop();
        _desktop = hidden;
        _hidden = hidden.Name;
        _visible = mode == "spectate" ? WindowsRuntime.CurrentDesktop() : null;
        if (_visible is not null && string.IsNullOrWhiteSpace(_visible))
            throw new InvalidOperationException("Spectate requires an interactive Windows desktop");
        manifest["visibleSeat"] = _visible is null ? null : "p1";
        _seats = Enumerable.Range(0, BotSeats(cfg))
            .Select(i => Path.Combine(output, "engine", Seat(i))).ToArray();
        Assets.ProvisionSeats(runtime, bridge, _seats);
    }

    public void Dispose() => _desktop?.Dispose();

    public async Task<RoundObservation> RunRoundAsync(ArenaConfig cfg, MatchLimits limits, Round round,
        RoundBots bots, string output, CancellationToken ct)
    {
        if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException();
        var roots = _seats;
        GameProcess?[] players = new GameProcess?[roots.Length];
        try
        {
            int[] ports = Assets.ReserveLoopbackPorts();
            for (int i = 0; i < roots.Length; i++)
            {
                Assets.PrepareSeat(roots[i], _map!, cfg, round, ports, i);
                string archiveFlag = Path.Combine(roots[i], "arena-archive.flag");
                if (cfg.AllowSetArchive) File.WriteAllText(archiveFlag, "");
                else File.Delete(archiveFlag);
            }
            for (int i = 0; i < roots.Length; i++)
                players[i] = WindowsRuntime.Start(Path.Combine(roots[i], "syringe.exe"), roots[i],
                    [Path.Combine(roots[i], "gamemd.exe"), "--args=-SPAWN",
                     "-i=CnCNet-Spawner.dll", "-i=ArenaBridge.dll"], i == 0 ? _visible ?? _hidden! : _hidden!);
            return await FightAsync(cfg, limits, roots, players.Select(p => p!).ToArray(),
                                    bots, _visible is not null, round.Bots[0], ct);
        }
        finally
        {
            foreach (var player in players) player?.Dispose();
        }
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
    private static async Task<RoundObservation> FightAsync(ArenaConfig cfg, MatchLimits limits, string[] roots,
        GameProcess[] players, RoundBots bots, bool show, string botName, CancellationToken ct)
    {
        var clock = Stopwatch.StartNew();
        TimeSpan? started = null, terminal = null, stopped = null;
        var metrics = new RoundMetrics();
        int[] frames = metrics.Frames, sent = metrics.Sent;
        var lastSeen = new TimeSpan[2];
        var lastSent = new TimeSpan[2];
        var lastAck = new int[2];
        var finish = new Phase?[2];
        EnemyAliases[] visibleAliases = [new(), new()];
        var traceLogOffset = new long[roots.Length];
        var batchFirstSeq = new int[roots.Length];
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
                if (!ValidAck(lastAck[i], sent[i], view.Ack))
                    return Done("invalid", "native mailbox published an unexpected acknowledgment");
                lastAck[i] = view.Ack;
                if (view.Ack == sent[i] && bots.TraceAt(i) is { Submitted: true, Resolved: false } submitted)
                {
                    submitted.Resolve(ReadTraceReceipts(roots[i], batchFirstSeq[i], sent[i], ref traceLogOffset[i]));
                }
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
                visibleAliases[i].Refresh(view.Enemies, view.NeutralBuildings);
                metrics.Observe(i, view);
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
                    if (snapshots.Any(s => s!.SdkVersion != 6))
                        return Done("invalid", "competition rules require native SDK v6; rebuild ArenaBridge.dll");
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
                        if (ack < sent[i] && now - lastSent[i] > TimeSpan.FromSeconds(4))
                            return Done("invalid", "native mailbox acknowledgment failed");
                    }
                    sawOrders |= snapshots.Any(s => s!.Orders.Length > 0 || s.Capabilities is { Count: > 0 } ||
                        s.Superweapons is { Length: > 0 });
                    if (frame - first < limits.MaxFrames && frame >= lastDecision + cfg.IntervalFrames
                        && snapshots.Select((s, i) => s!.Ack == sent[i]).All(acknowledged => acknowledged))
                    {
                        var orders = await Task.WhenAll(snapshots.Select((s, i) => bots.DecideAsync(i, s!, played, ct,
                            visibleAliases: visibleAliases[i])));
                        if (bots.HardStallOutcome is { } stall) return Wrap(stall);
                        if (BotForfeit(orders.Select(o => o.Error).ToArray()) is { } fault)
                            return Wrap(fault);
                        for (int i = 0; i < roots.Length; i++)
                        {
                            metrics.RecordStep(i, orders[i].Orders.Length);
                            if (orders[i].Orders.Length == 0) continue;
                            batchFirstSeq[i] = sent[i] + 1;
                            int batchLastSeq = NativeView.WriteBatch(roots[i], batchFirstSeq[i], orders[i].Orders);
                            if (bots.TraceAt(i) is { } submitted) submitted.Submitted = true;
                            foreach (var order in orders[i].Orders) metrics.Record(i, order);
                            Debug.Assert(sent[i] == batchLastSeq);
                            lastSent[i] = clock.Elapsed;
                        }
                        played++;
                        lastDecision = frame;
                    }
                }
                if (started is null && now > TimeSpan.FromSeconds(cfg.LoadSeconds))
                    return Done("invalid", viewed ? "engine seats never became ready"
                        : "native YR window was not visible or could not be protected from input");
                if (started is { } began && (now - began > TimeSpan.FromSeconds(limits.MatchSeconds)
                                               || frames.Take(roots.Length).Min() - first >= limits.MaxFrames))
                    return sawOrders ? Done("timeout", "no native winner")
                        : Done("invalid", "no native legal orders exposed");
            }
            await Task.Delay(40, ct);
        }

        RoundObservation Done(string status, string reason) => Wrap(new(status, null, reason));
        RoundObservation Wrap(Outcome result) => metrics.Wrap(result, played, brutal) with
        {
            GameTimeFrames = started is null ? 0 : frames.Take(roots.Length).Min() - first,
        };
    }

    internal static bool ValidAck(int previous, int sent, int observed) =>
        observed >= previous && observed <= sent && (observed == previous || observed == sent);

    // The batch ACK is not proof of insertion. Read only the traced seat's
    // own journal and retain no engine IDs or raw text.
    internal static (string Status, string? Reason) ReadTraceReceipt(string root, int sequence, ref long offset) =>
        ReadTraceReceipts(root, sequence, sequence, ref offset)[0];

    internal static (string Status, string? Reason)[] ReadTraceReceipts(string root, int first, int last, ref long offset)
    {
        var results = new (string Status, string? Reason)[last - first + 1];
        Array.Fill(results, ("unknown", "acknowledged_without_receipt"));
        try
        {
            using var file = new FileStream(Path.Combine(root, "arena-native.log"), FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            file.Position = offset;
            using var reader = new StreamReader(file);
            const string prefix = "cmd seq=";
            while (reader.ReadLine() is { } line)
            {
                // The bridge writes ASCII and translates LF to CRLF on Windows.
                offset += line.Length + (OperatingSystem.IsWindows() ? 2 : 1);
                if (!line.StartsWith(prefix, StringComparison.Ordinal)) continue;
                int colon = line.IndexOf(':', prefix.Length);
                if (colon < 0 || !int.TryParse(line.AsSpan(prefix.Length, colon - prefix.Length), out int seq) || seq < first || seq > last)
                    continue;
                string detail = line[(colon + 1)..].TrimStart();
                if (detail.StartsWith("dispatched ", StringComparison.Ordinal)) results[seq - first] = ("executed", null);
                else if (detail.StartsWith("native action returned false ", StringComparison.Ordinal)) results[seq - first] = ("invalidated", "native_not_dispatched");
                else if (detail.StartsWith("rejected", StringComparison.Ordinal)) results[seq - first] = ("rejected", "engine_validation");
                else if (detail.StartsWith("dropped (retry limit)", StringComparison.Ordinal)) results[seq - first] = ("invalidated", "native_retry_limit");
                else continue;
                if (seq == last) break;
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        return results;
    }
}
