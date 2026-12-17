using System.Buffers.Binary;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text.Json;

namespace RaArena;

// This is a staged build receipt, not proof of origin. The organizer controls
// the staging root and imports receipts and executables from its build workers.
internal sealed record CppBuildReceipt(int SchemaVersion, string Target, string SourceSha256,
    string BinarySha256, string Toolchain, string? SdkSha256 = null, string? DefinitionSha256 = null);

internal sealed record CppSubmissionMetadata(string Language, int[] Sides, string[] Sources,
    string? Name = null, string? Version = null);

internal sealed record CppBotArtifact(string Executable, CppBuildReceipt Build, CppSubmissionMetadata Metadata,
    string ReceiptSha256)
{
    internal static string Target => (OperatingSystem.IsWindows(), OperatingSystem.IsLinux(),
        RuntimeInformation.ProcessArchitecture) switch
    {
        (true, _, Architecture.X64) => "win-x64",
        (_, true, Architecture.X64) => "linux-x64",
        _ => throw new PlatformNotSupportedException("C++ bot artifacts require Windows x64 or Linux x64"),
    };

    internal static bool IsRankedToolchain(string target, string toolchain) => target switch
    {
        "linux-x64" => toolchain.StartsWith("g++-", StringComparison.Ordinal) ||
                       toolchain.StartsWith("clang++-", StringComparison.Ordinal),
        "win-x64" => toolchain.StartsWith("msvc-", StringComparison.Ordinal),
        _ => false,
    };

    internal static CppSubmissionMetadata LoadMetadata(string directory)
    {
        RequirePlainDirectory(directory);
        var metadata = ReadJson<CppSubmissionMetadata>(Path.Combine(directory, "bot.json"), 32 * 1024, out _);
        if (metadata.Language != "cpp" || metadata.Sides is not { Length: >= 1 and <= 10 } sides ||
            !BotMetadata.ValidSides(sides) || sides.Distinct().Count() != sides.Length ||
            metadata.Sources is not { Length: >= 1 and <= 256 } sources ||
            sources.Any(path => !ValidSource(path)) ||
            sources.Distinct(StringComparer.OrdinalIgnoreCase).Count() != sources.Length ||
            (metadata.Name is not null && !BotMetadata.ValidName(metadata.Name)) ||
            !BotMetadata.ValidVersion(metadata.Version))
            throw new InvalidDataException("Invalid C++ bot.json metadata");
        return metadata;
    }

    internal static CppBotArtifact Load(string directory, string? pinnedHash = null)
    {
        var metadata = LoadMetadata(directory);
        string target = Target;
        var build = ReadJson<CppBuildReceipt>(Path.Combine(directory, "build.json"), 4096, out string receiptSha256);
        if (build.SchemaVersion != 1 || build.Target != target || !IsHash(build.SourceSha256) ||
            ((build.SdkSha256 is not null || build.DefinitionSha256 is not null) &&
                (!IsHash(build.SdkSha256) || !IsHash(build.DefinitionSha256))) ||
            !IsHash(build.BinarySha256) || string.IsNullOrWhiteSpace(build.Toolchain) ||
            build.Toolchain.Length > 256 || build.Toolchain.Any(char.IsControl))
            throw new InvalidDataException($"Invalid C++ build receipt (expected {target})");

        string executable = Path.Combine(directory, target == "win-x64" ? "bot.exe" : "bot");
        RequirePlainFile(executable);
        using var input = File.OpenRead(executable);
        if (input.Length > 128 * 1024 * 1024 || !IsNativeX64Image(input, target))
            throw new InvalidDataException($"C++ executable is not a supported {target} image");
        input.Position = 0;
        string actual = Convert.ToHexString(SHA256.HashData(input)).ToLowerInvariant();
        if (!actual.Equals(build.BinarySha256, StringComparison.OrdinalIgnoreCase) ||
            (pinnedHash is not null && !actual.Equals(pinnedHash, StringComparison.OrdinalIgnoreCase)))
            throw new InvalidDataException("C++ executable hash mismatch");
        return new(executable, build with { BinarySha256 = actual }, metadata, receiptSha256);
    }

    private static bool IsNativeX64Image(Stream file, string target)
    {
        if (target == "win-x64") return global::RaArena.Build.WinX64BotImage.IsNative(file);
        Span<byte> start = stackalloc byte[64];
        if (file.Length < start.Length) return false;
        file.ReadExactly(start);
        return start[..6].SequenceEqual("\u007fELF\u0002\u0001"u8) &&
            BinaryPrimitives.ReadUInt16LittleEndian(start[16..]) is 2 or 3 &&
            BinaryPrimitives.ReadUInt16LittleEndian(start[18..]) == 0x3e;
    }

    private static T ReadJson<T>(string path, int maxBytes, out string digest) where T : class
    {
        RequirePlainFile(path);
        var bytes = BoundedFile.ReadAllBytes(path, maxBytes);
        digest = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        using var json = JsonDocument.Parse(bytes);
        if (json.RootElement.ValueKind != JsonValueKind.Object)
            throw new InvalidDataException("C++ artifact metadata must be an object");
        var seen = new HashSet<string>(StringComparer.Ordinal);
        foreach (var property in json.RootElement.EnumerateObject())
            if (!seen.Add(property.Name)) throw new InvalidDataException("Duplicate key in C++ artifact metadata");
        return json.RootElement.Deserialize<T>(Program.Json) ?? throw new InvalidDataException("Missing C++ artifact metadata");
    }

    private static void RequirePlainDirectory(string path)
    {
        for (DirectoryInfo? directory = new(path); directory is not null; directory = directory.Parent)
        {
            var attributes = File.GetAttributes(directory.FullName);
            if ((attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) != FileAttributes.Directory)
                throw new InvalidDataException("C++ artifacts need a normal staging directory, not a link");
        }
    }

    private static void RequirePlainFile(string path)
    {
        if ((File.GetAttributes(path) & (FileAttributes.Directory | FileAttributes.ReparsePoint | FileAttributes.Device)) != 0)
            throw new InvalidDataException("C++ artifact files cannot be links, directories or devices");
    }

    private static bool IsHash(string? value) => value is { Length: 64 } && value.All(char.IsAsciiHexDigit);

    private static bool ValidSource(string? value) => value is { Length: > 4 and <= 240 } &&
        value.EndsWith(".cpp", StringComparison.Ordinal) &&
        value[..^4].Split('/').All(part => part is not ("." or "..") && part.Length != 0 &&
            part.All(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_' or '.') && part[^1] != '.');
}
