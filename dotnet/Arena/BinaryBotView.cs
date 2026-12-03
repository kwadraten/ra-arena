using System.Buffers;
using System.Buffers.Binary;
using System.Text;

namespace RaArena;

internal sealed class BinaryBotView
{
    private readonly Dictionary<string, ushort> _symbols = new(StringComparer.Ordinal);
    private readonly List<string> _symbolOrder = [];
    private readonly ArrayBufferWriter<byte> _body = new(8192);

    internal static ReadOnlyMemory<byte> Encode(BotView view, byte[] terrain, bool veterancy = false,
                                                bool mapKnowledge = false, bool superweaponTimers = false)
    {
        if (superweaponTimers) mapKnowledge = true;
        var w = new BinaryBotView();
        w.Int(view.Tick);
        w.Int(view.Frame);
        w.Int(view.MaxOrdersPerStep);
        w.Int(view.Rally[0]);
        w.Int(view.Rally[1]);
        w.Byte(view.Economy is null ? 0 : 1);
        if (view.Economy is { } eco)
        {
            w.Int(eco.Credits); w.Int(eco.PowerOutput); w.Int(eco.PowerDrain);
        }
        w.Rows(view.Units, u => w.Unit(u, veterancy || mapKnowledge));
        w.Rows(view.Buildings, w.Unit);
        w.Rows(view.Enemies, w.Unit);
        w.Rows(view.NeutralBuildings, w.Unit);
        w.Rows(view.Actions, a =>
        {
            w.Symbol(a.Id); w.Symbol(a.Kind); w.Symbol(a.Unit); w.Symbol(a.Type);
            w.Symbol(a.Category); w.Symbol(a.Target); w.Optional(a.X); w.Optional(a.Y);
        });
        w.Rows(view.Production, p =>
        {
            w.Symbol(p.Category); w.Symbol(p.Type); w.Symbol(p.State); w.Int(p.Progress); w.Int(p.Queued);
        });
        w.Rows(view.Superweapons, s => { w.Symbol(s.Type); w.Symbol(s.Target); });
        w.Rows(view.Players, p =>
        {
            w.Symbol(p.Name); w.Symbol(p.Country);
            w.Byte((p.Human ? 1 : 0) | (p.Defeated ? 2 : 0) | (p.Own ? 4 : 0));
        });
        if (mapKnowledge)
        {
            w.Rows(view.Allies, u => w.Unit(u, true));
            w.Rows(view.ExploredTerrain, row => { w.Int(row.Y); w.Int(row.X); w.Symbol(row.Cells); });
        }
        if (superweaponTimers)
            w.Rows(view.SuperweaponTimers, timer =>
            {
                w.Symbol(timer.Type); w.Symbol(timer.State); w.Int(timer.FramesRemaining);
            });
        w.Int(terrain.Length);
        w._body.Write(terrain);

        // Symbol IDs follow insertion order. Write the table before its references.
        var table = new ArrayBufferWriter<byte>();
        U16(table, w._symbols.Count);
        foreach (string s in w._symbolOrder)
        {
            int bytes = Encoding.UTF8.GetByteCount(s);
            U16(table, bytes);
            table.Advance(Encoding.UTF8.GetBytes(s, table.GetSpan(bytes)));
        }
        int version = superweaponTimers ? 4 : mapKnowledge ? 3 : veterancy ? 2 : 1;
        var header = Encoding.ASCII.GetBytes(FormattableString.Invariant($"VIEW{version} {table.WrittenCount + w._body.WrittenCount}\n"));
        var wire = new ArrayBufferWriter<byte>(header.Length + table.WrittenCount + w._body.WrittenCount);
        wire.Write(header);
        wire.Write(table.WrittenSpan);
        wire.Write(w._body.WrittenSpan);
        return wire.WrittenMemory;
    }

    private void Unit(BotUnit u) => Unit(u, false);

    private void Unit(BotUnit u, bool veterancy)
    {
        Symbol(u.Id); Symbol(u.Category); Symbol(u.Type); Symbol(u.Mode); Symbol(u.Owner);
        Int(u.X); Int(u.Y); Optional(u.Health); Optional(u.Cargo); Optional(u.Occupants); Optional(u.Capacity);
        Rows(u.Capabilities, Symbol);
        if (veterancy) Optional(u.Veterancy);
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
