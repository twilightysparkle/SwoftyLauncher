---
title: Record values
description: Write a record struct with SWOFTY_RECORD and use the value types records are made of (Text, Colour, Path, Curve, Ref, Keyed and the rest) with swofty/record.hpp.
---

# Record values

A **record** is a C++ struct whose fields are listed with `SWOFTY_RECORD`. Records are the items a [registry](/std/registry) holds: a team, a car, an engine sound, one season of a career. `swofty/record.hpp` has the value types records are made of, the macros that declare a record, and the JSON form the core reads and writes.

```cpp [native/src/teams.hpp]
#include <swofty/registry.hpp>

using namespace swofty;

namespace my_addon::teams {

struct Driver;                         // forward-declared: Ref<> only needs the name
struct Identity;

struct Seat {
    int slot = 0;                       // the key of the list
    Ref<Driver> driver;                 // a record id, checked when the registry resolves
    std::optional<int> number;          // absent in the JSON when empty
    Text label;                         // a language key, or Text::literal("...") for plain text
    Colour colour{"#FF8000"};           // written as "#FF8000"
};
SWOFTY_RECORD(Seat, slot, driver, number, label, colour)

struct Constructor {
    static constexpr Version version{1, 0};
    std::string name;                   // "Scuderia Toro Rosso"
    std::string country;                // "italy"
    Ref<Identity> team;
    Curve aero;                         // [[x, y], ...]
    Path logo;                          // Path::file("img/logo.png") or Path::stock("...")
    Keyed<Seat, &Seat::slot> seats;     // a list whose elements are found by slot
    json::Value extra;                  // fields from a newer minor this struct does not list
};
SWOFTY_RECORD(Constructor, name, country, team, aero, logo, seats)
SWOFTY_RECORD_REGISTRY(Constructor, "teams.constructors")

}
```

- **Header:** `swofty/record.hpp`, namespace `swofty` (value types) and `swofty::detail` (macros expand here); the registry and `SWOFTY_REGISTER` are in `swofty/registry.hpp`. It is not in the addon template's `native/include/`; `swofty dev new <id> --registry` copies the SDK headers in
- **Table:** none: header only, any thread
- **Exceptions:** none of these types throw; converting to and from JSON reports failure through its return value
- **Docs:** [The registry](/std/registry) has `Registry<T>`, layers, tags and the register file; [Layers](/std/layers), [Reading records](/std/reading) and [Inheritance](/std/inheritance) show how records are used
- **JSON:** the header includes `swofty/json.hpp` (`swofty::json::Value`) for `extra` and `json::Value` fields; the JSON form below is what `to_json` writes and `from_json` reads

## SWOFTY_RECORD

`SWOFTY_RECORD(Type, field, ...)` lists the record's fields, in the order data files, origins and the schema use. Put it at namespace scope, in the struct's namespace, after the struct.

- A field listed in `SWOFTY_RECORD` is the name of a member of the struct (its C++ name is the JSON name, except that a member named `cls` is written as `class`).
- Fields of the struct that are not listed are not part of the record's JSON form. `static constexpr Version version{...}`, when a struct has one, is the record's version and is not listed.
- A `json::Value extra` member, when the struct has one, keeps every field the JSON has and the struct does not list. A record written by a newer minor therefore round-trips unchanged through an older addon.
- `SWOFTY_RECORD_REGISTRY(Type, "name")` names the registry the record belongs to; put it in the type's namespace. It is used for cross-references and `events::Context::record<T>()`, and it works on a forward-declared type.

## to_json and from_json

```cpp
std::string text = swofty::to_json(constructor);            // the record as JSON text
Constructor back;
bool ok = swofty::from_json(R"({"name":"Arrows","country":"italy"})", back);   // false on a wrong shape
```

- `to_json(value)` writes the record, its `Keyed` lists and its `extra` members as compact JSON.
- `from_json(text, value)` reads a record from JSON text. A field the JSON lacks keeps the value the struct already had. A field of the wrong JSON kind makes it return `false`; the other fields are still read into the struct, before and after the bad one. Unknown fields are ignored unless the struct has `extra`, which takes them.
- `to_json` and `from_json` are in namespace `swofty`, for any type with `SWOFTY_RECORD`.

## Field types and their JSON form

| C++ type | Written as | Read from |
|---|---|---|
| `bool` | `true` / `false` | a boolean |
| integers, `float`, `double` | a number; a non-finite float is written as `null` | a number |
| `std::string` | a string | a string |
| `char` | a one-character string | a one-character string |
| an enum | its name when declared with `SWOFTY_ENUM`; else its integer value | the name, or the number |
| `std::chrono::year_month_day` | `"YYYY-MM-DD"` | the same text |
| `json::Value` | the value as it is | any value |
| `std::optional<T>` | the value, or `null` when empty | `null` resets it |
| `std::vector<T>`, `std::array<T, N>` | an array | an array of the same length for `std::array` |
| `std::map<K, V>` | an object; the key as a string (an enum name or a number for other keys) | the same; other keys are parsed as integers |
| a struct with `SWOFTY_RECORD` | an object of its listed fields | the same; see `extra` above |

### The record value types

- **`Text`**: a language key (`Text("lng_team_mer_title")`, or `Text::key(...)`) or plain text (`Text::literal("Mercedes")`). A key is written as a string, a literal as `{"literal":"..."}`, and an empty `Text` as `""`. `str()` is the key or the text, `is_literal()` says which, `empty()` says whether it has no text.
- **`Colour`**: an ARGB colour (`uint32_t`) or from `"#RRGGBB"` or `"#AARRGGBB"` text. Written as `"#RRGGBB"` when opaque and `"#AARRGGBB"` otherwise; read only from a string that starts with `#`. `argb()` and `hex()` read it back.
- **`Path`**: `Path::file(path)` is a string, `Path::stock(game_path)` is `{"stock":"..."}`, `Path::archive(json)` is raw JSON text and an empty `Path` is `null`. `Path::kind()` is one of `none`, `file`, `stock`, `archive`; `file(path)` and `stock(path)` are short names for the two factories.
- **`Curve`**: a list of `[x, y]` float points (`points`). `Curve::flat(from, to, value)` makes a flat two-point curve; `scale_y(f)` and `add_y(f)` change the points and return the curve. Written as `[[x, y], ...]`.
- **`StatId`**: a stat id (`int64_t`) or `StatId::automatic` (`value` of -1). Written as `"auto"` when automatic and as a number otherwise; read from `"auto"`, `null` or a number of 0 or more.
- **`Ref<T>`**: the id of another record (`Ref<T>("my_addon/arrows")`, `""` or `null` when empty). `optional()` adds a trailing `?` (the reference may be absent) and `or_else(other)` adds an alternative after `|`; both return a new `Ref` and leave this one alone. `resolved()` reports whether the id resolves in its registry (needs `swofty/registry.hpp`). Written as its id string or `null`.
- **`LooseRef<T>`**: a name for a record of `T` that the schema does not resolve: a record id, a bare key or a stock route. A `Ref<T>` converts to it. Written as its string or `null`. A name that matches nothing is reported where it is used, not when the record is written.
- **`Version`**: `{major, minor}`, both `uint32_t` (default `{1, 0}`).
- **`Errors`**: a list of `(path, message)` pairs a validation or handler fills. `add(path, message)`, `empty()` and `all()`.
- **`Token`**: a move-only handle for a subscription (`watch`). It releases its id when it is destroyed or reset; `id()` and `operator bool` read it.
- **`Result`** and **`result_name(Result)`**: the record helper result codes: `ok`, `late`, `unavailable`, `invalid`, `too_small`.
- **`is_key(name)`**: true for a non-empty name of `a-z`, `0-9` and `_`.

## Keyed lists

`Keyed<T, &T::key, ...>` is a list of records of `T` whose elements are found by one or more key fields instead of by position. It is a `std::vector<T>` with lookups, and it is written as an array.

```cpp
struct Stint {
    int round = 0;
    Ref<Driver> driver;
};
struct Season {
    Keyed<Stint, &Stint::round> stints;
};
SWOFTY_RECORD(Stint, round, driver)
SWOFTY_RECORD(Season, stints)

Season s;
s.stints.at(3).driver = Ref<Driver>("my_addon/arrow");  // finds round 3, or adds one with round 3
Stint *st = s.stints.find(3);                           // nullptr when there is none
s.stints.erase(3);                                      // true when one was removed
for (const Stint &e : s.stints) { }                     // rounds in list order
```

- `find(key...)` returns a pointer to the element whose key fields match every value, or `nullptr`.
- `at(key...)` returns that element, or adds one with its key fields set to the values and returns it.
- `erase(key...)` removes the first matching element and returns whether one was removed.
- `size()`, `empty()`, `clear()`, `push_back(e)`, `items()`, `begin()` and `end()` work on the list in its order.
- The JSON form is the plain array of the elements, in list order; the keys are fields of each element.

## Enums

`SWOFTY_ENUM(Type, first, second, ...)` gives an enum its JSON names, in declaration order from 0:

```cpp
enum class Surface { dry, wet, damp };
SWOFTY_ENUM(Surface, dry, wet, damp)
struct Grip { Surface surface = Surface::dry; float level = 1.0f; };
SWOFTY_RECORD(Grip, surface, level)
```

- `swofty_enum_name(v)` returns the name (`"wet"`) and `swofty_enum_parse(text, &v)` reads it back. A value past the last name gives `""` and is not parsed.
- An enum without `SWOFTY_ENUM` is written as its integer value.
- `SWOFTY_ENUM(Applies, ...)` and `SWOFTY_ENUM(Scope, ...)` are the examples in the header itself.

## Field schemas

A field that takes fewer values than its type, such as a `char` that holds one of four operators and nothing else, can give its own JSON schema. Define `swofty_field_schema(const Type *, std::string_view field)` next to `SWOFTY_RECORD`, in the struct's namespace; it returns the schema text for that field, or an empty string for the type's schema. The core uses it when it exports a record's schema.
