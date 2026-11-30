// Catch2 v3 tests for native/arena_policy.h AllowsBoard, AllowsUnload and
// AllowsVehicleRepair - the transport order gates of the RA Arena YR 1.001
// bridge.
//
// Every expectation below is derived from the arena rules of play, not from
// the implementation under test:
//
//   1. Boarding is entirely legal, and every native transport is fair game
//      (所有原生运输工具，登乘完全合法 - current arena ruling). Ground (Flak
//      Track, Battle Fortress), air (Night Hawk) and naval (Amphibious
//      Transport) movers all board through one transport fact, gathered from
//      the target's own type data - a type that carries passengers - never
//      from a hard-coded whitelist of type names. The policy's signature
//      carries only booleans, so a future or modded transport qualifies the
//      moment its type carries passengers; there is no list inside the
//      policy to keep in sync.
//   2. The gates ride on the engine's own verdicts: nativeEnter,
//      nativeUnload and nativeRepair stand for what the engine's cursor and
//      command eligibility actually offer at click time. A disabled native
//      cursor vetoes the order no matter how legal everything else is - the
//      policy must never fabricate an order the engine itself would not
//      offer.
//   3. Ownership is own-things-only (本方专属): boarding and vehicle repair
//      accept exactly Relation::Own; allied, enemy, neutral and unknown
//      transports and vehicles all refuse. Unload states the same rule as a
//      boolean.
//   4. Vehicle repair is a healing weapon on an own, visible, damaged
//      vehicle (满血不修 - a healthy vehicle takes no repair order).
//      Buildings and infantry are not vehicle-repair targets - their paths
//      are the wrench and the engineer, pinned in arena_policy_tests.cpp -
//      and a unit without a healing weapon cannot issue the order at all.
//   5. Unload releases passengers only from a transport that is ours, is in
//      a state that can unload right now (not mid-deploy, not already
//      unloading, on usable ground), actually has passengers aboard, and is
//      offered the native unload command. An empty transport has nothing to
//      release.
//   6. Ordinary game input remains legal (普通游戏输入保持合法): every
//      happy-path story below is a click a vanilla player could make - an
//      infantryman entering his own transport, an owner calling the unload
//      command, a repair vehicle fixing an own damaged tank. The gates
//      enforce ownership and fact discipline; they never invent new
//      refusals beyond the arena rules.
//
// What these tests do NOT cover: the raw YR wiring - reading the passenger
// capacity off a real TechnoTypeClass, the enter / unload / repair cursors
// off a real FootClass, or the healing warhead off a real weapon - is a
// separate, in-game task (the "runtime verification owed" notes below). The
// stand-in type table carries no engine types; the policy under test is
// engine-free C++, and so are these tests.

#include <catch2/catch_test_macros.hpp>

#include <string>

#include "arena_policy.h"

namespace ap = arena::policy;

namespace
{
	constexpr ap::Relation kRelations[] = {
		ap::Relation::Own,
		ap::Relation::Ally,
		ap::Relation::Enemy,
		ap::Relation::Neutral,
		ap::Relation::Unknown,
	};

	constexpr bool Bit(unsigned pack, unsigned bit)
	{
		return (pack & (1u << bit)) != 0;
	}

	// Stand-ins for the native type data the transport fact is gathered
	// from. The bridge reads the target's own passenger capacity and turns
	// it into one boolean before the policy is ever consulted; the mover's
	// domain never reaches the policy at all (naval transports are
	// water-going units in the engine's type system, so the same capacity
	// read covers all three domains).
	enum class Domain { Ground, Air, Naval };

	struct StandInType
	{
		const char* name;
		Domain domain;
		int passengerSlots; // the type datum the bridge reads
	};

	// A transport and a non-transport from every domain: the six native
	// shapes the sweep below must separate by the capacity alone.
	constexpr StandInType kStandIns[] = {
		{"Flak Track", Domain::Ground, 4},
		{"Battle Fortress", Domain::Ground, 5},
		{"Night Hawk", Domain::Air, 5},
		{"Amphibious Transport", Domain::Naval, 12},
		{"Grizzly Battle Tank", Domain::Ground, 0},
		{"Black Eagle", Domain::Air, 0},
		{"Aegis Cruiser", Domain::Naval, 0},
	};

	// The transport fact, gathered exactly the way the bridge gathers it
	// from the type's own data: a positive passenger capacity is a
	// transport. No type name, no domain, no whitelist.
	constexpr bool TransportFact(const StandInType& type)
	{
		return type.passengerSlots > 0;
	}

	// The rule table restated independently from the arena rules. The
	// exhaustive sweeps at the bottom compare the implementation against
	// these restatements over every combination of inputs.
	constexpr bool ExpectedBoard(ap::Relation relation, bool visible, bool transport, bool nativeEnter)
	{
		// 登乘: a passenger enters an own, visible transport under a live
		// native enter cursor. All four facts or nothing.
		return relation == ap::Relation::Own && visible && transport && nativeEnter;
	}

	constexpr bool ExpectedUnload(bool own, bool ready, bool occupied, bool nativeUnload)
	{
		// 卸载: ours, unloadable right now, passengers aboard, native
		// command offered. All four facts or nothing.
		return own && ready && occupied && nativeUnload;
	}

	constexpr bool ExpectedVehicleRepair(ap::Relation relation, bool visible, bool vehicle, bool damaged,
		bool repairWeapon, bool nativeRepair)
	{
		// 载具维修: an own, visible, damaged vehicle, a healing weapon in
		// hand, under a live native repair cursor. All six facts or nothing.
		return relation == ap::Relation::Own && visible && vehicle && damaged && repairWeapon && nativeRepair;
	}
}

// ---------------------------------------------------------------------------
// Compile-time spot checks: the transport gates must stay usable in constant
// expressions, since the bridge resolves static facts at build time where
// possible, and the two headline rulings must hold at build time too.
// ---------------------------------------------------------------------------
static_assert(ap::AllowsBoard(ap::Relation::Own, true, true, true),
	"boarding an own transport is entirely legal (current arena ruling)");
static_assert(ap::AllowsBoard(ap::Relation::Own, true, TransportFact(kStandIns[0]), true),
	"a ground transport boards through its capacity alone");
static_assert(!ap::AllowsBoard(ap::Relation::Own, true, TransportFact(kStandIns[4]), true),
	"a tank with no passenger capacity is no boarding target");
static_assert(!ap::AllowsBoard(ap::Relation::Ally, true, true, true),
	"no boarding foreign transports through the bridge");
static_assert(!ap::AllowsBoard(ap::Relation::Own, true, true, false),
	"a disabled native enter cursor vetoes boarding");
static_assert(ap::AllowsUnload(true, true, true, true),
	"the ordinary unload command is legal");
static_assert(!ap::AllowsUnload(true, true, true, false),
	"a disabled native unload command vetoes the order");
static_assert(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, true, true, true),
	"repairing an own damaged vehicle is legal");
static_assert(!ap::AllowsVehicleRepair(ap::Relation::Enemy, true, true, true, true, true),
	"no repairing foreign vehicles");
static_assert(!ap::AllowsVehicleRepair(ap::Relation::Own, true, true, false, true, true),
	"a healthy vehicle takes no repair order");
static_assert(!ap::AllowsVehicleRepair(ap::Relation::Own, true, false, true, true, true),
	"vehicle repair never targets a building or an infantryman");
static_assert(!ap::AllowsVehicleRepair(ap::Relation::Own, true, true, true, false, true),
	"a unit without a healing weapon cannot issue the order");

// ---------------------------------------------------------------------------
// The ordinary stories
// ---------------------------------------------------------------------------

TEST_CASE("the ordinary game stories stay legal for all three transport gates", "[transport][smoke]")
{
	// 普通游戏输入保持合法: each gate has exactly one vanilla story that
	// must pass, paired with the same story minus its decisive fact, which
	// must fail.

	SECTION("board: a rifleman clicks his own visible transport, the engine offers the enter cursor")
	{
		CHECK(ap::AllowsBoard(ap::Relation::Own, true, true, true));
		// The engine's enter cursor is withdrawn: no order goes out.
		CHECK_FALSE(ap::AllowsBoard(ap::Relation::Own, true, true, false));
	}

	SECTION("unload: the owner of an occupied, ready transport calls the unload command")
	{
		CHECK(ap::AllowsUnload(true, true, true, true));
		// Nobody aboard: nothing to release.
		CHECK_FALSE(ap::AllowsUnload(true, true, false, true));
	}

	SECTION("repair: a repair vehicle fixes an own damaged tank under the repair cursor")
	{
		CHECK(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, true, true, true));
		// 满血不修: the same tank at full health refuses the wrench.
		CHECK_FALSE(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, false, true, true));
	}
}

// ---------------------------------------------------------------------------
// Boarding
// ---------------------------------------------------------------------------

TEST_CASE("every native transport boards through its own capacity, never a whitelist", "[transport][board]")
{
	// 所有原生运输工具，登乘完全合法 (current arena ruling): the ruling allows
	// all native transports, so the gate may consult nothing but the
	// gathered transport fact. The stand-ins span ground, air and naval
	// movers; the policy takes booleans only, so there is no place inside
	// it where a type name or a domain could hide.

	SECTION("ground, air and naval transports all board through the same fact")
	{
		for (const auto& type : kStandIns)
		{
			CAPTURE(type.name);
			// Runtime verification owed: whether the real bridge reads the
			// capacity off TechnoTypeClass::Passengers for a live Unit or
			// Aircraft is an in-game task; here the gathered fact is already
			// the policy's input.
			CHECK(ap::AllowsBoard(ap::Relation::Own, true, TransportFact(type), true) == TransportFact(type));
		}
		// The sweep above boards a ground, an air and a naval transport,
		// and refuses a ground, an air and a naval non-transport: six
		// verdicts, one fact.
	}

	SECTION("a hypothetical transport from any domain gains boarding by capacity alone")
	{
		// Not one of the native types: a modded zeppelin, a drill APC, a
		// hover ferry. Each qualifies the moment its type carries
		// passengers - proof in concept that a new transport needs no
		// whitelist edit and no policy edit.
		constexpr StandInType modded[] = {
			{"Tesla Zeppelin", Domain::Air, 3},
			{"Drill APC", Domain::Ground, 2},
			{"Sea Lifter", Domain::Naval, 6},
			{"Hover Ferry", Domain::Naval, 8},
		};
		for (const auto& type : modded)
		{
			CAPTURE(type.name);
			CHECK(ap::AllowsBoard(ap::Relation::Own, true, TransportFact(type), true));
		}
	}

	SECTION("a hidden transport refuses the boarding click")
	{
		// 隐藏目标: with the transport lost to fog, nothing else about it
		// matters - the same discipline every other gate keeps.
		CHECK_FALSE(ap::AllowsBoard(ap::Relation::Own, false, true, true));
	}
}

// ---------------------------------------------------------------------------
// Unloading
// ---------------------------------------------------------------------------

TEST_CASE("unload releases passengers only from an own, ready, occupied transport", "[transport][unload]")
{
	SECTION("the ordinary unload command on an own occupied transport passes")
	{
		CHECK(ap::AllowsUnload(true, true, true, true));
	}

	SECTION("a transport that is not ours refuses the unload order")
	{
		// 本方专属: the bridge issues commands for the seat's own things
		// only; an allied or captured transport is never unloaded by us.
		CHECK_FALSE(ap::AllowsUnload(false, true, true, true));
	}

	SECTION("a transport not in a state to unload right now refuses")
	{
		// `ready` is the engine-side state the bridge gathers: mid-deploy,
		// already unloading (current or queued mission), or parked on
		// unusable ground all make the release impossible. The policy only
		// insists that the gathered state be ready.
		CHECK_FALSE(ap::AllowsUnload(true, false, true, true));
	}

	SECTION("an empty transport has nothing to release")
	{
		CHECK_FALSE(ap::AllowsUnload(true, true, false, true));
	}
}

// ---------------------------------------------------------------------------
// Vehicle repair
// ---------------------------------------------------------------------------

TEST_CASE("vehicle repair is a healing weapon on an own, visible, damaged vehicle", "[transport][repair]")
{
	SECTION("the ordinary repair story passes: own, visible, damaged, armed, cursor live")
	{
		CHECK(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, true, true, true));
	}

	SECTION("a healthy vehicle takes no repair order")
	{
		// 满血不修: an undamaged target must not distract the repair
		// cursor; the engine itself would not offer the wrench either.
		CHECK_FALSE(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, false, true, true));
	}

	SECTION("buildings and infantry are not vehicle-repair targets")
	{
		// The wrench on a building and the engineer's building repair are
		// different orders with their own gates (arena_policy_tests.cpp
		// pins those); the vehicle gate refuses a non-vehicle target
		// outright.
		CHECK_FALSE(ap::AllowsVehicleRepair(ap::Relation::Own, true, false, true, true, true));
	}

	SECTION("a unit without a healing weapon cannot issue the order")
	{
		// The repairer must actually carry a healing weapon - a gun that
		// deals damage never becomes a wrench.
		CHECK_FALSE(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, true, false, true));
	}

	SECTION("a hidden vehicle refuses repair")
	{
		// 隐藏目标: fog kills the order like it kills every other one.
		CHECK_FALSE(ap::AllowsVehicleRepair(ap::Relation::Own, false, true, true, true, true));
	}
}

// ---------------------------------------------------------------------------
// The native cursor discipline
// ---------------------------------------------------------------------------

TEST_CASE("a disabled native cursor or eligibility vetoes every transport gate", "[transport][native]")
{
	// The bridge rides on the engine's own verdicts: nativeEnter,
	// nativeUnload and nativeRepair are the cursor and command eligibility
	// the engine offers at click time. When the native cursor is disabled
	// - the engine refuses the click, or the bridge's cursor hook has
	// withdrawn it - the policy must not fabricate the order on top of the
	// dead cursor, however legal every other fact is.

	SECTION("board: the engine's enter cursor is off")
	{
		// Runtime verification owed: the raw MouseOverObject == Enter read
		// off a live actor is an in-game task.
		CHECK_FALSE(ap::AllowsBoard(ap::Relation::Own, true, true, false));
	}

	SECTION("unload: the native unload command is not offered")
	{
		CHECK_FALSE(ap::AllowsUnload(true, true, true, false));
	}

	SECTION("repair: the engine's repair cursor is off")
	{
		CHECK_FALSE(ap::AllowsVehicleRepair(ap::Relation::Own, true, true, true, true, false));
	}
}

TEST_CASE("boarding and vehicle repair accept exactly the own relation", "[transport][relation]")
{
	// 本方专属: every other relation - ally, enemy, neutral and the unseen
	// unknown - refuses with all other facts legal. The exhaustive sweeps
	// below additionally prove that exactly one combination in each fact
	// space passes.
	for (const auto relation : kRelations)
	{
		CAPTURE(static_cast<int>(relation));
		const bool own = relation == ap::Relation::Own;
		CHECK(ap::AllowsBoard(relation, true, true, true) == own);
		CHECK(ap::AllowsVehicleRepair(relation, true, true, true, true, true) == own);
	}
}

// ---------------------------------------------------------------------------
// The regression net
// ---------------------------------------------------------------------------

TEST_CASE("AllowsBoard matches the rule table over the whole fact space", "[transport][exhaustive]")
{
	// Cross-checks every (relation, visible, transport, nativeEnter)
	// combination - 40 in all - against the independent restatement in
	// ExpectedBoard, and counts the legal ones: exactly one may pass.
	int grants = 0;
	int mismatches = 0;
	std::string first;
	for (const auto relation : kRelations)
	{
		for (unsigned pack = 0; pack < 0x08u; ++pack)
		{
			const bool visible = Bit(pack, 0);
			const bool transport = Bit(pack, 1);
			const bool nativeEnter = Bit(pack, 2);
			const bool expected = ExpectedBoard(relation, visible, transport, nativeEnter);
			if (ap::AllowsBoard(relation, visible, transport, nativeEnter) != expected)
			{
				++mismatches;
				if (first.empty())
					first = "relation=" + std::to_string(static_cast<int>(relation))
						+ " visible=" + std::to_string(visible ? 1 : 0)
						+ " transport=" + std::to_string(transport ? 1 : 0)
						+ " nativeEnter=" + std::to_string(nativeEnter ? 1 : 0);
			}
			grants += expected ? 1 : 0;
		}
	}
	INFO("first mismatch: " << first);
	CHECK(mismatches == 0);
	CHECK(grants == 1);
}

TEST_CASE("AllowsUnload matches the rule table over the whole fact space", "[transport][exhaustive]")
{
	// Cross-checks every (own, ready, occupied, nativeUnload) combination
	// - 16 in all - against the independent restatement in ExpectedUnload,
	// and counts the legal ones: exactly one may pass.
	int grants = 0;
	int mismatches = 0;
	std::string first;
	for (unsigned pack = 0; pack < 0x10u; ++pack)
	{
		const bool own = Bit(pack, 0);
		const bool ready = Bit(pack, 1);
		const bool occupied = Bit(pack, 2);
		const bool nativeUnload = Bit(pack, 3);
		const bool expected = ExpectedUnload(own, ready, occupied, nativeUnload);
		if (ap::AllowsUnload(own, ready, occupied, nativeUnload) != expected)
		{
			++mismatches;
			if (first.empty())
				first = "own=" + std::to_string(own ? 1 : 0)
					+ " ready=" + std::to_string(ready ? 1 : 0)
					+ " occupied=" + std::to_string(occupied ? 1 : 0)
					+ " nativeUnload=" + std::to_string(nativeUnload ? 1 : 0);
		}
		grants += expected ? 1 : 0;
	}
	INFO("first mismatch: " << first);
	CHECK(mismatches == 0);
	CHECK(grants == 1);
}

TEST_CASE("AllowsVehicleRepair matches the rule table over the whole fact space", "[transport][exhaustive]")
{
	// Cross-checks every (relation, visible, vehicle, damaged,
	// repairWeapon, nativeRepair) combination - 160 in all - against the
	// independent restatement in ExpectedVehicleRepair, and counts the
	// legal ones: exactly one may pass.
	int grants = 0;
	int mismatches = 0;
	std::string first;
	for (const auto relation : kRelations)
	{
		for (unsigned pack = 0; pack < 0x20u; ++pack)
		{
			const bool visible = Bit(pack, 0);
			const bool vehicle = Bit(pack, 1);
			const bool damaged = Bit(pack, 2);
			const bool repairWeapon = Bit(pack, 3);
			const bool nativeRepair = Bit(pack, 4);
			const bool expected = ExpectedVehicleRepair(relation, visible, vehicle, damaged,
				repairWeapon, nativeRepair);
			if (ap::AllowsVehicleRepair(relation, visible, vehicle, damaged, repairWeapon, nativeRepair) != expected)
			{
				++mismatches;
				if (first.empty())
					first = "relation=" + std::to_string(static_cast<int>(relation))
						+ " visible=" + std::to_string(visible ? 1 : 0)
						+ " vehicle=" + std::to_string(vehicle ? 1 : 0)
						+ " damaged=" + std::to_string(damaged ? 1 : 0)
						+ " repairWeapon=" + std::to_string(repairWeapon ? 1 : 0)
						+ " nativeRepair=" + std::to_string(nativeRepair ? 1 : 0);
			}
			grants += expected ? 1 : 0;
		}
	}
	INFO("first mismatch: " << first);
	CHECK(mismatches == 0);
	CHECK(grants == 1);
}
