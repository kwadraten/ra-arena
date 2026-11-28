#pragma once
#include "arena_policy.h"
#include <cstring>

namespace arena::mailbox
{
	inline constexpr int MaxOrders = 128;
	inline constexpr int RetryFrames = 3;
	struct Order
	{
		uint64_t seq, actor, a, b;
		char* kind;
	};

	// Validate the complete file before calling any producer. Input has room
	// for its terminator; tokens point into that private buffer.
	inline int Parse(char* input, size_t size, Order (&orders)[MaxOrders], uint64_t prior)
	{
		if (!size || input[size - 1] != '\n' || std::memchr(input, 0, size)) return 0;
		int count = 0;
		bool super = false;
		for (auto line = input; *line;)
		{
			if (count == MaxOrders) return 0;
			auto nl = std::strchr(line, '\n');
			*nl = 0;
			if (nl > line && nl[-1] == '\r') nl[-1] = 0;
			char* fields[5]{line};
			for (int i = 1; i < 5; ++i)
			{
				auto tab = std::strchr(fields[i - 1], '\t');
				if (!tab) return 0;
				*tab = 0;
				fields[i] = tab + 1;
			}
			auto& order = orders[count++];
			if (!policy::ParseUnsigned(fields[0], order.seq, 0x7fffffff) || order.seq <= prior ||
				!policy::ParseUnsigned(fields[2], order.actor, 0x7fffffff) ||
				!policy::ParseUnsigned(fields[3], order.a, 0x7fffffff) ||
				!policy::ParseUnsigned(fields[4], order.b, 0x7fffffff)) return 0;
			order.kind = fields[1];
			const size_t kindLen = std::strlen(order.kind);
			if (!kindLen || kindLen > 40) return 0;
			for (auto p = order.kind; *p; ++p)
				if (*p < '!' || *p > '~') return 0;
			if (!std::strncmp(order.kind, "superweapon:", 12))
			{
				if (super) return 0;
				super = true;
			}
			prior = order.seq;
			line = nl + 1;
		}
		return count;
	}
}
