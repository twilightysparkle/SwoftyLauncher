// Host-native unit test for the core's UI root children guard (native/src/core/guards/engine/ui_root_children_logic.hpp).
// Built and run by native/test/run_tests.sh ui_root_children.

#include "core/guards/engine/ui_root_children_logic.hpp"

#include <cstdio>
#include <cstring>
#include <memory>
#include <vector>

namespace rc = runtime::ui_root_children;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Element {
    alignas(16) unsigned char bytes[0x1b0] = {};
    std::vector<Element *> children;

    uintptr_t at() const { return reinterpret_cast<uintptr_t>(bytes); }
    uintptr_t slot() const { return *reinterpret_cast<const uintptr_t *>(bytes + rc::NODE_SLOT); }
    void set_slot(uintptr_t v) { *reinterpret_cast<uintptr_t *>(bytes + rc::NODE_SLOT) = v; }
};

// Lays a tree out as Ui_LayoutTree_FlattenNode does: depth first, one slot an element, then (n + 4) / 8 slots for the
// child indices that do not fit in it.
struct Tree {
    struct alignas(16) Slot {
        unsigned char bytes[rc::SLOT_BYTES];
    };

    std::vector<std::unique_ptr<Element>> elements;
    std::vector<Slot> slots;
    alignas(16) unsigned char walker[0x200] = {};
    alignas(16) unsigned char item[0x40] = {};

    Element *add(Element *parent)
    {
        elements.push_back(std::make_unique<Element>());
        Element *e = elements.back().get();
        if (parent)
            parent->children.push_back(e);
        return e;
    }

    std::vector<Element *> add(Element *parent, size_t n)
    {
        std::vector<Element *> out;
        for (size_t i = 0; i < n; i++)
            out.push_back(add(parent));
        return out;
    }

    static size_t size(const Element *e)
    {
        size_t n = 1 + (e->children.size() + 4) / 8;
        for (const Element *child : e->children)
            n += size(child);
        return n;
    }

    size_t place(Element *e, size_t index)
    {
        unsigned char *slot = slots[index].bytes;
        uintptr_t at = reinterpret_cast<uintptr_t>(slot);
        int64_t back = static_cast<int64_t>(e->at() - at) >> 4;
        uint64_t word = (uint64_t(back) & 0xfffffffffull) | (0x5ull << 36) | (0x7fffull << 49);
        std::memcpy(slot, &word, sizeof word);
        size_t n = e->children.size(), next = index + 1 + (n + 4) / 8;
        std::memset(slot + rc::SLOT_BYTES, 0xff, (next - index - 1) * rc::SLOT_BYTES);
        slot[rc::SLOT_COUNT] = uint8_t(n);
        for (size_t i = 0; i < 3; i++)
            std::memcpy(slot + rc::SLOT_CHILDREN + i * 2, &rc::NO_CHILD, 2);
        e->set_slot(at);
        for (size_t i = 0; i < n; i++) {
            uint16_t child = uint16_t(next);
            std::memcpy(slot + rc::SLOT_CHILDREN + i * 2, &child, sizeof child);
            next = place(e->children[i], next);
        }
        return next;
    }

    void flatten(uint8_t id = 3)
    {
        Element *root = elements[0].get();
        slots.assign(size(root), {});
        place(root, 0);
        uintptr_t buffer = reinterpret_cast<uintptr_t>(slots.data()), at = root->at();
        std::memcpy(walker + rc::WALKER_SLOTS + id * sizeof buffer, &buffer, sizeof buffer);
        std::memcpy(item + rc::ITEM_ROOT, &at, sizeof at);
        item[rc::ITEM_TREE] = id;
    }

    rc::Result release()
    {
        return rc::release([](uintptr_t, size_t) { return true; }, reinterpret_cast<uintptr_t>(walker),
                           reinterpret_cast<uintptr_t>(item));
    }

    size_t kept() const
    {
        size_t n = 0;
        for (auto &e : elements)
            n += e->slot() != 0;
        return n;
    }
};

static void wide(size_t n, size_t cleared, const char *what)
{
    Tree t;
    Element *root = t.add(nullptr);
    t.add(root, n);
    t.flatten();
    rc::Result r = t.release();
    expect(r.cleared == cleared && r.widest == n && r.tree == 3 && t.kept() == n + 1 - cleared, what);
}

int main()
{
    for (size_t n : {size_t(1), size_t(3), size_t(4), size_t(47), size_t(255)})
        wide(n, 0, "up to 255 children are all counted and nothing is written");
    wide(256, 257, "256 children count as none, and the whole tree is cleared");
    wide(257, 258, "257 children count as one, and the whole tree is cleared");
    wide(259, 260, "three counted children past the 256 are found");
    wide(600, 601, "600 children count as 88, and all of them are reached");

    {
        Tree t;
        Element *root = t.add(nullptr);
        auto top = t.add(root, 303);
        auto under_counted = t.add(top[0], 260);
        t.add(top[100], 10);
        t.add(under_counted[200], 2);
        t.flatten();
        rc::Result r = t.release();
        expect(r.cleared == 576 && r.widest == 303 && !t.kept(),
               "a wide parent inside a wide parent: every element of the tree is cleared");
    }

    {
        Tree t;
        Element *root = t.add(nullptr);
        Element *a = t.add(root);
        Element *b = t.add(a);
        t.add(b, 300);
        t.flatten();
        expect(t.release().cleared == 303 && !t.kept(), "a wide parent is found at depth");
    }

    {
        Tree t;
        Element *root = t.add(nullptr);
        auto children = t.add(root, 303);
        t.flatten();
        root->children.resize(10);
        expect(t.release().cleared == 304 && !t.kept() && !children[302]->slot(),
               "children taken off their parent after the flatten are still cleared");
    }

    {
        Tree t;
        Element *root = t.add(nullptr);
        auto children = t.add(root, 300);
        t.flatten();
        Tree::Slot foreign{};
        uintptr_t elsewhere = reinterpret_cast<uintptr_t>(&foreign);
        children[50]->set_slot(elsewhere);
        children[51]->set_slot(children[52]->slot());
        uintptr_t other = children[52]->slot();
        rc::Result r = t.release();
        expect(r.cleared == 299 && children[50]->slot() == elsewhere && children[51]->slot() == other,
               "a pointer that is not the element's own slot in this tree is left alone");
    }

    {
        Tree t;
        Element *root = t.add(nullptr);
        t.add(root, 300);
        t.flatten();
        t.item[rc::ITEM_TREE] = rc::NO_TREE;
        expect(t.release().cleared == 0 && t.kept() == 301, "an unregistered root is not touched");
    }

    {
        Tree t;
        Element *root = t.add(nullptr);
        t.add(root, 300);
        t.flatten();
        uint16_t back = 0;
        std::memcpy(t.slots[39].bytes + rc::SLOT_CHILDREN, &back, sizeof back);
        t.slots[39].bytes[rc::SLOT_COUNT] = 1;
        expect(t.release().cleared == 301 && !t.kept(), "a child index that points back is not followed");
    }

    {
        Tree t;
        Element *root = t.add(nullptr);
        t.add(root, 300);
        t.flatten();
        uintptr_t buffer = reinterpret_cast<uintptr_t>(t.slots.data());
        rc::Result r = rc::release([buffer](uintptr_t p, size_t) { return p != buffer; }, reinterpret_cast<uintptr_t>(t.walker),
                                   reinterpret_cast<uintptr_t>(t.item));
        expect(r.cleared == 0 && t.kept() == 301, "an unreadable slot buffer is not read");
    }

    return failed ? 1 : 0;
}
