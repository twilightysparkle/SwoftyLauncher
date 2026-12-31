#pragma once
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <map>
#include <sstream>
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

// Whether the popup is shown. env is SWOFTY_RACE_DATES_POPUP: 0 turns it off everywhere, 1 on everywhere. Without it only
// the clear case is told: one player outside a room, not My Team, the calendar and the championship in the same season,
// no two race weekends on one day, and the same shortage on an earlier visit (Sightings).
inline bool popup_on(std::string_view env, bool clear) { return env == "1" || (env != "0" && clear); }

inline bool clear_case(const hub_calendar::RaceDates &d, uint32_t season, int championship, bool single)
{
    return single && !d.same_day && !d.unknown && championship >= 0 && uint32_t(championship) == season;
}

// A shortage as a Team HQ visit found it: the figures, the game day and the game start (session).
struct Sighting {
    int season = -1;
    uint32_t rounds = 0;
    size_t weekends = 0, without = 0;
    uint32_t day = 0;
    std::string session;
};

// The first visit of each career that found its present shortage, kept as one line per career across game starts.
class Sightings {
public:
    // Whether an earlier visit, on another day or in another session, found the same figures. A repair or an edit of the
    // rounds changes them, and they are counted anew.
    bool confirms(const std::string &career, const Sighting &now)
    {
        auto it = all_.find(career);
        if (it == all_.end() || it->second.season != now.season || it->second.rounds != now.rounds ||
            it->second.weekends != now.weekends || it->second.without != now.without) {
            all_[career] = now;
            changed_ = true;
            return false;
        }
        return it->second.day != now.day || it->second.session != now.session;
    }

    void forget(const std::string &career) { changed_ = all_.erase(career) > 0 || changed_; }

    // Whether there is something new to write since the last call.
    bool changed() { return std::exchange(changed_, false); }

    std::string text() const
    {
        std::string out;
        for (const auto &[career, s] : all_)
            out += career + '\t' + std::to_string(s.season) + '\t' + std::to_string(s.rounds) + '\t' +
                   std::to_string(s.weekends) + '\t' + std::to_string(s.without) + '\t' + std::to_string(s.day) + '\t' +
                   s.session + '\n';
        return out;
    }

    void read(const std::string &text)
    {
        all_.clear();
        std::istringstream lines(text);
        for (std::string line; std::getline(lines, line);) {
            std::istringstream fields(line);
            std::string career;
            Sighting s;
            if (std::getline(fields, career, '\t') &&
                fields >> s.season >> s.rounds >> s.weekends >> s.without >> s.day >> s.session)
                all_[career] = s;
        }
    }

private:
    std::map<std::string, Sighting> all_;
    bool changed_ = false;
};

constexpr uint64_t SECOND_LOOK_MS = 5000;

struct Seen {
    std::string career;
    int season = -1;
    Warning warning;
    bool clear = false; // clear_case
    size_t weekends = 0;
    uint32_t day = 0;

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
     "Runden ohne Renntermin in dieser Saison: {without} von {rounds}. Nach dem Kalender würde die Saison etwa nach Runde "
     "{last} stehen bleiben. Prüfe das, bevor Runde {last} beendet ist: Bleib am Team-Hauptquartier und öffne im Launcher "
     "Career Editor > Season. Die Karte „Round count“ entscheidet. Sagt sie, dass der Kalender nicht zu den "
     "Rennwochenenden passt, bewahre eine Kopie deines Spielstands auf und nutze \"Repair the round count\". Fehlt die "
     "Karte „Round count“, rücke nicht über Runde {last} hinaus vor und drücke im Launcher auf \"Logs senden\". "
     "Dafür brauchst du das Add-on Career Mode Editor (ab Version 0.4.25); fehlt es, beende das Spiel und installiere es "
     "zuerst im Launcher. Wechsle das Kalender-Add-on nicht mitten in einer Karriere.",
     "Runden ohne Renntermin in dieser Saison: {without} von {rounds}. Die Saison würde nach Runde {last} stehen bleiben. "
     "Bewahre eine Kopie deines Spielstands auf, beende Runde {last} noch nicht und bitte im Launcher über \"Logs senden\" "
     "um Hilfe. Wechsle das Kalender-Add-on nicht mitten in einer Karriere.",
     "Runden ohne Renntermin in dieser Saison: {without} von {rounds}. Nach Runde {last} gibt es keine Renntermine mehr, "
     "von hier aus geht die Saison nicht weiter. Rücke nicht weiter vor, sondern lade einen Spielstand von vor dem "
     "Wochenende von Runde {last}. Dort steht dann, was zu tun ist. Wechsle das Kalender-Add-on nicht mitten in einer "
     "Karriere.",
     "Keine der {rounds} Runden dieser Saison hat einen Renntermin, sie kann nicht gefahren werden. Rücke nicht weiter "
     "vor, bewahre eine Kopie deines Spielstands auf und bitte im Launcher über \"Logs senden\" um Hilfe. Wechsle das "
     "Kalender-Add-on nicht mitten in einer Karriere."},
    {"spa mex", "Faltan fechas de carrera",
     "Rondas de esta temporada sin fecha de carrera: {without} de {rounds}. Según el calendario, la temporada se "
     "detendría más o menos después de la ronda {last}. Compruébalo antes de que termine la ronda {last}: quédate en "
     "la sede del equipo y abre en el launcher Career Editor > Season. La tarjeta \"Round count\" decide: si dice que el "
     "calendario no coincide con los fines de semana de carrera, guarda una copia de tu partida y usa \"Repair the round "
     "count\". Si no aparece la tarjeta \"Round count\", no avances más allá de la ronda {last} y pulsa \"Enviar registros"
     "\" en el launcher. Necesitas el complemento Career Mode Editor (0.4.25 o posterior); si no lo tienes, cierra el juego "
     "e instálalo primero desde el launcher. No cambies el complemento de calendario en mitad de una trayectoria.",
     "Rondas de esta temporada sin fecha de carrera: {without} de {rounds}. La temporada se detendría después de la ronda "
     "{last}. Guarda una copia de tu partida, no termines todavía la ronda {last} y pide ayuda con \"Enviar registros\" en "
     "el launcher. No cambies el complemento de calendario en mitad de una trayectoria.",
     "Rondas de esta temporada sin fecha de carrera: {without} de {rounds}. Después de la ronda {last} no quedan fechas de "
     "carrera, así que la temporada no puede seguir desde aquí. No avances: carga una partida de antes del fin de semana "
     "de la ronda {last}. Allí este mensaje te dirá qué hacer. No cambies el complemento de calendario en mitad de una "
     "trayectoria.",
     "Ninguna de las {rounds} rondas de esta temporada tiene fecha de carrera, así que no se puede correr. No avances, "
     "guarda una copia de tu partida y pide ayuda con \"Enviar registros\" en el launcher. No cambies el complemento de "
     "calendario en mitad de una trayectoria."},
    {"bra", "Faltam datas de corrida",
     "Etapas desta temporada sem data de corrida: {without} de {rounds}. Pelo calendário, a temporada pararia mais ou "
     "menos depois da etapa {last}. Confira antes de a etapa {last} terminar: fique na sede da equipe e abra no launcher "
     "Career Editor > Season. O cartão \"Round count\" decide: se ele disser que o calendário não bate com os fins de "
     "semana de corrida, guarde uma cópia do seu save e use \"Repair the round count\". Se não houver cartão \"Round "
     "count\", não avance além da etapa {last} e use \"Enviar logs\" no launcher. É preciso o complemento Career Mode "
     "Editor (0.4.25 ou mais recente); se não estiver instalado, feche o jogo e instale-o primeiro pelo launcher. Não "
     "troque o complemento de calendário no meio de uma carreira.",
     "Etapas desta temporada sem data de corrida: {without} de {rounds}. A temporada pararia depois da etapa {last}. Guarde "
     "uma cópia do seu save, não termine a etapa {last} ainda e peça ajuda com \"Enviar logs\" no launcher. Não troque "
     "o complemento de calendário no meio de uma carreira.",
     "Etapas desta temporada sem data de corrida: {without} de {rounds}. Depois da etapa {last} não há mais datas de "
     "corrida, então a temporada não pode continuar daqui. Não avance: carregue um save de antes do fim de semana da "
     "etapa {last}. Lá esta mensagem dirá o que fazer. Não troque o complemento de calendário no meio de uma carreira.",
     "Nenhuma das {rounds} etapas desta temporada tem data de corrida, então ela não pode ser disputada. Não avance, "
     "guarde uma cópia do seu save e peça ajuda com \"Enviar logs\" no launcher. Não troque o complemento de calendário "
     "no meio de uma carreira."},
    {"kor", "레이스 날짜 부족",
     "이번 시즌에서 레이스 날짜가 없는 라운드: {rounds}라운드 중 {without}개. 캘린더상 시즌이 "
     "{last}라운드 무렵 이후에 멈출 수 있습니다. {last}라운드가 끝나기 전에 확인하세요. 팀 "
     "HQ에 머문 채 런처에서 Career Editor > Season을 여세요. \"Round count\" 카드가 기준입니다. "
     "카드에 캘린더가 레이스 주말과 맞지 않는다고 나오면 세이브 사본을 보관하고 \"Repair "
     "the round count\"를 사용하세요. \"Round count\" 카드가 없으면 {last}라운드 이후로 진행하지 "
     "말고 런처에서 \"로그 보내기\"를 누르세요. Career Mode Editor 애드온(0.4.25 이상)이 "
     "필요합니다. 설치되어 있지 않다면 게임을 종료하고 런처에서 먼저 설치하세요. 커리어 "
     "도중에는 캘린더 애드온을 바꾸지 마세요.",
     "이번 시즌에서 레이스 날짜가 없는 라운드: {rounds}라운드 중 {without}개. 시즌이 "
     "{last}라운드 이후에 멈춥니다. 세이브 사본을 보관하고, {last}라운드를 아직 끝내지 말고 "
     "런처의 \"로그 보내기\"로 도움을 요청하세요. 커리어 도중에는 캘린더 애드온을 바꾸지 "
     "마세요.",
     "이번 시즌에서 레이스 날짜가 없는 라운드: {rounds}라운드 중 {without}개. {last}라운드 "
     "이후로 남은 레이스 날짜가 없어 여기서는 시즌을 이어갈 수 없습니다. 더 진행하지 "
     "말고 {last}라운드 주말이 시작되기 전의 세이브를 불러오세요. 그러면 이 메시지가 할 "
     "일을 알려 줍니다. 커리어 도중에는 캘린더 애드온을 바꾸지 마세요.",
     "이번 시즌의 {rounds}개 라운드 모두 레이스 날짜가 없어 시즌을 진행할 수 없습니다. 더 "
     "진행하지 말고 세이브 사본을 보관한 다음 런처의 \"로그 보내기\"로 도움을 요청하세요. "
     "커리어 도중에는 캘린더 애드온을 바꾸지 마세요."},
    {"rus", "Не хватает дат гонок",
     "Этапы этого сезона без даты гонки: {without} из {rounds}. По календарю "
     "сезон остановится примерно после этапа {last}. Проверьте это до "
     "завершения этапа {last}: оставайтесь в штаб-квартире команды и "
     "откройте в лаунчере Career Editor > Season. Решает карточка \"Round count\": если "
     "в ней сказано, что календарь не совпадает с гоночными "
     "уик-эндами, сохраните копию своего сохранения и используйте \""
     "Repair the round count\". Если карточки \"Round count\" нет, не продвигайтесь "
     "дальше этапа {last} и нажмите \"Отправить журналы\" в лаунчере. Для "
     "этого нужно дополнение Career Mode Editor (0.4.25 или новее); если оно не "
     "установлено, закройте игру и сначала установите его в лаунчере. "
     "Не меняйте дополнение с календарём в середине карьеры.",
     "Этапы этого сезона без даты гонки: {without} из {rounds}. Сезон "
     "остановится после этапа {last}. Сохраните копию своего сохранения, "
     "пока не завершайте этап {last} и попросите помощи через \"Отправить "
     "журналы\" в лаунчере. Не меняйте дополнение с календарём в "
     "середине карьеры.",
     "Этапы этого сезона без даты гонки: {without} из {rounds}. После этапа {last} "
     "дат гонок больше нет, поэтому отсюда сезон продолжить нельзя. Не "
     "продвигайтесь дальше: загрузите сохранение, сделанное до "
     "начала уик-энда этапа {last}. Там это сообщение подскажет, что "
     "делать. Не меняйте дополнение с календарём в середине карьеры.",
     "Ни у одного из этапов этого сезона (всего {rounds}) нет даты гонки, "
     "поэтому провести его нельзя. Не продвигайтесь дальше, сохраните "
     "копию своего сохранения и попросите помощи через \"Отправить "
     "журналы\" в лаунчере. Не меняйте дополнение с календарём в "
     "середине карьеры."},
    {"zhs", "缺少比赛日期",
     "本赛季没有比赛日期的轮次：共 {rounds} 轮中有 {without} 轮。按赛历，赛季大约会在第 "
     "{last} 轮之后停住。请在第 {last} 轮结束之前检查：停留在车队总部，在启动器中打开 "
     "Career Editor > Season。以“Round count”卡片为准：如果卡片显示赛历与比赛周末不符，请先保"
     "留一份存档副本，再使用“Repair the round count”。如果没有“Round count”卡片，请不要推进"
     "到第 {last} 轮之后，并在启动器中点击“发送日志”。这需要 Career Mode Editor 插件（0.4.25 "
     "或更高版本）；如果尚未安装，请关闭游戏并先在启动器中安装。请不要在生涯中途更换"
     "赛历插件。",
     "本赛季没有比赛日期的轮次：共 {rounds} 轮中有 {without} 轮。赛季会在第 {last} 轮之后停住"
     "。请保留一份存档副本，先不要完成第 {last} 轮，并在启动器中通过“发送日志”寻求帮"
     "助。请不要在生涯中途更换赛历插件。",
     "本赛季没有比赛日期的轮次：共 {rounds} 轮中有 {without} 轮。第 {last} 轮之后已没有比赛日"
     "期，赛季无法从这里继续。请不要继续推进，改为载入第 {last} 轮比赛周末开始之前的存"
     "档。届时此消息会告诉你该怎么做。请不要在生涯中途更换赛历插件。",
     "本赛季的 {rounds} 轮都没有比赛日期，因此无法进行。请不要继续推进，保留一份存档副本"
     "，并在启动器中通过“发送日志”寻求帮助。请不要在生涯中途更换赛历插件。"},
    {"", "Race dates are missing",
     "Rounds of this season without a race date: {without} of {rounds}. By the calendar the season would stop after about "
     "round {last}. Check this before round {last} is over: stay at Team HQ and open Career Editor > Season in the "
     "launcher. Its Round count card decides. If the card says the calendar doesn't match the race weekends, keep a copy of "
     "your save and use \"Repair the round count\". If the card isn't there, don't advance past round {last} and press \""
     "Send logs\" in the launcher. This needs the Career Mode Editor add-on (0.4.25 or newer): if it isn't installed, close "
     "the game and install it in the launcher first. Don't change your calendar add-on in the middle of a career.",
     "Rounds of this season without a race date: {without} of {rounds}. The season would stop after round {last}. Keep a "
     "copy of your save, don't finish round {last} yet, and ask for help with \"Send logs\" in the launcher. Don't change "
     "your calendar add-on in the middle of a career.",
     "Rounds of this season without a race date: {without} of {rounds}. No race dates are left after round {last}, so the "
     "season can't go on from here. Don't advance: load a save from before round {last}'s weekend. This message then says "
     "what to do there. Don't change your calendar add-on in the middle of a career.",
     "None of this season's {rounds} rounds has a race date, so it can't be raced. Don't advance, keep a copy of your save "
     "and ask for help with \"Send logs\" in the launcher. Don't change your calendar add-on in the middle of a career."},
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
    put("{without}", uint32_t(w.without));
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
