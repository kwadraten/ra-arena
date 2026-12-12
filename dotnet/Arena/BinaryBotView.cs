using System.Buffers;
using System.Buffers.Binary;
using System.Text;

namespace RaArena;

internal sealed partial class BinaryBotView
{
    private readonly Dictionary<string, ushort> _symbols = new(StringComparer.Ordinal);
    private readonly List<string> _symbolOrder = [];
    private readonly ArrayBufferWriter<byte> _body = new(8192);

    internal static ReadOnlyMemory<byte> Encode(BotView view, byte[] terrain, bool veterancy = false,
                                                bool mapKnowledge = false, bool superweaponTimers = false)
    {
        int version = superweaponTimers ? 4 : mapKnowledge ? 3 : veterancy ? 2 : 1;
        return EncodeVersion(view, terrain, version);
    }

    internal static ReadOnlyMemory<byte> EncodeVersion(BotView view, byte[] terrain, int version)
    {
        var w = new BinaryBotView();
        w.WriteBody(view, terrain, version);

        // Symbol IDs follow insertion order. Write the table before its references.
        var table = new ArrayBufferWriter<byte>();
        U16(table, w._symbols.Count);
        foreach (string s in w._symbolOrder)
        {
            int bytes = Encoding.UTF8.GetByteCount(s);
            U16(table, bytes);
            table.Advance(Encoding.UTF8.GetBytes(s, table.GetSpan(bytes)));
        }
        var header = Encoding.ASCII.GetBytes(FormattableString.Invariant($"VIEW{version} {table.WrittenCount + w._body.WrittenCount}\n"));
        var wire = new ArrayBufferWriter<byte>(header.Length + table.WrittenCount + w._body.WrittenCount);
        wire.Write(header);
        wire.Write(table.WrittenSpan);
        wire.Write(w._body.WrittenSpan);
        return wire.WrittenMemory;
    }

    private void Rows<T>(T[]? rows, Action<T> write)
    {
        U16(_body, rows?.Length ?? ushort.MaxValue);
        if (rows is not null)
            foreach (var row in rows) write(row);
    }

    private void Symbol(string? value)
    {
        if (value is null) { U16(_body, 0); return; }
        if (!_symbols.TryGetValue(value, out ushort id))
        {
            id = checked((ushort)(_symbols.Count + 1));
            _symbols.Add(value, id);
            _symbolOrder.Add(value);
        }
        U16(_body, id);
    }

    private void Optional(int? value) => Int(value ?? int.MinValue);
    private void Int(int value)
    {
        BinaryPrimitives.WriteInt32LittleEndian(_body.GetSpan(4), value);
        _body.Advance(4);
    }
    private void Byte(int value)
    {
        _body.GetSpan(1)[0] = (byte)value;
        _body.Advance(1);
    }
    private static void U16(ArrayBufferWriter<byte> buffer, int value)
    {
        BinaryPrimitives.WriteUInt16LittleEndian(buffer.GetSpan(2), checked((ushort)value));
        buffer.Advance(2);
    }
}
