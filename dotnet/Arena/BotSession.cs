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

    private BotFault(string category, string message, bool hostWall) : base(message) =>
        (Category, HostWall) = (category, hostWall);

    public static BotFault Create(BotSpec spec, string category, string message, bool hostWall = false) =>
        new(category, spec.Redact ? category : message, hostWall);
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
    private readonly BotPipe _output;
    private readonly BotSpec _spec;
    private readonly IDisposable? _limit;
    private readonly bool _diagnostics;
    private Task<string[]>? _pending;
    private int _version = 1;
    private CpuBudget? _budget;
    private bool _firstDecision = true;
    private bool _late, _unavailable;
    private int _lastObservationBytes = 4096;

    public int ProtocolVersion => _version;
    internal double StartupMs { get; private set; }
    internal string WorkerKind { get; private set; } = "external";
    internal int PlatformStalls { get; private set; }
    internal bool HardPlatformStall { get; private set; }

    internal static string ParseWorker(Options opts)
    {
        string worker = opts.Optional("lua-worker") ?? "auto";
        return worker is "auto" or "aot" or "jit" ? worker :
            throw new ArgumentException("--lua-worker must be auto, aot or jit");
    }

    internal static string? AotWorkerPath()
    {
        string executable = OperatingSystem.IsWindows() ? "LuaBotWorker.exe" : "LuaBotWorker";
        return new[]
        {
            Path.Combine(AppContext.BaseDirectory, executable),
            Path.Combine(RunOptions.ProjectRoot(), "runtime", "lua-workers",
                System.Runtime.InteropServices.RuntimeInformation.RuntimeIdentifier, executable),
        }.FirstOrDefault(File.Exists);
    }

    private BotSession(Process worker, IDisposable? limit, BotSpec spec, bool diagnostics)
    {
        _worker = worker;
        _limit = limit;
        _spec = spec;
        _diagnostics = diagnostics;
        _input = worker.StandardInput.BaseStream;
        _outputStream = worker.StandardOutput.BaseStream;
        _output = new(_outputStream);
    }

    public static async Task<BotSession> StartAsync(string script, int memoryMb, CancellationToken ct) =>
        await StartAsync(await PreparedBot.LoadAsync(new("lua", script), ct), memoryMb, ct);

    public static async Task<BotSession> StartAsync(PreparedBot bot, int memoryMb, CancellationToken ct,
        bool diagnostics = false, string worker = "auto")
    {
        if (bot.LoadFault is { } fault) throw fault;
        var spec = bot.Spec;
        diagnostics &= !spec.Redact;
        var startup = Stopwatch.StartNew();
        string? aot = spec.External || worker == "jit" ? null : AotWorkerPath();
        if (!spec.External && worker == "aot" && aot is null)
            throw new InvalidOperationException("LuaBotWorker is missing. Publish the Native AOT worker or select --lua-worker jit.");
        string path = spec.External ? spec.Path : aot ?? Environment.ProcessPath ??
            throw new InvalidOperationException("Cannot resolve the Arena host");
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
        if (spec.External)
        {
            foreach (string arg in spec.Args ?? []) info.ArgumentList.Add(arg);
        }
        else if (aot is null)
        {
            if (Path.GetFileNameWithoutExtension(path).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
                info.ArgumentList.Add(typeof(Program).Assembly.Location);
            info.ArgumentList.Add("--worker");
            info.Environment["DOTNET_ReadyToRun"] = "1";
            // Avoid asynchronous recompilation competing for the bot's own CPU budget.
            info.Environment["DOTNET_TieredCompilation"] = "0";
            info.Environment["DOTNET_TieredPGO"] = "0";
        }
        info.Environment["DOTNET_GCHeapHardLimit"] = ((long)memoryMb * 1024 * 1024 / 2).ToString("x");
        if (!spec.External)
        {
            info.Environment["DOTNET_gcServer"] = "0";
            info.Environment["DOTNET_gcConcurrent"] = "1";
        }
        Process? process = null;
        IDisposable? limit = null;
        BotSession? session = null;
        try
        {
            process = Process.Start(info) ?? throw new InvalidOperationException("Worker did not start");
            // Drain bytes, not lines: never buffer arbitrary bot diagnostics or persist them.
            _ = DiscardStderrAsync(process.StandardError.BaseStream);
            if (OperatingSystem.IsWindows())
                limit = WindowsRuntime.LimitWorker(process, (long)memoryMb * 1024 * 1024);
            session = new(process, limit, spec, diagnostics);
            session.WorkerKind = spec.External ? "external" : aot is null ? "jit" : "aot";
            string mode = spec.Hidden ? "hidden" : diagnostics ? "lua-trace" : "lua";
            byte[] boot = spec.External ? "BOOT\n"u8.ToArray() :
                BotProtocol.Utf8.GetBytes(FormattableString.Invariant($"BOOT\nPAYLOAD {mode} {bot.Bytes!.Length}\n"));
            var msg = await session.ExchangeAsync(boot, PreparedBot.StartupLimit - bot.LoadTime - startup.Elapsed, ct, bot.Bytes);
            if (msg.Type != "ready" || msg.ProtocolVersion is not (1 or BotProtocol.Version) || msg.Tick is not null || msg.ActionId.ValueKind != JsonValueKind.Undefined ||
                msg.ActionIds.ValueKind != JsonValueKind.Undefined || msg.Category is not null || msg.Message is not null || msg.HasDiagnostics ||
                msg.Name is not null && !BotMetadata.ValidName(msg.Name) || !BotMetadata.ValidVersion(msg.Version))
                throw session.Fault("protocol_error", "Malformed or incompatible bot startup reply");
            session._version = msg.ProtocolVersion.Value;
            session.StartupMs = startup.Elapsed.TotalMilliseconds;
            if (spec.External)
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
            }
            if (e is IOException or UnauthorizedAccessException or InvalidOperationException or System.ComponentModel.Win32Exception)
                throw BotFault.Create(spec, "crashed", e.Message);
            throw;
        }
    }

    public async Task<string> DecideAsync(BotView view, int timeoutMs, CancellationToken ct) =>
        (await DecideOrdersAsync(view, timeoutMs, ct)).SingleOrDefault() ?? "wait";

    public Task<string[]> DecideOrdersAsync(BotView view, int timeoutMs, CancellationToken ct, TraceStep? trace = null,
        bool accountTimeout = false)
    {
        if (!_diagnostics) trace = null;
        if (_version == 1) view = view with { MaxOrdersPerStep = 1 };
        long started = Stopwatch.GetTimestamp();
        var buffer = new ArrayBufferWriter<byte>(_lastObservationBytes);
        using (var writer = new Utf8JsonWriter(buffer, new() { Encoder = ObservationJson.Encoder }))
            JsonSerializer.Serialize(writer, view, ObservationJson);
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
        if (line.Length > BotProtocol.ObservationBytes + 1) throw Fault("protocol_error", "Observation exceeds 1 MiB");
        if (trace is not null) trace.Observation = line;
        var msg = await ExchangeAsync(line, TimeSpan.FromMilliseconds(timeoutMs), ct, trace: trace, accountTimeout: accountTimeout);
        bool array = msg.ActionIds.ValueKind != JsonValueKind.Undefined;
        if (msg.Type != "act" || msg.ProtocolVersion is not null || array &&
            (_version == 1 || msg.ActionId.ValueKind != JsonValueKind.Undefined || msg.ActionIds.ValueKind != JsonValueKind.Array) ||
            msg.Category is not null || msg.Message is not null || msg.Version is not null || msg.Name is not null)
            throw Fault("protocol_error", "Malformed action reply or unsupported actionIds");
        if (msg.Tick != view.Tick || array && msg.ActionIds.GetArrayLength() > view.MaxOrdersPerStep)
            throw Fault("invalid_action", "Stale tick or exceeded maxOrdersPerStep");
        var ids = array ? msg.ActionIds.EnumerateArray().Select(e => e.ValueKind == JsonValueKind.String ? e.GetString() : null).ToArray() :
            [msg.ActionId.ValueKind == JsonValueKind.String ? msg.ActionId.GetString() : null];
        var keys = new HashSet<string>(StringComparer.Ordinal);
        foreach (string? id in ids)
        {
            var action = id is null ? null : view.Actions.FirstOrDefault(a => a.Id == id) ??
                (_version == 2 ? NativeView.ResolveRequest(view, id) : null);
            if (action is null || action.Kind == "wait" && array)
                throw Fault("invalid_action", "Unoffered or malformed action");
            string key = action.Kind switch
            {
                "sell_wall" => $"wall:{action.X}:{action.Y}",
                "detonate" => $"object:{action.Target}",
                "superweapon" => "superweapon",
                "produce" or "hold" or "resume" or "cancel" or "place" => $"production:{action.Category}",
                _ => $"object:{action.Unit}",
            };
            if (!keys.Add(key)) throw Fault("invalid_action", "Duplicate actor or queue in decision");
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
        TraceStep? trace = _diagnostics ? beginTrace?.Invoke() : null;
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
            if (_budget is not null) before = CpuTime();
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
                if (budget.Exceeded(elapsed)) throw CpuFault(elapsed);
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
                    throw CpuFault(used!.Value);
                case DecisionBudget.HardPlatformStall:
                    if (realtime) throw Fault("timeout", "Worker stopped at the hard wall limit");
                    RecordStall(hard: true);
                    throw Fault("platform_stall", "Worker stopped at the hard wall limit");
                case DecisionBudget.PlatformStall when !realtime:
                    RecordStall(hard: false);
                    break;
            }
            if (_budget is { } active)
                _budget = active.Charge(used ?? throw Fault("crashed", "Bot CPU accounting unavailable"));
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

        BotFault CpuFault(TimeSpan elapsed) => Fault("cpu_limit", FormattableString.Invariant(
            $"Bot exceeded its CPU budget ({elapsed.TotalMilliseconds:F1} ms used, {_budget!.Value.PerStep.TotalMilliseconds:F1} ms per decision") +
            (_budget.Value.Remaining is null ? ")" : ", CPU bank exhausted)"));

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
            throw Fault("crashed", "Bot CPU time could not be read (worker exited or accounting unavailable)");
        }
    }

    private TimeSpan? TryCpuTime()
    {
        try { return CpuTime(); }
        catch (BotFault) { return null; }
    }

    private ulong? TryCpuCycles() => OperatingSystem.IsWindows() &&
        WindowsRuntime.TryProcessCycles(_worker, out ulong value) ? value : null;

    private async Task<Reply> ExchangeAsync(ReadOnlyMemory<byte> line, TimeSpan duration, CancellationToken ct, byte[]? payload = null,
        TraceStep? trace = null, bool accountTimeout = false)
    {
        if (duration <= TimeSpan.Zero) throw Fault("timeout", "Bot exceeded its time budget");
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(duration);
        long sent = Stopwatch.GetTimestamp();
        Task<string?> io = TransferAsync(deadline.Token);
        try
        {
            string? response = await io.WaitAsync(deadline.Token);
            long received = Stopwatch.GetTimestamp();
            if (response is null) throw Fault("crashed", "Bot exited without a reply");
            var reply = JsonSerializer.Deserialize<Reply>(response, ReplyJson)
                         ?? throw Fault("protocol_error", "Missing bot response");
            if (reply.HasDiagnostics && (_version != 2 || reply.Type != "act" && !(_diagnostics && reply.Type == "error") ||
                !_diagnostics && (reply.LogTruncated is not null || reply.Instructions is not null || reply.Performance is not null) ||
                reply.Log.ValueKind != JsonValueKind.Undefined && (reply.Log.ValueKind != JsonValueKind.Array ||
                    reply.Log.EnumerateArray().Any(l => l.ValueKind != JsonValueKind.String))))
                throw Fault("protocol_error", "Unexpected decision diagnostics");
            if (trace is not null)
            {
                var action = reply.ActionIds.ValueKind != JsonValueKind.Undefined ? reply.ActionIds : reply.ActionId;
                if (action.ValueKind is JsonValueKind.String or JsonValueKind.Array) trace.Reply = action;
                if (reply.Log.ValueKind == JsonValueKind.Array) trace.Log = reply.Log.EnumerateArray().Select(l => l.GetString()!).ToArray();
                trace.LogTruncated = reply.LogTruncated == true;
                trace.Instructions = reply.Instructions;
                if (reply.Performance is { } perf && sent <= perf.Received && perf.Received <= perf.ReplyStarted &&
                    perf.ReplyStarted <= received)
                {
                    trace.Performance = perf;
                    trace.TransferMs = Stopwatch.GetElapsedTime(sent, perf.Received).TotalMilliseconds;
                    trace.ReplyMs = Stopwatch.GetElapsedTime(perf.ReplyStarted, received).TotalMilliseconds;
                }
            }
            if (reply.Type == "error")
            {
                if (reply.Tick is not null || reply.ActionId.ValueKind != JsonValueKind.Undefined || reply.ActionIds.ValueKind != JsonValueKind.Undefined ||
                    reply.ProtocolVersion is not null || reply.Name is not null || reply.Version is not null ||
                    reply.Category is not null && !BotProtocol.IsCategory(reply.Category))
                    throw Fault("protocol_error", "Malformed error reply");
                string category = reply.Category ?? "runtime_error";
                throw Fault(category, _spec.Redact ? category : SafeMessage(reply.Message));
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
                : Fault("crashed", "Bot closed its pipe");
        }

        catch (Exception e) when (e is JsonException or DecoderFallbackException or InvalidDataException)
        {
            throw Fault("protocol_error", "Malformed or oversized bot response");
        }

        BotFault WallTimeout() => BotFault.Create(_spec, "timeout", "Bot exceeded its time budget", hostWall: accountTimeout);

        async Task<string?> TransferAsync(CancellationToken token)
        {
            await _input.WriteAsync(line, token);
            if (payload is not null) await _input.WriteAsync(payload.AsMemory(), token);
            await _input.FlushAsync(token);
            return await _output.LineAsync(_version == 1 ? BotProtocol.ReplyBytes :
                _diagnostics ? BotProtocol.TracedLuaReplyBytes : BotProtocol.ReplyBytesV2, token);
        }
    }

    private static string SafeMessage(string? value) => string.IsNullOrWhiteSpace(value)
        ? "Lua strategy returned an error"
        : new string(value.Where(c => !char.IsControl(c)).Take(200).ToArray());

    private BotFault Fault(string category, string message) => BotFault.Create(_spec, category, message);

    private static readonly JsonSerializerOptions ReplyJson = new(Program.Json)
    {
        NumberHandling = JsonNumberHandling.Strict,
    };

    private sealed record Reply(string? Type, int? Tick, JsonElement ActionId, string? Message, string? Category,
        int? ProtocolVersion, JsonElement ActionIds, string? Name, string? Version, JsonElement Log,
        bool? LogTruncated, long? Instructions, WorkerPerformance? Performance)
    {
        public bool HasDiagnostics => Log.ValueKind != JsonValueKind.Undefined || LogTruncated is not null ||
            Instructions is not null || Performance is not null;
    }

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
        _limit?.Dispose();
        Stop(_worker);
        _input.Dispose();
        _outputStream.Dispose();
        _worker.StandardError.BaseStream.Dispose();
        _worker.Dispose();
    }
}
