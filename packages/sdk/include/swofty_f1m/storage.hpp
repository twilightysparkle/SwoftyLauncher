// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <string_view>
#include <vector>
#include <swofty_f1m/host.hpp>

// The addon's own files, in its data folder. Updates and restores leave them alone. A path is relative, with / between its
// parts; one that leaves the folder is refused. Any thread.

namespace swofty::f1m::storage {

inline Result<std::string> read(const std::string &path)
{
    std::string buf(4096, '\0');
    for (int tries = 0; tries < 4; tries++) {
        std::size_t size = 0;
        const Status s = detail::call(&SwoftyF1mHost::storage, &SwoftyF1mStorage::read, path.c_str(),
                                      static_cast<void *>(buf.data()), buf.size(), &size);
        if (!s)
            return s;
        const bool whole = size <= buf.size();
        buf.resize(size);
        if (whole)
            return buf;
    }
    return Status{Code::failed, "the file keeps growing"};
}

// Replaces the file in one step.
inline Status write(const std::string &path, std::string_view data)
{
    return detail::call(&SwoftyF1mHost::storage, &SwoftyF1mStorage::write, path.c_str(), static_cast<const void *>(data.data()),
                        data.size());
}

inline Status append(const std::string &path, std::string_view data)
{
    return detail::call(&SwoftyF1mHost::storage, &SwoftyF1mStorage::append, path.c_str(), static_cast<const void *>(data.data()),
                        data.size());
}

inline Status remove(const std::string &path)
{
    return detail::call(&SwoftyF1mHost::storage, &SwoftyF1mStorage::remove, path.c_str());
}

// The names in a folder, folders with a / at the end.
inline Result<std::vector<std::string>> list(const std::string &dir = "")
{
    const auto names = detail::text(&SwoftyF1mHost::storage, &SwoftyF1mStorage::list, dir.c_str());
    if (!names)
        return names.status;
    std::vector<std::string> out;
    for (std::string_view rest = *names; !rest.empty();) {
        const auto end = rest.find('\n');
        if (const auto name = rest.substr(0, end); !name.empty())
            out.emplace_back(name);
        rest.remove_prefix(end == std::string_view::npos ? rest.size() : end + 1);
    }
    return out;
}

}
