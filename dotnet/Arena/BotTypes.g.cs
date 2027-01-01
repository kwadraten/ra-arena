// Generated from protocol/types.toml by tools/protocol-codegen/generate.py. Do not edit.
#nullable enable
namespace RaArena;

internal sealed record BotUnit(
    string Id,
    int X,
    int Y,
    string? Category,
    string? Type,
    int? Health,
    string? Mode = null,
    string[]? Capabilities = null,
    int? Cargo = null,
    int? Occupants = null,
    int? Capacity = null,
    string? Owner = null,
    int? Veterancy = null,
    int? PassengerSizeUsed = null,
    string? Mission = null,
    bool? Moving = null,
    int? DestinationX = null,
    int? DestinationY = null,
    int? Ammo = null,
    int? MaxAmmo = null,
    bool? Reloading = null,
    string[]? Passengers = null,
    bool? WeaponReady = null,
    string? Target = null,
    int? TargetX = null,
    int? TargetY = null,
    bool? TargetInRange = null,
    bool? CanFireAtTarget = null,
    bool? Online = null,
    bool? UnderConstruction = null,
    bool? Deployed = null,
    bool? Cloaked = null,
    bool? Parasite = null,
    int? Facing = null,
    int? TurretFacing = null,
    int? Experience = null,
    int? ExperienceBits = null);

internal sealed record Economy(
    int Credits,
    int PowerOutput,
    int PowerDrain);

internal sealed record TerrainCell(
    int X,
    int Y,
    int Kind,
    bool? Gems = null,
    string? Object = null,
    string? Overlay = null,
    int? Height = null,
    int? BridgeDeck = null,
    bool? Obstructed = null,
    int? Passable = null,
    int[]? Zones = null,
    int? Ore = null,
    int? SiteFlags = null,
    int? DeckZone = null);

internal sealed record BotAction(
    string Id,
    string Kind,
    string? Unit = null,
    int? X = null,
    int? Y = null,
    string? Type = null,
    string? Category = null,
    string? Target = null);

internal sealed record Production(
    string Category,
    string Type,
    int Progress,
    string State,
    int Queued);

internal sealed record BotSuperWeapon(
    string Type,
    string Target);

internal sealed record BotPlayer(
    string Name,
    string? Country,
    bool Human,
    bool Defeated,
    bool Own);

internal sealed record ExploredRow(
    int Y,
    int X,
    string Cells);

internal sealed record BotSuperWeaponTimer(
    string Type,
    string State,
    int FramesRemaining);

internal sealed record MapInfo(
    string Name,
    int Width,
    int Height,
    string Coordinates,
    string Theater);

internal sealed record GameModeInfo(
    string Domain,
    string Id,
    string ModeClass,
    int? OriginalRow = null);

internal sealed record GameOptions(
    int StartingCredits,
    int UnitCount,
    bool Bases,
    int TechLevel,
    bool ShortGame,
    bool SuperWeapons,
    bool McvRedeploy,
    bool AllyChangeAllowed,
    bool BuildOffAlly,
    bool Shroud,
    bool FogOfWar);

internal sealed record PublicTypeRule(
    string Code,
    string Access,
    int? Price = null,
    int? BuildFrames = null,
    string[]? Prerequisites = null,
    string[]? Factories = null,
    int? Power = null,
    int? TechLevel = null,
    bool? StartingUnit = null,
    int? BuildLimit = null,
    string[]? Capabilities = null,
    int? Speed = null,
    int? Sight = null,
    int? PrimaryDamage = null,
    int? PrimaryRange = null,
    int? PrimaryRof = null,
    int? SecondaryDamage = null,
    int? SecondaryRange = null,
    int? SecondaryRof = null,
    int? SpeedType = null,
    int? MovementZone = null,
    int? Adjacent = null,
    bool? BaseProvider = null,
    int[]? Foundation = null,
    int[]? LandCosts = null);

internal sealed record Objective(
    string Id,
    string Kind,
    int Stage,
    string Status,
    string Source,
    string? PublicTarget = null,
    int? DeadlineFrame = null);

internal sealed record MatchInfo(
    int Revision,
    int EffectiveFrame,
    MapInfo Map,
    GameModeInfo Mode,
    int CompetitorSeats,
    string Role,
    GameOptions InitialOptions,
    GameOptions CurrentOptions,
    string RulesState,
    PublicTypeRule[] TypeRules,
    string ObjectiveState,
    Objective[] Objectives,
    string[]? StockPrerequisitesMet = null,
    int? BaseRevision = null);

internal sealed record PublicTimer(
    string Player,
    string Type,
    int DisplaySecondsRemaining);

internal sealed record VisibleProjectile(
    int X,
    int Y,
    int Z);

internal sealed record OrderResult(
    int Tick,
    int Index,
    string Status,
    string? Reason = null,
    string? Event = null,
    string? EventReason = null);

internal sealed record PlacementIndex(
    string Type,
    string Category,
    int[] Keys);

internal sealed record IdentityEvent(
    string Kind,
    int Frame,
    string? FromId = null,
    string? ToId = null,
    string? Cause = null);

internal sealed record ProductionJob(
    string JobId,
    string Category,
    string Type,
    int StartFrame,
    string State,
    string[] Products,
    int? Tick = null,
    int? Index = null);

internal sealed record BotView(
    int Tick,
    int Frame,
    int[] Rally,
    BotUnit[] Units,
    Economy? Economy,
    BotUnit[] Buildings,
    TerrainCell[] Terrain,
    BotUnit[] Enemies,
    BotAction[] Actions,
    Production[] Production,
    BotUnit[] NeutralBuildings,
    int MaxOrdersPerStep = 1,
    BotSuperWeapon[]? Superweapons = null,
    BotPlayer[]? Players = null,
    BotUnit[]? Allies = null,
    ExploredRow[]? ExploredTerrain = null,
    BotSuperWeaponTimer[]? SuperweaponTimers = null,
    MatchInfo? MatchInfo = null,
    PublicTimer[]? EnemySuperweaponTimers = null,
    VisibleProjectile[]? EnemyProjectiles = null,
    OrderResult[]? OrderResults = null,
    PlacementIndex[]? Placeable = null,
    int? TerrainStatus = null,
    int[]? Obstacles = null,
    IdentityEvent[]? IdentityEvents = null,
    ProductionJob[]? ProductionJobs = null);
