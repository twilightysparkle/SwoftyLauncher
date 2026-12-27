#pragma once
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <map>
#include <string>
#include <string_view>
#include <utility>

#include "core/career/hub_calendar_logic.hpp"

// The race dates warning without the game: what the player is told at Team HQ when the season has fewer race dates left
// than rounds (hub_calendar_logic.hpp race_dates). The game stops at each date and races the next round there, so the
// rounds without a date are always the last ones: the season stops after round last. Career Mode Editor's Repair the
// round count (0.4.25 or newer) takes rounds away until every round left has a date, from the last one back and only
// rounds not started, and refuses to end the season at once. So it helps only before round last is finished.
//
// last is the number the repair would cut the season to, so both count the same way: the dates after today, and one more
// for a date that runs today while its round isn't in progress. Once the round is complete and a begun date still runs,
// that count can be one too high, so judge waits until those days are over. It also says nothing when a figure it needs
// did not read, or for a round in progress in this season with no date of its own. At the end of a year the championship
// is a season ahead of the calendar until the next year begins, so round 1 not started a season ahead says nothing. A new
// season whose calendar has no race weekend at all yet says nothing either. Career Mode Editor doesn't edit the rounds of
// a career with two players or of My Team, so without editor nobody is sent to the repair. unsure marks a shortage left
// unsaid, which doesn't forget what the player was told before.
//
// When the calendar and the championship are in different seasons, judge counts the calendar's season and the editor the
// championship's, so their numbers can differ; the repair is never advised then.
//
// Add-ons may still write dates after Team HQ opens: Career Mode Editor puts the dates of added rounds back after a
// load. So a warning waits for a second look (SecondLook), SECOND_LOOK_MS later in the same Team HQ visit, and is only
// given when both looks say the same.

namespace runtime::race_dates_warning {

enum class Kind { none, repair, ask, gone, no_dates };

struct Warning {
    Kind kind = Kind::none;
    uint32_t last = 0, rounds = 0;
    size_t without = 0;
    bool unsure = false;

    bool operator==(const Warning &) const = default;
};

inline Warning judge(const hub_calendar::RaceDates &d, const hub_calendar::Weekend &w, uint32_t season, int championship,
                     bool editor = true)
{
    namespace hc = hub_calendar;
    if (!w.round || w.round > w.rounds || w.progress > hc::WEEKEND_COMPLETE || championship < 0 || d.unknown || d.first < 0 ||
        d.last < 0)
        return {};
    bool fresh = w.round == 1 && w.progress == hc::WEEKEND_NOT_STARTED;
    if (fresh && (championship == int(season) + 1 || !d.weekends))
        return {};
    bool in_progress = w.progress == hc::WEEKEND_IN_PROGRESS, running = d.begun_today || d.waiting_today;
    bool stranded = in_progress && !w.complete && !running;
    size_t need = hc::rounds_left(w) + (stranded ? 1 : 0);
    size_t have = d.later + (running && !in_progress ? 1 : 0);
    if (have >= need)
        return {};
    Warning out;
    out.unsure = (w.progress == hc::WEEKEND_COMPLETE && d.begun_today) || (stranded && championship == int(season));
    if (out.unsure)
        return out;
    out.without = need - have;
    out.rounds = w.rounds;
    out.last = w.rounds - uint32_t(std::min<size_t>(out.without, w.rounds));
    if (!out.last)
        out.kind = Kind::no_dates;
    else if (w.round > out.last || (w.round == out.last && w.progress == hc::WEEKEND_COMPLETE))
        out.kind = Kind::gone;
    else
        out.kind = editor && championship == int(season) && w.to_come >= out.without ? Kind::repair : Kind::ask;
    return out;
}

inline const char *kind_name(Kind k)
{
    switch (k) {
    case Kind::repair:
        return "the calendar repair can shorten the season";
    case Kind::ask:
        return "the calendar repair can't put it right";
    case Kind::gone:
        return "no date is left, an earlier save is needed";
    case Kind::no_dates:
        return "no round has a date";
    default:
        return "nothing to say";
    }
}

inline std::string describe(const Warning &w)
{
    return std::to_string(w.without) + " round(s) without a race date, the season stops after round " + std::to_string(w.last) +
           " of " + std::to_string(w.rounds) + " (" + kind_name(w.kind) + ")";
}

// One warning per state of a career, not one per visit. The last one told counts, so a player who goes back to an earlier
// save is told what to do there, and a season put right that goes wrong again is told again.
class Told {
public:
    bool due(const std::string &career, int season, const Warning &w)
    {
        if (w.kind == Kind::none) {
            last_.erase(career);
            return false;
        }
        State now{season, w};
        auto [it, fresh] = last_.try_emplace(career, now);
        if (!fresh && it->second == now)
            return false;
        it->second = now;
        return true;
    }

    void forget(const std::string &career) { last_.erase(career); }

private:
    struct State {
        int season = -1;
        Warning warning;

        bool operator==(const State &) const = default;
    };
    std::map<std::string, State> last_;
};

constexpr uint64_t SECOND_LOOK_MS = 5000;

struct Seen {
    std::string career;
    int season = -1;
    Warning warning;

    bool operator==(const Seen &) const = default;
};

class SecondLook {
public:
    void look(uint64_t now, Seen seen)
    {
        waiting_ = seen.warning.kind != Kind::none;
        at_ = now + SECOND_LOOK_MS;
        seen_ = std::move(seen);
    }

    bool due(uint64_t now) const { return waiting_ && now >= at_; }
    void cancel() { waiting_ = false; }

    // Whether the second look agrees with the one before it. One that doesn't, but still has a warning, waits for the next.
    bool agrees(uint64_t now, const Seen &seen)
    {
        if (waiting_ && seen == seen_) {
            waiting_ = false;
            return true;
        }
        look(now, seen);
        return false;
    }

private:
    bool waiting_ = false;
    uint64_t at_ = 0;
    Seen seen_;
};

struct Text {
    std::string title, body;
};

struct Words {
    const char *languages, *title, *repair, *ask, *gone, *no_dates;
};

// The game's language codes, English last for every other one. The Career Mode Editor's button is English in all of them.
inline constexpr Words WORDS[] = {
    {"ger", "Renntermine fehlen",
     "In dieser Saison hat nicht jede Runde einen Renntermin, sie würde nach Runde {last} von {rounds} stehen bleiben. "
     "Bewahre eine Kopie deines Spielstands auf und nutze dann \"Repair the round count\" im Career Mode Editor (ab Version "
     "0.4.25), bevor du "
     "Runde {last} beendest. Das nimmt die Runden ohne Termin heraus.",
     "In dieser Saison hat nicht jede Runde einen Renntermin, sie würde nach Runde {last} von {rounds} stehen bleiben. "
     "Bewahre eine Kopie deines Spielstands auf, beende Runde {last} noch nicht und bitte im Launcher über \"Logs senden\" um "
     "Hilfe.",
     "Nach Runde {last} von {rounds} hat diese Saison keine Renntermine mehr, von hier aus geht sie nicht weiter. Rücke nicht "
     "weiter vor, sondern lade einen Spielstand von vor dem Ende von Runde {last}. Dort steht dann, was zu tun ist.",
     "Keine der {rounds} Runden dieser Saison hat einen Renntermin, sie kann nicht gefahren werden. Rücke nicht weiter vor, "
     "bewahre eine Kopie deines Spielstands auf und bitte im Launcher über \"Logs senden\" um Hilfe."},
    {"spa mex", "Faltan fechas de carrera",
     "No todas las rondas de esta temporada tienen fecha de carrera: se detendría después de la ronda {last} de {rounds}. "
     "Guarda una copia de tu partida y usa \"Repair the round count\" en Career Mode Editor (0.4.25 o posterior) antes de "
     "terminar la ronda {last}. "
     "Eso quita las rondas sin fecha.",
     "No todas las rondas de esta temporada tienen fecha de carrera: se detendría después de la ronda {last} de {rounds}. "
     "Guarda una copia de tu partida, no termines todavía la ronda {last} y pide ayuda con \"Enviar registros\" en el launcher.",
     "Después de la ronda {last} de {rounds} no quedan fechas de carrera, así que la temporada no puede seguir desde aquí. No "
     "avances: carga una partida de antes de terminar la ronda {last}. Allí este mensaje te dirá qué hacer.",
     "Ninguna de las {rounds} rondas de esta temporada tiene fecha de carrera, así que no se puede correr. No avances, guarda "
     "una copia de tu partida y pide ayuda con \"Enviar registros\" en el launcher."},
    {"bra", "Faltam datas de corrida",
     "Nem todas as etapas desta temporada têm data de corrida: ela pararia depois da etapa {last} de {rounds}. Guarde uma cópia "
     "do seu save e use \"Repair the round count\" no Career Mode Editor (0.4.25 ou mais recente) antes de terminar a etapa "
     "{last}. Isso remove as "
     "etapas sem data.",
     "Nem todas as etapas desta temporada têm data de corrida: ela pararia depois da etapa {last} de {rounds}. Guarde uma cópia "
     "do seu save, não termine a etapa {last} ainda e peça ajuda com \"Enviar logs\" no launcher.",
     "Depois da etapa {last} de {rounds} não há mais datas de corrida, então a temporada não pode continuar daqui. Não avance: "
     "carregue um save de antes de terminar a etapa {last}. Lá esta mensagem dirá o que fazer.",
     "Nenhuma das {rounds} etapas desta temporada tem data de corrida, então ela não pode ser disputada. Não avance, guarde uma "
     "cópia do seu save e peça ajuda com \"Enviar logs\" no launcher."},
    {"kor", "레이스 날짜 부족",
     "이번 시즌에는 레이스 날짜가 없는 라운드가 있어 전체 {rounds}라운드 중 {last}라운드 이후에 시즌이 멈춥니다. 세이브 "
     "사본을 보관한 다음, {last}라운드를 끝내기 전에 Career Mode Editor(0.4.25 이상)에서 \"Repair the round count\"를 "
     "사용하세요. 날짜가 "
     "없는 라운드가 제거됩니다.",
     "이번 시즌에는 레이스 날짜가 없는 라운드가 있어 전체 {rounds}라운드 중 {last}라운드 이후에 시즌이 멈춥니다. 세이브 "
     "사본을 보관하고, {last}라운드를 아직 끝내지 말고 런처의 \"로그 보내기\"로 도움을 요청하세요.",
     "전체 {rounds}라운드 중 {last}라운드 이후로 남은 레이스 날짜가 없어 여기서는 시즌을 이어갈 수 없습니다. 더 진행하지 "
     "말고 {last}라운드를 끝내기 전의 세이브를 불러오세요. 그러면 이 메시지가 할 일을 알려 줍니다.",
     "이번 시즌의 {rounds}개 라운드 모두 레이스 날짜가 없어 시즌을 진행할 수 없습니다. 더 진행하지 말고 세이브 사본을 "
     "보관한 다음 런처의 \"로그 보내기\"로 도움을 요청하세요."},
    {"rus", "Не хватает дат гонок",
     "Не у всех этапов этого сезона есть дата гонки: он остановится после этапа {last} из {rounds}. Сохраните копию своего "
     "сохранения и используйте \"Repair the round count\" в Career Mode Editor (0.4.25 или новее) до завершения этапа {last}. "
     "Этапы без даты будут "
     "убраны.",
     "Не у всех этапов этого сезона есть дата гонки: он остановится после этапа {last} из {rounds}. Сохраните копию своего "
     "сохранения, пока не завершайте этап {last} и попросите помощи через \"Отправить журналы\" в лаунчере.",
     "После этапа {last} из {rounds} дат гонок больше нет, поэтому отсюда сезон продолжить нельзя. Не продвигайтесь дальше: "
     "загрузите сохранение, сделанное до завершения этапа {last}. Там это сообщение подскажет, что делать.",
     "Ни у одного из этапов этого сезона (всего {rounds}) нет даты гонки, поэтому провести его нельзя. Не продвигайтесь дальше, "
     "сохраните копию своего сохранения и попросите помощи через \"Отправить журналы\" в лаунчере."},
    {"zhs", "缺少比赛日期",
     "本赛季并非每一轮都有比赛日期：赛季会在第 {last} 轮（共 {rounds} 轮）之后停住。请先保留一份存档副本，然后在完成第 {last} "
     "轮之前使用 Career Mode Editor（0.4.25 或更高版本）中的“Repair the round count”。没有日期的轮次会被移除。",
     "本赛季并非每一轮都有比赛日期：赛季会在第 {last} 轮（共 {rounds} 轮）之后停住。请保留一份存档副本，先不要完成第 {last} "
     "轮，并在启动器中通过“发送日志”寻求帮助。",
     "第 {last} 轮（共 {rounds} 轮）之后已没有比赛日期，赛季无法从这里继续。请不要继续推进，改为载入完成第 {last} 轮之前的"
     "存档。届时此消息会告诉你该怎么做。",
     "本赛季的 {rounds} 轮都没有比赛日期，因此无法进行。请不要继续推进，保留一份存档副本，并在启动器中通过“发送日志”寻求帮助。"},
    {"", "Race dates are missing",
     "Not every round of this season has a race date: it would stop after round {last} of {rounds}. Keep a copy of your save, "
     "then use \"Repair the round count\" with Career Mode Editor 0.4.25 or newer before you finish round {last}. That takes out "
     "the rounds "
     "without a date.",
     "Not every round of this season has a race date: it would stop after round {last} of {rounds}. Keep a copy of your save, "
     "don't finish round {last} yet, and ask for help with \"Send logs\" in the launcher.",
     "This season has no race dates left after round {last} of {rounds}, so it can't go on from here. Don't advance: load a "
     "save from before you finished round {last}. This message then says what to do there.",
     "None of this season's {rounds} rounds has a race date, so it can't be raced. Don't advance, keep a copy of your save and "
     "ask for help with \"Send logs\" in the launcher."},
};

inline const Words &words(std::string_view language)
{
    const Words *all = WORDS;
    size_t n = sizeof WORDS / sizeof *WORDS;
    for (size_t i = 0; i + 1 < n; ++i) {
        std::string_view codes = all[i].languages;
        for (size_t at = 0; language.size() == 3 && at + 3 <= codes.size(); at += 4)
            if (codes.substr(at, 3) == language)
                return all[i];
    }
    return all[n - 1];
}

inline std::string fill(std::string text, const Warning &w)
{
    auto put = [&](std::string_view key, uint32_t value) {
        std::string v = std::to_string(value);
        for (size_t at = 0; (at = text.find(key, at)) != std::string::npos; at += v.size())
            text.replace(at, key.size(), v);
    };
    put("{last}", w.last);
    put("{rounds}", w.rounds);
    return text;
}

inline Text text(const Warning &w, std::string_view language)
{
    const Words &t = words(language);
    const char *body = w.kind == Kind::repair     ? t.repair
                       : w.kind == Kind::ask      ? t.ask
                       : w.kind == Kind::gone     ? t.gone
                       : w.kind == Kind::no_dates ? t.no_dates
                                                  : nullptr;
    if (!body)
        return {};
    return {t.title, fill(body, w)};
}

}
