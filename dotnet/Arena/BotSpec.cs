using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArena;

internal sealed record BotSpec(string Kind, string Path, string? Entry = null, string[]? Args = null,
    bool Hidden = false, string? Version = null, string? Sha256 = null)
{
    public bool Redact => Hidden || External;
    public bool External => Kind == "exe";
    [JsonIgnore]
    public bool SingleFile { get; init; }

    public static BotSpec Parse(JsonElement value) => value.ValueKind switch
    {
        JsonValueKind.String => new("lua", value.GetString()!) { SingleFile = true },
        JsonValueKind.Object => value.Deserialize<BotSpec>(ConfigJson)!,
        _ => throw new ArgumentException("Bot must be a Lua filename or a bot object"),
    };

    private static readonly JsonSerializerOptions ConfigJson = new(Program.Json)
    {
        IgnoreReadOnlyProperties = true,
    };

    internal static BotSpec FromArgument(string source)
    {
        if (source.TrimStart().StartsWith('{'))
        {
            using var doc = JsonDocument.Parse(source);
            return Parse(doc.RootElement);
        }
        if (System.IO.Path.GetExtension(source).Equals(".json", StringComparison.OrdinalIgnoreCase))
        {
            using var doc = JsonDocument.Parse(File.ReadAllBytes(source));
            BotSpec spec = Parse(doc.RootElement);
            string directory = System.IO.Path.GetDirectoryName(System.IO.Path.GetFullPath(source))!;
            return spec with { Path = System.IO.Path.GetFullPath(spec.Path, directory) };
        }
        return new("lua", source);
    }
}

internal sealed class PreparedBot(BotSpec spec)
{
    public BotSpec Spec { get; } = spec;
    public byte[]? Bytes { get; private set; }
    public BotPayload? PublicSources { get; private set; }
    public string? Sha256 { get; private set; }
    public string? DisplayName { get; set; }
    public string? Version { get; set; } = spec.Version;
    public BotFault? LoadFault { get; private set; }
    public TimeSpan LoadTime { get; private set; }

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
            return new(spec) { LoadFault = BotFault.Create(spec, "timeout", "Bot payload loading timed out") };
        }
        catch (Exception ex) when (spec.External && ex is IOException or UnauthorizedAccessException)
        {
            return new(spec) { LoadFault = BotFault.Create(spec, "crashed", "Executable bot could not be opened") };
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or InvalidDataException or JsonException or
            ArgumentException or NotSupportedException)
        {
            return new(spec) { LoadFault = BotFault.Create(spec, "protocol_error", ex.Message) };
        }
    }

    private static PreparedBot Load(BotSpec spec)
    {
        var bot = new PreparedBot(spec);
        if (spec.External)
        {
            try
            {
                using var exe = File.OpenRead(spec.Path);
                bot.Sha256 = Convert.ToHexString(SHA256.HashData(exe)).ToLowerInvariant();
                if (spec.Sha256 is not null && !spec.Sha256.Equals(bot.Sha256, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Executable bot hash mismatch");
            }
            catch (UnauthorizedAccessException) when (spec.Sha256 is not null)
            {
                // Linux execute-only: the administrator must pin the artifact hash in the config.
                bot.Sha256 = spec.Sha256.ToLowerInvariant();
            }
        }
        else
        {
            var payload = BotSource.Load(spec.Path, spec.Entry, spec.SingleFile);
            if (!spec.Redact) bot.PublicSources = payload;
            bot.Bytes = payload.Encode();
            bot.Sha256 = Hash(payload.DirectoryBot ? bot.Bytes : payload.Sources[payload.Entry]);
            bot.DisplayName = payload.Metadata.Name;
            bot.Version ??= payload.Metadata.Version;
        }
        return bot;
    }

    private static string Hash(byte[] data) => Convert.ToHexString(SHA256.HashData(data)).ToLowerInvariant();
}
