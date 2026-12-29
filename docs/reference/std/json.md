---
title: JSON
description: Parse, build, read, write and patch JSON with swofty/json.hpp, including JSON Pointers with the keyed form and merge patches for keyed lists.
---

# JSON

`swofty/json.hpp` is a self-contained JSON library for addons and the core. It has no dependencies and it throws nothing: a malformed document is reported through an `Error`, a lookup that misses returns a null value (or `false`), and a pointer or patch that cannot apply leaves the value as it was.

The core uses the same header for registry records and data files, so a value written by an addon and a value read by the core have the same types and the same text.

```cpp [native/src/settings_backup.cpp]
#include <swofty/json.hpp>
#include <swofty/mixin.hpp>

namespace json = swofty::json;

void save_backup()
{
    json::Value cfg = json::parse(R"({"preset":"wet","laps":5,"tyres":["wet","inter"]})");
    std::string preset{cfg["preset"].as_string("dry")};
    int laps = static_cast<int>(cfg["laps"].as_int(3));
    cfg["tyres"].push_back("soft");                       // the array holds three strings now
    cfg["options"]["ai_difficulty"] = 90;                 // a missing object is made on the way
    swofty::log("[backup] %s, %d laps, saved: %s", preset.c_str(), laps,
                json::dump(cfg).c_str());
}
```

```text
[backup] wet, 5 laps, saved: {"preset":"wet","laps":5,"tyres":["wet","inter","soft"],"options":{"ai_difficulty":90}}
```

- **Header:** `swofty/json.hpp`, namespace `swofty::json`. It is not in the addon template's `native/include/`; `swofty dev new <id> --registry` copies the SDK headers in
- **Table:** none: header only, any API version, any thread. A `Value` is not synchronised: guard one that is shared between threads, even for reads
- **Exceptions:** none; every function is `noexcept` or reports failure through its return value or `Error`

## Values

A `Value` holds one of seven kinds, read with `type()` or one of the `is_*()` calls:

| `Type` | Holds | Built from |
|---|---|---|
| `null` | nothing | `Value{}`, `nullptr` |
| `boolean` | `bool` | `true`, `false` |
| `integer` | `std::int64_t` | any integer of 64 bits or fewer |
| `floating` | `double` | `double`, `float` |
| `string` | `std::string` | `const char *`, `std::string_view`, `std::string` |
| `array` | `std::vector<Value>` (`Array`) | `Value::array({...})`, `Array` |
| `object` | `Object`, members in insertion order | `Value::object({...})`, `Object` |

- **Numbers keep their kind.** An integer literal that fits `std::int64_t` is an integer. A literal with a fraction or an exponent, or one too big for `std::int64_t`, is a double. An unsigned integer too big for `std::int64_t` becomes a double.
- **`dump` writes a double with a fraction or an exponent**, so it parses back as a double: `2.0` stays floating and `2` stays an integer. A NaN or infinite double is written as `null`.
- **Objects keep their members in insertion order.** A repeated key in a document keeps its first place and its last value.
- `Value::array()` and `Value::object()` take an initializer list: <span v-pre>`json::Value::object({{"name", "Wet race"}, {"laps", 5}})`</span>.

## Reading

```cpp
const json::Value &c = cfg;                          // read through a const reference: a non-const [] adds a missing key
const json::Value &v = c["preset"];                  // missing key: a null value, not an error
bool wet = c["preset"].as_string() == "wet";         // "" for a missing or non-string value
int laps = c["laps"].as_int(3);                      // the fallback is returned when the kind is wrong
double f = c["laps"].as_double(0.0);                 // integers convert to double
bool has = c.contains("options");                    // true when the key exists, whatever its value
const json::Value *p = c.find("laps");               // nullptr when the key is missing
```

- `operator[](key)` and `operator[](index)` on a const value give a null value for a missing key or an out-of-range index, and for a value of another kind. They never fail.
- `as_bool(fallback)`, `as_int(fallback)`, `as_double(fallback)` and `as_string(fallback)` return the fallback when the value is not of that kind. `as_int` also takes a double with no fraction that fits `std::int64_t`, and `as_double` takes either number kind.
- `if_string()`, `if_array()` and `if_object()` return a pointer to the held value, or `nullptr` when the value is of another kind.
- `size()` is the count of members of an object or elements of an array, and 0 for any other kind.
- An `Object` can also be read as a list of entries: `size()`, `entry(i)` (a `std::pair<std::string, Value>`), and `begin()` / `end()` iterate in insertion order. `find` and `contains` are key lookups.

## Writing

```cpp
json::Value v;                       // null
v["title"] = "Wet race";             // a value that is not an object becomes an empty one first
v["laps"] = 5;
v["tyres"].push_back("wet");
v["tyres"][4] = "inter";             // an array indexed past its end grows with nulls
v["tyres"][-1] = "soft";             // a negative index appends
v.erase("title");                    // remove a key; true when it was there
```

- A non-const `operator[](key)` turns the value into an object if it is not one. A non-const `operator[](index)` turns it into an array if it is not one.
- An `Object` has `insert(key, value)` (replaces an existing key in place, appends a new one), `insert_front(key, value)`, `erase(key)`, `clear()` and `reserve(n)`.

## parse

```cpp
json::Error err;
json::Value v = json::parse(text, &err);
if (!err.ok()) {
    swofty::log("[my-addon] bad JSON at line %zu, column %zu: %s", err.line, err.column, err.message.c_str());
    return;
}
```

- `parse(text, err = nullptr)` returns a null value and fills `err` (`offset`, `line`, `column`, `message`) on a malformed document. On success `err.ok()` is true; `err` is cleared first.
- `parse(text, options, err = nullptr)` takes `ParseOptions`. The defaults accept what most JSON readers do: a repeated key keeps its first place and its last value (`unique_keys` false), and a leading UTF-8 byte order mark is skipped (`allow_bom` true). `ParseOptions::strict()` sets `unique_keys` true and `allow_bom` false.
- A document nests at most `json::max_depth` (256) levels; a deeper one is refused.
- Only JSON text is accepted: no comments, no trailing commas, no single quotes.

## dump

```cpp
std::string compact = json::dump(v);          // one line, no spaces
std::string pretty  = json::dump(v, 2);       // two spaces per level, with newlines
std::string lines   = json::dump(v, 0);       // newlines, no indentation
```

`dump(v, indent = -1)`: a negative `indent` writes compact JSON on one line; `0` or more writes one member or element per line and `indent` spaces per nesting level. Strings are escaped; a double is always written with a fraction or an exponent.

## JSON Pointer

A pointer is an RFC 6901 path. The leading `/` is optional. `~0` is a literal `~` and `~1` a literal `/`.

```cpp
const json::Value *p = json::get(root, "/teams/0/name");     // nullptr when nothing is there
json::Value *q = root.get("teams/0/name");                   // the same, on a non-const value
json::set(root, "/teams/0/name", "Arrows");                  // creates the objects on the way
json::remove(root, "/teams/0/name");                         // false when nothing was there
std::string seg = json::escape("a/b");                       // "a~1b"
```

- `get` returns `nullptr` for a missing path.
- `set` creates the objects on its way, appends to an array with `-` or an index equal to its size, and fills its optional `Error`. It refuses to go through a value that is not an object, an array or a null, and leaves the value as it was when it refuses.
- `remove` cannot remove the root; it returns `false` when the path is not there.
- The free functions `json::get`, `json::set` and `json::remove` call the `Value` methods of the same names.

### The keyed form

A list whose elements carry key fields can be named by key instead of by index. A segment is `field=value`, several fields are joined with `,`, and a key value that holds `,`, `"` or `=`, is empty, or reads as a number, `true`, `false` or `null` is written as a JSON string:

```text
teams/slot=1/seats/0
changes/round=15,slot=8,seat=1
cars/id="a,b"/tyres
```

`json::key_segment(element, fields)` builds the segment of an element for a list of key fields, and returns an empty string when the element is not an object that carries every field as a string, number, bool or null.

## Merge patch and keyed lists

`json::merge_patch(target, patch, keys = {}, err = nullptr)` applies an RFC 7396 merge patch to `target` in place. `json::merged(target, patch, keys, err)` returns the patched copy and leaves `target` alone. `null` members of the patch remove the target's members; other members replace or recurse into objects.

`Keys` names the lists in the value that are keyed, by path: the fields that identify an element of the list. `"/teams"` is the list at the root's `teams`, `"*"` stands for any element on the way (`"/teams/*/drivers"`), and `""` is the root itself.

```cpp
json::Keys keys{{"/teams", {"slot"}}, {"/teams/*/drivers", {"id"}}};
json::Error err;
bool ok = json::merge_patch(target, patch, keys, &err);
```

For a list at a keyed path, the patch merges element by element:

- Each patch element is a merge patch on the target's element with the same key fields (strings, numbers or bools). A key the target lacks is appended.
- An element with `"$delete": true` removes the target's element with that key.
- An empty patch list changes nothing; a missing list becomes an empty one.
- An element without all its key fields, or a `$delete` that is not a bool, is an error: `merge_patch` returns false, fills `err`, and nothing changes.
- A list at a path that is not keyed replaces the target's whole, as in RFC 7396.

## Equality

`a == b` compares two `Value`s and their `Object`s. Values of different kinds are not equal, except that an integer and a double with the same value compare equal (`2` equals `2.0`). Objects compare equal when they have the same keys with the same values, in any order.

## Limits

- Documents nest at most `max_depth` (256) levels.
- Parse, dump, pointers and patches never throw; a malformed document, a missing value or a refused patch is reported through the return value or `Error`.
- A refused `set` and a `merge_patch` that returns `false` leave the value as it was. A merge patch does not refuse a target of another kind: an object patch turns it into an object.
