#pragma once
#include <cstddef>
#include <string>
#include <string_view>
#include <vector>

#include "core/runtime/json.hpp"

// The words for a career that held a sponsor an add-on adds that this profile's database lacks: the loading screen can get
// stuck, and the game drops the sponsor's record while it loads. They stay true after a save has made that permanent, since
// the career keeps the code until it loads with the sponsor defined. In the game's language, English for every other one.

namespace career::sponsor_need {

struct Sponsor {
    std::string name, addon;
    // The add-on is on, so it is the sponsor that has to be added again.
    bool on = false;
};

inline std::vector<Sponsor> parse(const json::Value &list)
{
    std::vector<Sponsor> out;
    for (const json::Value &s : list.a) {
        if (s["name"].type != json::Value::Str || s["addon"].type != json::Value::Str)
            continue;
        out.push_back({s["name"].s, s["addon"].s, s["on"].type == json::Value::Bool && s["on"].b});
    }
    return out;
}

struct Words {
    const char *languages, *one, *many, *turn_on, *add_one, *add_many;
};

inline constexpr Words WORDS[] = {
    {"ger",
     "Diese Karriere hatte den Sponsor {sponsors}, den dieses Profil nicht hat. Sie kann beim Laden hängen bleiben. Wird sie "
     "ohne ihn gespeichert, verschwindet der Sponsor aus der Karriere.",
     "Diese Karriere hatte Sponsoren, die dieses Profil nicht hat: {sponsors}. Sie kann beim Laden hängen bleiben. Wird sie "
     "ohne sie gespeichert, verschwinden diese Sponsoren aus der Karriere.",
     "Schalte ein: {addons}.", "Füge ihn wieder hinzu in: {addons}.", "Füge sie wieder hinzu in: {addons}."},
    {"spa mex",
     "Esta carrera ha tenido el patrocinador {sponsors}, que este perfil no tiene. Puede quedarse atascada al cargar. "
     "Guardarla sin él elimina el patrocinador de la carrera.",
     "Esta carrera ha tenido patrocinadores que este perfil no tiene: {sponsors}. Puede quedarse atascada al cargar. "
     "Guardarla sin ellos los elimina de la carrera.",
     "Activa: {addons}.", "Vuelve a añadirlo en: {addons}.", "Vuelve a añadirlos en: {addons}."},
    {"bra",
     "Esta carreira já teve o patrocinador {sponsors}, que este perfil não tem. Ela pode travar no carregamento. Salvá-la sem "
     "ele remove o patrocinador da carreira.",
     "Esta carreira já teve patrocinadores que este perfil não tem: {sponsors}. Ela pode travar no carregamento. Salvá-la sem "
     "eles os remove da carreira.",
     "Ative: {addons}.", "Adicione-o novamente em: {addons}.", "Adicione-os novamente em: {addons}."},
    {"kor",
     "이 커리어에는 이 프로필에 없는 스폰서({sponsors})가 있었습니다. 불러오는 중에 멈출 수 있습니다. 스폰서 없이 저장하면 "
     "커리어에서 해당 스폰서가 제거됩니다.",
     "이 커리어에는 이 프로필에 없는 스폰서들({sponsors})이 있었습니다. 불러오는 중에 멈출 수 있습니다. 스폰서 없이 저장하면 "
     "커리어에서 해당 스폰서들이 제거됩니다.",
     "다음을 켜세요: {addons}.", "다음에서 다시 추가하세요: {addons}.", "다음에서 다시 추가하세요: {addons}."},
    {"rus",
     "В этой карьере был спонсор {sponsors}, которого нет в этом профиле. Она может зависнуть на загрузке. Если сохранить её "
     "без него, спонсор будет удалён из карьеры.",
     "В этой карьере были спонсоры, которых нет в этом профиле: {sponsors}. Она может зависнуть на загрузке. Если сохранить "
     "её без них, эти спонсоры будут удалены из карьеры.",
     "Включите: {addons}.", "Добавьте его снова в: {addons}.", "Добавьте их снова в: {addons}."},
    {"zhs", "此生涯曾有本配置中没有的赞助商 {sponsors}。载入时可能会卡住。在缺少该赞助商的情况下存档，会将其从生涯中移除。",
     "此生涯曾有本配置中没有的赞助商 {sponsors}。载入时可能会卡住。在缺少这些赞助商的情况下存档，会将它们从生涯中移除。",
     "请启用：{addons}。", "请在以下插件中重新添加：{addons}。", "请在以下插件中重新添加：{addons}。"},
    {"",
     "This career has had the sponsor {sponsors}, which this profile does not have. It can get stuck loading. Saving it "
     "without the sponsor removes the sponsor from the career.",
     "This career has had sponsors this profile does not have: {sponsors}. It can get stuck loading. Saving it without them "
     "removes them from the career.",
     "Turn on: {addons}.", "Add it again in: {addons}.", "Add them again in: {addons}."},
};

inline const Words &words(std::string_view language)
{
    constexpr size_t n = sizeof WORDS / sizeof *WORDS;
    for (size_t i = 0; i + 1 < n; ++i) {
        std::string_view codes = WORDS[i].languages;
        for (size_t at = 0; language.size() == 3 && at + 3 <= codes.size(); at += 4)
            if (codes.substr(at, 3) == language)
                return WORDS[i];
    }
    return WORDS[n - 1];
}

inline std::string text(const std::vector<Sponsor> &sponsors, std::string_view language)
{
    constexpr size_t MAX_NAMES = 4;
    const Words &t = words(language);
    const bool chinese = std::string_view(t.languages) == "zhs";
    const char *comma = chinese ? "、" : ", ";
    std::string names, off, on;
    size_t added_again = 0;
    for (size_t i = 0; i < sponsors.size(); ++i) {
        const Sponsor &s = sponsors[i];
        if (i < MAX_NAMES)
            names += (i ? comma : "") + s.name;
        std::string &addons = s.on ? on : off;
        added_again += s.on;
        if ((comma + addons + comma).find(comma + s.addon + comma) == std::string::npos)
            addons += (addons.empty() ? "" : comma) + s.addon;
    }
    if (sponsors.size() > MAX_NAMES)
        names += " +" + std::to_string(sponsors.size() - MAX_NAMES);
    auto with = [](std::string from, std::string_view key, const std::string &value) {
        if (size_t at = from.find(key); at != std::string::npos)
            from.replace(at, key.size(), value);
        return from;
    };
    // Chinese and its full stop take no space between sentences.
    const char *space = chinese ? "" : " ";
    std::string out = with(sponsors.size() == 1 ? t.one : t.many, "{sponsors}", names);
    if (!off.empty())
        out += space + with(t.turn_on, "{addons}", off);
    if (!on.empty())
        out += space + with(added_again == 1 ? t.add_one : t.add_many, "{addons}", on);
    return out;
}

}
