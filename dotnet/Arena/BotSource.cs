using System.Text;
using System.Text.Json;

namespace RaArena;

internal static class BotSource
{
    public static BotPayload Load(string path, string? entry = null)
    {
        var files = new SortedDictionary<string, byte[]>(StringComparer.Ordinal);
        if (!Directory.Exists(path))
            throw new InvalidDataException("Lua bots must be a directory containing main.lua (single-file bots are disabled)");

        RejectLink(path);
        int total = 0;
        BotMetadata metadata = new(null, null, null, null);
        Visit(path, "");
        return new(metadata, entry ?? metadata.Entry ?? "main.lua", true, files);

        void Visit(string dir, string prefix)
        {
            foreach (string child in Directory.EnumerateFileSystemEntries(dir))
            {
                var attributes = RejectLink(child);
                string name = Path.GetFileName(child);
                string relative = prefix + name;
                if ((attributes & FileAttributes.Directory) != 0)
                {
                    if (!BotMetadata.ValidSegment(name) || relative.Length >= BotPayload.PathBytes)
                        throw new InvalidDataException("Invalid Lua bot directory name");
                    Visit(child, relative + "/");
                }
                else if (relative == "bot.json")
                {
                    var text = BotProtocol.Utf8.GetString(ReadFile(child, 4096)).TrimStart('\uFEFF');
                    metadata = JsonSerializer.Deserialize<BotMetadata>(text, Program.Json)
                        ?? throw new InvalidDataException("Missing bot.json object");
                }
                else if (name.EndsWith(".lua", StringComparison.Ordinal))
                {
                    if (files.Count >= BotPayload.FileCount || !BotPayload.ValidPath(relative))
                        throw new InvalidDataException("Invalid Lua module name or too many Lua files");
                    byte[] data = ReadFile(child, BotPayload.FileBytes);
                    total += data.Length;
                    if (total > BotPayload.TotalBytes) throw new InvalidDataException("Lua modules exceed 1 MiB");
                    files.Add(relative, data);
                }
            }
        }
    }

    private static FileAttributes RejectLink(string path)
    {
        var attributes = File.GetAttributes(path);
        if ((attributes & FileAttributes.ReparsePoint) != 0)
            throw new InvalidDataException("Lua bots cannot include symlinks or reparse points");
        return attributes;
    }

    public static int[]? LoadDeclaredSides(string path)
    {
        if (!Directory.Exists(path)) return null;
        string metaPath = Path.Combine(path, "bot.json");
        if (!File.Exists(metaPath)) return null;
        var text = BotProtocol.Utf8.GetString(ReadFile(metaPath, 4096)).TrimStart('\uFEFF');
        var metadata = JsonSerializer.Deserialize<BotMetadata>(text, Program.Json)
            ?? throw new InvalidDataException("Missing bot.json object");
        if (!BotMetadata.ValidSides(metadata.Sides))
            throw new InvalidDataException("Invalid bot sides metadata (must be non-empty array of 0..9)");
        return metadata.Sides;
    }

    public static byte[] ReadFile(string path, int maxBytes)
    {
        using var input = File.OpenRead(path);
        if (input.Length > maxBytes) throw new InvalidDataException($"Bot input exceeds {maxBytes} bytes");
        var bytes = new byte[(int)input.Length];
        input.ReadExactly(bytes);
        if (input.ReadByte() != -1) throw new InvalidDataException("Bot input changed while reading");
        return bytes;
    }
}
