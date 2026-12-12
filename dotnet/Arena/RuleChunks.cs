using System.Security.Cryptography;

namespace RaArena;

// Private, seat-local rule payload. Never expose partial updates to the cache.
internal static class RuleChunks
{
    internal static async Task<byte[]> ReadAsync(string header, int seat,
        Func<int, CancellationToken, Task<string>> readLine, CancellationToken ct)
    {
        const int size = BotProtocol.RuleChunkBytes;
        var fields = header.Split(' ');
        if (fields.Length != 5 || fields[0] != "RULESET" || fields[1] != seat.ToString() ||
            !int.TryParse(fields[2], out int length) || fields[2] != length.ToString() ||
            length <= size || length > size * BotProtocol.MaxRuleParts ||
            fields[3] != ((length + size - 1) / size).ToString() || fields[4].Length != 64 ||
            !fields[4].All(char.IsAsciiHexDigitLower))
            throw new InvalidDataException("Invalid VERA rule set header");
        byte[] buffer = new byte[length];
        for (int offset = 0; offset < length; offset += size)
        {
            string prefix = $"RULEPART {seat} {offset / size} ";
            int hexLength = 2 * Math.Min(size, length - offset);
            string line = await readLine(prefix.Length + hexLength, ct);
            if (line.Length != prefix.Length + hexLength || !line.StartsWith(prefix, StringComparison.Ordinal) ||
                !line.Skip(prefix.Length).All(char.IsAsciiHexDigitLower))
                throw new InvalidDataException("Unexpected VERA rule part");
            Convert.FromHexString(line.AsSpan(prefix.Length)).CopyTo(buffer, offset);
        }
        if (!string.Equals(Convert.ToHexString(SHA256.HashData(buffer)), fields[4], StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("VERA rule digest mismatch");
        return buffer;
    }
}
