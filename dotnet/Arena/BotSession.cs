using System.Buffers;
using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed class BotFault : Exception
{
    public string Category { get; }

    public bool HostWall { get; }
    public string? WorkerReason { get; private init; }

    public static BotFault Reported(string category, string? code, bool wasm)
    {
        // Never retain untrusted diagnostic strings. Only the sandboxed worker owns these codes.
        string? known = wasm ? (category, code) switch
        {
            ("protocol_error", "module_load") => "module_load",
            ("runtime_error", "operation_limit") => "operation_limit",
            ("runtime_error", "trap") => "trap",
            ("runtime_error", "invalid_import_call") => "invalid_import_call",
            ("invalid_action", "order_batch") => "order_batch",
            _ => null,
        } : null;
        return new(category, false) { WorkerReason = known };
    }

    // Only a category, never worker-supplied text or a local path, may enter a round result.
    private BotFault(string category, bool hostWall) : base(category) => (Category, HostWall) = (category, hostWall);

    internal static BotFault CpuLimit(BotFault? replyFault = null) =>
        new("cpu_limit", false) { WorkerReason = replyFault?.WorkerReason };

    public static BotFault Create(string category, bool hostWall = false) => new(category, hostWall);
}

internal sealed class BotSession : IDisposable
{
    private static readonly JsonSerializerOptions ObservationJson = new(Program.Json)
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };
    private readonly Process _worker;
    private readonly Stream _input;
    private readonly Stream _outputStream;
    private readonly Stream _errorStream;
    private readonly BotPipe _output;
    private TimeSpan? _lastProcessCpu;
    private readonly BotLaunch _launch;
    private readonly IDisposable? _limit;
    private Task<string[]>? _pending;
    private CpuBudget? _budget;
    private bool _firstDecision = true;
    private bool _late, _unavailable;
    internal PipelineProfile? Profile;
    internal int Seat;
    private int _lastObservationBytes = 4096;
    private string? _observationFormat;
    internal ulong? PeakCommitBytes =>
        OperatingSystem.IsWindows() && _limit is WindowsCppSandbox winSandbox ? winSandbox.PeakCommitBytes :
        OperatingSystem.IsLinux() && _limit is LinuxCppSandbox linuxSandbox ? linuxSandbox.PeakCommitBytes :
        null;
    private bool _chunkObservations;
    internal bool WantsPlaceable { get; private set; }
    internal bool WantsIdentity { get; private set; }
    internal bool WantsCommandEvents { get; private set; }
    internal bool WantsMatchInfo { get; private set; }

    public int ProtocolVersion => BotProtocol.Version;
    internal long ObservationWireBytes { get; private set; }
    internal double StartupMs { get; private set; }
    internal string WorkerKind => _launch.WorkerKind;
    internal int PlatformStalls { get; private set; }
    internal bool HardPlatformStall { get; private set; }

    private BotSession(Process worker, IDisposable? limit, BotLaunch launch,
        Stream input, Stream output, Stream error)
    {
        _worker = worker;
        _limit = limit;
        _launch = launch;
        _input = input;
        _outputStream = output;
        _errorStream = error;
        _output = new(_outputStream);
    }

    public static async Task<BotSession> StartAsync(PreparedBot bot, int memoryMb, CancellationToken ct,
        TimingSettings? timing = null)
    {
        if (bot.LoadFault is { } fault) throw fault;
        var spec = bot.Spec;
        var startup = Stopwatch.StartNew();
        string path = bot.Executable;
        var launch = BotLaunch.Resolve(spec, OperatingSystem.IsWindows(), OperatingSystem.IsLinux());
        var info = new ProcessStartInfo(path)
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            StandardInputEncoding = new UTF8Encoding(false),
            StandardOutputEncoding = new UTF8Encoding(false, true),
        };
        if (!spec.UsesSandbox)
        {
            foreach (string arg in spec.Args ?? []) info.ArgumentList.Add(arg);
            info.Environment["DOTNET_GCHeapHardLimit"] = ((long)memoryMb * 1024 * 1024 / 2).ToString("x");
        }
        Process? process = null;
        IDisposable? limit = null;
        BotSession? session = null;
        try
        {
            if (launch.AppContainer)
            {
                if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException("AppContainer requires Windows");
                var sandbox = WindowsCppSandbox.Start(path, memoryMb, bot.ExecutableHash, bot.Wasm,
                    cpuMetered: timing is { NoCpuLimit: false });
                limit = sandbox;
                process = sandbox.Process;
                session = new(process, limit, launch, sandbox.Input, sandbox.Output, sandbox.Error);
            }
            else if (launch.LinuxCgroup)
            {
                if (!OperatingSystem.IsLinux()) throw new PlatformNotSupportedException("Linux cgroups sandbox requires Linux");
                var sandbox = LinuxCppSandbox.Start(path, memoryMb, bot.ExecutableHash);
                limit = sandbox;
                process = sandbox.Process;
                session = new(process, limit, launch, sandbox.Input, sandbox.Output, sandbox.Error);
            }
            else
            {
                process = Process.Start(info) ?? throw new InvalidOperationException("Worker did not start");
                if (OperatingSystem.IsWindows())
                    limit = WindowsRuntime.LimitWorker(process, (long)memoryMb * 1024 * 1024);
                session = new(process, limit, launch, process.StandardInput.BaseStream,
                    process.StandardOutput.BaseStream, process.StandardError.BaseStream);
            }
            // Drain bytes, not lines: never buffer arbitrary bot diagnostics or persist them.
            _ = DiscardStderrAsync(session._errorStream);
            var msg = await session.ExchangeAsync(BotProtocol.Utf8.GetBytes(BotProtocol.Boot),
                PreparedBot.StartupLimit - bot.LoadTime - startup.Elapsed, ct, maxReplyBytes: BotProtocol.ReadyBytes);
            if (!msg.ValidReady(launch.CanNegotiateBinary))
                throw BotFault.Create("protocol_error");
            if (OperatingSystem.IsLinux() && limit is LinuxCppSandbox linuxCgroup)
                linuxCgroup.VerifyConfined();
            if (Environment.GetEnvironmentVariable("RA_ARENA_NO_BINARY_GRID") != "1")
                session._observationFormat = msg.ObservationFormat;
            (session.WantsMatchInfo, session._chunkObservations) = BotProtocol.NegotiateMatch(msg.Capability);
            var extensions = msg.Extensions?.Split(',') ?? [];
            session.WantsPlaceable = extensions.Contains("placeable-v1");
            session.WantsIdentity = extensions.Contains("identity-v1");
            session.WantsCommandEvents = extensions.Contains("command-events-v1");
            session.StartupMs = startup.Elapsed.TotalMilliseconds;
            if (timing?.NoCpuLimit != true)
                session._lastProcessCpu = session.CpuTime();
            if (spec.Kind == "exe")
            {
                bot.DisplayName = msg.Name;
                bot.Version ??= msg.Version;
            }
            return session;
        }
        catch (Exception e)
        {
            if (session is not null)
            {
                session.Dispose();
                if (e is SandboxHostException) throw;
            }
            else
            {
                limit?.Dispose();
                if (process is not null) { Stop(process); process.Dispose(); }
                if (launch.Isolated && e is not OperationCanceledException)
                    throw new InvalidOperationException($"{launch.WorkerKind} launch failed: {e.Message}", e);
            }
            if (e is IOException or UnauthorizedAccessException or InvalidOperationException or System.ComponentModel.Win32Exception)
                throw BotFault.Create("crashed");
            throw;
        }
    }

    public async Task<string> DecideAsync(BotView view, int timeoutMs, CancellationToken ct) =>
        (await DecideOrdersAsync(view, timeoutMs, ct)).SingleOrDefault() ?? "wait";

    public Task<string[]> DecideOrdersAsync(BotView view, int timeoutMs, CancellationToken ct, TraceStep? trace = null,
        bool accountTimeout = false)
    {
        if (view.ProductionJobs is { } jobs) _jobs.Bind(jobs, Results);
        if (Results.Length > 0) view = view with { OrderResults = Results.ToArray() };
        long started = Stopwatch.GetTimestamp();
        int cuts = 0;
        // Only v1 forces JSON. Record the actual format after any lossless fallback.
        var wire = EncodeObservation(view, trace is { Compact: false } ? null : _observationFormat, ref _lastObservationBytes, out var delivered, ref cuts);
        view = delivered;
        if (trace is not null) trace.View = delivered;
        if (trace is { Compact: true })
            trace.Format = wire.Span[0] == (byte)'{' ? "json" : _observationFormat;
        Profile?.Record(Seat, wire.Span, PipelineProfile.Elapsed(started), delivered.Tick, cuts);
        if (trace is not null) trace.SerializeMs = Stopwatch.GetElapsedTime(started).TotalMilliseconds;
        return DecideWireAsync(view, wire, timeoutMs, ct, trace, accountTimeout);
    }

    internal static ReadOnlyMemory<byte> EncodeObservation(BotView view, string? format, ref int capacity) =>
        EncodeObservation(view, format, ref capacity, out _);

    internal static ReadOnlyMemory<byte> EncodeObservation(BotView view, string? format, ref int capacity, out BotView delivered)
    {
        int cuts = 0;
        return EncodeObservation(view, format, ref capacity, out delivered, ref cuts);
    }

    private static ReadOnlyMemory<byte> EncodeObservation(BotView view, string? format, ref int capacity,
        out BotView delivered, ref int cuts)
    {
        delivered = view;
        // Older wire layouts cannot carry optional tactical data or order results.
        if (BinaryBotView.RequiresJson(view)) format = null;
        bool grid = format == BotProtocol.GridFormat;
        int version = BotProtocol.ViewVersion(format);
        byte[]? terrain = grid || version > 0 && BinaryBotView.Supports(view, version)
            ? TerrainBitmap.TryEncode(view.Terrain) : null;
        if (version > 0 && terrain is not null)
        {
            var wire = BinaryBotView.EncodeVersion(view, terrain, version);
            if (wire.Length <= BotProtocol.ObservationBytes + 1)
                return wire;
            terrain = null;
        }
        if (!grid) terrain = null;
        var buffer = new ArrayBufferWriter<byte>(capacity);
        using (var writer = new Utf8JsonWriter(buffer, new() { Encoder = ObservationJson.Encoder }))
            JsonSerializer.Serialize(writer, terrain is not null ? view with { Terrain = null! } : view, ObservationJson);
        if (terrain is not null)
        {
            var header = Encoding.ASCII.GetBytes(FormattableString.Invariant($"GRID1 {buffer.WrittenCount} {terrain.Length}\n"));
            if (header.Length + buffer.WrittenCount + terrain.Length <= BotProtocol.ObservationBytes + 1)
            {
                var wire = new ArrayBufferWriter<byte>(header.Length + buffer.WrittenCount + terrain.Length);
                wire.Write(header);
                wire.Write(buffer.WrittenSpan);
                wire.Write(terrain);
                capacity = buffer.WrittenCount + 256;
                return wire.WrittenMemory;
            }
            buffer.Clear();
            using var writer = new Utf8JsonWriter(buffer, new() { Encoder = ObservationJson.Encoder });
            JsonSerializer.Serialize(writer, view, ObservationJson);
        }
        // One count per actual retry, including two-stage placement pruning.
        // Extra sites must not displace observations already available to old bots.
        // Resolve requests against exactly the indexes delivered, including after fallback.
        if (buffer.WrittenCount > BotProtocol.ObservationBytes && view.Placeable is { } sites)
        {
            cuts++;
            var ready = sites.Where(row => view.Production.Any(q => q.State == "ready" && q.Type == row.Type)).ToArray();
            return EncodeObservation(view with { TerrainStatus = view.TerrainStatus | 4, Placeable = ready.Length > 0 && ready.Length < sites.Length ? ready : null },
                null, ref capacity, out delivered, ref cuts);
        }
        if (buffer.WrittenCount > BotProtocol.ObservationBytes && view.Terrain.Any(t => t.Passable.HasValue))
        {
            cuts++;
            // Drop optional data first. Preserve the sampled cells and action anchors.
            bool zones = view.Terrain.Any(t => t.Zones is not null);
            var terrainFallback = view.Terrain.Select(t => zones ? t with { Zones = null } :
                new TerrainCell(t.X, t.Y, t.Kind, t.Gems, t.Object, t.Overlay)).ToArray();
            return EncodeObservation(view with { Terrain = terrainFallback, TerrainStatus = view.TerrainStatus | (zones ? 8 : 16) }, null, ref capacity, out delivered, ref cuts);
        }
        if (buffer.WrittenCount > BotProtocol.ObservationBytes && view.Obstacles is not null)
        {
            cuts++;
            return EncodeObservation(view with { Obstacles = null, TerrainStatus = view.TerrainStatus | 2 },
                null, ref capacity, out delivered, ref cuts);
        }
        if (buffer.WrittenCount > BotProtocol.ObservationBytes && view.IdentityEvents is { } events)
        {
            cuts++;
            if (events.Length > 1 || view.ProductionJobs is not null || view.Buildings.Any(b => b.Passengers is not null))
                return EncodeObservation(view with {
                    IdentityEvents = [new("gap", events[0].Frame)], ProductionJobs = null,
                    Buildings = view.Buildings.Select(b => b with { Passengers = null }).ToArray()
                }, null, ref capacity, out delivered, ref cuts);
            // A missing negotiated field also signals a gap, even at the exact byte limit.
            return EncodeObservation(view with { IdentityEvents = null }, null, ref capacity, out delivered, ref cuts);
        }
        buffer.GetSpan(1)[0] = (byte)'\n';
        buffer.Advance(1);
        capacity = Math.Min(buffer.WrittenCount + 256, BotProtocol.ObservationBytes);
        return buffer.WrittenMemory;
    }

    internal Task<string[]> RerunAsync(string observation, BotView view, TimingSettings timing, CancellationToken ct,
        string? format = null)
    {
        var bytes = format is null ? BotProtocol.Utf8.GetBytes(observation + "\n")
            : EncodeObservation(view, format, ref _lastObservationBytes);
        return MeasureAsync((wall, token) => DecideWireAsync(view, bytes, wall, token,
            null, accountTimeout: true, compareReply: true), timing, ct, null);
    }

    internal static ReadOnlyMemory<byte> FrameObservation(ReadOnlyMemory<byte> line, bool chunks)
    {
        // MatchInfo always selects JSON. Split its containing observation as
        // bytes, so UTF-8 need only be decoded after all parts are verified.
        const int size = BotProtocol.ObservationPartBytes;
        if (line.Length > BotProtocol.ObservationBytes + 1)
            throw new InvalidDataException($"Arena observation exceeds {BotProtocol.ObservationBytes} bytes");
        if (!chunks || line.Length <= size + 1) return line;
        if (line.Span[^1] != (byte)'\n' || line.Span[0] != (byte)'{')
            throw new InvalidDataException("Expected a JSON observation");
        var body = line.Span[..^1];
        int count = (body.Length + size - 1) / size;
        string digest = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(body)).ToLowerInvariant();
        var buffer = new ArrayBufferWriter<byte>(body.Length + 96 + 12 * count);
        buffer.Write(Encoding.ASCII.GetBytes(FormattableString.Invariant($"{BotProtocol.ObservationPrefix}{body.Length} {count} {digest}\n")));
        for (int index = 0; index < count; index++)
        {
            buffer.Write(Encoding.ASCII.GetBytes(FormattableString.Invariant($"{BotProtocol.PartPrefix}{index} ")));
            int offset = index * size;
            buffer.Write(body.Slice(offset, Math.Min(size, body.Length - offset)));
            buffer.Write("\n"u8);
        }
        return buffer.WrittenMemory;
    }

    private async Task<string[]> DecideWireAsync(BotView view, ReadOnlyMemory<byte> line, int timeoutMs, CancellationToken ct, TraceStep? trace,
        bool accountTimeout, bool compareReply = false)
    {
        // Trace and rerun retain the original JSON. One exchange, deadline
        // and CPU charge cover every part, including first-step initialization.
        var wire = FrameObservation(line, _chunkObservations && view.MatchInfo is not null);
        ObservationWireBytes += wire.Length;
        if (trace is not null)
        {
            if (wire.Length != line.Length)
                trace.ObservationParts = (line.Length - 2) / BotProtocol.ObservationPartBytes + 1;
            trace.Observation = line;
        }
        var msg = await ExchangeAsync(wire, TimeSpan.FromMilliseconds(timeoutMs), ct, trace: trace, accountTimeout: accountTimeout);
        var selected = msg.ResolveOrders(view, out var results);
        Results = results;
        if (WantsIdentity) _jobs.Remember(view, selected, results);
        if (trace is not null)
        {
            trace.Chosen = selected;
            trace.Validation = results.ToArray();
        }
        // Compare the bot's original output, including any refused entries.
        return compareReply ? TraceCommand.DecisionIds(
            msg.ActionIds.ValueKind == JsonValueKind.Undefined ? msg.ActionId : msg.ActionIds) : selected;
    }

    private readonly JobOrigins _jobs = new();

    internal OrderResult[] Results { get; private set; } = [];

    internal void Receipt(string? bits, string? events = null)
    {
        ApplyReceipt(Results, bits, events);
        if (events is not null) Profile?.Receiver(bits!, events);
    }

    internal static void ApplyReceipt(OrderResult[] results, string? bits, string? events)
    {
        if (events is not null && events.Length != bits?.Length)
            throw new InvalidDataException("Unexpected receiver event count");
        var submitted = results.Where(r => r.Status == "submitted").ToArray();
        if (submitted.Length == 0 || bits is not null && submitted.Length != bits.Length)
            throw new InvalidDataException("Unexpected order receipt size");
        for (int i = 0; i < submitted.Length; ++i)
        {
            var row = submitted[i];
            char code = events?[i] ?? '-';
            if (code != '-' && bits?[i] != '1')
                throw new InvalidDataException("Unadmitted command has receiver event");
            string? refusal = code is '-' or 'C' ? null : BotProtocol.ReceiverRefusal(code);
            if (code != '-')
                row = row with { Event = code == 'C' ? "Commanded" : "OrderRefused", EventReason = refusal };
            if (bits?[i] == 's') continue;
            results[row.Index] = bits?[i] == '1' ? row with { Status = "admitted" } :
                row with { Status = "refused", Reason = bits?[i] == '0' ? "not_admitted" : "engine_validation" };
        }
    }

    public async Task<string[]> DecideAsync(BotView view, TimingSettings timing, TimeSpan? deadline, CancellationToken ct,
        Func<TraceStep?>? onDispatch = null)
    {
        if (_pending is { } late)
        {
            if (!late.IsCompleted) return [];
            await DrainAsync(ct);
        }
        if (_unavailable) return [];
        TraceStep? trace = onDispatch?.Invoke();
        var clock = Stopwatch.StartNew();
        var decision = MeasureAsync((wall, token) => DecideOrdersAsync(view, wall, token, trace, accountTimeout: true),
            timing, ct, trace, realtime: deadline is not null);
        _pending = decision;
        if (deadline is { } limit)
        {
            TimeSpan remaining = limit - clock.Elapsed;
            if (remaining <= TimeSpan.Zero) return Missed();
            try { await decision.WaitAsync(remaining, ct); }
            catch (TimeoutException) { return Missed(); }
            catch (BotFault) when (clock.Elapsed >= limit) { return Missed(); }
            if (clock.Elapsed >= limit) return Missed();
        }
        _pending = null;
        return await decision;

        string[] Missed()
        {
            _late = true;
            if (trace is not null) trace.Late = true;
            return [];
        }
    }

    public async Task DrainAsync(CancellationToken ct)
    {
        if (_pending is not { } pending) return;
        _pending = null;
        try { await pending.WaitAsync(ct); }
        catch (BotFault) when (_late) { _unavailable = true; }
        finally
        {
            if (_late) Results = Results.Select(r => r.Status == "submitted"
                ? r with { Status = "refused", Reason = "late" } : r).ToArray();
            _late = false;
        }
    }

    private async Task<string[]> MeasureAsync(Func<int, CancellationToken, Task<string[]>> decide,
        TimingSettings timing, CancellationToken ct, TraceStep? trace, bool realtime = false)
    {
        if (!timing.NoCpuLimit)
            _budget ??= CpuBudget.From(timing);
        var clock = Stopwatch.StartNew();
        int softWallMs = _firstDecision ? timing.FirstWallMs : timing.BotWallMs;
        _firstDecision = false;
        TimeSpan? before = null;
        ulong? cycles = trace is null ? null : TryCpuCycles();
        try
        {
            if (_budget is not null) before = _lastProcessCpu ?? CpuTime();
            else if (trace is not null) before = TryCpuTime();
            return await MeasuredDecisionAsync(decide, timing.HardWallMs, softWallMs, ct, before, trace, clock, realtime);
        }
        catch (BotFault fault)
        {
            if (trace is not null) trace.Fault = fault.Category;
            throw;
        }
        finally
        {
            if (trace is not null)
            {
                trace.WallMs = clock.Elapsed.TotalMilliseconds;
                if (trace.CpuMs is null && before is { } start && TryCpuTime() is { } end)
                    trace.CpuMs = (end - start).TotalMilliseconds;
                if (cycles is { } first && TryCpuCycles() is { } last && last >= first) trace.CpuCycles = last - first;
                trace.Completed = true;
            }
        }
    }

    private async Task<string[]> MeasuredDecisionAsync(Func<int, CancellationToken, Task<string[]>> decide,
        int hardWallMs, int softWallMs, CancellationToken ct, TimeSpan? start, TraceStep? trace, Stopwatch clock, bool realtime)
    {
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
        Task<string[]> reply = decide(hardWallMs, stop.Token);
        try
        {
            while (_budget is { } budget && !reply.IsCompleted)
            {
                await Task.WhenAny(reply, Task.Delay(5, ct));
                ct.ThrowIfCancellationRequested();
                if (reply.IsCompleted) break;
                if (TryCpuTime() is not { } now) break; // the worker may be exiting with a protocol error
                TimeSpan elapsed = now - start!.Value;
                if (trace is not null) trace.CpuMs = elapsed.TotalMilliseconds;
                if (budget.Exceeded(elapsed))
                {
                    Profile?.RecordCpu(Seat, elapsed);
                    throw BotFault.CpuLimit();
                }
            }
            string[] actions;
            BotFault? replyFault = null;
            try { actions = await reply; }
            catch (BotFault fault) { actions = []; replyFault = fault; }
            var wall = clock.Elapsed;
            bool hardTimeout = replyFault?.HostWall == true || wall.TotalMilliseconds >= hardWallMs;

            TimeSpan? used = start is { } before && TryCpuTime() is { } after ? after - before : null;
            if (used is { } measured) Profile?.RecordCpu(Seat, measured);
            if (trace is not null) trace.CpuMs = used?.TotalMilliseconds;
            if (hardTimeout) Stop(_worker);
            // Even an immediate error can follow substantial work between requests.
            // Give measured CPU the same priority as in the polling loop.
            var verdict = DecisionLimits.Classify(_budget, used, wall, softWallMs, hardTimeout);
            if (verdict == DecisionBudget.CpuLimit) throw BotFault.CpuLimit(replyFault);
            if (replyFault is { HostWall: false }) throw replyFault;
            switch (verdict)
            {
                case DecisionBudget.HardPlatformStall:
                    if (realtime) throw BotFault.Create("timeout");
                    RecordStall(hard: true);
                    throw BotFault.Create("platform_stall");
                case DecisionBudget.PlatformStall when !realtime:
                    RecordStall(hard: false);
                    break;
            }
            if (_budget is { } active)
            {
                _budget = active.Charge(used ?? throw BotFault.Create("crashed"));
                // Native code can keep working between requests. Charge that time at
                // the next decision instead of taking a fresh baseline after it ran.
                _lastProcessCpu = start!.Value + used.Value;
            }
            return actions;
        }
        finally
        {
            if (!reply.IsCompleted)
            {
                stop.Cancel();
                Stop(_worker);
            }
            try { await reply; }
            catch (Exception e) when (e is BotFault or OperationCanceledException) { }
        }

        void RecordStall(bool hard)
        {
            PlatformStalls++;
            HardPlatformStall = hard;
            if (trace is not null) trace.TimingEvent = hard ? "hard_platform_stall" : "platform_stall";
        }
    }

    private TimeSpan CpuTime()
    {
        if (OperatingSystem.IsLinux() && _limit is LinuxCppSandbox linuxSandbox &&
            linuxSandbox.TryCpuTime() is { } cgroupCpu)
            return cgroupCpu;
        try { _worker.Refresh(); return _worker.TotalProcessorTime; }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            throw BotFault.Create("crashed");
        }
    }

    private TimeSpan? TryCpuTime()
    {
        try { return CpuTime(); }
        catch (BotFault) { return null; }
    }

    private ulong? TryCpuCycles() => OperatingSystem.IsWindows() &&
        WindowsRuntime.TryProcessCycles(_worker, out ulong value) ? value : null;

    private async Task<BotReply> ExchangeAsync(ReadOnlyMemory<byte> line, TimeSpan duration, CancellationToken ct,
        TraceStep? trace = null, bool accountTimeout = false, int maxReplyBytes = BotProtocol.ReplyBytesV2)
    {
        if (duration <= TimeSpan.Zero) throw BotFault.Create("timeout");
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(duration);
        Task<string?> io = TransferAsync(deadline.Token);
        try
        {
            string? response = await io.WaitAsync(deadline.Token);
            if (response is null) throw BotFault.Create("crashed");
            var reply = JsonSerializer.Deserialize<BotReply>(response, ReplyJson)
                         ?? throw BotFault.Create("protocol_error");
            if (!reply.ValidLog())
                throw BotFault.Create("protocol_error");
            if (trace is not null)
            {
                var action = reply.ActionIds.ValueKind != JsonValueKind.Undefined ? reply.ActionIds : reply.ActionId;
                if (action.ValueKind is JsonValueKind.String or JsonValueKind.Array) trace.Reply = action;
                if (reply.Log.ValueKind == JsonValueKind.Array) trace.Log = reply.Log.EnumerateArray().Select(l => l.GetString()!).ToArray();
            }
            if (reply.Type == "error")
            {
                if (!reply.ValidError())
                    throw BotFault.Create("protocol_error");
                string category = reply.Category ?? BotProtocol.DefaultError;
                throw BotFault.Reported(category, reply.Message, _launch.WorkerErrors);
            }
            return reply;
        }
        catch (OperationCanceledException)
        {
            // Redirected Windows pipes can have a synchronous OS read/write behind ReadAsync.
            // Do not rely on cancellation of that operation to enforce the host deadline.
            _ = io.ContinueWith(t => _ = t.Exception, TaskContinuationOptions.OnlyOnFaulted |
                TaskContinuationOptions.ExecuteSynchronously);
            if (!accountTimeout) Stop(_worker);
            ct.ThrowIfCancellationRequested();
            throw WallTimeout();
        }
        catch (IOException)
        {
            ct.ThrowIfCancellationRequested();
            throw deadline.IsCancellationRequested ? WallTimeout()
                : BotFault.Create("crashed");
        }

        catch (Exception e) when (e is JsonException or DecoderFallbackException or InvalidDataException)
        {
            throw BotFault.Create("protocol_error");
        }

        BotFault WallTimeout() => BotFault.Create("timeout", hostWall: accountTimeout);

        async Task<string?> TransferAsync(CancellationToken token)
        {
            await _input.WriteAsync(line, token);
            await _input.FlushAsync(token);
            return await _output.LineAsync(maxReplyBytes, token);
        }
    }

    private static readonly JsonSerializerOptions ReplyJson = new(Program.Json)
    {
        NumberHandling = JsonNumberHandling.Strict,
    };

    private static async Task DiscardStderrAsync(Stream stream)
    {
        try { await stream.CopyToAsync(Stream.Null); }
        catch (Exception e) when (e is IOException or ObjectDisposedException) { }
    }

    private static void Stop(Process worker)
    {
        try
        {
            if (!worker.HasExited)
                worker.Kill(entireProcessTree: true);
            worker.WaitForExit(2000);
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
    }

    public void Dispose()
    {
        if (_pending is { } pending)
            _ = pending.ContinueWith(t => _ = t.Exception, TaskContinuationOptions.OnlyOnFaulted |
                TaskContinuationOptions.ExecuteSynchronously);
        if (_launch.Isolated)
        {
            _limit!.Dispose(); // the sandbox launcher owns both the process and all three pipes
            return;
        }
        _limit?.Dispose();
        Stop(_worker);
        _input.Dispose();
        _outputStream.Dispose();
        _errorStream.Dispose();
        _worker.Dispose();
    }
}
