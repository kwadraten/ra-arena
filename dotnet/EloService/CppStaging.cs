using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace RaArenaElo;

/// <summary>
/// Gate for the organizer-controlled C++ staging root. A directory only counts
/// as an official Elo bot when it carries a parseable <c>bot.json</c> declaring
/// <c>language: "cpp"</c>, a <c>schemaVersion: 1</c> build receipt targeting
/// <c>win-x64</c>, and a native Windows x64 <c>bot.exe</c> whose SHA-256 matches
/// the receipt. Unbuilt source directories and bare executables are never official input.
/// The checks mirror RaArena's CppBotArtifact so discovery never admits a bot
/// that the arena itself would refuse to stage.
/// </summary>
public static class CppStaging
{
    public const string Target = "win-x64";
    public const string ExecutableName = "bot.exe";

    public sealed record CppBuildReceipt(int SchemaVersion, string Target, string SourceSha256,
        string BinarySha256, string Toolchain);

    public sealed record CppBotMetadata(string Language, int[] Sides, string[] Sources,
        string? Name = null, string? Version = null);

    private static readonly UTF8Encoding Utf8 = new(false, true);

    // Same strictness as RaArena's Program.Json: camelCase, case-sensitive,
    // unknown members rejected.
    private static readonly JsonSerializerOptions ArtifactJson = new(JsonSerializerDefaults.Web)
    {
        PropertyNameCaseInsensitive = false,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
    };

    /// <summary>
    /// Validates <paramref name="directory"/> as a staged C++ bot. Returns
    /// <see langword="false"/> with the reason when the directory must be
    /// rejected (missing files, parse errors, wrong target, non-native image,
    /// or a hash mismatch).
    /// </summary>
    public static bool TryValidate(string name, string directory, out string? rejection)
    {
        try
        {
            Validate(name, directory);
            rejection = null;
            return true;
        }
        catch (Exception ex) when (ex is InvalidDataException or JsonException or ArgumentException
            or NotSupportedException or IOException or UnauthorizedAccessException)
        {
            rejection = ex.Message;
            return false;
        }
    }

    private static void Validate(string name, string directory)
    {
        if (!ValidName(name))
            throw new InvalidDataException("bot directory name must be 1-32 characters of letters, digits, '-' or '_'");

        RequirePlainDirectory(directory);

        var metadata = ReadJson<CppBotMetadata>(Path.Combine(directory, "bot.json"), 32 * 1024);
        if (metadata.Language != "cpp" || metadata.Sides is not { Length: >= 1 and <= 10 } sides ||
            !ValidSides(sides) || sides.Distinct().Count() != sides.Length ||
            metadata.Sources is not { Length: >= 1 and <= 256 } sources ||
            sources.Any(path => !ValidSource(path)) ||
            sources.Distinct(StringComparer.OrdinalIgnoreCase).Count() != sources.Length ||
            (metadata.Name is not null && !ValidName(metadata.Name)) ||
            !ValidVersion(metadata.Version))
            throw new InvalidDataException("bot.json must declare a staged cpp bot (language, sides, sources)");

        var build = ReadJson<CppBuildReceipt>(Path.Combine(directory, "build.json"), 4096);
        if (build.SchemaVersion != 1 || build.Target != Target || !IsHash(build.SourceSha256) ||
            !IsHash(build.BinarySha256) || string.IsNullOrWhiteSpace(build.Toolchain) ||
            build.Toolchain.Length > 256 || build.Toolchain.Any(char.IsControl) ||
            !build.Toolchain.StartsWith("msvc-", StringComparison.Ordinal))
            throw new InvalidDataException($"build.json must be a schemaVersion 1 build receipt for {Target}");

        string executable = Path.Combine(directory, ExecutableName);
        RequirePlainFile(executable);
        using var input = File.OpenRead(executable);
        if (input.Length > 128 * 1024 * 1024 || !IsNativeWindowsX64Image(input))
            throw new InvalidDataException("bot.exe is not a supported win-x64 native image");
        input.Position = 0;
        string actual = Convert.ToHexString(SHA256.HashData(input)).ToLowerInvariant();
        if (!actual.Equals(build.BinarySha256, StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("bot.exe hash does not match build.json binarySha256");
    }

    private static bool IsNativeWindowsX64Image(Stream file)
    {
        Span<byte> start = stackalloc byte[64];
        if (file.Length < start.Length) return false;
        file.ReadExactly(start);
        if (!start[..2].SequenceEqual("MZ"u8)) return false;
        int offset = BinaryPrimitives.ReadInt32LittleEndian(start[60..]);
        Span<byte> pe = stackalloc byte[26];
        if (offset < 64 || offset > file.Length - pe.Length) return false;
        file.Position = offset;
        file.ReadExactly(pe);
        ushort characteristics = BinaryPrimitives.ReadUInt16LittleEndian(pe[22..]);
        return pe[..4].SequenceEqual("PE\0\0"u8) && BinaryPrimitives.ReadUInt16LittleEndian(pe[4..]) == 0x8664 &&
            BinaryPrimitives.ReadUInt16LittleEndian(pe[20..]) >= 2 &&
            (characteristics & 0x2002) == 0x0002 && BinaryPrimitives.ReadUInt16LittleEndian(pe[24..]) == 0x020b;
    }

    private static T ReadJson<T>(string path, int maxBytes) where T : class
    {
        RequirePlainFile(path);
        var bytes = ReadFile(path, maxBytes);
        using var json = JsonDocument.Parse(bytes);
        if (json.RootElement.ValueKind != JsonValueKind.Object)
            throw new InvalidDataException($"{Path.GetFileName(path)} must contain a JSON object");
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var property in json.RootElement.EnumerateObject())
            if (!seen.Add(property.Name))
                throw new InvalidDataException($"Duplicate key in {Path.GetFileName(path)}");
        return json.RootElement.Deserialize<T>(ArtifactJson)
            ?? throw new InvalidDataException($"Missing {Path.GetFileName(path)} object");
    }

    private static byte[] ReadFile(string path, int maxBytes)
    {
        using var input = File.OpenRead(path);
        if (input.Length > maxBytes) throw new InvalidDataException($"Staged file exceeds {maxBytes} bytes");
        var bytes = new byte[(int)input.Length];
        input.ReadExactly(bytes);
        if (input.ReadByte() != -1) throw new InvalidDataException("Staged file changed while reading");
        return bytes;
    }

    private static void RequirePlainDirectory(string path)
    {
        for (var directory = new DirectoryInfo(path); directory is not null; directory = directory.Parent)
        {
            var attributes = File.GetAttributes(directory.FullName);
            if ((attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != FileAttributes.Directory)
                throw new InvalidDataException("C++ artifacts need a normal staging directory, not a link");
        }
    }

    private static void RequirePlainFile(string path)
    {
        if (!File.Exists(path))
            throw new InvalidDataException($"{Path.GetFileName(path)} is missing");
        if ((File.GetAttributes(path) & (FileAttributes.Directory | FileAttributes.ReparsePoint | FileAttributes.Device)) != 0)
            throw new InvalidDataException("C++ artifact files cannot be links, directories or devices");
    }

    private static bool IsHash(string? value) => value is { Length: 64 } && value.All(char.IsAsciiHexDigit);
    private static bool IsNameChar(char c) => char.IsAsciiLetterOrDigit(c) || c is '_' or '-';
    private static bool ValidName(string? value) => value is { Length: >= 1 and <= 32 } && value.All(IsNameChar);
    private static bool ValidVersion(string? value) => value is null ||
        (value.Length is >= 1 and <= 64 && !value.Any(char.IsControl) && Utf8.GetByteCount(value) <= 256);
    private static bool ValidSides(int[]? value) => value is not null &&
        value.Length is >= 1 and <= 10 && value.All(s => s is >= 0 and <= 9);

    private static bool ValidSource(string? value) => value is { Length: > 4 and <= 240 } &&
        value.EndsWith(".cpp", StringComparison.Ordinal) &&
        value[..^4].Split('/').All(part => part is not ("." or "..") && part.Length != 0 &&
            part.All(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_' or '.') && part[^1] != '.');
}
