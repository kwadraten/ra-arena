using System.Globalization;
using RaArena;

CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
return args.Length == 0 ? await LuaWorker.RunAsync(SealedSlot.OpenEmbedded) : 2;
