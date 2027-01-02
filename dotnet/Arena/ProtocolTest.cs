using System.Text.Json;

namespace RaArena;

internal static class ProtocolTest
{
    private static string Fixture(string name)
    {
        using var reader = new StreamReader(typeof(ProtocolTest).Assembly.GetManifestResourceStream(name)!);
        return reader.ReadToEnd().ReplaceLineEndings("\n");
    }

    internal static void CheckCandidates(string snapshot, Action<bool, string> require)
    {
        var vectors = JsonSerializer.Deserialize<string[][]>(Fixture("candidates.json"))!;
        foreach (var row in vectors)
        {
            string kind = row[0];
            string Wire(string args) => snapshot + $"a\t{kind}\t{args.Replace(' ', '\t')}\n";
            var native = NativeView.ParseVera(Wire(row[1]));
            require(Vr1Orders.Encode(native.Orders.Single()) == kind + "\t" + row[1].Replace(' ', '\t'),
                $"VR1 order failed to round-trip for {kind}");
            var view = native.Filter(2, [10, 10], new());
            string expected = kind == "force_attack_target" ? "force_attack" : kind;
            require(view.Actions is [{ Kind: "wait" }, { Id: "a2_0" } action] && action.Kind == expected,
                $"unexpected VR1 candidate projection for {kind}");
            try { NativeView.ParseVera(Wire(row[2])); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException($"Accepted invalid VR1 candidate {kind}");
        }
    }

    private static async Task CheckRuleParts(Action<bool, string> require)
    {
        byte[] data = Enumerable.Repeat((byte)'a', BotProtocol.RuleChunkBytes).Append((byte)'b').ToArray();
        string digest = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(data)).ToLowerInvariant();
        string header = $"RULESET 1 {data.Length} 2 {digest}";
        string first = "RULEPART 1 0 " + string.Concat(Enumerable.Repeat("61", data.Length - 1));
        const string last = "RULEPART 1 1 62";
        static Task<byte[]> Read(string head, params string[] parts)
        {
            var queue = new Queue<string>(parts);
            return RuleChunks.ReadAsync(head, 1, (_, _) => Task.FromResult(queue.TryDequeue(out var part) ?
                part : throw new InvalidDataException("missing part")), CancellationToken.None);
        }
        require(data.SequenceEqual(await Read(header, first, last)), "bounded rule packet");
        foreach (var (head, parts) in new (string, string[])[]
        {
            (header, [first]), (header, [last, first]), (header, [first, first]),
            (header, [first, "RULEPART 0 1 62"]), (header, [first, "RULEPART 1 1 63"]),
            (header, [first, "RULEPART 1 1 gg"]), (header, [first, last + "0"]),
            (header.Replace(" 2 ", " 3 "), []), ($"RULESET 1 262145 129 {digest}", []),
            (header.Replace(digest, new string('0', 64)), [first, last])
        })
        {
            try { await Read(head, parts); }
            catch (InvalidDataException) { continue; }
            throw new InvalidOperationException("Accepted invalid rule chunk sequence");
        }
    }

    private static void CheckMapSnapshots(Action<bool, string> require)
    {
        static void MustReject(Action read)
        {
            try { read(); }
            catch (InvalidDataException) { return; }
            throw new InvalidOperationException("Accepted inconsistent map or loaded room");
        }

        using var catalog = JsonDocument.Parse(Fixture("catalog.json"));
        var loaded = catalog.RootElement.GetProperty("loaded");
        var reservations = catalog.RootElement.GetProperty("maps")[0].GetProperty("fixedAi")
            .EnumerateArray().Select(slot => new FixedAiSeat(slot.GetInt32(), 3)).ToArray();
        var room = new ArenaConfig
        {
            Rules = "full", GameMode = "yr:navalwar", Players = JsonSerializer.SerializeToElement("max"),
            Fill = "bot", Repeats = 3, FixedAi = reservations
        };
        var maps = catalog.RootElement.GetProperty("maps");
        var first = maps[0].GetProperty("info");
        var actual = MapSeats.FromHost(first);
        var second = MapSeats.FromHost(maps[1].GetProperty("info"));
        require(actual.Max == 4 && second.Max == 2 &&
                MapSeats.FromHost(JsonSerializer.SerializeToElement(new { maxSeats = 2, starts = new[] { 0, 1 } })).Max == 2,
                "same title, independent capacity and legacy map-info");
        var schedule = MatchPlan.Create(room, new Dictionary<string, string> { ["bot"] = "fixture" },
            Directory.GetCurrentDirectory(), null).ResolveSeats(actual);
        int competitors = loaded.GetProperty("competitorSeats").GetInt32();
        var starts = loaded.GetProperty("competitorStarts").Deserialize<int[]>()!;
        var fixedStarts = loaded.GetProperty("fixedStarts").Deserialize<int[]>()!;
        foreach (var round in schedule.Rounds)
        {
            var slots = round.Seats!;
            require(round.CompetitorSeats(room) == competitors &&
                slots.Take(competitors).Select(s => s.Waypoint).Order().SequenceEqual(starts) &&
                slots.Skip(competitors).All(s => s.Native) &&
                slots.Skip(competitors).Select(s => s.Waypoint).SequenceEqual(fixedStarts),
                "catalog fixed slots convert to exact engine waypoints");
        }
        require(schedule.Rounds.Select(r => r.Seats![0].Waypoint).SequenceEqual(starts),
            "competitors rotate over unreserved starts");

        var edited = System.Text.Json.Nodes.JsonNode.Parse(first.GetRawText())!;
        var cells = edited["startCells"]!.AsArray();
        cells[1] = cells[0]!.DeepClone();
        MustReject(() => MapSeats.FromHost(JsonSerializer.SerializeToElement(edited)));
        cells[1]!["waypoint"] = 1;
        MustReject(() => MapSeats.FromHost(JsonSerializer.SerializeToElement(edited)));
        cells[1]!.AsObject().Remove("x");
        MustReject(() => MapSeats.FromHost(JsonSerializer.SerializeToElement(edited)));
        cells.RemoveAt(1);
        MustReject(() => MapSeats.FromHost(JsonSerializer.SerializeToElement(edited)));

        var opening = catalog.RootElement.GetProperty("opening");
        var layers = catalog.RootElement.GetProperty("layers");
        var modeIds = maps[0].GetProperty("modes").Deserialize<string[]>()!;
        require(layers.GetArrayLength() == modeIds.Length, "all declared modes have loaded vectors");
        foreach (var layer in layers.EnumerateArray())
        {
            string id = layer.GetProperty("id").GetString()!;
            var mode = StockMode.Resolve("yr:" + id);
            var packet = System.Text.Json.Nodes.JsonNode.Parse(opening.GetRawText())!;
            foreach (string key in new[] { "class", "originalRow", "overrideFile" })
                packet["mode"]![key] = System.Text.Json.Nodes.JsonNode.Parse(layer.GetProperty(key).GetRawText());
            var selected = room with { GameMode = mode.Id };
            MatchInfo Project() => mode.Opening(JsonSerializer.SerializeToElement(packet), selected, competitors);
            var info = Project();
            var extended = JsonSerializer.Deserialize<BotView>(Fixture("view4.json"), Program.Json)! with
            {
                ExploredTerrain = null, Allies = null, SuperweaponTimers = [],
                EnemySuperweaponTimers = [new("red", "SW", 17)],
                EnemyProjectiles = [new(128, 240, 32)],
                MatchInfo = info with { Mode = info.Mode with { Id = "unknown.example" } }
            };
            int capacity = 4096;
            var json = BotSession.EncodeObservation(extended, null, ref capacity);
            foreach (var format in new[] { "view-v1", "view-v2", "view-v3", "view-v4", "view-v5", "view-v6", "view-v7", "grid-v1" })
                require(json.Span.IndexOf("unknown.example"u8) >= 0 &&
                        BotSession.EncodeObservation(extended, format, ref capacity).Span.SequenceEqual(json.Span),
                        $"match metadata requires lossless JSON even with {format}");
            require(modeIds.Contains(info.Mode.Id) && info.Mode.Domain == "yr" && info.Mode.Id == id &&
                    info.Mode.OriginalRow == mode.OriginalRow && info.CompetitorSeats == competitors &&
                    info.Map == new MapInfo("Arena.MAP", 60, 64, "rx-ry", "SNOW") && info.InitialOptions == info.CurrentOptions &&
                    info.CurrentOptions is { StartingCredits: 10000, UnitCount: 0, SuperWeapons: false } &&
                    !JsonSerializer.Serialize(info, Program.Json).Contains("unknown.example"),
                    "loaded mode and public options remain separate from catalog extensions");
            if (id != "teamgame")
            {
                var ra2 = StockMode.Resolve("ra2:" + id);
                var ra2Cfg = room with { GameMode = ra2.Id };
                MustReject(() => ra2.Opening(JsonSerializer.SerializeToElement(packet), ra2Cfg, competitors));
                packet["mode"]!["namespace"] = "ra2";
                packet["mode"]!["overrideFile"] = ra2.OverrideFile;
                var original = ra2.Opening(JsonSerializer.SerializeToElement(packet), ra2Cfg, competitors);
                require(original.Mode.Domain == "ra2" && original.Mode.Id == id, "original RA2 mode");
                MustReject(() => Project());
                packet["mode"]!["namespace"] = "yr";
                packet["mode"]!["overrideFile"] = mode.OverrideFile;
            }
            packet["mode"]!["superWeapons"] = true;
            MustReject(() => Project());
            packet["mode"]!["superWeapons"] = false;
            packet["mode"]!["overrideFile"] = id == "duel" ? "MPNavalMD.ini" : "MPDuelMD.ini";
            MustReject(() => Project());
        }
    }

    private static void CheckScenarioSchema(Action<bool, string> require)
    {
        var room = new ArenaConfig { Rules = "full", GameMode = "yr:battle", IntervalFrames = 16, MaxFrames = 128 };
        var round = new Round(1, 1, 1, ["first", "second"],
            [new("first", 0, 0, 0, false, null), new("second", 1, 1, 1, false, null)]);
        using var cases = JsonDocument.Parse(Fixture("scenarios.json"));
        foreach (var row in cases.RootElement.EnumerateArray())
        {
            var input = System.Text.Json.Nodes.JsonNode.Parse(row.GetProperty("policy").GetRawText())!;
            input["team"] = 0;
            input["mapSha256"] = new string('a', 64);
            input["rulesHash"] = "0000000000000001";
            bool ok = true;
            try { input.Deserialize<DefensePolicy>(Program.Json)!.Validate(room, round); }
            catch (Exception e) when (e is ArgumentException or JsonException) { ok = false; }
            require(ok == row.GetProperty("valid").GetBoolean(), $"scenario {row.GetProperty("case")}");
        }
    }

    public static async Task RunAsync(Action<bool, string> require)
    {
        var cpp = new BotSpec("cpp", "stage");
        var wasm = new BotSpec("wasm", "bot.wasm");
        require(BotLaunch.Resolve(cpp, true, false) == new BotLaunch("cpp-appcontainer", BotSandbox.WindowsAppContainer, true, false)
            && BotLaunch.Resolve(cpp, false, true) == new BotLaunch("cpp-cgroup", BotSandbox.LinuxCgroup, true, false)
            && BotLaunch.Resolve(wasm, true, false) == new BotLaunch("wasmtime-appcontainer", BotSandbox.WindowsAppContainer, false, true)
            && BotLaunch.Resolve(new("exe", "test"), true, false) == new BotLaunch("external", BotSandbox.None, false, false)
            && BotLaunch.Resolve(cpp with { AllowUnsandboxedCpp = true }, false, true) ==
                new BotLaunch("cpp-unsandboxed", BotSandbox.None, true, false), "worker launch capabilities");
        foreach (var bot in new[] { wasm, wasm with { AllowUnsandboxedCpp = true } })
        {
            try { BotLaunch.Resolve(bot, false, true); }
            catch (InvalidOperationException) { continue; }
            throw new InvalidOperationException($"Unexpected Linux fallback for {bot.Kind}");
        }
        try
        {
            BotLaunch.Resolve(cpp, false, false);
            throw new InvalidOperationException("Unexpected fallback for cpp on unsupported OS");
        }
        catch (InvalidOperationException) { }

        await CheckRuleParts(require);
        var external = LobbyCatalog.Parse("""
            [GameModes]
            6=Fleet
            [Fleet]
            ForcedSpawnIniOptions=Launch
            [Launch]
            GameMode=8
            Other=1
            [MultiMaps]
            0=Maps\fixture
            [Maps\fixture]
            GameModes=Fleet,fleet,MadeUp
            MaxPlayers=3
            Briefing=AI Spot 3
            Waypoint0=30040
            Waypoint1=40030
            Waypoint2=50060
            [Maps\unlisted]
            GameModes=
            """u8.ToArray());
        var declared = external.Find(@"Maps\fixture");
        require(declared.Listed && declared.FixedSlots is null && declared.CompetitorSeats is null &&
            declared.Modes is [{ ListIndex: 6, SpawnRow: 8, ExtraSpawnOptions: true, UnverifiedObjective: true },
                { Tag: "MadeUp", ListIndex: null, SpawnRow: null, UnverifiedObjective: true }] &&
            external.Find(@"Maps\unlisted") is { Listed: false, Modes.Length: 0 },
            "lobby positions, tags and unverified text do not authorize starts or modes");
        CheckMapSnapshots(require);
        CheckScenarioSchema(require);
        require(BotProtocol.NegotiateMatch(null) == (false, false) &&
                BotProtocol.NegotiateMatch("match-info-v2") == (false, false) &&
                BotProtocol.NegotiateMatch("match-info-v1") == (true, false) &&
                BotProtocol.NegotiateMatch("match-info-chunks-v1") == (true, true),
                "only negotiated capabilities enable metadata and framing");
        var json = Fixture("view4.json");
        var view = JsonSerializer.Deserialize<BotView>(json, Program.Json)!;
        var expected = Convert.FromHexString(Fixture("view4.hex").Replace("\n", ""));
        int capacity = 4096;
        byte[] Encode(BotView v, string? format) => BotSession.EncodeObservation(v, format, ref capacity).ToArray();
        require(Encode(view, "view-v4").SequenceEqual(expected), "VIEW4 complete wire vector");
        foreach (var format in new[] { null, "view-v1", "view-v2", "view-v3" })
            require(Encode(view, format).SequenceEqual(BotProtocol.Utf8.GetBytes(json)), $"lossless JSON fallback {format}");
        var mobile = new BotView(6, 96, [9, 10], [
            new("u1", 4, 5, "naval", "SAPC", 100, Occupants: 1, Capacity: 12, Veterancy: 0, PassengerSizeUsed: 3,
                Mission: "Move", Moving: true, DestinationX: 7, DestinationY: 8, Passengers: ["u2"]),
            new("u3", 6, 7, "aircraft", "ORCA", 5, Mission: "Sleep", Moving: false, Ammo: 0, MaxAmmo: 1, Reloading: true)
        ], null, [], [], [], [], [], []);
        require(Encode(mobile, "view-v6").SequenceEqual(Convert.FromHexString(Fixture("view6.hex").Trim())) &&
                Encode(mobile, "view-v5").SequenceEqual(Encode(mobile, null)), "VIEW6 own unit state and lossless fallback");
        var identity = mobile with {
            Tick = 7, Frame = 112,
            Buildings = [new("u5", 1, 2, "building", "GACNST", 100), new("u6", 3, 2, "building", "CAHSE07", 100, Occupants: 1, Capacity: 5, Passengers: ["u7"])],
            ProductionJobs = [new("j1", "infantry", "E2", 81, "released", ["u7"], 5, 2)],
            IdentityEvents = [new("interval", 96), new("transformed", 101, "u4", "u5", "deploy")]
        };
        var origins = new JobOrigins();
        origins.Remember(mobile with { Frame = 80, Tick = 5, Actions = [new("a5_0", "produce", Type: "E2", Category: "infantry")] },
            ["a5_0"], [new(5, 0, "refused"), new(5, 1, "refused"), new(5, 2, "submitted")]);
        var queue = new[] { new ProductionJob("j1", "infantry", "E2", 81, "queued", []) };
        origins.Bind(queue, [new(5, 2, "admitted")]);
        require(queue[0] is { Tick: 5, Index: 2 }, "production uses original reply index");
        queue[0] = queue[0] with { State = "released", Products = ["u7"], Tick = null, Index = null };
        origins.Bind(queue, []);
        require(queue[0] is { Tick: 5, Index: 2, Products: ["u7"] }, "promotion retains original job");
        require(Encode(identity, "view-v7").SequenceEqual(Convert.FromHexString(Fixture("view7.hex").Trim())) &&
                Encode(identity, null).SequenceEqual(BotProtocol.Utf8.GetBytes(Fixture("view7.json").Trim() + "\n")),
                "VIEW7 and JSON identity fixtures");
        var oversizedIdentity = identity with {
            IdentityEvents = [new("interval", 96), new("transformed", 101, "u4", "u5", new string('x', BotProtocol.ObservationBytes))],
            OrderResults = [new(6, 0, "admitted")]
        };
        var clipped = BotSession.EncodeObservation(oversizedIdentity, null, ref capacity, out var deliveredIdentity);
        require(clipped.Length <= BotProtocol.ObservationBytes + 1 &&
                deliveredIdentity is { IdentityEvents: [{ Kind: "gap" }], OrderResults: [{ Status: "admitted" }] } &&
                deliveredIdentity.Units.Length == 2, "identity overflow signals gap without losing receipts");
        require(Encode(identity, "view-v6").SequenceEqual(Encode(identity, null)), "VIEW6 cannot drop identity data");
        const string roster = "VR1\t0\tplaying\t0\nv\t6\np\t1\t1\t1\nP\tMe\t-\thuman\talive\town\nP\tred\t-\thuman\talive\tother\n";
        var observed = NativeView.ParseVera(roster + "S\tred\tSW\t17\nJ\t128\t240\t32\n").Filter(0, [9,10], new());
        require(observed.EnemySuperweaponTimers is [{ Player:"red", Type:"SW", DisplaySecondsRemaining:17 }] &&
            observed.EnemyProjectiles is [{ X:128, Y:240, Z:32 }], "visual rows survive native projection");
        var visuals = view with { EnemySuperweaponTimers = observed.EnemySuperweaponTimers,
                                  EnemyProjectiles = observed.EnemyProjectiles };
        require(Encode(visuals, "view-v5").SequenceEqual(Convert.FromHexString(Fixture("view5.hex").Replace("\n",""))) &&
                Encode(visuals, "view-v4")[0] == '{', "VIEW5 and lossless legacy fallback");
        var dense = NativeView.ParseVera(roster + string.Concat(Enumerable.Repeat("J\t131056\t131056\t-160\n",1024)))
            .Filter(0, [9,10], new());
        require(dense.EnemyProjectiles?.Length == 1024 && Encode(dense,"view-v5").Length < 14000 &&
                Encode(dense,null).Length < 45000, "dense visual sample budget");
        // Exercise independent row budgets together. Alias numbers and locations
        // are synthetic, no match data is needed to stress both wire encodings.
        var stress = visuals with
        {
            Units = Enumerable.Range(0,1024).Select(i => view.Units[0] with { Id = $"u{i}" }).ToArray(),
            Buildings = [],
            Enemies = Enumerable.Range(0,512).Select(i => view.Enemies[0] with { Id = $"e{i}" }).ToArray(),
            Allies = Enumerable.Range(0,1024).Select(i => view.Allies![0] with { Id = $"l{i}" }).ToArray(),
            Actions = Enumerable.Range(0,1800).Select(i => view.Actions[1] with { Id = $"a2_{i}" }).ToArray(),
            Production = Enumerable.Repeat(view.Production[0],1024).ToArray(),
            Terrain = Enumerable.Range(0,4096).Select(i => new TerrainCell(i % 64, i / 64, 5, true)).ToArray(),
            EnemySuperweaponTimers = Enumerable.Range(0,8).Select(i => new PublicTimer($"p{i}", "SW", 17)).ToArray(),
            EnemyProjectiles = dense.EnemyProjectiles,
        };
        var fallback = Encode(stress, "view-v4");
        var packed = Encode(stress, "view-v5");
        require(fallback[0] == '{' && fallback.Length <= BotProtocol.ObservationBytes &&
            packed.AsSpan().StartsWith("VIEW5 "u8) && packed.Length < fallback.Length &&
            JsonSerializer.Deserialize<BotView>(fallback, Program.Json) is
                { Actions.Length: 1800, Terrain.Length: 4096, EnemyProjectiles.Length: 1024,
                  EnemySuperweaponTimers.Length: 8, Units.Length: 1024, Allies.Length: 1024, Enemies.Length: 512 },
            "dense legacy and VIEW5 views preserve complete observations");
        try
        {
            BotSession.FrameObservation(Encode(stress with { Actions = Enumerable.Repeat(view.Actions[1],20000).ToArray() }, null), true);
            throw new InvalidOperationException("Oversized observation accepted");
        }
        catch (InvalidDataException) { }
        var noTimers = view with { SuperweaponTimers = [] };
        var old = noTimers with { ExploredTerrain = null, Allies = null };
        foreach (var (file, format, input) in new[] {
            ("view1", "view-v1", old), ("view2", "view-v2", old),
            ("view3", "view-v3", noTimers), ("grid1", "grid-v1", view),
        })
        {
            var bytes = Convert.FromHexString(Fixture(file + ".hex").Replace("\n", ""));
            require(Encode(input, format).SequenceEqual(bytes), $"{format} frozen observation");
        }
        require(Encode(noTimers, "view-v3").AsSpan().StartsWith("VIEW3 "u8) &&
                Encode(noTimers, "view-v2")[0] == '{' &&
                Encode(view with { Terrain = [.. view.Terrain, .. view.Terrain] }, "view-v4")[0] == '{',
                "empty timers, map knowledge and unencodable terrain");

        foreach (string kind in new[] { "march", "attack_march" })
        {
            var legacy = view with { ExploredTerrain = null };
            string token = $"r:2:{kind}:u1:";
            require(NativeView.ResolveRequest(legacy, token + "9:10") is not null &&
                    NativeView.ResolveRequest(legacy, token + "10:10") is null &&
                    NativeView.ResolveRequest(view, token + "10:10") is not null &&
                    NativeView.ResolveRequest(view with { ExploredTerrain = [] }, token + "511:0") is not null &&
                    NativeView.ResolveRequest(view, token + "512:0") is null, $"map presence gates {kind}");
        }

        var routing = view with
        {
            Units = [view.Units[0] with { Id = "u1", Capabilities = ["march", "march_path", "stop"] },
                     view.Units[0] with { Id = "u2", Capabilities = ["march_path", "attack_march_path"] }]
        };
        var blind = routing with
        {
            ExploredTerrain = [], Terrain = [],
            Units = [routing.Units[0] with { Capabilities = ["fire_ground"] }],
            Buildings = [new("b1", 1, 1, "building", "ATESLA", 100, Capabilities: ["turret_fire"])]
        };
        require(NativeView.ResolveRequest(blind, "r:2:fire_ground:u1:30:40") is { X:30, Y:40 } &&
                NativeView.ResolveRequest(blind, "r:2:turret_fire:b1:30:40") is { X:30, Y:40 } &&
                NativeView.ResolveRequest(blind, "r:2:turret_fire:u1:30:40") is null &&
                NativeView.ResolveRequest(blind, "r:2:fire_ground:b1:30:40") is null &&
                NativeView.ResolveRequest(blind with { ExploredTerrain = null }, "r:2:fire_ground:u1:30:40") is null,
                "coordinate fire requires the correct grant and map authorization");
        const string route = "r:2:march_path:u1:9:10:25:36:50:49";
        var move = NativeView.ResolveRequest(routing, route)!;
        require(move is { X: 9, Y: 10 } && BotProtocol.PathTail(move) is [(25, 36), (50, 49)] &&
                Vr1Orders.Encode(new(move.Kind, 7, 9, 10, Waypoints: BotProtocol.PathTail(move))) ==
                    "march_path\t7\t9\t10\t25\t36\t50\t49" &&
                NativeView.ResolveRequest(view, route) is null &&
                NativeView.ResolveRequest(routing with { ExploredTerrain = null }, route) is null &&
                NativeView.ResolveRequest(routing, "r:2:attack_march_path:u2:0:0:511:0") is not null,
                "only negotiated paths. Recheck every cell, preserve the exact sequence");
        foreach (string token in new[] {
            "r:2:march_path:u1:1:2", "r:2:march_path:u1:1:2:3", "r:2:march_path:u1:1:2:3:512",
            "r:2:march_path:u1:1:2:3:-1", "r:2:march_path:u1:1:2:3:4:1:2",
            "r:2:march_path:u1:1:2:3:4:5:6:7:8:9:10:11:12:13:14", "r:2:march:u1:9:10:11:12",
            "r:2:attack_march_path:u1:1:2:3:4", "r:2:march_path:e1:1:2:3:4", "r:1:march_path:u1:1:2:3:4",
        }) require(NativeView.ResolveRequest(routing, token) is null, $"invalid path {token}");
        foreach (string other in new[] { "r:2:stop:u1", "r:2:march_path:u2:7:11:25:36:60:59",
                                         "r:2:march_path:u2:7:11:25:36", "r:2:attack_march_path:u2:7:11:25:36:50:49" })
            await BotPackagingTest.ExpectOutcomeAsync("ids", "refused", routing, require, route, other);
        const string follower = "r:2:march_path:u2:8:11:25:36:50:49";
        using (var worker = await BotPackagingTest.Start("ids", route, follower))
            require((await worker.DecideOrdersAsync(routing, 2000, default)) is [route, follower],
                    "two independent leads may converge on a common suffix");

        // A targeted grant is independent of the local terrain sample and the
        // optional exploration grid. The host checks the actual map and rules.
        foreach (var sample in new[] { view, view with { ExploredTerrain = null } })
        {
            var drop = sample with { Terrain = [], Superweapons = [new("AmericanParaDropSpecial", "cell")] };
            const string token = "r:2:superweapon:AmericanParaDropSpecial";
            require(NativeView.ResolveRequest(drop, token + ":100:101") is { X: 100, Y: 101 } &&
                    NativeView.ResolveRequest(drop, token) is null &&
                    NativeView.ResolveRequest(drop, token + ":512:101") is null &&
                    NativeView.ResolveRequest(drop, "r:2:superweapon:NukeSpecial:100:101") is null,
                    "unseen superweapon cells still require a current grant and valid coordinates");
        }

        string[] vocabulary = [
            "stop", "scatter", "guard", "guard_cell", "guard_target", "move", "attack_move", "march",
            "attack_march", "move_target", "attack_move_target", "set_rally", "primary_factory", "enter",
            "garrison", "plant_c4", "recycle", "power_toggle", "set_archive", "fire_ground", "turret_fire",
        ];
        require(vocabulary.All(k => BotProtocol.ParameterShape(k) is not null) &&
                BotProtocol.ParameterShape("superweapon") is null &&
                NativeView.ValidCapabilityRow(vocabulary[..19]) && !NativeView.ValidCapabilityRow(vocabulary[..20]) &&
                !NativeView.ValidCapabilityRow(["stop", "stop"]), "VR1 row cap precedes actor authorization");

        CheckActions(view, require);
        var batch = view with
        {
            Actions = [.. view.Actions, new("p", "produce", Category: "vehicle"),
                       new("q", "cancel", Category: "vehicle"), new("i", "produce", Category: "infantry")],
            Superweapons = [.. view.Superweapons!, new("Other", "none")],
        };
        using (var mixed = await BotPackagingTest.Start("ids", "unknown", "p", "i", "q"))
        {
            require((await mixed.DecideOrdersAsync(batch, 2000, default)) is ["p", "i"], "keep valid orders");
            mixed.Receipt("1v");
            require(mixed.Results is [{ Index: 0, Reason: "unknown_action" }, { Index: 1, Status: "admitted" },
                { Index: 2, Reason: "engine_validation" }, { Index: 3, Reason: "order_limit" }], "original receipt indices");
        }
        using (var worker = await BotPackagingTest.Start("ids", "p", "i", "r:2:superweapon:Other"))
            require((await worker.DecideOrdersAsync(batch, 2000, default)) is ["p", "i", "r:2:superweapon:Other"],
                    "different production channels preserve order");
        foreach (string[] ids in new string[][] {
            ["a2_0", "r:2:march:u1:9:10"], ["p", "q"], ["r:2:superweapon:SW:9:10", "r:2:superweapon:Other"],
            ["p", "i", "a2_0", "r:2:superweapon:Other"], ["r:1:march:u1:9:10"],
        }) await BotPackagingTest.ExpectOutcomeAsync("ids", "refused", batch, require, ids);
        foreach (var (raw, category) in new[] {
            ("""{"type":"act","tick":2,"actionIds":[],"actionId":"wait"}""", "protocol_error"),
            ("""{"type":"act","tick":2,"actionIds":[],"actionId":null}""", "protocol_error"),
            ("""{"type":"act","tick":2,"actionIds":[null]}""", "refused"),
            ("""{"type":"act","tick":2,"actionIds":["wait"]}""", "refused"),
            ("""{"type":"act","tick":2,"actionIds":[],"log":null}""", "protocol_error"),
            ("""{"type":"act","tick":1,"actionIds":[]}""", "refused"),
            ("""{"type":"act","tick":2,"actionIds":null}""", "protocol_error"),
            ("""{"type":"act","tick":2,"actionId":null}""", "refused"),
            ("""{"type":"act","tick":2}""", "refused"),
            ("""{"type":"act","tick":2,"actionIds":[],"future":1}""", "protocol_error"),
            ("""{"type":"error","category":"unknown"}""", "protocol_error"),
            ("""{"type":"error","category":"cpu_limit"}""", "cpu_limit"),
        }) await BotPackagingTest.ExpectOutcomeAsync("raw", category, batch, require, raw);

        foreach (int limit in new[] { 4096, 16384 })
        {
            BotPipe Pipe(string s) => new(new MemoryStream(BotProtocol.Utf8.GetBytes(s)));
            string full = new('x', limit);
            var pipe = Pipe(full + "\n" + full[1..] + "\r\n");
            require(await pipe.LineAsync(limit, default) == full && await pipe.LineAsync(limit, default) == full[1..] &&
                    await pipe.LineAsync(limit, default) is null, "LF, CRLF, read-ahead and EOF");
            foreach (string bad in new[] { full + "\r\n", full + "x\n", "truncated" })
            {
                try { await Pipe(bad).LineAsync(limit, default); }
                catch (InvalidDataException) { continue; }
                throw new InvalidOperationException("Accepted malformed bot line");
            }
        }
    }

    private static void CheckActions(BotView view, Action<bool, string> require)
    {
        var authorized = view with
        {
            Units = [view.Units[0] with { Capabilities = ["guard_target", "enter", "recycle", "garrison",
                "move_target", "attack_move_target", "plant_c4"] }],
            Buildings = [view.Buildings[0] with { Capabilities = ["set_archive"] }],
            Enemies = [.. view.Enemies, new("e2", 7, 8, "building", "B", 95)],
        };
        foreach (var (kind, targets) in new (string, string[])[] {
            ("guard_target", ["b1"]), ("enter", ["b1"]), ("recycle", ["b1"]), ("garrison", ["b1", "n1"]),
            ("move_target", ["b1", "e1", "e2", "n1"]), ("attack_move_target", ["e1", "e2"]),
            ("plant_c4", ["e2"]), ("set_archive", ["u1", "e1", "e2", "n1"]),
        })
        {
            string actor = kind == "set_archive" ? "b1" : "u1";
            foreach (string id in new[] { "u1", "b1", "e1", "e2", "n1", "l1", "e404" })
            {
                var result = NativeView.ResolveRequest(authorized, $"r:2:{kind}:{actor}:{id}");
                require((result is not null) == targets.Contains(id), $"scope of {kind} for {id}");
            }
        }
        var mismatched = authorized with
        {
            Units = [authorized.Units[0] with { Capabilities = ["power_toggle"] }],
            Buildings = [authorized.Buildings[0] with { Capabilities = ["stop"] }],
        };
        require(NativeView.ResolveRequest(mismatched, "r:2:power_toggle:u1") is null &&
                NativeView.ResolveRequest(mismatched, "r:2:stop:b1") is null, "capability must match actor class");
        require(BotProtocol.PublicKind("force_attack_target") == "force_attack" &&
                BotProtocol.PublicKind("attack") == "attack", "candidate projection");
        require(BotProtocol.BatchKey(new("a", "detonate", Target: "u1")) ==
                BotProtocol.BatchKey(new("b", "stop", "u1")) &&
                BotProtocol.BatchKey(new("c", "sell_wall", X: 9, Y: 10)) !=
                BotProtocol.BatchKey(new("d", "sell_wall", X: 10, Y: 9)), "world orders share the correct channels");
        require(!BotProtocol.ValidCandidate("move", 1, -1, 0, null, 5, 6) &&
                !BotProtocol.ValidCandidate("move", 1, 0, 512, null, 5, 6) &&
                BotProtocol.ValidCandidate("move", 1, 0, 511, null, 5, 6) &&
                !BotProtocol.ValidCandidate("produce", 0, 0, 0, "unknown", 7, 6) &&
                BotProtocol.ValidCandidate("produce", 0, 0, 0, "vehicle", 7, 6), "candidate range and category");
        require(!BotProtocol.ValidCandidate("march", 1, 10, 10, null, 5, 6) &&
                !BotProtocol.ValidCandidate("guard_target", 1, 2, 0, null, 5, 6) &&
                !BotProtocol.ValidCandidate("superweapon", 0, 10, 10, null, 5, 6) &&
                BotProtocol.ValidCandidate("move", 1, 10, 10, null, 5, 6),
                "request-only actions must not become VR1 candidates");
    }
}
