using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.Versioning;
using System.Text;

namespace RaArena;

[SupportedOSPlatform("windows")]
internal static class OnlineCommand
{
    private sealed record SeatIdentity(int Pid, long CreationTime, int HouseIndex, int Mode, byte[] Raw);

    internal static async Task<int> RunAsync(Options opts, CancellationToken ct)
    {
        string root = Path.TrimEndingDirectorySeparator(Path.GetFullPath(opts.Required("game-dir")));
        bool install = opts.Flag("install"), restore = opts.Flag("restore");
        if (install && restore) throw new ArgumentException("Choose --install or --restore");
        if (install || restore)
        {
            string? bridge = install ? opts.PathOr("bridge", Path.Combine(RunOptions.ProjectRoot(), "runtime/native/ArenaBridge.dll")) : null;
            opts.CheckUnused();
            if (install) OnlineProfile.Install(root, bridge!);
            else OnlineProfile.Restore(root);
            Console.WriteLine(install ? "Arena online profile installed." : "Arena online profile restored.");
            return 0;
        }

        var spec = BotSpec.FromArgument(opts.Required("bot"));
        if (spec.Kind != "lua" || spec.Args is not null || spec.Sha256 is not null || string.IsNullOrWhiteSpace(spec.Path))
            throw new ArgumentException("Online requires a Lua file, directory or Lua bot specification");
        spec = spec with { Path = Path.GetFullPath(spec.Path) };
        string output = Path.GetFullPath(opts.Required("out"));
        if (Path.Exists(output) || Assets.IsWithin(root, output) || Assets.IsWithin(output, root))
            throw new ArgumentException("--out must be a new directory outside the game directory");
        bool allowOnline = opts.Flag("allow-online"), launch = opts.Flag("launch");
        string traceMode = opts.Optional("trace") ?? "own";
        if (traceMode is not ("own" or "none")) throw new ArgumentException("--trace must be own or none");
        string luaWorker = BotSession.ParseWorker(opts);
        int interval = Number(opts, "interval-frames", 32, 1, 120);
        int wait = Number(opts, "wait-seconds", 90, 3, 600);
        int session = Number(opts, "session-seconds", 0, 1, 28800);
        opts.CheckUnused();
        OnlineProfile.Verify(root);

        string command = Path.Combine(root, "arena-command.txt");
        string viewFile = Path.Combine(root, "arena-view.txt");
        using var instance = new FileStream(Path.Combine(root, "arena-online.lock"), FileMode.OpenOrCreate,
            FileAccess.ReadWrite, FileShare.None, 1, FileOptions.DeleteOnClose);
        if (Path.Exists(command)) throw new InvalidDataException("The game directory already contains a pending Arena command");
        var bot = await PreparedBot.LoadAsync(spec, ct);
        if (bot.LoadFault is { } loadFault) throw loadFault;

        using var desktop = launch ? WindowsRuntime.OpenDesktop() : null;
        using var launcher = launch ? LaunchStaged() : null;
        Console.WriteLine("Waiting for the local YR seat.");
        var (seat, process) = await WaitForSeatAsync(root, wait, launcher, ct);
        using (process)
        {
            var spawn = OnlineSpawn.Read(root);
            spawn.Authorize(allowOnline, engineInternet: seat.Mode == 4);
            if (spawn.Skirmish != (seat.Mode == 5) || File.GetLastWriteTimeUtc(Path.Combine(root, "spawn.ini")) > process.StartTime.ToUniversalTime())
                throw new InvalidDataException("spawn.ini does not match the running game");
            Console.WriteLine($"Local player {spawn.Name}, source index {spawn.SourceIndex?.ToString() ?? "unspecified"}, engine house {seat.HouseIndex}.");
            Directory.CreateDirectory(output);
            var round = new Round(1, spawn.Seed, 0, ["local"]);
            var cfg = new ArenaConfig { IntervalFrames = interval, GameSpeed = spawn.GameSpeed };
            int fps = CncnetBackend.LogicFps(spawn.GameSpeed, spawn.Skirmish);
            var timing = new TimingSettings("realtime", cfg.BotMs, null, 2000, false);
            using var trace = traceMode == "own" && !spec.Redact ? new BotTrace(output, 0, round) : null;
            using var bots = new RoundBots(cfg, timing, 1, trace, luaWorker);
            var fault = await bots.BootAsync(round, new() { ["local"] = bot }, ct);
            trace?.Header(round, bot, bots.ProtocolVersion(0), cfg, new(null, int.MaxValue, session, fps, spawn.GameSpeed),
                timing, "YR-1.001-online", "realtime", spawn.Map, cfg.MaxOrdersPerStep, null, bots.WorkerKind(0));
            if (fault is not null) return Finish(new RoundMetrics().Wrap(fault with { Winner = null }, 0));

            string active = Path.Combine(root, "arena-online-active.txt");
            var armedAt = DateTime.UtcNow;
            bool armed = false;
            RoundObservation result;
            try
            {
                // Opt in per controller session so an older controller can use the same installed DLL.
                using var gems = new FileStream(Path.Combine(root, "arena-gems.flag"), FileMode.CreateNew, FileAccess.Write,
                    FileShare.Read, 4096, FileOptions.DeleteOnClose);
                using var arm = new FileStream(active, FileMode.CreateNew, FileAccess.Write,
                    FileShare.Read, 4096, FileOptions.DeleteOnClose);
                armed = true;
                arm.Write(seat.Raw);
                arm.Flush();
                result = await ControlAsync(root, viewFile, process, armedAt, cfg, fps, session, bots, ct);
            }
            finally { if (armed) File.Delete(command); }
            return Finish(result);

            int Finish(RoundObservation result)
            {
                trace?.Finish(result);
                Assets.WriteJson(Path.Combine(output, "session.json"), new
                {
                    local = new { spawn.Name, spawn.SourceIndex, seat.HouseIndex, seat.Mode },
                    spawn.Map, spawn.Skirmish, spawn.LoopbackLan, result.Result.Status, result.Result.Winner,
                    result.Result.Reason, frame = result.Frames[0], result.Decisions, ordersSent = result.OrdersSent[0],
                    movementSeen = result.MovementSeen[0], result.OrdersByKind, result.SeenBuildingTypes, result.LuaWorkers,
                });
                Console.WriteLine($"{result.Result.Status} ({result.Result.Winner ?? "-"}) at frame {result.Frames[0]} — {result.Result.Reason}");
                return result.Result.Status switch { "finished" => 0, "cancelled" => 130, _ => 2 };
            }
        }

        GameProcess LaunchStaged()
        {
            if (!OnlineProfile.IsStaged(root) || File.Exists(Path.Combine(root, "Resources/ClientDefinitions.ini")))
                throw new ArgumentException("--launch requires an Arena-staged runtime; start the installed client normally");
            OnlineProfile.RequireIdle(root);
            OnlineSpawn.Read(root).Authorize(allowOnline);
            return WindowsRuntime.Start(Path.Combine(root, "syringe.exe"), root,
                [Path.Combine(root, "gamemd.exe"), "--args=-SPAWN", "-i=CnCNet-Spawner.dll", "-i=ArenaBridge.dll"], desktop!.Name);
        }
    }

    private static async Task<(SeatIdentity Seat, Process Game)> WaitForSeatAsync(string root, int seconds, GameProcess? launcher, CancellationToken ct)
    {
        var clock = Stopwatch.StartNew();
        while (clock.Elapsed.TotalSeconds < seconds)
        {
            ct.ThrowIfCancellationRequested();
            var seat = ReadSeat(root);
            if (seat is not null && (launcher is null || launcher.GamePid == seat.Pid))
            {
                Process? game = MatchProcess(root, seat);
                if (game is not null) return (seat, game);
            }
            if (launcher?.HasExited == true) throw new InvalidDataException("Syringe exited before announcing a local seat");
            await Task.Delay(50, ct);
        }
        throw new InvalidDataException("Timed out waiting for an Arena-enabled local human seat");
    }

    private static SeatIdentity? ReadSeat(string root)
    {
        try
        {
            using var input = new FileStream(Path.Combine(root, "arena-online-seat.txt"), FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            if (input.Length is < 1 or > 96) return null;
            byte[] raw = new byte[(int)input.Length];
            input.ReadExactly(raw);
            return raw[^1] == '\n' && Encoding.ASCII.GetString(raw, 0, raw.Length - 1).Split('\t') is [var p, var t, var h, var m] &&
                int.TryParse(p, out int pid) && pid > 0 && long.TryParse(t, out long creation) && creation > 0 &&
                int.TryParse(h, out int house) && house >= 0 && int.TryParse(m, out int mode) && mode is 3 or 4 or 5
                ? new(pid, creation, house, mode, raw) : null;
        }
        catch (IOException) { return null; }
    }

    private static Process? MatchProcess(string root, SeatIdentity seat)
    {
        Process? process = null;
        try
        {
            process = Process.GetProcessById(seat.Pid);
            string? path = process.MainModule?.FileName;
            if (path is not null && string.Equals(Path.GetDirectoryName(path), root, StringComparison.OrdinalIgnoreCase) &&
                Path.GetFileName(path).ToLowerInvariant() is "gamemd.exe" or "gamemd-spawn.exe" &&
                process.StartTime.ToFileTimeUtc() == seat.CreationTime && !process.HasExited)
            {
                var matched = process;
                process = null;
                return matched;
            }
        }
        catch (Exception e) when (e is ArgumentException or InvalidOperationException or Win32Exception) { }
        finally { process?.Dispose(); }
        return null;
    }

    private static async Task<RoundObservation> ControlAsync(string root, string viewFile, Process process, DateTime armedAt,
        ArenaConfig cfg, int fps, int limitSeconds, RoundBots bots, CancellationToken ct)
    {
        var metrics = new RoundMetrics();
        var clock = Stopwatch.StartNew();
        var visible = new EnemyAliases();
        int lastDecision = -cfg.IntervalFrames, lastAck = 0, batchStart = 0;
        long logOffset = 0;
        TimeSpan? lastFrameAt = null;
        TimeSpan lastSentAt = TimeSpan.Zero;
        try
        {
            while (true)
            {
                ct.ThrowIfCancellationRequested();
                var now = clock.Elapsed;
                if (File.GetLastWriteTimeUtc(viewFile) >= armedAt && NativeView.Read(root) is { } view)
                {
                    if (view.SdkVersion != 6 || !CncnetBackend.ValidAck(lastAck, metrics.Sent[0], view.Ack) || view.Frame < metrics.Frames[0])
                        return Complete(new("invalid", null, "Unexpected online bridge view or acknowledgment"));
                    if (view.Frame != metrics.Frames[0]) lastFrameAt = now;
                    lastAck = view.Ack;
                    metrics.Frames[0] = view.Frame;
                    if (view.Ack == metrics.Sent[0] && bots.TraceAt(0) is { Submitted: true, Resolved: false } prior)
                        prior.Resolve(CncnetBackend.ReadTraceReceipts(root, batchStart, view.Ack, ref logOffset));
                    if (view.Phase is Phase.Win or Phase.Loss or Phase.Draw)
                        return Complete(new("finished", view.Phase == Phase.Win ? "p1" : view.Phase == Phase.Loss ? "opponent" : null,
                            $"local bridge reported {view.Phase.ToString().ToLowerInvariant()}"));
                    if (view.Phase == Phase.Playing && !process.HasExited)
                    {
                        lastFrameAt ??= now;
                        if (view.Ack != metrics.Sent[0] && now - lastSentAt > TimeSpan.FromSeconds(4))
                            return Complete(new("invalid", null, "Online mailbox acknowledgment timed out"));
                        visible.Refresh(view.Enemies, view.NeutralBuildings);
                        if (view.Ack == metrics.Sent[0] && view.Frame >= lastDecision + cfg.IntervalFrames)
                        {
                            metrics.Observe(0, view);
                            var decision = await bots.DecideAsync(0, view, metrics.Decisions++, ct,
                                TimeSpan.FromSeconds((double)cfg.IntervalFrames / fps), visible);
                            if (bots.HardStallOutcome is { } stall) return Complete(stall);
                            if (decision.Error is { } error) return Complete(new("bot_error", null, error));
                            if (decision.Orders.Length != 0 && !process.HasExited)
                            {
                                batchStart = metrics.Sent[0] + 1;
                                NativeView.WriteBatch(root, batchStart, decision.Orders);
                                if (bots.TraceAt(0) is { } row) row.Submitted = true;
                                foreach (var order in decision.Orders) metrics.Record(0, order);
                                lastSentAt = clock.Elapsed;
                            }
                            lastDecision = view.Frame;
                        }
                    }
                }
                if (process.HasExited) return Complete(new("invalid", null, "The game exited before a terminal bridge view"));
                if (limitSeconds > 0 && now.TotalSeconds >= limitSeconds) return Complete(new("timeout", null, "Session wall limit reached"));
                if (lastFrameAt is null && now.TotalSeconds > cfg.LoadSeconds)
                    return Complete(new("invalid", null, "The bridge did not publish an armed view"));
                await Task.Delay(25, ct);
            }
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            return Complete(new("cancelled", null, "Controller stopped"));
        }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException)
        {
            return Complete(new("invalid", null, e.Message));
        }
        RoundObservation Complete(Outcome result) => metrics.Wrap(result, metrics.Decisions, gameTimeFrames: metrics.Frames[0]) with
        { LuaWorkers = bots.WorkerKinds, PlatformStalls = bots.PlatformStalls };
    }

    private static int Number(Options opts, string key, int fallback, int min, int max) =>
        opts.Optional(key) is not { } raw ? fallback : int.TryParse(raw, out int n) && n >= min && n <= max
            ? n : throw new ArgumentException($"--{key} must be between {min} and {max}");
}
