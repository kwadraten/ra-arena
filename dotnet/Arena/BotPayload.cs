using System.IO.Compression;
using System.Security.Cryptography;

namespace RaArena;

internal sealed record BotMetadata(string? Name, string? Version, string? Entry, int? Sdk, int[]? Sides = null)
{
    public static bool ValidName(string? value) => value is { Length: >= 1 and <= 32 } && value.All(IsNameChar);
    public static bool ValidVersion(string? value) => value is null ||
        (value.Length is >= 1 and <= 64 && !value.Any(char.IsControl) && BotProtocol.Utf8.GetByteCount(value) <= 256);
    public static bool ValidSides(int[]? value) => value is null ||
        (value.Length is >= 1 and <= 10 && value.All(s => s is >= 0 and <= 9));
    public static bool ValidSegment(string value) => value.Length > 0 && value.All(IsNameChar);
    private static bool IsNameChar(char c) => char.IsAsciiLetterOrDigit(c) || c is '_' or '-';
}

internal sealed class BotPayload
{
    public const int FileBytes = 128 * 1024;
    public const int FileCount = 256;
    public const int TotalBytes = 1024 * 1024;
    public const int PathBytes = 240;
    public const int MaxBytes = 1280 * 1024;
    public const int SdkVersion = 6;

    public BotMetadata Metadata { get; }
    public string Entry { get; }
    public bool DirectoryBot { get; }
    public IReadOnlyDictionary<string, byte[]> Sources { get; }

    public BotPayload(BotMetadata metadata, string entry, bool directoryBot, SortedDictionary<string, byte[]> sources)
    {
        if (metadata.Name is not null && !BotMetadata.ValidName(metadata.Name) ||
            !BotMetadata.ValidVersion(metadata.Version) ||
            !BotMetadata.ValidSides(metadata.Sides))
            throw new InvalidDataException("Invalid bot name, version, or sides metadata");
        if (metadata.Sdk is < 1 or > SdkVersion) throw new InvalidDataException($"Bot requires unsupported SDK (available: {SdkVersion})");
        if (!ValidPath(entry) || !sources.ContainsKey(entry)) throw new InvalidDataException("Lua bot entry not found");
        if (!directoryBot) throw new InvalidDataException("Single-file Lua bots are disabled; use a bot directory");
        if (sources.Count is < 1 or > FileCount ||
            sources.Values.Sum(b => (long)b.Length) > TotalBytes)
            throw new InvalidDataException("Lua bot exceeds the module count or size limit");
        foreach (var (path, bytes) in sources)
        {
            if (!ValidPath(path) || bytes.Length > FileBytes) throw new InvalidDataException("Invalid Lua module path or size");
            _ = BotProtocol.Utf8.GetCharCount(bytes);
        }
        Metadata = metadata with { Entry = null };
        Entry = entry;
        DirectoryBot = directoryBot;
        Sources = new System.Collections.ObjectModel.ReadOnlyDictionary<string, byte[]>(sources);
    }

    public static bool ValidPath(string path) => path.Length is > 4 and <= PathBytes &&
        path.EndsWith(".lua", StringComparison.Ordinal) && path[..^4].Split('/').All(BotMetadata.ValidSegment);

    public string Text(string path) => BotProtocol.Utf8.GetString(Sources[path]).TrimStart('\uFEFF');

    public byte[] Encode()
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, BotProtocol.Utf8);
        writer.Write("RALUA001"u8);
        writer.Write(DirectoryBot);
        writer.Write(Metadata.Name ?? "");
        writer.Write(Metadata.Version ?? "");
        writer.Write(Metadata.Sdk ?? 0);
        writer.Write(Entry);
        writer.Write(Sources.Count);
        foreach (var (path, bytes) in Sources)
        {
            writer.Write(path);
            writer.Write(bytes.Length);
            writer.Write(bytes);
        }
        return stream.ToArray();
    }

    public static BotPayload Decode(byte[] bytes)
    {
        if (bytes.Length > MaxBytes) throw new InvalidDataException("Oversized Lua payload");
        using var stream = new MemoryStream(bytes, writable: false);
        using var reader = new BinaryReader(stream, BotProtocol.Utf8);
        if (!reader.ReadBytes(8).AsSpan().SequenceEqual("RALUA001"u8)) throw new InvalidDataException("Unknown Lua payload format");
        bool directory = reader.ReadBoolean();
        string name = reader.ReadString(), version = reader.ReadString();
        int sdk = reader.ReadInt32();
        string entry = reader.ReadString();
        int count = reader.ReadInt32();
        if (count is < 1 or > FileCount) throw new InvalidDataException("Invalid Lua module count");
        var sources = new SortedDictionary<string, byte[]>(StringComparer.Ordinal);
        for (int i = 0; i < count; i++)
        {
            string path = reader.ReadString();
            int size = reader.ReadInt32();
            if (size is < 0 or > FileBytes || size > stream.Length - stream.Position ||
                !sources.TryAdd(path, reader.ReadBytes(size)))
                throw new InvalidDataException("Invalid Lua module record");
        }
        if (stream.Position != stream.Length) throw new InvalidDataException("Unexpected data after Lua payload");
        return new(new(name == "" ? null : name, version == "" ? null : version, null, sdk == 0 ? null : sdk), entry, directory, sources);
    }
}

// Internal format for the executable's embedded resource, not a deployable file.
internal static class SealedPayload
{
    private static ReadOnlySpan<byte> Magic => "RAEXE001"u8;
    private const int Header = 8 + 32 + 12 + 16; // magic, AES-256 key, nonce, authentication tag

    public static byte[] Seal(BotPayload payload)
    {
        using var packed = new MemoryStream();
        using (var zip = new BrotliStream(packed, CompressionLevel.Optimal, leaveOpen: true)) zip.Write(payload.Encode());
        byte[] bytes = new byte[checked(Header + (int)packed.Length)];
        var data = bytes.AsSpan();
        Magic.CopyTo(data);
        RandomNumberGenerator.Fill(data[8..52]);
        using var aes = new AesGcm(data[8..40], 16);
        aes.Encrypt(data[40..52], packed.GetBuffer().AsSpan(0, (int)packed.Length), data[Header..], data[52..Header], Magic);
        if (bytes.Length > BotPayload.MaxBytes) throw new InvalidDataException("Oversized sealed payload");
        return bytes;
    }

    public static BotPayload Open(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length <= Header || bytes.Length > BotPayload.MaxBytes || !bytes[..8].SequenceEqual(Magic))
            throw new InvalidDataException("Invalid sealed payload header");
        var packed = new byte[bytes.Length - Header];
        using (var aes = new AesGcm(bytes[8..40], 16))
            aes.Decrypt(bytes[40..52], bytes[Header..], bytes[52..Header], packed, Magic);
        using var zip = new BrotliStream(new MemoryStream(packed, writable: false), CompressionMode.Decompress);
        var raw = new byte[BotPayload.MaxBytes + 1];
        int size = zip.ReadAtLeast(raw, raw.Length, false);
        if (size > BotPayload.MaxBytes) throw new InvalidDataException("Oversized decompressed bot payload");
        return BotPayload.Decode(raw[..size]);
    }
}
