// Generated from protocol/transport/{view,grid}.toml and protocol/types.toml. Do not edit.
using System.Buffers;

namespace RaArena;

internal static partial class TerrainBitmap
{
    private const int Side = 512;
    private const int MaxSamples = 4096;
    private const int TokenMax = 23;
    private const int MaxKind = 11;
    private const int Kind = 15;
    private const int HasGems = 16;
    private const int Gems = 32;
    private const int Object = 64;
    private const int Overlay = 128;
}

internal sealed partial class BinaryBotView
{
    private void WriteProductionJob(ProductionJob row)
    {
        Symbol(row.JobId);
        Symbol(row.Category);
        Symbol(row.Type);
        Int(row.StartFrame);
        Symbol(row.State);
        Rows(row.Products, Symbol);
        Optional(row.Tick);
        Optional(row.Index);
    }

    private void WriteIdentityEvent(IdentityEvent row)
    {
        Symbol(row.Kind);
        Int(row.Frame);
        Symbol(row.FromId);
        Symbol(row.ToId);
        Symbol(row.Cause);
    }

    private void WritePublicTimer(PublicTimer row)
    {
        Symbol(row.Player);
        Symbol(row.Type);
        Int(row.DisplaySecondsRemaining);
    }

    private void WriteVisibleProjectile(VisibleProjectile row)
    {
        Int(row.X);
        Int(row.Y);
        Int(row.Z);
    }

    private void WriteEconomy(Economy row)
    {
        Int(row.Credits);
        Int(row.PowerOutput);
        Int(row.PowerDrain);
    }

    private void WriteBotUnit(BotUnit row, bool veterancy, bool unitState)
    {
        Symbol(row.Id);
        Symbol(row.Category);
        Symbol(row.Type);
        Symbol(row.Mode);
        Symbol(row.Owner);
        Int(row.X);
        Int(row.Y);
        Optional(row.Health);
        Optional(row.Cargo);
        Optional(row.Occupants);
        Optional(row.Capacity);
        Rows(row.Capabilities, Symbol);
        if (veterancy) Optional(row.Veterancy);
        if (unitState) Optional(row.PassengerSizeUsed);
        if (unitState) Symbol(row.Mission);
        if (unitState) Byte(row.Moving switch { true => 1, false => 0, null => 2 });
        if (unitState) Optional(row.DestinationX);
        if (unitState) Optional(row.DestinationY);
        if (unitState) Optional(row.Ammo);
        if (unitState) Optional(row.MaxAmmo);
        if (unitState) Byte(row.Reloading switch { true => 1, false => 0, null => 2 });
        if (unitState) Rows(row.Passengers, Symbol);
    }

    private void WriteBotAction(BotAction row)
    {
        Symbol(row.Id);
        Symbol(row.Kind);
        Symbol(row.Unit);
        Symbol(row.Type);
        Symbol(row.Category);
        Symbol(row.Target);
        Optional(row.X);
        Optional(row.Y);
    }

    private void WriteProduction(Production row)
    {
        Symbol(row.Category);
        Symbol(row.Type);
        Symbol(row.State);
        Int(row.Progress);
        Int(row.Queued);
    }

    private void WriteBotSuperWeapon(BotSuperWeapon row)
    {
        Symbol(row.Type);
        Symbol(row.Target);
    }

    private void WriteBotPlayer(BotPlayer row)
    {
        Symbol(row.Name);
        Symbol(row.Country);
        Byte((row.Human ? 1 : 0) | (row.Defeated ? 2 : 0) | (row.Own ? 4 : 0));
    }

    private void WriteExploredRow(ExploredRow row)
    {
        Int(row.Y);
        Int(row.X);
        Symbol(row.Cells);
    }

    private void WriteBotSuperWeaponTimer(BotSuperWeaponTimer row)
    {
        Symbol(row.Type);
        Symbol(row.State);
        Int(row.FramesRemaining);
    }

    internal static bool RequiresJson(BotView view) =>
        view.MatchInfo is not null || view.OrderResults is not null || view.Placeable is not null || view.TerrainStatus is not null || view.Obstacles is not null ||
        view.Terrain.Any(c => c.Height is not null || c.BridgeDeck is not null || c.Obstructed is not null || c.Passable is not null || c.Zones is not null || c.Ore is not null || c.SiteFlags is not null || c.DeckZone is not null) ||
        view.Units.Concat(view.Buildings).Concat(view.Enemies).Concat(view.NeutralBuildings).Concat(view.Allies ?? []).Any(u => u.WeaponReady is not null || u.Target is not null || u.TargetX is not null || u.TargetY is not null || u.TargetInRange is not null || u.CanFireAtTarget is not null || u.Online is not null || u.UnderConstruction is not null || u.Deployed is not null || u.Cloaked is not null || u.Parasite is not null || u.Facing is not null || u.TurretFacing is not null || u.Experience is not null || u.ExperienceBits is not null);

    internal static bool Supports(BotView view, int version) =>
        (version >= 7 || view.IdentityEvents is null && view.ProductionJobs is null && !view.Buildings.Any(u => u.Passengers is not null)) &&
        (version >= 6 || !view.Units.Any(u => u.PassengerSizeUsed is not null || u.Mission is not null || u.Moving is not null || u.DestinationX is not null || u.DestinationY is not null || u.Ammo is not null || u.MaxAmmo is not null || u.Reloading is not null || u.Passengers is not null)) &&
        (view.ExploredTerrain is null || version >= 3) &&
        (view.EnemyProjectiles is not { Length: > 0 } || version >= 5) &&
        (view.EnemySuperweaponTimers is not { Length: > 0 } || version >= 5) &&
        (view.SuperweaponTimers is not { Length: > 0 } || version >= 4);

    private void WriteBody(BotView view, byte[] terrain, int version)
    {
        Int(view.Tick);
        Int(view.Frame);
        Int(view.MaxOrdersPerStep);
        Int(view.Rally[0]);
        Int(view.Rally[1]);
        Byte(view.Economy is null ? 0 : 1);
        if (view.Economy is { } eco) WriteEconomy(eco);
        Rows(view.Units, row => WriteBotUnit(row, version >= 2, version >= 6));
        Rows(view.Buildings, row => WriteBotUnit(row, false, version >= 7));
        Rows(view.Enemies, row => WriteBotUnit(row, false, false));
        Rows(view.NeutralBuildings, row => WriteBotUnit(row, false, false));
        Rows(view.Actions, WriteBotAction);
        Rows(view.Production, WriteProduction);
        Rows(view.Superweapons, WriteBotSuperWeapon);
        Rows(view.Players, WriteBotPlayer);
        if (version >= 3) Rows(view.Allies, row => WriteBotUnit(row, version >= 3, false));
        if (version >= 3) Rows(view.ExploredTerrain, WriteExploredRow);
        if (version >= 4) Rows(view.SuperweaponTimers, WriteBotSuperWeaponTimer);
        if (version >= 5) Rows(view.EnemySuperweaponTimers, WritePublicTimer);
        if (version >= 5) Rows(view.EnemyProjectiles, WriteVisibleProjectile);
        if (version >= 7) Rows(view.IdentityEvents, WriteIdentityEvent);
        if (version >= 7) Rows(view.ProductionJobs, WriteProductionJob);
        Int(terrain.Length);
        _body.Write(terrain);
    }
}
