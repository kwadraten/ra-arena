using System.Buffers;
using System.Text;

namespace RaArena;

internal static partial class BotProtocol
{
    public static readonly UTF8Encoding Utf8 = new(false, true);
}

// Bounded UTF-8 framing. Keep read-ahead for the next line.
internal sealed class BotPipe(Stream stream)
{
    private readonly byte[] _buffer = new byte[8192];
    private readonly ArrayBufferWriter<byte> _line = new();
    private int _start, _end;

    public async Task<string?> LineAsync(int maxBytes, CancellationToken ct)
    {
        return await LineBytesAsync(maxBytes, ct) is { } line ? BotProtocol.Utf8.GetString(line.Span) : null;
    }

    // The returned memory is valid until the next line read.
    public async ValueTask<ReadOnlyMemory<byte>?> LineBytesAsync(int maxBytes, CancellationToken ct)
    {
        _line.ResetWrittenCount();
        while (await FillAsync(ct))
        {
            int nl = Array.IndexOf(_buffer, (byte)'\n', _start, _end - _start);
            int next = nl < 0 ? _end : nl;
            int count = next - _start;
            if (_line.WrittenCount + count > maxBytes) throw new InvalidDataException("Bot protocol line too long");
            if (nl >= 0 && _line.WrittenCount == 0)
            {
                if (count > 0 && _buffer[next - 1] == '\r') count--;
                var bytes = _buffer.AsMemory(_start, count);
                _start = next + 1;
                return bytes;
            }
            _line.Write(_buffer.AsSpan(_start, count));
            _start = next;
            if (nl < 0) continue;
            _start++;
            return _line.WrittenSpan[^1] == '\r' ? _line.WrittenMemory[..^1] : _line.WrittenMemory;
        }
        if (_line.WrittenCount != 0) throw new InvalidDataException("Unterminated bot protocol line");
        return null;
    }

    private async ValueTask<bool> FillAsync(CancellationToken ct)
    {
        if (_start < _end) return true;
        _start = 0;
        _end = await stream.ReadAsync(_buffer.AsMemory(), ct);
        return _end != 0;
    }
}
