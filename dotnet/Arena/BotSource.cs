using System.Text;
using System.Text.Json;

namespace RaArena;

internal static class BotSource
{
    public static BotPayload Load(string path, string? entry = null, bool singleFile = false)
    {
        var files = new SortedDictionary<string, byte[]>(StringComparer.Ordinal);
        if (!Directory.Exists(path))
        {
            if (!Path.GetExtension(path).Equals(".lua", StringComparison.OrdinalIgnoreCase) || entry is not null)
                throw new InvalidDataException("A single-file bot needs a .lua path and no entry override");
            RejectLink(path);
            byte[] bytes = ReadFile(path, BotPayload.FileBytes);
            if (bytes.Length == 0) throw new InvalidDataException("Lua script is empty");
            files.Add("main.lua", bytes);
            return new(new(null, null, null, null), "main.lua", false, files);
        }
        if (singleFile) throw new InvalidDataException("String bot entries must point to a single Lua file");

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

    public static byte[] ReadFile(string path, int maxBytes)
    {
        using var input = File.OpenRead(path);
        if (input.Length > maxBytes) throw new InvalidDataException($"Bot input exceeds {maxBytes} bytes");
        var bytes = new byte[(int)input.Length];
        input.ReadExactly(bytes);
        if (input.ReadByte() != -1) throw new InvalidDataException("Bot input changed while reading");
        return bytes;
    }

    public static void Pack(BotPayload payload, string target)
    {
        // Resolve aliases by physical file, including foo/init.lua -> foo and foo.init.
        var code = new StringBuilder("""
            return (function(__ra_modules, __ra_entry)
            local __ra_cache, __ra_loading, __ra_failed = {}, {}, {}
            local __ra_type, __ra_match, __ra_gsub, __ra_find, __ra_error, __ra_pcall =
              type, string.match, string.gsub, string.find, error, pcall
            function require(name)
              if __ra_type(name) ~= 'string' or #name > 240 or not __ra_match(name, '^[A-Za-z0-9_.%-]+$')
                or __ra_find(name, '..', 1, true) or __ra_match(name, '^%.') or __ra_match(name, '%.$') then
                __ra_error('invalid module name')
              end
              local stem = __ra_gsub(name, '%.', '/')
              local path = stem .. '.lua'
              if not __ra_modules[path] then path = stem .. '/init.lua' end
              local f = __ra_modules[path]
              if not f then __ra_error('module not found') end
              if __ra_loading[path] then __ra_error('cyclic module dependency') end
              if __ra_failed[path] then __ra_error('module previously failed') end
              if __ra_cache[path] ~= nil then return __ra_cache[path] end
              __ra_loading[path] = true
              local ok, v = __ra_pcall(f)
              __ra_loading[path] = nil
              if not ok then __ra_failed[path] = true; __ra_error(v, 0) end
              if v == nil then v = true end
              __ra_cache[path] = v
              return v
            end
            __ra_loading[__ra_entry] = true
            local __ra_decide = __ra_modules[__ra_entry]()
            __ra_loading[__ra_entry] = nil
            __ra_cache[__ra_entry] = __ra_decide
            return __ra_decide
            end)({

            """);
        // Module functions are arguments outside the loader's scope; its tables aren't visible to sources.
        foreach (var path in payload.Sources.Keys)
        {
            code.Append("[\"").Append(path).Append("\"] = function(...)\n")
                .Append(payload.Text(path)).Append("\nend,\n");
        }
        code.Append("}, \"").Append(payload.Entry).Append("\")\n");
        byte[] bytes = BotProtocol.Utf8.GetBytes(code.ToString());
        if (bytes.Length > BotPayload.FileBytes) throw new InvalidDataException("Packed Lua exceeds the 128 KiB single-file limit");
        using var output = new FileStream(target, FileMode.CreateNew, FileAccess.Write);
        output.Write(bytes);
    }
}
