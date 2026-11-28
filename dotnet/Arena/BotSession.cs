using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed class BotFault(string message) : Exception(message);

internal sealed class BotSession : IDisposable
{
    private static readonly JsonSerializerOptions ObservationJson = new(Program.Json)
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };
    private readonly Process _worker;
    private readonly IDisposable? _limit;
    private Task<string>? _pending;
    private CpuBudget? _budget;

    private BotSession(Process worker, IDisposable? limit)
    {
        _worker = worker;
        _limit = limit;
    }

    public static async Task<BotSession> StartAsync(string script, int memoryMb, CancellationToken ct)
    {
        string path = Environment.ProcessPath ?? throw new InvalidOperationException("Cannot resolve the Arena host");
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
        if (Path.GetFileNameWithoutExtension(path).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
            info.ArgumentList.Add(typeof(Program).Assembly.Location);
        info.ArgumentList.Add("--worker");
        info.ArgumentList.Add(script);
        info.Environment["DOTNET_GCHeapHardLimit"] = ((long)memoryMb * 1024 * 1024 / 2).ToString("x");
        Process process = Process.Start(info) ?? throw new InvalidOperationException("Worker did not start");
        process.ErrorDataReceived += (_, _) => { }; // never feed bot diagnostics into an opponent's view
        process.BeginErrorReadLine();

        IDisposable? limit = null;
        BotSession? session = null;
        try
        {
            if (OperatingSystem.IsWindows())
                limit = WindowsRuntime.LimitWorker(process, (long)memoryMb * 1024 * 1024);
            session = new(process, limit);
            var msg = await session.ExchangeAsync("BOOT", TimeSpan.FromSeconds(10), ct);
            if (msg.Type != "ready" || msg.Tick is not null || msg.ActionId is not null)
                throw new BotFault("Malformed Lua worker startup reply");
            return session;
        }
        catch
        {
            if (session is not null)
                session.Dispose();
            else
            {
                limit?.Dispose();
                Stop(process);
                process.Dispose();
            }
            throw;
        }
    }

    public async Task<string> DecideAsync(BotView view, int timeoutMs, CancellationToken ct)
    {
        string line = JsonSerializer.Serialize(view, ObservationJson);
        var msg = await ExchangeAsync(line, TimeSpan.FromMilliseconds(timeoutMs), ct);
        if (msg.Type != "act" || msg.Tick != view.Tick || msg.ActionId is not { } id ||
            !view.Actions.Any(a => a.Id == id))
            throw new BotFault("Stale or unoffered action");
        return id;
    }

    public async Task<string> DecideAsync(BotView view, TimingSettings timing, TimeSpan? deadline, CancellationToken ct)
    {
        if (_pending is { } late)
        {
            if (!late.IsCompleted) return "wait";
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
            if (remaining <= TimeSpan.Zero && !decision.IsFaulted) return "wait";
            if (remaining > TimeSpan.Zero)
            {
                try { await decision.WaitAsync(remaining, ct); }
                catch (TimeoutException) { return "wait"; }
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

    private async Task<string> MeasuredDecisionAsync(BotView view, int wallMs, CancellationToken ct)
    {
        if (_budget is not { } budget) return await DecideAsync(view, wallMs, ct);
        TimeSpan before = CpuTime();
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(ct);
        Task<string> reply = DecideAsync(view, wallMs, stop.Token);
        try
        {
            TimeSpan elapsed;
            while (!reply.IsCompleted)
            {
                await Task.WhenAny(reply, Task.Delay(5, ct));
                ct.ThrowIfCancellationRequested();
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

        BotFault CpuFault(TimeSpan elapsed) => new(FormattableString.Invariant(
            $"Lua bot exceeded its CPU budget ({elapsed.TotalMilliseconds:F1} ms used, {budget.PerStep.TotalMilliseconds:F1} ms per decision") +
            (budget.Remaining is null ? ")" : "; CPU bank exhausted)"));
    }

    private TimeSpan CpuTime()
    {
        try { return _worker.TotalProcessorTime; }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            throw new BotFault("Lua worker CPU time could not be read (worker exited or accounting unavailable)");
        }
    }

    private async Task<Reply> ExchangeAsync(string line, TimeSpan duration, CancellationToken ct)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(ct);
        deadline.CancelAfter(duration);
        try
        {
            await _worker.StandardInput.WriteLineAsync(line.AsMemory(), deadline.Token);
            await _worker.StandardInput.FlushAsync(deadline.Token);
            string? response = await _worker.StandardOutput.ReadLineAsync(deadline.Token);
            if (response is null || response.Length > 4096)
                throw new BotFault("Lua worker exited or produced an oversized response");
            var reply = JsonSerializer.Deserialize<Reply>(response, Program.Json)
                        ?? throw new BotFault("Missing Lua worker response");
            if (reply.Type == "error")
                throw new BotFault(SafeMessage(reply.Message));
            return reply;
        }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new BotFault("Lua bot exceeded its time budget");
        }
        catch (IOException)
        {
            throw new BotFault("Lua worker closed its pipe");
        }
        catch (Exception e) when (e is JsonException or DecoderFallbackException)
        {
            throw new BotFault("Malformed Lua worker response");
        }
    }

    private static string SafeMessage(string? value) => string.IsNullOrWhiteSpace(value)
        ? "Lua strategy returned an error"
        : new string(value.Where(c => !char.IsControl(c)).Take(200).ToArray());

    private sealed record Reply(string? Type, int? Tick, string? ActionId, string? Message);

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
        _worker.Dispose();
    }
}
