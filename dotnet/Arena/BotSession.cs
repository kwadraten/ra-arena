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

    // Only a category, never worker-supplied text or a local path, may enter a round result.
    private BotFault(string category, bool hostWall) : base(category) => (Category, HostWall) = (category, hostWall);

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
    private TimeSpan? _lastCppCpu;
    private readonly BotSpec _spec;
    private readonly IDisposable? _limit;
    private Task<string[]>? _pending;
    private CpuBudget? _budget;
    private bool _firstDecision = true;
    private bool _late, _unavailable;
    private int _lastObservationBytes = 4096;
    private bool _binaryGrid;
    private bool _binaryView;
    private bool _binaryVeterancy;
    private bool _binaryMapKnowledge;
    private bool _binarySuperweaponTimers;

    public int ProtocolVersion => BotProtocol.Version;
    internal long ObservationWireBytes { get; private set; }
    internal double StartupMs { get; private set; }
    internal string WorkerKind { get; private set; } = "external";
    internal int PlatformStalls { get; private set; }
    internal bool HardPlatformStall { get; private set; }

    private BotSession(Process worker, IDisposable? limit, BotSpec spec,
        Stream input, Stream output, Stream error)
    {
        _worker = worker;
        _limit = limit;
        _spec = spec;
        _input = input;
        _outputStream = output;
        _errorStream = error;
        _output = new(_outputStream);
    }

    public static async Task<BotSession> StartAsync(PreparedBot bot, int memoryMb, CancellationToken ct)
    {
        if (bot.LoadFault is { } fault) throw fault;
        var spec = bot.Spec;
        var startup = Stopwatch.StartNew();
        string path = spec.Cpp ? bot.CppArtifact!.Executable : spec.Path;
        if (spec.Cpp && !OperatingSystem.IsWindows() && (!OperatingSystem.IsLinux() || !spec.AllowUnsandboxedCpp))
            throw new InvalidOperationException("This platform has no ranked C++ runner");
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
        if (!spec.Cpp)
        {
            foreach (string arg in spec.Args ?? []) info.ArgumentList.Add(arg);
            info.Environment["DOTNET_GCHeapHardLimit"] = ((long)memoryMb * 1024 * 1024 / 2).ToString("x");
        }
        Process? process = null;
        IDisposable? limit = null;
        BotSession? session = null;
        try
        {
            if (spec.Cpp && OperatingSystem.IsWindows())
            {
                var sandbox = WindowsCppSandbox.Start(path, memoryMb, bot.CppArtifact!.Build.BinarySha256);
                limit = sandbox;
                process = sandbox.Process;
                session = new(process, limit, spec, sandbox.Input, sandbox.Output, sandbox.Error)
                    { WorkerKind = "cpp-appcontainer" };
            }
            else
            {
                process = Process.Start(info) ?? throw new InvalidOperationException("Worker did not start");
                if (OperatingSystem.IsWindows())
                    limit = WindowsRuntime.LimitWorker(process, (long)memoryMb * 1024 * 1024);
                session = new(process, limit, spec, process.StandardInput.BaseStream,
                    process.StandardOutput.BaseStream, process.StandardError.BaseStream)
                    { WorkerKind = spec.Cpp ? "cpp-unsandboxed" : "external" };
            }
            // Drain bytes, not lines: never buffer arbitrary bot diagnostics or persist them.
            _ = DiscardStderrAsync(session._errorStream);
            var msg = await session.ExchangeAsync("BOOT\n"u8.ToArray(),
                PreparedBot.StartupLimit - bot.LoadTime - startup.Elapsed, ct, maxReplyBytes: BotProtocol.ReadyBytes);
            if (msg.Type != "ready" || msg.ProtocolVersion != BotProtocol.Version || msg.Tick is not null ||
                msg.ActionId.ValueKind != JsonValueKind.Undefined || msg.ActionIds.ValueKind != JsonValueKind.Undefined ||
                msg.Category is not null || msg.Message is not null || msg.Log.ValueKind != JsonValueKind.Undefined ||
                msg.Name is not null && !BotMetadata.ValidName(msg.Name) || !BotMetadata.ValidVersion(msg.Version) ||
                msg.ObservationFormat is not null && (!spec.Cpp || msg.ObservationFormat is not ("grid-v1" or "view-v1" or "view-v2" or "view-v3" or "view-v4")))
                throw BotFault.Create("protocol_error");
            if (Environment.GetEnvironmentVariable("RA_ARENA_NO_BINARY_GRID") != "1")
            {
                session._binaryGrid = msg.ObservationFormat == "grid-v1";
                session._binaryView = msg.ObservationFormat is "view-v1" or "view-v2" or "view-v3" or "view-v4";
                session._binaryVeterancy = msg.ObservationFormat == "view-v2";
                session._binaryMapKnowledge = msg.ObservationFormat is "view-v3" or "view-v4";
                session._binarySuperweaponTimers = msg.ObservationFormat == "view-v4";
            }
            session.StartupMs = startup.Elapsed.TotalMilliseconds;
            if (spec.Cpp)
                session._lastCppCpu = session.CpuTime();
            else
            {
                bot.DisplayName = msg.Name;
                bot.Version ??= msg.Version;
            }
            return session;
        }
        catch (Exception e)
        {
            if (session is not null)
                session.Dispose();
            else
            {
                limit?.Dispose();
                if (process is not null) { Stop(process); process.Dispose(); }
                if (spec.Cpp && OperatingSystem.IsWindows() && e is not OperationCanceledException)
                    throw new InvalidOperationException($"C++ AppContainer launch failed: {e.Message}", e);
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
        long started = Stopwatch.GetTimestamp();
        // Keep the trace's exact JSON observation and existing rerun tooling.
        byte[]? terrain = (_binaryGrid || _binaryView) && trace is null ? TerrainBitmap.TryEncode(view.Terrain) : null;
        bool hasSuperweaponTimers = view.SuperweaponTimers is { Length: > 0 };
        if (_binaryView && (!hasSuperweaponTimers || _binarySuperweaponTimers) && terrain is not null &&
            (view.ExploredTerrain is null || _binaryMapKnowledge))
        {
            var wire = BinaryBotView.Encode(view, terrain, _binaryVeterancy, _binaryMapKnowledge, _binarySuperweaponTimers);
            if (wire.Length <= BotProtocol.ObservationBytes + 1)
                return DecideWireAsync(view, wire, timeoutMs, ct, trace, accountTimeout);
            terrain = null;
        }
        if (!_binaryGrid) terrain = null;
        var buffer = new ArrayBufferWriter<byte>(_lastObservationBytes);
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
                _lastObservationBytes = buffer.WrittenCount + 256;
                return DecideWireAsync(view, wire.WrittenMemory, timeoutMs, ct, trace, accountTimeout);
            }
            buffer.Clear();
            using var writer = new Utf8JsonWriter(buffer, new() { Encoder = ObservationJson.Encoder });
            JsonSerializer.Serialize(writer, view, ObservationJson);
        }
        buffer.GetSpan(1)[0] = (byte)'\n';
        buffer.Advance(1);
        _lastObservationBytes = Math.Min(buffer.WrittenCount + 256, BotProtocol.ObservationBytes);
        if (trace is not null) trace.SerializeMs = Stopwatch.GetElapsedTime(started).TotalMilliseconds;
        return DecideWireAsync(view, buffer.WrittenMemory, timeoutMs, ct, trace, accountTimeout);
    }

    internal Task<string[]> RerunAsync(string observation, BotView view, TimingSettings timing, CancellationToken ct) =>
        MeasureAsync((wall, token) => DecideWireAsync(view, BotProtocol.Utf8.GetBytes(observation + "\n"), wall, token,
            null, accountTimeout: true), timing, ct, null);

    private async Task<string[]> DecideWireAsync(BotView view, ReadOnlyMemory<byte> line, int timeoutMs, CancellationToken ct, TraceStep? trace,
        bool accountTimeout)
    {
        if (line.Length > BotProtocol.ObservationBytes + 1) throw BotFault.Create("protocol_error");
        ObservationWireBytes += line.Length;
        if (trace is not null) trace.Observation = line;
        var msg = await ExchangeAsync(line, TimeSpan.FromMilliseconds(timeoutMs), ct, trace: trace, accountTimeout: accountTimeout);
        bool array = msg.ActionIds.ValueKind != JsonValueKind.Undefined;
        if (msg.Type != "act" || msg.ProtocolVersion is not null || msg.ObservationFormat is not null || array &&
            (msg.ActionId.ValueKind != JsonValueKind.Undefined || msg.ActionIds.ValueKind != JsonValueKind.Array) ||
            msg.Category is not null || msg.Message is not null || msg.Version is not null || msg.Name is not null)
            throw BotFault.Create("protocol_error");
        if (msg.Tick != view.Tick || array && msg.ActionIds.GetArrayLength() > view.MaxOrdersPerStep)
            throw BotFault.Create("invalid_action");
        var ids = array ? msg.ActionIds.EnumerateArray().Select(e => e.ValueKind == JsonValueKind.String ? e.GetString() : null).ToArray() :
            [msg.ActionId.ValueKind == JsonValueKind.String ? msg.ActionId.GetString() : null];
        var keys = new HashSet<string>(StringComparer.Ordinal);
        foreach (string? id in ids)
        {
            var action = id is null ? null : view.Actions.FirstOrDefault(a => a.Id == id) ??
                NativeView.ResolveRequest(view, id);
            if (action is null || action.Kind == "wait" && array)
                throw BotFault.Create("invalid_action");
            string key = action.Kind switch
            {
                "sell_wall" => $"wall:{action.X}:{action.Y}",
                "detonate" => $"object:{action.Target}",
                "superweapon" => "superweapon",
                "produce" or "hold" or "resume" or "cancel" or "place" => $"production:{action.Category}",
                _ => $"object:{action.Unit}",
            };
            if (!keys.Add(key)) throw BotFault.Create("invalid_action");
        }
        string[] selected = ids is ["wait"] ? [] : ids.Select(id => id!).ToArray();
        if (trace is not null) trace.Chosen = selected;
        return selected;
    }

    public async Task<string[]> DecideAsync(BotView view, TimingSettings timing, TimeSpan? deadline, CancellationToken ct,
        Func<TraceStep?>? beginTrace = null)
    {
        if (_pending is { } late)
        {
            if (!late.IsCompleted) return [];
            await DrainAsync(ct);
        }
        if (_unavailable) return [];
        TraceStep? trace = beginTrace?.Invoke();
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
        finally { _late = false; }
    }

    private async Task<string[]> MeasureAsync(Func<int, CancellationToken, Task<string[]>> decide,
        TimingSettings timing, CancellationToken ct, TraceStep? trace, bool realtime = false)
    {
        if (!timing.NoCpuLimit)
            _budget ??= new(TimeSpan.FromMilliseconds(timing.BotCpuMs),
                timing.BotCpuBankSeconds is { } seconds ? TimeSpan.FromSeconds(seconds) : null);
        var clock = Stopwatch.StartNew();
        int softWallMs = _firstDecision ? timing.FirstWallMs : timing.BotWallMs;
        _firstDecision = false;
        TimeSpan? before = null;
        ulong? cycles = trace is null ? null : TryCpuCycles();
        try
        {
            if (_budget is not null) before = _spec.Cpp ? _lastCppCpu ?? CpuTime() : CpuTime();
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
                if (budget.Exceeded(elapsed)) throw CpuFault();
            }
            string[] actions;
            bool hardTimeout = false;
            try { actions = await reply; }
            catch (BotFault fault) when (fault.HostWall) { actions = []; hardTimeout = true; }
            var wall = clock.Elapsed;
            hardTimeout |= wall.TotalMilliseconds >= hardWallMs;

            TimeSpan? used = start is { } before && TryCpuTime() is { } after ? after - before : null;
            if (trace is not null) trace.CpuMs = used?.TotalMilliseconds;
            if (hardTimeout) Stop(_worker);
            switch (DecisionLimits.Classify(_budget, used, wall, softWallMs, hardTimeout))
            {
                case DecisionBudget.CpuLimit:
                    throw CpuFault();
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
                if (_spec.Cpp) _lastCppCpu = start!.Value + used.Value;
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

        BotFault CpuFault() => BotFault.Create("cpu_limit");

        void RecordStall(bool hard)
        {
            PlatformStalls++;
            HardPlatformStall = hard;
            if (trace is not null) trace.TimingEvent = hard ? "hard_platform_stall" : "platform_stall";
        }
    }

    private TimeSpan CpuTime()
    {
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

    private async Task<Reply> ExchangeAsync(ReadOnlyMemory<byte> line, TimeSpan duration, CancellationToken ct,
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
            var reply = JsonSerializer.Deserialize<Reply>(response, ReplyJson)
                         ?? throw BotFault.Create("protocol_error");
            if (reply.Log.ValueKind != JsonValueKind.Undefined &&
                (reply.Type != "act" || reply.Log.ValueKind != JsonValueKind.Array ||
                 reply.Log.EnumerateArray().Any(l => l.ValueKind != JsonValueKind.String)))
                throw BotFault.Create("protocol_error");
            if (trace is not null)
            {
                var action = reply.ActionIds.ValueKind != JsonValueKind.Undefined ? reply.ActionIds : reply.ActionId;
                if (action.ValueKind is JsonValueKind.String or JsonValueKind.Array) trace.Reply = action;
                if (reply.Log.ValueKind == JsonValueKind.Array) trace.Log = reply.Log.EnumerateArray().Select(l => l.GetString()!).ToArray();
            }
            if (reply.Type == "error")
            {
                if (reply.Tick is not null || reply.ActionId.ValueKind != JsonValueKind.Undefined || reply.ActionIds.ValueKind != JsonValueKind.Undefined ||
                    reply.ProtocolVersion is not null || reply.Name is not null || reply.Version is not null ||
                    reply.ObservationFormat is not null ||
                    reply.Category is not null && !BotProtocol.IsCategory(reply.Category))
                    throw BotFault.Create("protocol_error");
                string category = reply.Category ?? "runtime_error";
                throw BotFault.Create(category);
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

    private sealed record Reply(string? Type, int? Tick, JsonElement ActionId, string? Message, string? Category,
        int? ProtocolVersion, JsonElement ActionIds, string? Name, string? Version, JsonElement Log,
        string? ObservationFormat);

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
        if (_spec.Cpp && OperatingSystem.IsWindows())
        {
            _limit!.Dispose(); // the AppContainer launcher owns both the process and all three pipes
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
