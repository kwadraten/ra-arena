using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Lua;
using Lua.IO;
using Lua.Platforms;
using Lua.Runtime;
using Lua.Standard;

namespace RaArena;

/// <summary>
/// One-shot Lua bot worker. Loads a bounded in-memory Lua payload that returns a
/// <c>decide(api)</c> function, greets the coordinator with a
/// versioned ready line on stdout, then answers one JSON observation
/// line per stdin line with <c>{"type":"act","tick":...,"actionId":...}</c>.
/// Any failure is reported as a single <c>{"type":"error","message":...}</c>
/// line (bounded diagnostics or category only for hidden bots) and the
/// process exits non-zero.
///
/// Sandboxing contract for the embedded Lua-CSharp (Lua 5.2) state:
/// <list type="bullet">
///   <item>No file system: the platform file system rejects every open,
///   and <c>load</c>/<c>dofile</c>/<c>loadfile</c>/<c>package</c> are not installed.
///   Directory bots can require modules only from their immutable payload.</item>
///   <item>No <c>io</c>, <c>os</c>, or <c>debug</c> libraries; <c>print</c> is
///   reimplemented as a bounded trace diagnostic and
///   <c>collectgarbage</c> is removed.</item>
///   <item>Safe surface: assert/error/ipairs/next/pairs/pcall/rawequal/rawget/
///   rawlen/rawset/select/setmetatable/getmetatable/tonumber/tostring/type/
///   xpcall/_G/_VERSION plus the full string, table, math, bit32 and
///   coroutine libraries. <c>string.dump</c> exists upstream but throws
///   NotSupportedException in 0.5.8, so it is removed as well.</item>
///   <item>The <c>api</c> object is the only game query surface. It is an
///   empty proxy table whose metatable serves reads from a hidden dispatch
///   table (__index), rejects every assignment (__newindex fires on the
///   empty table), and blocks setmetatable (__metatable). rawset can shadow
///   keys on the proxy itself, which only breaks the script's own view.</item>
///   <item>Every <c>api.*()</c> returns new Lua tables that contain only the
///   whitelisted fields of the current frozen observation; no CLR object is
///   ever exposed as (light) userdata and nothing writable crosses into Lua.</item>
///   <item>A host count hook enforces a per-decision Lua instruction budget
///   plus a whole-match cap and a call-depth cap. The hook raises
///   <see cref="LuaRuntimeException"/>, which a script can technically pcall;
///   that is accepted because budget use is cumulative, so retrying only
///   spends more of the budget. The host also applies a wall-clock decision
///   deadline and a per-line / total byte cap as outer guards.</item>
/// </list>
/// </summary>
internal static partial class LuaWorker
{
    const int MaxErrorMessageChars = 480;
    const int MaxDecisions = 200_000;
    const int MaxCallDepth = 200;
    const int HookIntervalInstructions = 100;
    const int MaxHookRethrowsPerDecision = 8;
    const long InstructionsPerDecision = 400_000;
    const long InstructionsForLoad = 2_000_000;
    const long TotalInstructionBudget = 200_000_000;
    // With no embedded payload, the host sends a bounded binary frame after BOOT.
    public static async Task<int> RunAsync(Func<BotPayload>? embedded = null, CancellationToken cancellationToken = default,
        bool warmup = false)
    {
        using var stdin = Console.OpenStandardInput();
        var lines = new BotPipe(stdin);
        await using var stdout = new StreamWriter(
            Console.OpenStandardOutput(), new UTF8Encoding(false), 64 * 1024)
        { AutoFlush = true, NewLine = "\n" };

        bool redact = true;
        bool ready = false;
        var budget = new InstructionBudget();
        StepLog? log = null;
        try
        {
            if (await lines.LineAsync(16, cancellationToken) != "BOOT")
            {
                await ErrorAsync("protocol_error", "Missing BOOT");
                return 1;
            }

            BotPayload payload;
            if (embedded is not null) payload = embedded();
            else
            {
                string[]? header = (await lines.LineAsync(48, cancellationToken))?.Split(' ');
                if (header is not ["PAYLOAD", var mode, var sizeText] || mode is not ("lua" or "lua-trace" or "hidden") ||
                    !int.TryParse(sizeText, System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out int size) ||
                    size is < 1 or > BotPayload.MaxBytes)
                {
                    await ErrorAsync("protocol_error", "Invalid payload header");
                    return 1;
                }
                byte[] bytes = await lines.BytesAsync(size, cancellationToken);
                redact = mode == "hidden";
                if (mode == "lua-trace") log = new StepLog();
                payload = BotPayload.Decode(bytes);
            }

            if (warmup) await WarmupAsync(cancellationToken);
            var frame = new FrameCache(log);
            using var state = CreateSandboxedState(budget, frame);

            budget.Arm(InstructionsForLoad);
            var modules = new ModuleLoader(payload);
            if (payload.DirectoryBot) state.Environment["require"] = new LuaFunction("require", modules.RequireAsync);
            LuaValue decideValue = await modules.LoadAsync(state, payload.Entry, "arena-bot", cancellationToken);

            if (!decideValue.TryRead<LuaFunction>(out var decide))
            {
                await ErrorAsync("runtime_error", "script must return a decide(api) function");
                return 1;
            }
            if (budget.Exhausted) throw new WorkerException("startup instruction budget exhausted");

            await ReplyAsync(new("ready", ProtocolVersion: BotProtocol.Version, Name: payload.Metadata.Name,
                Version: payload.Metadata.Version));
            ready = true;

            for (long steps = 0; steps < MaxDecisions; steps++)
            {
                ReadOnlyMemory<byte>? input;
                try
                {
                    input = await lines.LineBytesAsync(BotProtocol.ObservationBytes, cancellationToken);
                }
                catch (OperationCanceledException)
                {
                    throw;
                }
                catch (Exception ex)
                {
                    await ErrorAsync("protocol_error", $"cannot read observation: {SafeMessage(ex)}");
                    return 2;
                }

                if (input is not { } line)
                {
                    return 0; // coordinator closed the pipe: match over
                }

                if (line.Length == 0)
                {
                    continue;
                }

                long received = Stopwatch.GetTimestamp();
                var counters = log is null ? default : RuntimeCounters.Read();
                ObservationDto? observation;
                try
                {
                    _ = BotProtocol.Utf8.GetCharCount(line.Span);
                    observation = JsonSerializer.Deserialize(line.Span, WireJson.Default.ObservationDto);
                }
                catch (Exception ex) when (ex is JsonException or DecoderFallbackException)
                {
                    await ErrorAsync("protocol_error", $"invalid observation: {SafeMessage(ex)}");
                    return 2;
                }

                if (observation is null)
                {
                    await ErrorAsync("protocol_error", "invalid observation: not a JSON object");
                    return 2;
                }

                double jsonMs = log is null ? 0 : Stopwatch.GetElapsedTime(received).TotalMilliseconds;
                log?.Begin();
                frame.MaterializeTicks = 0;
                long decisionStarted = Stopwatch.GetTimestamp();
                string[] actions;
                try
                {
                    actions = await DecideAsync(
                        state, decide, frame, observation, budget, cancellationToken);
                }
                catch (Exception ex)
                {
                    await ErrorAsync(Category(ex), SafeMessage(ex));
                    return 2;
                }

                double luaMs = log is null ? 0 : Stopwatch.GetElapsedTime(decisionStarted).TotalMilliseconds;
                double materializeMs = frame.MaterializeTicks * 1000.0 / Stopwatch.Frequency;
                var reply = WithDiagnostics(actions is [var actionId] ? new("act", Tick: observation.Tick, ActionId: actionId) :
                    new("act", Tick: observation.Tick, ActionIds: actions));
                if (log is not null)
                    reply = reply with { Performance = RuntimeCounters.Read().Since(counters, received, jsonMs,
                        materializeMs, Math.Max(0, luaMs - materializeMs)) };
                await ReplyAsync(reply);
            }

            await ErrorAsync("cpu_limit", "decision limit reached");
            return 2;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            return 2; // host cancelled the worker; nothing more to say
        }
        catch (Exception ex)
        {
            try
            {
                await ErrorAsync(Category(ex), SafeMessage(ex));
            }
            catch
            {
                // stdout itself failed; give up silently
            }

            return ready ? 2 : 1;
        }

        Task ReplyAsync(WorkerReply reply) => stdout.WriteLineAsync(
            JsonSerializer.Serialize(reply, WireJson.Default.WorkerReply).AsMemory(), cancellationToken);
        Task ErrorAsync(string category, string message) => ReplyAsync(WithDiagnostics(new("error", Category: category,
            Message: redact ? null : SanitizeErrorText(message, MaxErrorMessageChars))));
        WorkerReply WithDiagnostics(WorkerReply reply) => log is not { Active: true } ? reply : reply with
        {
            Log = log.End(), LogTruncated = log.Truncated ? true : null, Instructions = budget.Used,
        };
        string Category(Exception e) => e is InvalidActionException ? "invalid_action" :
            budget.Exhausted ? "cpu_limit" : e is InvalidDataException or EndOfStreamException or DecoderFallbackException
                or System.Security.Cryptography.CryptographicException ? "protocol_error" : "runtime_error";
    }

    // Run only trusted code, in a fresh VM. The bot's module cache, instruction
    // budget and globals start after this fixture has been discarded.
    private static async Task WarmupAsync(CancellationToken ct)
    {
        var budget = new InstructionBudget();
        var frame = new FrameCache(null);
        using var state = CreateSandboxedState(budget, frame);
        var decide = state.Load("""
            local a = api.actions()
            for _, cell in ipairs(api.terrain()) do assert(cell.x == 1) end
            for _, obj in ipairs(api.units()) do assert(api.unit(obj.id).x == 1) end
            api.buildings(); api.enemies(); api.neutral_buildings()
            api.production(); api.economy(); api.rally(); api.actions("wait")
            return a[1].id
            """, "arena-warmup");
        var sample = JsonSerializer.Deserialize("""
            {"tick":0,"frame":0,"rally":[1,1],"terrain":[{"x":1,"y":1,"kind":0}],
             "units":[{"id":"u1","x":1,"y":1}],"buildings":[],"enemies":[],"neutralBuildings":[],
             "production":[],"economy":{"credits":0},"actions":[{"id":"wait","kind":"wait"}]}
            """u8, WireJson.Default.ObservationDto)!;
        for (int i = 0; i < 4; i++)
            _ = await DecideAsync(state, decide, frame, sample, budget, ct);
        _ = JsonSerializer.Serialize(new WorkerReply("act", Tick: 0, ActionId: "wait"), WireJson.Default.WorkerReply);
        _ = RuntimeCounters.Read();
    }

    // ------------------------------------------------------------- sandboxing

    static LuaState CreateSandboxedState(InstructionBudget budget, FrameCache frame)
    {
        var platform = new LuaPlatform(
            FileSystem: new DeniedFileSystem(),
            OsEnvironment: new DeniedOsEnvironment(),
            StandardIO: new QuietStandardIO(),
            TimeProvider: TimeProvider.System);

        var state = LuaState.Create(platform);
        state.MaxCallDepth = MaxCallDepth;
        var env = state.Environment;

        state.OpenBasicLibrary();
        state.OpenStringLibrary();
        state.OpenTableLibrary();
        state.OpenMathLibrary();
        state.OpenBitwiseLibrary();
        state.OpenCoroutineLibrary();

        // Remove everything that could load code, reach the outside world or
        // interfere with the host: dynamic code loading, file access, GC churn.
        foreach (var name in new[]
        {
            "dofile", "load", "loadfile", "collectgarbage", "print", "require",
            "module", "setfenv", "getfenv", "newproxy",
        })
        {
            env[name] = LuaValue.Nil;
        }

        env["package"] = LuaValue.Nil;
        env["io"] = LuaValue.Nil;
        env["os"] = LuaValue.Nil;
        env["debug"] = LuaValue.Nil;
        env["string"] = StripDump(env["string"]);

        env["print"] = new LuaFunction("print", frame.WriteLog);

        env["api"] = frame.ApiTable;

        state.SetHook(
            new LuaFunction("ht-budget", budget.Hook),
            mask: "",
            count: HookIntervalInstructions);
        budget.Arm(InstructionsForLoad);
        return state;
    }

    static LuaValue StripDump(LuaValue stringLibrary)
    {
        if (stringLibrary.TryRead<LuaTable>(out var table))
        {
            table["dump"] = LuaValue.Nil;
        }

        return stringLibrary;
    }

    sealed class ModuleLoader(BotPayload payload)
    {
        private readonly Dictionary<string, LuaValue> _cache = new(StringComparer.Ordinal);
        private readonly HashSet<string> _loading = new(StringComparer.Ordinal);
        private readonly HashSet<string> _failed = new(StringComparer.Ordinal);

        public async ValueTask<int> RequireAsync(LuaFunctionExecutionContext ctx, CancellationToken ct)
        {
            if (!ctx.HasArgument(0) || ctx.Arguments[0].Type != LuaValueType.String ||
                !ctx.Arguments[0].TryRead<string>(out var name) || name.Length > BotPayload.PathBytes ||
                !name.Split('.').All(BotMetadata.ValidSegment))
                throw new LuaRuntimeException(ctx.State, "invalid module name");

            string stem = name.Replace('.', '/');
            string path = stem + ".lua";
            if (!payload.Sources.ContainsKey(path)) path = stem + "/init.lua";
            if (!payload.Sources.ContainsKey(path)) throw new LuaRuntimeException(ctx.State, "module not found");
            if (_loading.Contains(path)) throw new LuaRuntimeException(ctx.State, "cyclic module dependency");
            if (_failed.Contains(path)) throw new LuaRuntimeException(ctx.State, "module previously failed");
            if (!_cache.TryGetValue(path, out var value))
            {
                try { value = await LoadAsync(ctx.State, path, "arena-module", ct); }
                catch (OperationCanceledException) { throw; }
                catch (LuaRuntimeException) { throw; }
                catch (Exception e) { throw new LuaRuntimeException(ctx.State, SafeMessage(e)); }
            }
            return ctx.Return(value);
        }

        public async ValueTask<LuaValue> LoadAsync(LuaState state, string path, string chunk, CancellationToken ct)
        {
            _loading.Add(path);
            try
            {
                var closure = state.Load(payload.Text(path), chunk);
                var values = await state.CallAsync(closure, [], ct);
                LuaValue value = values.Length == 0 ? LuaValue.Nil : values[0];
                _cache.Add(path, value.Type == LuaValueType.Nil ? (LuaValue)true : value);
                return _cache[path];
            }
            catch
            {
                _failed.Add(path);
                throw;
            }
            finally { _loading.Remove(path); }
        }
    }

    internal sealed class StepLog
    {
        internal const int StepBytes = 4096, MatchBytes = 1024 * 1024;
        private int match = MatchBytes, step;
        private readonly List<string> lines = [];
        public bool Active { get; private set; }
        public bool Truncated { get; private set; }

        public void Begin() { step = StepBytes; Truncated = false; Active = true; lines.Clear(); }
        public string[]? End() { Active = false; return lines.Count == 0 ? null : lines.ToArray(); }

        public void Add(ReadOnlySpan<LuaValue> args)
        {
            if (!Active || Truncated) return;
            int capacity = Math.Min(step, match) - 1; // include one byte per line, even for an empty call
            if (capacity < 0) { Truncated = true; return; }
            int used = 0;
            var line = new StringBuilder();
            for (int i = 0; i < args.Length && !Truncated; i++)
            {
                if (i != 0 && used == capacity) { Truncated = true; break; }
                if (i != 0) { line.Append('\t'); used++; }
                var val = args[i];
                string text = val.Type is LuaValueType.String or LuaValueType.Number or LuaValueType.Boolean or LuaValueType.Nil
                    ? val.ToString() : $"<{val.Type.ToString().ToLowerInvariant()}>";
                foreach (var rune in text.EnumerateRunes())
                {
                    if (used + rune.Utf8SequenceLength > capacity) { Truncated = true; break; }
                    line.Append(rune.ToString());
                    used += rune.Utf8SequenceLength;
                }
            }
            lines.Add(line.ToString());
            step -= used + 1;
            match -= used + 1;
        }
    }

    // ------------------------------------------------------------------- api

    static LuaTable BuildApiTable(FrameCache frame)
    {
        var api = new LuaTable(0, 14);
        api["log"] = new LuaFunction("api.log", frame.WriteLog);
        api["tick"] = new LuaFunction("api.tick",
            (ctx, ct) => new(ctx.Return(frame.Require().Tick)));
        api["frame"] = new LuaFunction("api.frame",
            (ctx, ct) => new(ctx.Return(frame.Require().Frame)));
        api["limits"] = new LuaFunction("api.limits", (ctx, ct) => new(ctx.Return(new LuaTable(0, 2)
        {
            ["maxOrdersPerStep"] = frame.Require().MaxOrdersPerStep,
            ["maxCellCoordinate"] = 511,
        })));
        api["order"] = new LuaFunction("api.order", (ctx, ct) =>
        {
            var args = ctx.Arguments;
            if (args.Length is < 2 or > 3 || args[0].Type != LuaValueType.String ||
                args[1].Type != LuaValueType.String) return new(ctx.Return(LuaValue.Nil));
            string kind = args[0].Read<string>(), actor = args[1].Read<string>();
            if (kind.Length > 24 || actor.Length > 23) return new(ctx.Return(LuaValue.Nil));
            string suffix = "";
            if (args.Length == 3 && args[2].Type != LuaValueType.Nil)
            {
                if (args[2].Type == LuaValueType.String && args[2].Read<string>() is { Length: <= 16 } target && !target.Contains(':'))
                {
                    if (kind is "guard" or "move" or "attack_move") kind += "_target";
                    suffix = ":" + target;
                }
                else if (args[2].TryRead<LuaTable>(out var cell) && Coordinate(cell["x"], out int x) && Coordinate(cell["y"], out int y))
                {
                    if (kind == "guard") kind = "guard_cell";
                    suffix = FormattableString.Invariant($":{x}:{y}");
                }
                else return new(ctx.Return(LuaValue.Nil));
            }
            var current = frame.Require();
            if (kind == "superweapon")
            {
                var sw = current.Superweapons?.FirstOrDefault(w => w.Type == actor);
                return new(ctx.Return((sw?.Target == "none" && suffix.Length == 0 || sw?.Target == "cell" && suffix.Count(c => c == ':') == 2)
                    ? (LuaValue)FormattableString.Invariant($"r:{current.Tick}:{kind}:{actor}{suffix}") : LuaValue.Nil));
            }
            var owned = (current.Units ?? []).Concat(current.Buildings ?? []).FirstOrDefault(e => e.Id == actor);
            var shape = BotProtocol.ParameterShape(kind);
            if (owned?.Capabilities?.Contains(kind) != true || shape is null ||
                suffix.Count(c => c == ':') != (shape == "cell" ? 2 : shape == "object" ? 1 : 0))
                return new(ctx.Return(LuaValue.Nil));
            return new(ctx.Return(FormattableString.Invariant($"r:{current.Tick}:{kind}:{actor}{suffix}")));

            static bool Coordinate(LuaValue v, out int coordinate)
            {
                coordinate = 0;
                if (v.Type != LuaValueType.Number || !v.TryRead<double>(out double n) ||
                    n is < 0 or > 511 || n != Math.Truncate(n)) return false;
                coordinate = (int)n;
                return true;
            }
        });
        api["superweapons"] = new LuaFunction("api.superweapons", (ctx, ct) =>
        {
            var items = frame.Require().Superweapons ?? [];
            var table = new LuaTable(items.Length, 0);
            for (int i = 0; i < items.Length; i++)
                table[i + 1] = new LuaTable(0, 2) { ["type"] = items[i].Type, ["target"] = items[i].Target };
            return new(ctx.Return(table));
        });
        api["rally"] = new LuaFunction("api.rally",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Rally()))));
        api["units"] = new LuaFunction("api.units",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Units()))));
        api["economy"] = new LuaFunction("api.economy",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Economy()))));
        api["buildings"] = new LuaFunction("api.buildings",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Buildings()))));
        api["terrain"] = new LuaFunction("api.terrain",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Terrain()))));
        api["production"] = new LuaFunction("api.production",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Production()))));
        api["enemies"] = new LuaFunction("api.enemies",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Enemies()))));
        api["neutral_buildings"] = new LuaFunction("api.neutral_buildings",
            (ctx, ct) => new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.NeutralBuildings()))));
        api["actions"] = new LuaFunction("api.actions", (ctx, ct) =>
        {
            // Optional exact kind filter: api.actions("produce").
            string? filter = null;
            if (ctx.Arguments.Length > 0)
            {
                var arg = ctx.Arguments[0];
                if (arg.Type is not LuaValueType.String
                    || !arg.TryRead<string>(out filter))
                {
                    throw new LuaRuntimeException(
                        ctx.State, "api.actions expects a kind string or nothing");
                }
            }

            return new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Actions(filter))));
        });
        api["unit"] = new LuaFunction("api.unit", (ctx, ct) =>
        {
            string? alias = Alias(ctx);
            return new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Unit(alias))));
        });
        api["enemy"] = new LuaFunction("api.enemy", (ctx, ct) =>
        {
            string? alias = Alias(ctx);
            return new(ctx.Return(frame.TrackMaterialization(frame.StartMaterialization(), frame.Enemy(alias))));
        });
        return api;

        static string? Alias(LuaFunctionExecutionContext ctx)
        {
            // Convenience lookups; a missing or non-string alias finds nothing.
            if (ctx.Arguments.Length == 0
                || ctx.Arguments[0].Type is not LuaValueType.String)
            {
                return null;
            }

            return ctx.Arguments[0].Read<string>();
        }
    }

    /// <summary>
    /// The api object visible to scripts: an empty table whose metatable
    /// resolves reads against the real api map and rejects every write.
    /// A plain table cannot be made read-only because __newindex only fires
    /// for absent keys; the proxy keeps zero keys so every assignment is
    /// intercepted. rawset can still stash shadow entries, which only breaks
    /// the script's own view — the dispatch functions are never exposed.
    /// </summary>
    static LuaTable BuildApiProxy(LuaTable api)
    {
        var proxy = new LuaTable();
        var meta = new LuaTable(0, 3)
        {
            [Metamethods.Metatable] = "sandboxed api",
            [Metamethods.Index] = api,
            [Metamethods.NewIndex] = new LuaFunction("api.blocked", static (ctx, ct)
                => throw new LuaRuntimeException(ctx.State, "api is read-only")),
            [Metamethods.Pairs] = new LuaFunction("api.pairs", static (ctx, ct)
                => throw new LuaRuntimeException(ctx.State, "api is not enumerable")),
        };
        proxy.Metatable = meta;
        return proxy;
    }

    // --------------------------------------------------------------- decide()

    static async Task<string[]> DecideAsync(
        LuaState state,
        LuaFunction decide,
        FrameCache frame,
        ObservationDto observation,
        InstructionBudget budget,
        CancellationToken ct)
    {
        try
        {
            budget.Arm(InstructionsPerDecision);
            frame.TrackMaterialization(frame.StartMaterialization(), frame.Current = observation);
            var results = await state.CallAsync(
                decide, [frame.ApiTable], ct);

            if (budget.Exhausted) throw new WorkerException("decision instruction budget exhausted");

            if (results.Length == 0 || !results[0].ToBoolean())
            {
                return []; // nil or false means "no order this tick"
            }
            if (results[0].TryRead<LuaTable>(out var array))
            {
                var ids = new string[observation.MaxOrdersPerStep];
                int count = 0, maxIndex = 0;
                foreach (var (key, value) in array)
                {
                    if (value.Type == LuaValueType.Nil) continue;
                    if (key.Type != LuaValueType.Number || !key.TryRead<double>(out double n) ||
                        n < 1 || n > ids.Length || n != Math.Truncate(n))
                        throw new InvalidActionException("decide() must return a dense array within maxOrdersPerStep");
                    int index = (int)n;
                    string id = ReadId(value);
                    if (id == "wait") throw new InvalidActionException("Use an empty array instead of wait in an array");
                    ids[index - 1] = id;
                    count++;
                    maxIndex = Math.Max(maxIndex, index);
                }
                if (count != maxIndex) throw new InvalidActionException("decide() returned a sparse array");
                return ids[..count];
            }
            return [ReadId(results[0])];

            string ReadId(LuaValue value)
            {
                if (value.Type != LuaValueType.String || !value.TryRead<string>(out var id))
                    throw new InvalidActionException("decide() must return an action string or an array of action strings");
                id = id.Trim();
                if (!frame.AllowedIds.Contains(id) && !(id.Length <= 96 && id.StartsWith("r:", StringComparison.Ordinal)))
                    throw new InvalidActionException("decide() returned an action not offered this tick");
                return id;
            }
        }
        catch (OperationCanceledException ex) when (budget.Terminated)
        {
            // The budget hook escalated past catchable Lua errors; report the
            // real reason rather than a bare cancellation.
            throw new WorkerException(
                ex.InnerException?.Message ?? "decision instruction budget exhausted");
        }
    }

    // ------------------------------------------------------------ error text

    static string SafeMessage(Exception exception)
    {
        string text = exception switch
        {
            LuaRuntimeException lua when lua.ErrorObject.Type is LuaValueType.String
                => lua.ErrorObject.Read<string>(),
            LuaRuntimeException lua => lua.Message,
            LuaStackOverflowException => "stack overflow",
            OperationCanceledException => "operation cancelled",
            _ => exception.Message,
        };
        return SanitizeErrorText(text, MaxErrorMessageChars);
    }

    static string SanitizeErrorText(string? text, int maxChars)
    {
        if (string.IsNullOrEmpty(text))
        {
            return "error";
        }

        var builder = new StringBuilder(text.Length);
        var lastSpace = false;
        foreach (var c in text)
        {
            if (char.IsControl(c))
            {
                if (!lastSpace)
                {
                    builder.Append(' ');
                    lastSpace = true;
                }

                continue;
            }

            builder.Append(c);
            lastSpace = c == ' ';
        }

        var cleaned = builder.ToString().Trim();
        if (cleaned.Length == 0)
        {
            return "error";
        }

        // Replace whitespace-delimited tokens that look like filesystem paths
        // so host directory layout cannot leak through exception messages.
        var index = 0;
        builder.Clear();
        while (index < cleaned.Length)
        {
            var space = cleaned.IndexOf(' ', index);
            var word = space < 0 ? cleaned[index..] : cleaned[index..space];
            builder.Append(LooksLikePath(word) ? "[path]" : word);
            if (space < 0)
            {
                break;
            }

            builder.Append(' ');
            index = space + 1;
            while (index < cleaned.Length && cleaned[index] == ' ')
            {
                index++;
            }
        }

        var result = builder.ToString();
        return result.Length <= maxChars ? result : result[..maxChars];
    }

    static bool LooksLikePath(string word)
    {
        // Windows drive prefix ("C:\..." or "C:/..."), a rooted path, or a
        // token embedding directory separators next to a filename.
        if (word.Length >= 3
            && char.IsAsciiLetter(word[0])
            && word[1] == ':'
            && (word[2] == '\\' || word[2] == '/'))
        {
            return true;
        }

        if (word.StartsWith('/') || word.StartsWith("\\\\", StringComparison.Ordinal))
        {
            return true;
        }

        return (word.Contains('\\') || word.Contains('/'))
            && word.IndexOf('.') >= 0;
    }

    // -------------------------------------------------------------- dto data

    sealed class WorkerException(string message, Exception? inner = null)
        : Exception(message, inner);
    sealed class InvalidActionException(string message) : Exception(message);

    internal sealed record WorkerReply(string Type, int? ProtocolVersion = null, int? Tick = null,
        string? ActionId = null, string? Category = null, string? Message = null,
        string? Name = null, string? Version = null, string[]? ActionIds = null,
        string[]? Log = null, bool? LogTruncated = null, long? Instructions = null, WorkerPerformance? Performance = null);

    [JsonSourceGenerationOptions(PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull)]
    [JsonSerializable(typeof(WorkerReply))]
    [JsonSerializable(typeof(ObservationDto))]
    internal sealed partial class WireJson : JsonSerializerContext;

    internal sealed class ObservationDto
    {
        [JsonPropertyName("tick")] public int Tick { get; set; }
        [JsonPropertyName("frame")] public int Frame { get; set; }
        [JsonPropertyName("rally")] public int[]? Rally { get; set; }
        [JsonPropertyName("units")] public List<EntityDto>? Units { get; set; }
        [JsonPropertyName("economy")] public EconomyDto? Economy { get; set; }
        [JsonPropertyName("buildings")] public List<EntityDto>? Buildings { get; set; }
        [JsonPropertyName("terrain")] public List<TerrainDto>? Terrain { get; set; }
        [JsonPropertyName("production")] public List<ProductionDto>? Production { get; set; }
        [JsonPropertyName("enemies")] public List<EntityDto>? Enemies { get; set; }
        [JsonPropertyName("neutralBuildings")] public List<EntityDto>? NeutralBuildings { get; set; }
        [JsonPropertyName("actions")] public List<ActionDto>? Actions { get; set; }
        [JsonPropertyName("maxOrdersPerStep")] public int MaxOrdersPerStep { get; set; } = 1;
        [JsonPropertyName("superweapons")] public BotSuperWeapon[]? Superweapons { get; set; }
    }

    internal sealed class EntityDto
    {
        [JsonPropertyName("id")] public string? Id { get; set; }
        [JsonPropertyName("x")] public int X { get; set; }
        [JsonPropertyName("y")] public int Y { get; set; }
        [JsonPropertyName("category")] public string? Category { get; set; }
        [JsonPropertyName("type")] public string? Type { get; set; }
        [JsonPropertyName("health")] public int? Health { get; set; }
        [JsonPropertyName("mode")] public string? Mode { get; set; }
        [JsonPropertyName("cargo")] public int? Cargo { get; set; }
        [JsonPropertyName("occupants")] public int? Occupants { get; set; }
        [JsonPropertyName("capacity")] public int? Capacity { get; set; }
        [JsonPropertyName("capabilities")] public string[]? Capabilities { get; set; }
    }

    internal sealed class EconomyDto
    {
        [JsonPropertyName("credits")] public int Credits { get; set; }
        [JsonPropertyName("powerOutput")] public int PowerOutput { get; set; }
        [JsonPropertyName("powerDrain")] public int PowerDrain { get; set; }
    }

    internal sealed class TerrainDto
    {
        [JsonPropertyName("x")] public int X { get; set; }
        [JsonPropertyName("y")] public int Y { get; set; }
        [JsonPropertyName("kind")] public int Kind { get; set; }
        [JsonPropertyName("gems")] public bool? Gems { get; set; }
        [JsonPropertyName("object")] public string? Object { get; set; }
        [JsonPropertyName("overlay")] public string? Overlay { get; set; }
    }

    internal sealed class ProductionDto
    {
        [JsonPropertyName("category")] public string? Category { get; set; }
        [JsonPropertyName("type")] public string? Type { get; set; }
        [JsonPropertyName("progress")] public int Progress { get; set; }
        [JsonPropertyName("state")] public string? State { get; set; }
        [JsonPropertyName("queued")] public int Queued { get; set; }
    }

    internal sealed class ActionDto
    {
        [JsonPropertyName("id")] public string? Id { get; set; }
        [JsonPropertyName("kind")] public string? Kind { get; set; }
        [JsonPropertyName("unit")] public string? Unit { get; set; }
        [JsonPropertyName("x")] public int? X { get; set; }
        [JsonPropertyName("y")] public int? Y { get; set; }
        [JsonPropertyName("type")] public string? Type { get; set; }
        [JsonPropertyName("category")] public string? Category { get; set; }
        [JsonPropertyName("target")] public string? Target { get; set; }
    }

    // ------------------------------------------------------------ lua bridge

    /// <summary>
    /// Frozen per-decision view. Each api.* getter builds fresh Lua tables
    /// once per frame and caches them, so repeated api.units() calls within
    /// one decide() return the same snapshot and nothing crosses frames.
    /// </summary>
    sealed class FrameCache(StepLog? log)
    {
        internal long MaterializeTicks;

        internal long StartMaterialization() => log is null ? 0 : Stopwatch.GetTimestamp();

        internal T TrackMaterialization<T>(long started, T result)
        {
            if (started != 0) MaterializeTicks += Stopwatch.GetTimestamp() - started;
            return result;
        }

        ObservationDto? current;
        LuaTable? api;
        LuaTable? rally;
        LuaTable? units;
        LuaTable? buildings;
        LuaTable? enemies;
        LuaTable? neutralBuildings;
        LuaTable? production;
        LuaTable? economy;
        LuaTable? terrain;
        LuaTable? actions;
        Dictionary<string, EntityDto>? ownById;
        Dictionary<string, EntityDto>? enemyById;
        ILookup<string, ActionDto>? actionsByKind;
        bool economyBuilt;
        readonly HashSet<string> allowed = new(StringComparer.Ordinal);

        public ObservationDto Current
        {
            get => current ?? throw new WorkerException(
                "api is only available while decide() runs");
            set
            {
                current = value;
                rally = units = buildings = enemies = neutralBuildings = production = economy
                    = terrain = actions = null;
                ownById = enemyById = null;
                actionsByKind = null;
                economyBuilt = false;
                allowed.Clear();
                if (value.Actions is { } list)
                {
                    foreach (var action in list)
                    {
                        if (action.Id is { Length: > 0 } id)
                        {
                            allowed.Add(id);
                        }
                    }
                }
            }
        }

        public LuaTable ApiTable => api ??= BuildApiProxy(BuildApiTable(this));
        public HashSet<string> AllowedIds => allowed;

        public ValueTask<int> WriteLog(LuaFunctionExecutionContext ctx, CancellationToken ct)
        {
            if (log is { Active: true }) log.Add(ctx.Arguments);
            return new(ctx.Return());
        }

        public ObservationDto Require() => Current;

        public LuaValue Rally()
        {
            if (rally is { } cached)
            {
                return cached;
            }

            if (Current.Rally is not { Length: >= 2 } r)
            {
                return LuaValue.Nil;
            }

            var table = new LuaTable(0, 2) { ["x"] = r[0], ["y"] = r[1] };
            rally = table;
            return table;
        }

        public LuaTable Units() => units ??= EntitiesToLua(Current.Units);
        public LuaTable Buildings() => buildings ??= EntitiesToLua(Current.Buildings);

        // Only fields the referee already filtered reach Lua; there is no
        // separate engine query behind these snapshots.
        public LuaTable Enemies() => enemies ??= EntitiesToLua(Current.Enemies);
        public LuaTable NeutralBuildings() => neutralBuildings ??= EntitiesToLua(Current.NeutralBuildings);
        public LuaTable Production() => production ??= ProductionToLua(Current.Production);

        public LuaValue Unit(string? alias)
        {
            if (alias is null) return LuaValue.Nil;
            ownById ??= Index(Current.Units, Current.Buildings);
            return ownById.TryGetValue(alias, out var value) ? EntityToLua(value) : LuaValue.Nil;
        }

        /// <summary>api.enemy(alias): the already-filtered enemy snapshot.</summary>
        public LuaValue Enemy(string? alias)
        {
            if (alias is null) return LuaValue.Nil;
            enemyById ??= Index(Current.Enemies);
            return enemyById.TryGetValue(alias, out var value) ? EntityToLua(value) : LuaValue.Nil;
        }

        static Dictionary<string, EntityDto> Index(params List<EntityDto>?[] groups)
        {
            var index = new Dictionary<string, EntityDto>(StringComparer.Ordinal);
            foreach (var list in groups)
            {
                if (list is null) continue;
                foreach (var entity in list)
                {
                    if (entity.Id is { } id) index.TryAdd(id, entity);
                }
            }
            return index;
        }

        public LuaValue Economy()
        {
            if (economyBuilt)
            {
                return economy is null ? LuaValue.Nil : economy;
            }

            economyBuilt = true;
            var e = Current.Economy;
            if (e is null)
            {
                return LuaValue.Nil;
            }

            economy = new LuaTable(0, 3)
            {
                ["credits"] = e.Credits,
                ["powerOutput"] = e.PowerOutput,
                ["powerDrain"] = e.PowerDrain,
            };
            return economy;
        }

        public LuaTable Terrain()
        {
            if (terrain is { } cached)
            {
                return cached;
            }

            var list = Current.Terrain;
            var table = new LuaTable(list?.Count ?? 0, 0);
            if (list is { } items)
            {
                var i = 0;
                foreach (var t in items)
                {
                    var cell = new LuaTable(0, 3 + (t.Gems == true ? 1 : 0) + (t.Object is null ? 0 : 1) + (t.Overlay is null ? 0 : 1))
                    {
                        ["x"] = t.X, ["y"] = t.Y, ["kind"] = t.Kind,
                    };
                    if (t.Gems == true) cell["gems"] = true;
                    if (t.Object is { } obj) cell["object"] = obj;
                    if (t.Overlay is { } overlay) cell["overlay"] = overlay;
                    table[++i] = cell;
                }
            }

            return terrain = table;
        }

        /// <summary>
        /// api.actions() exposes the unfiltered offer list once per frame;
        /// api.actions("kind") returns a fresh table with only that kind.
        /// Both still come from the same frozen observation.
        /// </summary>
        public LuaTable Actions(string? kind = null)
        {
            if (kind is null && actions is { } cached)
            {
                return cached;
            }

            var list = Current.Actions;
            if (kind is not null)
            {
                actionsByKind ??= (list ?? []).ToLookup(a => a.Kind ?? "", StringComparer.Ordinal);
                var matches = actionsByKind[kind];
                return ConvertActions(matches, matches.Count());
            }
            return actions = ConvertActions(list ?? [], list?.Count ?? 0);

            static LuaTable ConvertActions(IEnumerable<ActionDto> offers, int count)
            {
                var table = new LuaTable(count, 0);
                int i = 0;
                foreach (var offer in offers) table[++i] = ActionToLua(offer);
                return table;
            }
        }

        static LuaTable ActionToLua(ActionDto a)
        {
            var entry = new LuaTable(0, 8);
            entry["id"] = a.Id ?? "";
            entry["kind"] = a.Kind ?? "";
            if (a.Unit is { } u)
            {
                entry["unit"] = u;
            }

            // wait carries no target; x/y may be omitted or null.
            if (a.X is { } ax)
            {
                entry["x"] = ax;
            }

            if (a.Y is { } ay)
            {
                entry["y"] = ay;
            }

            if (a.Type is { } type)
            {
                entry["type"] = type;
            }

            if (a.Category is { } category)
            {
                entry["category"] = category;
            }

            if (a.Target is { } target)
            {
                entry["target"] = target;
            }

            return entry;
        }

        static LuaTable ProductionToLua(List<ProductionDto>? items)
        {
            var table = new LuaTable(items?.Count ?? 0, 0);
            if (items is null)
            {
                return table;
            }

            var i = 0;
            foreach (var p in items)
            {
                table[++i] = new LuaTable(0, 5)
                {
                    ["category"] = p.Category ?? "",
                    ["type"] = p.Type ?? "",
                    ["progress"] = p.Progress,
                    ["state"] = p.State ?? "",
                    ["queued"] = p.Queued,
                };
            }

            return table;
        }

        static LuaTable EntitiesToLua(List<EntityDto>? entities)
        {
            var table = new LuaTable(entities?.Count ?? 0, 0);
            if (entities is null)
            {
                return table;
            }

            var i = 0;
            foreach (var e in entities)
            {
                table[++i] = EntityToLua(e);
            }

            return table;
        }

        static LuaTable EntityToLua(EntityDto e)
        {
            var entry = new LuaTable(0, 6)
            {
                ["id"] = e.Id ?? "",
                ["x"] = e.X,
                ["y"] = e.Y,
            };
            if (e.Category is { } category)
            {
                entry["category"] = category;
            }
            if (e.Type is { } type)
            {
                entry["type"] = type;
            }

            if (e.Health is { } health)
            {
                entry["health"] = health;
            }
            if (e.Mode is { } mode)
            {
                entry["mode"] = mode;
            }
            if (e.Cargo is { } cargo)
            {
                entry["cargo"] = cargo;
            }
            if (e.Occupants is { } occupants)
            {
                entry["occupants"] = occupants;
            }
            if (e.Capacity is { } capacity)
            {
                entry["capacity"] = capacity;
            }
            if (e.Capabilities is { } capabilities)
            {
                var kinds = new LuaTable(capabilities.Length, 0);
                for (int i = 0; i < capabilities.Length; i++) kinds[i + 1] = capabilities[i];
                entry["capabilities"] = kinds;
            }

            return entry;
        }

    }

    /// <summary>
    /// Per-decision and match-wide Lua instruction accounting enforced by the
    /// host count hook. The hook runs inside the Lua VM; throwing a
    /// LuaRuntimeException unwinds the running chunk like any Lua error.
    /// </summary>
    sealed class InstructionBudget
    {
        long remaining;
        long armed;
        long remainingTotal = TotalInstructionBudget;
        int rethrows;
        public bool Terminated { get; private set; }
        public bool Exhausted => rethrows > 0;
        public long Used => armed - remaining;

        public void Arm(long instructions)
        {
            remaining = instructions;
            armed = instructions;
            rethrows = 0;
            Terminated = false;
        }

        public ValueTask<int> Hook(
            LuaFunctionExecutionContext context, CancellationToken cancellationToken)
        {
            // OCE is not catchable by pcall, so a cancelled decision unwinds
            // immediately instead of looping on swallowed Lua errors.
            cancellationToken.ThrowIfCancellationRequested();

            remaining -= HookIntervalInstructions;
            remainingTotal -= HookIntervalInstructions;
            if (remaining <= 0)
            {
                Fail("decision instruction budget exhausted");
            }

            if (remainingTotal <= 0)
            {
                Fail("match instruction budget exhausted");
            }

            return new(context.Return());

            void Fail(string reason)
            {
                // A pcall inside the script may swallow the error and retry;
                // only allow a few hook re-entries before escalating. Plain
                // OperationCanceledException unwinds through pcall.
                if (++rethrows > MaxHookRethrowsPerDecision)
                {
                    Terminated = true;
                    throw new OperationCanceledException(reason);
                }

                throw new LuaRuntimeException(context.State, reason);
            }
        }
    }

    // --------------------------------------------------------- lua platform

    sealed class DeniedFileSystem : ILuaFileSystem
    {
        public bool IsReadable(string path) => false;

        public ValueTask<ILuaStream> Open(
            string path, LuaFileOpenMode mode, CancellationToken cancellationToken)
            => throw new IOException("file access is not available");

        public ValueTask Rename(
            string oldName, string newName, CancellationToken cancellationToken)
            => throw new IOException("file access is not available");

        public ValueTask Remove(string path, CancellationToken cancellationToken)
            => throw new IOException("file access is not available");

        public string GetTempFileName()
            => throw new IOException("file access is not available");

        public ValueTask<ILuaStream> OpenTempFileStream(
            CancellationToken cancellationToken)
            => throw new IOException("file access is not available");
    }

    sealed class DeniedOsEnvironment : ILuaOsEnvironment
    {
        public string? GetEnvironmentVariable(string name) => null;

        public ValueTask Exit(int exitCode, CancellationToken cancellationToken)
            => throw new IOException("os.exit is not available");

        public double GetTotalProcessorTime() => 0;
    }

    sealed class QuietStandardIO : ILuaStandardIO
    {
        public ILuaStream Input { get; } = new EmptyStream();
        public ILuaStream Output { get; } = new DiscardStream();
        public ILuaStream Error { get; } = new DiscardStream();
    }

    sealed class EmptyStream : ILuaStream
    {
        public bool IsOpen => true;
        public LuaFileOpenMode Mode => LuaFileOpenMode.Read;
        public void Dispose() { }

        public ValueTask<string> ReadAllAsync(CancellationToken cancellationToken)
            => new("");

        public ValueTask<string?> ReadLineAsync(
            bool keepEol, CancellationToken cancellationToken)
            => new((string?)null);

        public ValueTask<string?> ReadAsync(int count, CancellationToken cancellationToken)
            => new((string?)null);

        public ValueTask<double?> ReadNumberAsync(CancellationToken cancellationToken)
            => new((double?)null);
    }

    sealed class DiscardStream : ILuaStream
    {
        public bool IsOpen => true;
        public LuaFileOpenMode Mode => LuaFileOpenMode.Write;
        public void Dispose() { }

        public ValueTask WriteAsync(
            ReadOnlyMemory<char> content, CancellationToken cancellationToken)
            => default;

        public ValueTask FlushAsync(CancellationToken cancellationToken)
            => default;
    }
}
