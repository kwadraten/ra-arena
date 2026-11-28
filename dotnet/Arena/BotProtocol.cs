using System.Text;

namespace RaArena;

internal sealed record BotSuperWeapon(string Type, string Target);

internal static class BotProtocol
{
    public const int Version = 2;
    public const int ObservationBytes = 1024 * 1024;
    public const int ReplyBytes = 4096;
    public const int ReplyBytesV2 = 16 * 1024;
    // Private trusted Lua worker: 4 KiB of log strings can expand up to sixfold in JSON.
    public const int TracedLuaReplyBytes = 48 * 1024;
    public static readonly UTF8Encoding Utf8 = new(false, true);

    public static bool IsCategory(string? value) => value is "runtime_error" or "timeout" or "cpu_limit"
        or "invalid_action" or "protocol_error" or "crashed";

    internal static string? ParameterShape(string kind) => kind switch
    {
        "stop" or "scatter" or "guard" or "primary_factory" or "power_toggle" => "self",
        "move" or "attack_move" or "guard_cell" or "set_rally" => "cell",
        "move_target" or "attack_move_target" or "guard_target" or "enter" or "garrison" or "plant_c4" or "recycle" or "set_archive" => "object",
        _ => null,
    };
}

// Bounded UTF-8 framing. Keep read-ahead for the next frame, including binary startup payloads.
internal sealed class BotPipe(Stream stream)
{
    private readonly byte[] _buffer = new byte[8192];
    private int _start, _end;

    public async Task<string?> LineAsync(int maxBytes, CancellationToken ct)
    {
        using var line = new MemoryStream();
        while (await FillAsync(ct))
        {
            int nl = Array.IndexOf(_buffer, (byte)'\n', _start, _end - _start);
            int next = nl < 0 ? _end : nl;
            int count = next - _start;
            if (line.Length + count > maxBytes) throw new InvalidDataException("Bot protocol line too long");
            if (nl >= 0 && line.Length == 0)
            {
                if (count > 0 && _buffer[next - 1] == '\r') count--;
                string text = BotProtocol.Utf8.GetString(_buffer, _start, count);
                _start = next + 1;
                return text;
            }
            line.Write(_buffer, _start, count);
            _start = next;
            if (nl < 0) continue;
            _start++;
            int length = (int)line.Length;
            byte[] bytes = line.GetBuffer();
            if (length > 0 && bytes[length - 1] == '\r') length--;
            return BotProtocol.Utf8.GetString(bytes, 0, length);
        }
        if (line.Length != 0) throw new InvalidDataException("Unterminated bot protocol line");
        return null;
    }

    public async Task<byte[]> BytesAsync(int size, CancellationToken ct)
    {
        var bytes = new byte[size];
        int offset = 0;
        while (offset < size && await FillAsync(ct))
        {
            int count = Math.Min(size - offset, _end - _start);
            _buffer.AsSpan(_start, count).CopyTo(bytes.AsSpan(offset));
            _start += count;
            offset += count;
        }
        return offset == size ? bytes : throw new EndOfStreamException("Incomplete bot payload");
    }

    private async ValueTask<bool> FillAsync(CancellationToken ct)
    {
        if (_start < _end) return true;
        _start = 0;
        _end = await stream.ReadAsync(_buffer.AsMemory(), ct);
        return _end != 0;
    }
}
