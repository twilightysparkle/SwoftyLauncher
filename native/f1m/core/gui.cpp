#include "gui.hpp"

#include <swofty/json.hpp>

namespace f1m::gui {

Status views_json(Platform &p, const Rows &rows, uintptr_t mode, const IsA &is_a, std::string *json)
{
    using swofty::json::Array;
    using swofty::json::Object;
    using swofty::json::Value;
    uintptr_t manager = 0;
    if (!mode || !p.get(mode + MODE_EVENTS_MANAGER, &manager) || !manager || !is_a(manager, "ManagementGUIEventsManager"))
        return Status::refused("the career has no GUI events manager (not at a career screen)");
    uintptr_t map = manager + MANAGER_VIEWS, elements = 0, secondary = 0;
    int32_t num = 0, num_bits = 0;
    if (!p.get(map + MAP_DATA, &elements) || !p.get(map + MAP_NUM, &num) || !p.get(map + MAP_SECONDARY_BITS, &secondary) ||
        !p.get(map + MAP_NUM_BITS, &num_bits) || !elements || num <= 0 || static_cast<size_t>(num) > MAX_VIEWS ||
        num_bits < num || (!secondary && static_cast<size_t>(num) > INLINE_BITS))
        return Status::refused("the GUI events manager's view map does not read");
    uintptr_t fanfares_class = 0, mail_class = 0, fanfares = 0, mail = 0;
    if (rows.fanfares_class && !p.call(rows.fanfares_class, 0, 0, 0, &fanfares_class))
        fanfares_class = 0;
    if (rows.mail_class && !p.call(rows.mail_class, 0, 0, 0, &mail_class))
        mail_class = 0;
    Array views;
    uintptr_t bits = secondary ? secondary : map + MAP_INLINE_BITS;
    for (int32_t i = 0; i < num; i++) {
        uint32_t word = 0;
        uintptr_t cls = 0, view = 0;
        if (!p.get(bits + static_cast<uintptr_t>(i / 32) * 4, &word) || !((word >> (i % 32)) & 1))
            continue;
        if (!p.get(elements + static_cast<uintptr_t>(i) * ELEMENT, &cls) ||
            !p.get(elements + static_cast<uintptr_t>(i) * ELEMENT + 8, &view))
            continue;
        if (cls && cls == fanfares_class)
            fanfares = view;
        if (cls && cls == mail_class)
            mail = view;
        Object e;
        e["class"] = static_cast<int64_t>(cls);
        e["view"] = static_cast<int64_t>(view);
        views.emplace_back(Value(std::move(e)));
    }
    Object o;
    o["events_manager"] = static_cast<int64_t>(manager);
    o["views"] = Value(std::move(views));
    o["fanfares_class"] = static_cast<int64_t>(fanfares_class);
    o["mail_class"] = static_cast<int64_t>(mail_class);
    o["fanfares"] = static_cast<int64_t>(fanfares);
    o["mail"] = static_cast<int64_t>(mail);
    *json = swofty::json::dump(Value(std::move(o)));
    return Status::good();
}

} // namespace f1m::gui
