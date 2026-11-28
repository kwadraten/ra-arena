using System.Buffers.Binary;

namespace RaArena;

internal static class SealedSlot
{
    // Must match the MSBuild resource generator in SealedBot.csproj.
    private static ReadOnlySpan<byte> Head => "RAARENA_SEALED_SLOT_BEGIN_v1!"u8;
    private static ReadOnlySpan<byte> Tail => "RAARENA_SEALED_SLOT_END_v1!"u8;

    public static BotPayload OpenEmbedded()
    {
        using var resource = typeof(SealedSlot).Assembly.GetManifestResourceStream("RaArena.SealedSlot")
            ?? throw new InvalidDataException("Missing sealed bot resource");
        Span<byte> header = stackalloc byte[Head.Length + 4];
        resource.ReadExactly(header);
        int count = BinaryPrimitives.ReadInt32LittleEndian(header[Head.Length..]);
        if (!header[..Head.Length].SequenceEqual(Head) || count is < 1 or > BotPayload.MaxBytes)
            throw new InvalidDataException("Unsealed or invalid bot executable");
        var data = new byte[count];
        resource.ReadExactly(data);
        return SealedPayload.Open(data);
    }

    public static void Fill(byte[] stub, byte[] payload)
    {
        int index = 0, slot = -1;
        while (index < stub.Length)
        {
            int found = stub.AsSpan(index).IndexOf(Head);
            if (found < 0) break;
            index += found + Head.Length;
            const int reserve = 4 + BotPayload.MaxBytes;
            if (stub.Length - index < reserve + Tail.Length ||
                !stub.AsSpan(index + reserve, Tail.Length).SequenceEqual(Tail) ||
                stub.AsSpan(index, reserve).ContainsAnyExcept((byte)0)) continue;
            if (slot != -1) throw new InvalidDataException("Ambiguous sealed bot stub resource");
            slot = index;
        }
        if (slot == -1) throw new InvalidDataException("Sealed bot stub has no empty v1 slot; publish the Native AOT stub");
        BinaryPrimitives.WriteInt32LittleEndian(stub.AsSpan(slot), payload.Length);
        payload.CopyTo(stub, slot + 4);
    }
}
