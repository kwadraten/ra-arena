using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed class BotFault : Exception
{
    public string Category { get; }

    private BotFault(string category, string message) : base(message) => Category = category;

    public static BotFault Create(BotSpec spec, string category, string message) =>
        new(category, spec.Redact ? category : message);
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
    private Task<string[]>? _pending;
    private int _version = 1;
    private CpuBudget? _budget;

    private BotSession(Process worker, IDisposable? limit, BotSpec spec)
    {
        _worker = worker;
        _limit = limit;
        _spec = spec;
        _input = worker.StandardInput.BaseStream;
        _outputStream = worker.StandardOutput.BaseStream;
        _output = new(_outputStream);
    }

    public static async Task<BotSession> StartAsync(string script, int memoryMb, CancellationToken ct) =>
        await StartAsync(await PreparedBot.LoadAsync(new("lua", script), ct), memoryMb, ct);

    public static async Task<BotSession> StartAsync(PreparedBot bot, int memoryMb, CancellationToken ct)
    {
        if (bot.LoadFault is { } fault) throw fault;
        var spec = bot.Spec;
        var startup = Stopwatch.StartNew();
        string path = spec.External ? spec.Path : Environment.ProcessPath ?? throw new InvalidOperationException("Cannot resolve the Arena host");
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
        else
        {
            if (Path.GetFileNameWithoutExtension(path).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
                info.ArgumentList.Add(typeof(Program).Assembly.Location);
            info.ArgumentList.Add("--worker");
        }
        info.Environment["DOTNET_GCHeapHardLimit"] = ((long)memoryMb * 1024 * 1024 / 2).ToString("x");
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
            session = new(process, limit, spec);
            string mode = spec.Hidden ? "hidden" : "lua";
            byte[] boot = spec.External ? "BOOT\n"u8.ToArray() :
                BotProtocol.Utf8.GetBytes(FormattableString.Invariant($"BOOT\nPAYLOAD {mode} {bot.Bytes!.Length}\n"));
            var msg = await session.ExchangeAsync(boot, PreparedBot.StartupLimit - bot.LoadTime - startup.Elapsed, ct, bot.Bytes);
            if (msg.Type != "ready" || msg.ProtocolVersion is not (1 or BotProtocol.Version) || msg.Tick is not null || msg.ActionId.ValueKind != JsonValueKind.Undefined ||
                msg.ActionIds.ValueKind != JsonValueKind.Undefined || msg.Category is not null || msg.Message is not null ||
                msg.Name is not null && !BotMetadata.ValidName(msg.Name) || !BotMetadata.ValidVersion(msg.Version))
                throw session.Fault("protocol_error", "Malformed or incompatible bot startup reply");
            session._version = msg.ProtocolVersion.Value;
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

    public async Task<string[]> DecideOrdersAsync(BotView view, int timeoutMs, CancellationToken ct)
    {
        if (_version == 1) view = view with { MaxOrdersPerStep = 1 };
        byte[] line = BotProtocol.Utf8.GetBytes(JsonSerializer.Serialize(view, ObservationJson) + "\n");
        if (line.Length > BotProtocol.ObservationBytes + 1) throw Fault("protocol_error", "Observation exceeds 1 MiB");
        TraceObservation(line);
        var msg = await ExchangeAsync(line, TimeSpan.FromMilliseconds(timeoutMs), ct);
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
        return ids is ["wait"] ? [] : ids.Select(id => id!).ToArray();
    }

    public async Task<string[]> DecideAsync(BotView view, TimingSettings timing, TimeSpan? deadline, CancellationToken ct)
    {
        if (_pending is { } late)
        {
            if (!late.IsCompleted) return [];
            await DrainAsync(ct); // surface faults, never use a late action
        }
        if (!timing.NoCpuLimit)
            _budget ??= new(TimeSpan.FromMilliseconds(timing.BotCpuMs),
                timing.BotCpuBankSeconds is { } seconds ? TimeSpan.FromSeconds(seconds) : null);

        var clock = Stopwatch.StartNew();
        var decision = MeasuredDecisionAsync(view, timing.BotWallMs, ct);
        _pending = decision;
        if (deadline is { } limit)
        {
            TimeSpan remaining = limit - clock.Elapsed;
            if (remaining <= TimeSpan.Zero && !decision.IsFaulted) return [];
            if (remaining > TimeSpan.Zero)
            {
                try { await decision.WaitAsync(remaining, ct); }
                catch (TimeoutException) { return []; }
            }
        }
        _pending = null;
        return await decision;
    }

    public async Task DrainAsync(CancellationToken ct)
    {
        if (_pending is not { } pending) return;
        _pending = null;
        await pending.WaitAsync(ct);
    }

    private async Task<string[]> MeasuredDecisionAsync(BotView view, int wallMs, CancellationToken ct)
    {
        if (_budget is not { } budget) return await DecideOrdersAsync(view, wallMs, ct);
        TimeSpan before = CpuTime();
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
        Task<string[]> reply = DecideOrdersAsync(view, wallMs, stop.Token);
        try
        {
            TimeSpan elapsed;
            while (!reply.IsCompleted)
            {
                await Task.WhenAny(reply, Task.Delay(5, ct));
                ct.ThrowIfCancellationRequested();
                if (reply.IsCompleted) break;
                elapsed = CpuTime() - before;
                if (budget.Exceeded(elapsed)) throw CpuFault(elapsed);
            }
            try { elapsed = CpuTime() - before; }
            catch (BotFault) when (reply.IsFaulted) { return await reply; }
            if (budget.Exceeded(elapsed)) throw CpuFault(elapsed);
            _budget = budget.Charge(elapsed);
            return await reply;
        }
        finally
        {
            stop.Cancel();
            try { await reply; }
            catch (Exception e) when (e is BotFault or OperationCanceledException) { }
        }

        BotFault CpuFault(TimeSpan elapsed) => Fault("cpu_limit", FormattableString.Invariant(
            $"Bot exceeded its CPU budget ({elapsed.TotalMilliseconds:F1} ms used, {budget.PerStep.TotalMilliseconds:F1} ms per decision") +
            (budget.Remaining is null ? ")" : "; CPU bank exhausted)"));
    }

    private TimeSpan CpuTime()
    {
        try { _worker.Refresh(); return _worker.TotalProcessorTime; }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            throw Fault("crashed", "Bot CPU time could not be read (worker exited or accounting unavailable)");
        }
    }

    // Debug trace: when RA_ARENA_BOTTRACE_DIR names a directory, every
    // observation offered to this bot is mirrored there as one JSON file per
    // step. Offline tools (mock harnesses, decision forensics) can replay the
    // exact stream the bot saw without weakening the worker sandbox.
    private void TraceObservation(byte[] line)
    {
        string? dir = Environment.GetEnvironmentVariable("RA_ARENA_BOTTRACE_DIR");
        if (string.IsNullOrEmpty(dir)) return;
        try
        {
            Directory.CreateDirectory(dir);
            string file = Path.Combine(dir, $"{_traceStep++:D5}-{_specPathHash}.json");
            File.WriteAllBytes(file, line[..^1]); // strip trailing newline
        }
        catch (Exception) { /* tracing must never break a match */ }
    }

    private int _traceStep;
    private string _tracePathHash = "";
    private string _specPathHash => _tracePathHash.Length != 0 ? _tracePathHash :
        _tracePathHash = Convert.ToHexString(
            System.Security.Cryptography.SHA256.HashData(BotProtocol.Utf8.GetBytes(_spec.Path)))[..6].ToLowerInvariant();

    private async Task<Reply> ExchangeAsync(byte[] line, TimeSpan duration, CancellationToken ct, byte[]? payload = null)
    {
        if (duration <= TimeSpan.Zero) throw Fault("timeout", "Bot exceeded its time budget");
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(duration);
        Task<string?> io = TransferAsync(deadline.Token);
        try
        {
            string? response = await io.WaitAsync(deadline.Token);
            if (response is null) throw Fault("crashed", "Bot exited without a reply");
            var reply = JsonSerializer.Deserialize<Reply>(response, ReplyJson)
                         ?? throw Fault("protocol_error", "Missing bot response");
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
            Stop(_worker);
            ct.ThrowIfCancellationRequested();
            throw Fault("timeout", "Bot exceeded its time budget");
        }
        catch (IOException)
        {
            ct.ThrowIfCancellationRequested();
            throw deadline.IsCancellationRequested ? Fault("timeout", "Bot exceeded its time budget")
                : Fault("crashed", "Bot closed its pipe");
        }
        catch (Exception e) when (e is JsonException or DecoderFallbackException or InvalidDataException)
        {
            throw Fault("protocol_error", "Malformed or oversized bot response");
        }

        async Task<string?> TransferAsync(CancellationToken token)
        {
            await _input.WriteAsync(line.AsMemory(), token);
            if (payload is not null) await _input.WriteAsync(payload.AsMemory(), token);
            await _input.FlushAsync(token);
            return await _output.LineAsync(_version == 1 ? BotProtocol.ReplyBytes : BotProtocol.ReplyBytesV2, token);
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
        int? ProtocolVersion, JsonElement ActionIds, string? Name, string? Version);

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
