#include "core/frontend/showroom_tiles_logic.hpp"
#include "core/frontend/tile_list.hpp"
#include "core/frontend/tile_records_read.hpp"
#include "core/frontend/vm_string.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/game.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstring>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

// ui.tile records of place showroom: series tiles appended to the Showroom (FeTile_Build_List menu kind 4) after its
// stock tiles. The menu kind 4 case ends through site_FeTile_CareerContentEnd, the jmp that ends the career content
// case, with r14 the TileList; the career content handler leaves the Showroom list alone, and this handler leaves every
// list but the Showroom's alone (the one holding the F1 2025 tile, id showroom_f1, whose vtable slot 20 is
// FeTile_Get_ListFirstEntrantId). For each record FeHome_Add_CareerTile appends button_N; its home item is replaced by a
// series item (FeTile_ItemWithFiveStrings_Ctor, id showroom_f1, the press route) on a copy of the F1 2025 tile's vtable
// whose strings slot names the record's entrant list, game setup mode, scene and title, whose populate shows a literal
// title or description, and whose press checks the list is in the mode before the game's press runs. The populate loop
// after the site initialises and populates the new tiles with the stock ones. The set is offered only when an enabled
// record has place showroom, so without one the Showroom is the game's.

namespace frontend::showroom {

namespace {

namespace tr = frontend::tile_records;
namespace mem = swofty::mem;
namespace guards = swofty_core::guards;
using namespace swofty::game;

constexpr const char *MIXIN = "swofty_core.dll (showroom tiles)";
constexpr const char *SITE = "site_FeTile_CareerContentEnd";
constexpr size_t NESTR_CHARS = 9;
constexpr size_t NAME_MAX = 128;

using Populate = void(HomeItem *, void *, uint32_t);
using Press = Action *(HomeItem *, Action *);
using Strings = void(HomeItem *);

struct Entry {
    std::string id, title, description, entrant_list, game_setup_mode, scene;
    bool title_localised = true, description_localised = true;
};

uintptr_t first_entrant = 0, item_ctor = 0;
std::atomic<void **> stock_vt{nullptr};
std::mutex lock;
std::unordered_map<const HomeItem *, Entry> entries;
constinit guards::LogFirst<6> build_lines, refused_lines, press_lines, shape_lines;

bool entry_of(const HomeItem *item, Entry &out)
{
    std::lock_guard<std::mutex> g(lock);
    auto it = entries.find(item);
    if (it == entries.end())
        return false;
    out = it->second;
    return true;
}

template <class T> T at(const void *base, size_t off)
{
    T v{};
    std::memcpy(&v, static_cast<const uint8_t *>(base) + off, sizeof v);
    return v;
}

const char *chars_of(const NeStr *s)
{
    return s && mem::readable(s, NESTR_CHARS + 1) ? reinterpret_cast<const char *>(s) + NESTR_CHARS : nullptr;
}

void set_field(void *field, const char *text) { Ne_Make_StrFromCStr(static_cast<NeStr **>(field), text, 0, 0); }

void **stock_slots() { return stock_vt.load(); }

void strings(HomeItem *item)
{
    Entry e;
    if (!entry_of(item, e)) {
        if (void **vt = stock_slots())
            reinterpret_cast<Strings *>(vt[STRINGS_SLOT])(item);
        return;
    }
    auto *raw = reinterpret_cast<uint8_t *>(item);
    set_field(raw + ITEM_MODE, e.game_setup_mode.c_str());
    set_field(raw + ITEM_LIST, e.entrant_list.c_str());
    set_field(raw + ITEM_SCENE, e.scene.c_str());
    raw[ITEM_SERIES] = SERIES_F1;
    set_field(raw + ITEM_TITLE, e.title.c_str());
    set_field(raw + ITEM_DESCRIPTION, e.description.c_str());
    raw[ITEM_SHOWROOM] = 1;
}

void populate(HomeItem *item, void *node, uint32_t a7)
{
    void **vt = stock_slots();
    if (!vt)
        return;
    reinterpret_cast<Populate *>(vt[POPULATE_SLOT])(item, node, a7);
    Entry e;
    auto *vm = static_cast<uint8_t *>(item->button_node.node);
    if (!entry_of(item, e) || !vm)
        return;
    void *reg = *g_Vm_Registry, *parent = vm + 8;
    uint8_t no = 0;
    if (!e.title_localised) {
        frontend::vm::set_string(reg, parent, "title", e.title.c_str());
        Vm_Set_Bool(reg, parent, "title_localised", &no, 1);
    }
    if (!e.description_localised) {
        frontend::vm::set_string(reg, parent, "description", e.description.c_str());
        Vm_Set_Bool(reg, parent, "description_localised", &no, 1);
    }
}

bool name_is(uintptr_t holder, const std::string &want)
{
    uintptr_t text = 0;
    if (!holder || !mem::read(holder + HOLDER_TEXT, text) || !text || !mem::readable(text, want.size() + 1))
        return false;
    return std::memcmp(reinterpret_cast<const char *>(text), want.c_str(), want.size() + 1) == 0;
}

// The same walk the game's press makes, bounded: the mode named game_setup_mode in the menu's mode list, then the list
// named entrant_list in that mode's entrant setup modes.
bool list_in_mode(const HomeItem *item, const Entry &e, std::string &why)
{
    uintptr_t menu = 0, begin = 0, end = 0;
    auto *raw = reinterpret_cast<const uint8_t *>(item);
    if (!mem::read(reinterpret_cast<uintptr_t>(raw + ITEM_MENU), menu) || !menu || !mem::read(menu + MENU_MODES_BEGIN, begin) ||
        !mem::read(menu + MENU_MODES_END, end) || !begin || end < begin || (end - begin) % MODE_ENTRY ||
        (end - begin) / MODE_ENTRY > MAX_MODES) {
        why = "the tile has no menu systems to find game setup modes in";
        return false;
    }
    uintptr_t mode = 0;
    for (uintptr_t p = begin; p < end && !mode; p += MODE_ENTRY) {
        uintptr_t rec = 0, holder = 0;
        if (mem::read(p + MODE_ENTRY_AT, rec) && rec && mem::read(rec + MODE_NAME_HOLDER, holder) &&
            name_is(holder, e.game_setup_mode))
            mode = rec;
    }
    if (!mode) {
        why = "the menu has no game setup mode " + e.game_setup_mode;
        return false;
    }
    uint64_t setups = 0;
    if (!mem::read(mode + MODE_SETUP_COUNT, setups) || setups > MAX_SETUPS) {
        why = "game setup mode " + e.game_setup_mode + " has no readable entrant setup modes";
        return false;
    }
    for (uint64_t i = 0; i < setups; i++) {
        uintptr_t setup = 0;
        uint64_t lists = 0;
        if (!mem::read(mode + MODE_SETUPS + i * 8, setup) || !setup || !mem::read(setup + SETUP_LIST_COUNT, lists) ||
            lists > MAX_SETUP_LISTS)
            continue;
        for (uint64_t j = 0; j < lists; j++) {
            uintptr_t list = 0, holder = 0;
            if (mem::read(setup + SETUP_LISTS + j * 8, list) && list && mem::read(list + LIST_NAME_HOLDER, holder) &&
                name_is(holder, e.entrant_list))
                return true;
        }
    }
    why = "entrant list " + e.entrant_list + " is not in game setup mode " + e.game_setup_mode + "'s entrant setup modes";
    return false;
}

Action *press(HomeItem *item, Action *out)
{
    Entry e;
    std::string why = "the tile is not one this core added";
    void **vt = stock_slots();
    if (!vt || !entry_of(item, e) || !list_in_mode(item, e, why)) {
        if (auto n = press_lines.note())
            swofty::log("[ui.tile] showroom: tile %s pressed: %s; press ignored%s", e.id.empty() ? "?" : e.id.c_str(),
                        why.c_str(), n.tail ? n.tail : "");
        out->type = 1;
        out->str = nullptr;
        return out;
    }
    if (auto n = press_lines.note())
        swofty::log("[ui.tile] showroom: tile %s pressed: entrant list %s, game setup mode %s, scene %s%s", e.id.c_str(),
                    e.entrant_list.c_str(), e.game_setup_mode.c_str(), e.scene.c_str(), n.tail ? n.tail : "");
    return reinterpret_cast<Press *>(vt[PRESS_SLOT])(item, out);
}

HomeItem *item_of(const TileEntry *e)
{
    Tile *tile = nullptr;
    HomeItem *item = nullptr;
    if (!mem::read(&e->tile, tile) || !tile || !mem::read(&tile->item, item) || !item || !mem::readable(item, sizeof(HomeItem)))
        return nullptr;
    return item;
}

// The Showroom's F1 2025 tile, or null when the list is another screen's or the tile is not the item this core knows.
HomeItem *find_model(TileList *list, size_t &stock)
{
    stock = 0;
    auto b = reinterpret_cast<uintptr_t>(list->items_begin), e = reinterpret_cast<uintptr_t>(list->items_end);
    if (!b || e <= b || (e - b) % sizeof(TileEntry) || (e - b) / sizeof(TileEntry) > tr::TILE_CAP)
        return nullptr;
    stock = (e - b) / sizeof(TileEntry);
    std::vector<const char *> ids;
    std::vector<HomeItem *> items;
    for (auto *entry = list->items_begin; entry < list->items_end; entry++) {
        HomeItem *item = item_of(entry);
        items.push_back(item);
        ids.push_back(item ? chars_of(item->id) : nullptr);
    }
    auto at_model = model_index(ids);
    if (!at_model)
        return nullptr;
    HomeItem *model = items[*at_model];
    void **vt = nullptr;
    if (!mem::read(model, vt) || !vt || !mem::readable(vt - 1, (VTABLE_SLOTS + 1) * sizeof(void *)) ||
        reinterpret_cast<uintptr_t>(vt[FIRST_ENTRANT_SLOT]) != first_entrant) {
        if (auto n = shape_lines.note())
            swofty::log("[ui.tile] showroom: the %s tile's item is not the series item this core knows (slot %zu is not "
                        "FeTile_Get_ListFirstEntrantId); no showroom tile added%s",
                        MODEL_ID, FIRST_ENTRANT_SLOT, n.tail ? n.tail : "");
        return nullptr;
    }
    return model;
}

Db game_db()
{
    Db db;
    const SwoftyDb *t = runtime::db_table();
    if (!t || !t->available || !t->row || !t->int_at || !t->string_at || !t->available())
        return db;
    db.list_row = [t](const std::string &label) {
        SwoftyDbCursor c{};
        return t->row(LISTS_TABLE, label.c_str(), &c) == SWOFTY_ASSET_OK;
    };
    db.mode_row = [t](const std::string &label) {
        SwoftyDbCursor c{};
        return t->row(MODES_TABLE, label.c_str(), &c) == SWOFTY_ASSET_OK;
    };
    int64_t rows = 0;
    if (t->int_at(SCENE_COUNT_KEY, &rows) != SWOFTY_ASSET_OK || rows < 0 || rows > MAX_SCENE_ROWS)
        return db;
    std::vector<std::string> modes;
    for (int64_t i = 0; i < rows; i++) {
        const char *s = nullptr;
        if (t->string_at(scene_mode_key(i).c_str(), &s) == SWOFTY_ASSET_OK && s)
            modes.emplace_back(s);
    }
    db.scene_modes = std::move(modes);
    return db;
}

HomeItem *make_item(NeAllocator *alloc, void **vt)
{
    auto alloc_fn = reinterpret_cast<void *(*)(NeAllocator *, size_t, size_t)>(alloc->vtable->alloc);
    auto *item = static_cast<HomeItem *>(alloc_fn(alloc, ITEM_SIZE, ITEM_ALIGN));
    if (!item)
        return nullptr;
    reinterpret_cast<FeTile_ItemWithFiveStrings_Ctor_t *>(item_ctor)(item, alloc, MODEL_ID);
    *reinterpret_cast<void ***>(item) = vt;
    swofty::subclass(item,
                     {{POPULATE_SLOT, reinterpret_cast<void *>(&populate)},
                      {PRESS_SLOT, reinterpret_cast<void *>(&press)},
                      {STRINGS_SLOT, reinterpret_cast<void *>(&strings)}},
                     VTABLE_SLOTS);
    return item;
}

// Appends button_<index> and swaps its home item for a series item, the way the career content tiles swap theirs.
HomeItem *place_item(TileList *list, uint8_t index, void **vt, const std::string &id)
{
    size_t before = size_t(list->items_end - list->items_begin), after = 0;
    FeHome_Add_CareerTile(list, index);
    frontend::tile_list::last_item(list, &after);
    Tile *tile = after == before + 1 ? list->items_end[-1].tile : nullptr;
    auto *tile_alloc = tile ? at<NeAllocator *>(tile, TILE_ALLOCATOR) : nullptr;
    auto *alloc = at<NeAllocator *>(list, LIST_ALLOCATOR);
    if (!tile || !tile->item || !tile_alloc || !alloc) {
        swofty::log("[ui.tile] showroom: %s: the tile adder gave %zu -> %zu items; tile not added", id.c_str(), before, after);
        return nullptr;
    }
    HomeItem *item = make_item(alloc, vt);
    if (!item) {
        swofty::log("[ui.tile] showroom: %s: could not allocate its series item; button_%u stays a plain tile", id.c_str(),
                    unsigned(index));
        return nullptr;
    }
    HomeItem *old = tile->item;
    tile->item = item;
    std::memcpy(reinterpret_cast<uint8_t *>(tile) + TILE_ALLOCATOR, &alloc, sizeof alloc);
    reinterpret_cast<void (*)(HomeItem *, int)>(reinterpret_cast<void *const *>(old->vtable)[0])(old, 0);
    reinterpret_cast<void (*)(NeAllocator *, void *)>(tile_alloc->vtable->free)(tile_alloc, old);
    return item;
}

void list_end(SwoftyContext *c)
{
    auto *list = reinterpret_cast<TileList *>(c->r14);
    if (!list || !mem::readable(list, sizeof(TileList)))
        return;
    size_t stock = 0;
    HomeItem *model = find_model(list, stock);
    if (!model)
        return;
    {
        std::lock_guard<std::mutex> g(lock);
        entries.clear();
    }
    tr::Options opt;
    opt.cap = room_for(stock);
    auto found = tr::read(tr::Place::showroom, opt);
    for (auto &line : found.lines)
        if (auto n = build_lines.note())
            swofty::log("[ui.tile] %s%s", line.c_str(), n.tail ? n.tail : "");
    if (found.tiles.empty())
        return;
    void **vt = *reinterpret_cast<void ***>(model);
    stock_vt = vt;
    Db db = game_db();
    size_t added = 0, refused = 0;
    for (auto &t : found.tiles) {
        if (std::string why = refusal(t, db); !why.empty()) {
            refused++;
            if (auto n = refused_lines.note())
                swofty::log("[ui.tile] showroom: %s not added: %s%s", t.id.c_str(), why.c_str(), n.tail ? n.tail : "");
            continue;
        }
        auto index = uint8_t(stock + added + 1);
        HomeItem *item = place_item(list, index, vt, t.id);
        if (!item)
            break;
        {
            std::lock_guard<std::mutex> g(lock);
            entries[item] = Entry{t.id,        t.title,    t.description,         t.entrant_list, t.game_setup_mode,
                                  scene_of(t), !t.literal, !t.description_literal};
        }
        added++;
        if (auto n = build_lines.note())
            swofty::log("[ui.tile] showroom: tile %s added as button_%u (entrant list %s, game setup mode %s, scene %s)%s",
                        t.id.c_str(), unsigned(index), t.entrant_list.c_str(), t.game_setup_mode.c_str(), scene_of(t).c_str(),
                        n.tail ? n.tail : "");
    }
    if (auto n = build_lines.note())
        swofty::log("[ui.tile] showroom: %zu of %zu tile record(s) added after %zu stock tile(s) (%zu not added, %zu gated out, "
                    "%zu refused, %zu over the cap)%s",
                    added, found.tiles.size(), stock, refused, found.gated_out, found.refused, found.capped,
                    n.tail ? n.tail : "");
}

class ShowroomTiles final : public guards::SiteGuard {
public:
    ShowroomTiles()
        : SiteGuard(
              guards::CoreSetId::showroom_tiles,
              {
                  .set = MIXIN,
                  .name = "[ui.tile] showroom",
                  .env = "SWOFTY_SHOWROOM_TILES",
                  .keeps = {{"FeTile_Get_ListFirstEntrantId", &first_entrant}, {"FeTile_ItemWithFiveStrings_Ctor", &item_ctor}},
                  .needs = {SITE, "FeTile_Get_ListFirstEntrantId", "FeHome_Add_CareerTile", "FeTile_ItemWithFiveStrings_Ctor",
                            "Ne_Make_StrFromCStr", "Vm_Set_String", "Vm_Set_Bool", "g_Vm_Registry"},
                  .mixins = {{SITE, SWOFTY_MIXIN_SITE, 110, (void *)&list_end, nullptr}},
                  .armed = "ui.tile records of place showroom are added after the Showroom's stock series tiles",
              })
    {
    }

private:
    bool ready() const override { return tr::has_place(tr::Place::showroom); }
};

ShowroomTiles guard;

}

}
