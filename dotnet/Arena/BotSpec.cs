using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal enum BotSandbox { None, WindowsAppContainer, LinuxCgroup }

internal readonly record struct BotLaunch(string WorkerKind, BotSandbox Sandbox,
    bool ChargeBetweenRequests, bool CanNegotiateBinary, bool WorkerErrors)
{
    internal bool AppContainer => Sandbox == BotSandbox.WindowsAppContainer;
    internal bool LinuxCgroup => Sandbox == BotSandbox.LinuxCgroup;
    internal bool Isolated => Sandbox != BotSandbox.None;

    public static BotLaunch Resolve(BotSpec spec, bool windows, bool linux) => spec.Kind switch
    {
        "exe" => new("external", BotSandbox.None, ChargeBetweenRequests: false,
            CanNegotiateBinary: false, WorkerErrors: false),
        "cpp" when windows =>
            new("cpp-appcontainer", BotSandbox.WindowsAppContainer,
                ChargeBetweenRequests: true, CanNegotiateBinary: true, WorkerErrors: false),
        "cpp" when linux && spec.AllowUnsandboxedCpp =>
            new("cpp-unsandboxed", BotSandbox.None,
                ChargeBetweenRequests: true, CanNegotiateBinary: true, WorkerErrors: false),
        "cpp" when linux =>
            new("cpp-cgroup", BotSandbox.LinuxCgroup,
                ChargeBetweenRequests: true, CanNegotiateBinary: true, WorkerErrors: false),
        "wasm" when windows => new("wasmtime-appcontainer", BotSandbox.WindowsAppContainer,
            ChargeBetweenRequests: true, CanNegotiateBinary: false, WorkerErrors: true),
        _ => throw new InvalidOperationException("This platform has no compatible sandbox"),
    };
}

internal sealed record BotSpec(string Kind, string Path, string[]? Args = null,
    bool Hidden = false, string? Version = null, string? Sha256 = null)
{
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ReceiptSha256 { get; init; }
    public bool Redact => Hidden || Kind == "exe";
    public bool Cpp => Kind == "cpp";
    [JsonIgnore] public bool Wasm => Kind == "wasm";
    [JsonIgnore] public bool UsesSandbox => Cpp || Wasm;
    [JsonIgnore] public bool AllowUnsandboxedCpp { get; init; }

    public static BotSpec Parse(JsonElement value)
    {
        var spec = value.ValueKind switch
        {
            JsonValueKind.String => new("cpp", value.GetString()!),
            JsonValueKind.Object => value.Deserialize<BotSpec>(Program.Json)!,
            _ => throw new ArgumentException("Bot must be a staged C++ artifact directory or a bot object"),
        };
        spec.Validate();
        return spec;
    }

    internal void Validate()
    {
        if (Kind is not ("exe" or "cpp" or "wasm") || string.IsNullOrWhiteSpace(Path) ||
            Args is not null && (Kind != "exe" || Args.Length > 64 || Args.Any(a => a is null || a.Length > 2048 || a.Contains('\0'))) ||
            Sha256 is not null && (Sha256.Length != 64 || !Sha256.All(char.IsAsciiHexDigit)) ||
            ReceiptSha256 is not null && (!Wasm || Sha256 is null || ReceiptSha256.Length != 64 ||
                !ReceiptSha256.All(char.IsAsciiHexDigit)) ||
            !BotMetadata.ValidVersion(Version))
            throw new ArgumentException("Invalid bot configuration (expected kind 'cpp', 'wasm' or 'exe')");
    }

    internal static BotSpec FromArgument(string source)
    {
        if (source.TrimStart().StartsWith('{'))
        {
            using var doc = JsonDocument.Parse(source);
            return Parse(doc.RootElement);
        }
        if (System.IO.Path.GetExtension(source).Equals(".json", StringComparison.OrdinalIgnoreCase))
        {
            using var doc = JsonDocument.Parse(BoundedFile.ReadAllBytes(source, 1024 * 1024));
            BotSpec spec = Parse(doc.RootElement);
            string directory = System.IO.Path.GetDirectoryName(System.IO.Path.GetFullPath(source))!;
            return spec with { Path = System.IO.Path.GetFullPath(spec.Path, directory) };
        }
        return new("cpp", source);
    }
}

internal sealed class PreparedBot(BotSpec spec)
{
    public BotSpec Spec { get; } = spec;
    public string? Sha256 { get; private set; }
    public string? DisplayName { get; set; }
    public string? Version { get; set; } = spec.Version;
    public BotFault? LoadFault { get; private set; }
    public TimeSpan LoadTime { get; private set; }
    public CppBotArtifact? CppArtifact { get; private set; }

    public WasmSnapshot? Wasm { get; private set; }
    public string Executable => Wasm?.Worker ?? CppArtifact?.Executable ?? Spec.Path;
    public string ExecutableHash => Wasm?.WorkerHash ?? CppArtifact!.Build.BinarySha256;

    public static readonly TimeSpan StartupLimit = TimeSpan.FromSeconds(10);

    public static async Task<PreparedBot> LoadAsync(BotSpec spec, CancellationToken ct)
    {
        var clock = Stopwatch.StartNew();
        try
        {
            var loaded = await Task.Run(() => Load(spec), ct).WaitAsync(StartupLimit, ct);
            loaded.LoadTime = clock.Elapsed;
            return loaded;
        }
        catch (TimeoutException)
        {
            return new(spec) { LoadFault = BotFault.Create("timeout") };
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return new(spec) { LoadFault = BotFault.Create("crashed") };
        }
        catch (Exception ex) when (ex is InvalidDataException or JsonException or ArgumentException or NotSupportedException)
        {
            return new(spec) { LoadFault = BotFault.Create("protocol_error") };
        }
    }

    private static PreparedBot Load(BotSpec spec)
    {
        spec.Validate();
        var bot = new PreparedBot(spec);
        if (spec.Wasm)
        {
            bot.Wasm = WasmSnapshot.Load(spec);
            bot.Sha256 = bot.Wasm.ModuleHash;
            bot.Version ??= "1";
        }
        else if (spec.Cpp)
        {
            var artifact = CppBotArtifact.Load(spec.Path, spec.Sha256);
            bot.CppArtifact = artifact;
            bot.Sha256 = artifact.Build.BinarySha256;
            bot.DisplayName = artifact.Metadata.Name;
            bot.Version ??= artifact.Metadata.Version;
        }
        else
        {
            try
            {
                using var exe = File.OpenRead(spec.Path);
                bot.Sha256 = Convert.ToHexString(SHA256.HashData(exe)).ToLowerInvariant();
                if (spec.Sha256 is not null && !spec.Sha256.Equals(bot.Sha256, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Executable bot hash mismatch");
            }
            catch (UnauthorizedAccessException) when (OperatingSystem.IsLinux() && spec.Sha256 is not null)
            {
                // Linux execute-only: the administrator must pin the artifact hash in the config.
                bot.Sha256 = spec.Sha256.ToLowerInvariant();
            }
        }
        return bot;
    }
}
