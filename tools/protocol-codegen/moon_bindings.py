"""Generate MoonBit wrappers for the reviewed little-endian VERA20K layouts."""
import re

# A change to the order or width of any argument requires a new buffer binding.
SIGNATURES = {
    "log": "(ptr, len)",
    "has_kind": "(table: i32, id: i32) -> i32",
    "frame": "() -> i32",
    "get": "(ref: i64, prop: i32, out: ptr) -> status",
    "get_many": "(refs: ptr, n: i32, props: ptr, m: i32, out: ptr, count_out: ptr) -> status",
    "find": "(query: ptr, len: i32, out: ptr, cap: i32, res: ptr) -> status",
    "order": "(house: i64, ptr, len: i32) -> status",
    "lookup": "(kind: i32, ptr, len, out: ptr) -> status",
    "name_of": "(kind: i32, id: i32, out: ptr, cap: i32, len_out: ptr) -> status",
    "random": "(lo: i32, hi: i32, out: ptr) -> status"
}


def validate(table):
    policy = table["allowed"]
    if (table["module"] != "vera:sim@1.0" or set(policy["imports"]) != set(SIGNATURES)
            or any(table["imports"].get(k) != v for k, v in SIGNATURES.items())):
        raise ValueError("review MoonBit import signatures")
    page = policy.get("page_capacity")
    if type(page) is not int or not 1 <= page <= table["limits"]["max_scan"]:
        raise ValueError("invalid MoonBit page capacity")
    if table["limits"]["max_clauses"] < 1 or table["limits"]["max_units"] < 1:
        raise ValueError("MoonBit needs a filtered query and single-actor orders")


def render(base, table, grid):
    offsets, sizes = table["offsets"], table["sizes"]
    page = table["allowed"]["page_capacity"]
    query, order = sizes["query"], sizes["order"]
    filtered = query + sizes["clause"]
    words = {k: n // 8 for group in ("query", "order") for k, n in offsets[group].items()}
    words.update(property=(query + offsets["clause"]["property"]) // 8,
                 clause_value=(query + offsets["clause"]["value"]) // 8, actor=order // 8)

    # Fixed literals avoid SIMD instructions emitted by some array initializers.
    def buffer(size, ones=()):
        return "[" + ", ".join("1L" if i in ones else "0L" for i in range(size // 8)) + "]"

    if sizes["find_result"] != 16 or offsets["find_result"] != {"count": 0, "next": 8}:
        raise ValueError("review MoonBit find result layout")
    count = words["clause_count"]
    values = dict(words, RESULT_ZERO=buffer(sizes["find_result"]), QUERY=query, FILTERED=filtered, ORDER=order, PAGE=page,
                  MAX_KIND=grid["max_kind"], PAGE_ZERO=buffer(page * 8), QUERY_ZERO=buffer(query),
                  LAST_SCOPE=max(table["scopes"].values()), LAST_PROPERTY=max(table["properties"].values()),
                  ORDER_ZERO=buffer(order + 8), FILTERED_ZERO=buffer(filtered, (count,)),
                  PLACE_ZERO=buffer(filtered, (count, words["clause_value"])))
    template = (base / "tools/protocol-codegen/sdk.mbt.in").read_text(encoding="utf-8")
    tokens = set(re.findall(r"@(\w+)@", template))
    if not tokens <= set(values):
        raise ValueError("unknown MoonBit ABI template field")
    banner = "// Generated from tools/protocol-codegen/sdk.mbt.in and the VERA20K ABI. Do not edit.\n"
    return banner + re.sub(r"@(\w+)@", lambda m: str(values[m[1]]), template)
