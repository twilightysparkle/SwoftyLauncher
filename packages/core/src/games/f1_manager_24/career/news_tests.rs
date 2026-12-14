use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;
use crate::games::f1_manager_24::career::inbox::Wait;
use crate::games::f1_manager_24::career::{Career, Did, strings};
use crate::games::f1_manager_24::saves::tests::{career_file, temp};

const REAL: &str = "SWOFTY_F1M_SAVES";
const CAREER: &str = "14AB3A7D80C56D21706021A9BEE6A2C5";

/// The mail tables as the game makes them, and the rows they point at.
const SCHEMA: &str = "
CREATE TABLE Mail_Enum_Attachment_Status (Status INTEGER PRIMARY KEY NOT NULL,Name TEXT NOT NULL);
CREATE TABLE Mail_Enum_BlockType (Type INTEGER UNIQUE PRIMARY KEY NOT NULL,Name TEXT NOT NULL);
CREATE TABLE Mail_Enum_Trigger (Value INTEGER PRIMARY KEY NOT NULL,Name TEXT NOT NULL);
CREATE TABLE Mail_Enum_Attachment_StatType (Type INTEGER PRIMARY KEY NOT NULL,Name TEXT NOT NULL);
CREATE TABLE Mail_Enum_ChainType (Value INTEGER PRIMARY KEY NOT NULL, Name STRING NOT NULL);
CREATE TABLE Mail_Inbox (MailID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, Day INTEGER DEFAULT NULL, Subject text DEFAULT NULL, Icon text DEFAULT NULL, ReferenceID INTEGER NOT NULL DEFAULT -1, SenderName text DEFAULT NULL, SenderSubLabel text DEFAULT NULL, SenderIcon text DEFAULT NULL, StretchOddAttachments INTEGER DEFAULT (0), Filters INTEGER NOT NULL DEFAULT 0, Unread INTEGER NOT NULL DEFAULT 1, BlockType INTEGER NOT NULL DEFAULT 0, InitialBlockType INTEGER NOT NULL DEFAULT 0, OnReadTrigger INTEGER NOT NULL DEFAULT 0, Flagged INTEGER DEFAULT 0, FOREIGN KEY (BlockType) REFERENCES Mail_Enum_BlockType (Type) ON DELETE CASCADE ON UPDATE RESTRICT, FOREIGN KEY (InitialBlockType) REFERENCES Mail_Enum_BlockType (Type) ON DELETE CASCADE ON UPDATE RESTRICT, FOREIGN KEY (OnReadTrigger) REFERENCES Mail_Enum_Trigger (Value) ON DELETE CASCADE ON UPDATE RESTRICT);
CREATE TABLE Mail_Dilemmas_Responses (MailID INTEGER NOT NULL,ResponseNumber INTEGER NOT NULL,Selected INTEGER NOT NULL DEFAULT 0,Label text NOT NULL,Icon text DEFAULT NULL,PRIMARY KEY (MailID,ResponseNumber),FOREIGN KEY (MailID) REFERENCES Mail_Inbox (MailID) ON DELETE CASCADE ON UPDATE CASCADE);
CREATE TABLE Mail_Dilemmas_ResponseEffects (MailID INTEGER NOT NULL,ResponseNumber INTEGER NOT NULL,EffectNumber INTEGER NOT NULL,Label text NOT NULL,Status text NOT NULL,Icon text DEFAULT NULL,ReferenceID INTEGER NOT NULL DEFAULT -1,SubReferenceID INTEGER DEFAULT NULL,Effect INTEGER NOT NULL,EffectType INTEGER NOT NULL,Value decimal(10,6) NOT NULL,Duration INTEGER DEFAULT NULL,Hidden INTEGER NOT NULL DEFAULT 0,PRIMARY KEY (MailID,ResponseNumber,EffectNumber),FOREIGN KEY (MailID, ResponseNumber) REFERENCES Mail_Dilemmas_Responses (MailID, ResponseNumber) ON DELETE CASCADE ON UPDATE CASCADE);
CREATE TABLE Mail_Inbox_Attachments (AttachmentID INTEGER PRIMARY KEY NOT NULL,MailID INTEGER NOT NULL,Name TEXT NOT NULL,FOREIGN KEY (MailID) REFERENCES Mail_Inbox (MailID) ON DELETE CASCADE);
CREATE TABLE Mail_Inbox_Links (MailID INTEGER NOT NULL,Address TEXT NOT NULL,LinkNumber INTEGER NOT NULL,Label TEXT NOT NULL,Icon TEXT DEFAULT NULL,PRIMARY KEY (MailID,Address),FOREIGN KEY (MailID) REFERENCES Mail_Inbox (MailID) ON DELETE CASCADE);
CREATE TABLE Mail_Chains (ChainType INTEGER NOT NULL REFERENCES Mail_Enum_ChainType (Value) ON DELETE CASCADE ON UPDATE RESTRICT, ReferenceID INTEGER NOT NULL DEFAULT (- 1), SubReferenceID INTEGER NOT NULL DEFAULT (- 1), LastTriggerDay INTEGER NOT NULL, Cooldown INTEGER NOT NULL, Completed INTEGER NOT NULL DEFAULT (0), PRIMARY KEY (ChainType, ReferenceID, SubReferenceID));
CREATE TABLE Mail_ChainSequences (ChainType INTEGER NOT NULL, ReferenceID INTEGER DEFAULT (- 1) NOT NULL, SubReferenceID INTEGER NOT NULL DEFAULT (- 1), Position INTEGER NOT NULL, MailID INTEGER NOT NULL REFERENCES Mail_Inbox (MailID) ON DELETE CASCADE ON UPDATE RESTRICT, PRIMARY KEY (ChainType, ReferenceID, SubReferenceID, Position), FOREIGN KEY (ChainType, ReferenceID, SubReferenceID) REFERENCES Mail_Chains (ChainType, ReferenceID, SubReferenceID) ON DELETE CASCADE ON UPDATE RESTRICT);
CREATE TABLE Mail_Inbox_AttachmentStats (AttachmentStatID INTEGER PRIMARY KEY NOT NULL, AttachmentID INTEGER NOT NULL, Name TEXT NOT NULL, Type INTEGER NOT NULL, Status INTEGER NOT NULL, Icon TEXT DEFAULT NULL, Modifiers TEXT DEFAULT NULL, FOREIGN KEY (AttachmentID) REFERENCES Mail_Inbox_Attachments (AttachmentID) ON DELETE CASCADE, FOREIGN KEY (Type) REFERENCES Mail_Enum_Attachment_StatType (Type), FOREIGN KEY (Status) REFERENCES Mail_Enum_Attachment_Status (Status));
CREATE TABLE Mail_Inbox_AttachmentStats_StringValues (AttachmentStatID INTEGER NOT NULL REFERENCES Mail_Inbox_AttachmentStats (AttachmentStatID) ON DELETE CASCADE ON UPDATE RESTRICT, Number INTEGER NOT NULL, Value STRING NOT NULL, PRIMARY KEY (AttachmentStatID, Number));
CREATE TABLE Mail_Inbox_AttachmentStats_Values (AttachmentStatID INTEGER REFERENCES Mail_Inbox_AttachmentStats (AttachmentStatID) ON DELETE CASCADE ON UPDATE RESTRICT NOT NULL, Number INTEGER NOT NULL, Value DECIMAL (10, 5) NOT NULL, NumOfDecimals INTEGER NOT NULL, PRIMARY KEY (AttachmentStatID, Number));
CREATE TABLE Mail_Inbox_Sections (MailID INTEGER REFERENCES Mail_Inbox (MailID) ON DELETE CASCADE ON UPDATE RESTRICT NOT NULL, Number INTEGER NOT NULL, Title TEXT, Text TEXT, Image TEXT, ImageCaption TEXT, PRIMARY KEY (MailID, Number));
CREATE TABLE Teams (Formula INTEGER NOT NULL, TeamID INTEGER PRIMARY KEY NOT NULL, TeamName TEXT, TeamNameLocKey TEXT);
CREATE TABLE Staff_BasicData (StaffID INTEGER PRIMARY KEY NOT NULL, FirstName TEXT NOT NULL, LastName TEXT NOT NULL);
CREATE TABLE Staff_GameData (StaffID INTEGER PRIMARY KEY NOT NULL REFERENCES Staff_BasicData (StaffID), StaffType INTEGER NOT NULL);
CREATE TABLE Staff_Contracts (StaffID INTEGER NOT NULL, ContractType INTEGER NOT NULL DEFAULT 0, TeamID INTEGER NOT NULL REFERENCES Teams (TeamID), PosInTeam INTEGER NOT NULL);
CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY NOT NULL, Name TEXT NOT NULL);
CREATE TABLE Races (RaceID INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, SeasonID INTEGER NOT NULL, Day INTEGER NOT NULL, TrackID INTEGER NOT NULL REFERENCES Races_Tracks (TrackID));
CREATE TABLE Player (FirstName TEXT, LastName TEXT, TeamID INTEGER REFERENCES Teams (TeamID), FirstGameDay INTEGER);
CREATE TABLE Player_State (Day INTEGER, CurrentSeason INTEGER);

INSERT INTO Mail_Enum_Attachment_Status VALUES (0, 'Neutral'), (1, 'Negative'), (2, 'Positive'), (3, 'Warning');
INSERT INTO Mail_Enum_BlockType VALUES (0, 'None'), (1, 'Attention'), (2, 'RequiresResponse');
INSERT INTO Mail_Enum_Trigger VALUES (0, 'None'), (1, 'Tutorial');
WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 22)
  INSERT INTO Mail_Enum_Attachment_StatType SELECT i, 'Type' || i FROM n;
INSERT INTO Mail_Enum_ChainType VALUES (1, 'DriverUnhappy');
INSERT INTO Teams VALUES (1, 1, 'Ferrari', '[TeamName_F1_Ferrari]'), (1, 2, 'McLaren', '[TeamName_F1_McLaren]'),
  (2, 11, 'Prema', '[TeamName_F2_PremaRacing]');
INSERT INTO Staff_BasicData VALUES (1, '[StaffName_Forename_Male_Lando]', '[StaffName_Surname_Norris]'),
  (2, '[StaffName_Forename_Male_Pete]', '[StaffName_Surname_Engineer]'),
  (3, '[StaffName_Forename_Female_Jo]', '[StaffName_Surname_Reporter]');
INSERT INTO Staff_GameData VALUES (1, 0), (2, 2), (3, 1);
INSERT INTO Staff_Contracts VALUES (1, 0, 11, 1), (1, 0, 2, 1), (2, 0, 2, 1);
INSERT INTO Races_Tracks VALUES (1, 'AlbertPark'), (2, 'Bahrain');
INSERT INTO Races VALUES (1, 2025, 45725, 2), (2, 2025, 45739, 1);
INSERT INTO Player VALUES ('Jo', 'Manager', 2, 45700);
INSERT INTO Player_State VALUES (45737, 2025);

INSERT INTO Mail_Inbox (MailID, Day, Subject, Icon, ReferenceID, SenderName, SenderSubLabel, SenderIcon, Filters, Unread, BlockType, InitialBlockType, Flagged) VALUES
  (1, 45701, '[MAIL_WELCOME]', 'board', -1, '[MAIL_SENDER_BOARD]', NULL, 'board', 1, 0, 0, 0, 0),
  (2, 45730, '[MAIL_DILEMMA_SUBJECT]', 'staff', 2, NULL, NULL, NULL, 1024, 1, 2, 2, 0),
  (3, 45736, '[MAIL_RACE_PREP]', 'flag', -1, '[MAIL_SENDER_F1JOURNALIST]', NULL, 'journalism', 128, 1, 1, 1, 0),
  (4, 45735, '[MAIL_UNHAPPY_1]', 'helmet', 1, NULL, NULL, NULL, 1024, 0, 0, 0, 0),
  (5, 45720, '[MAIL_NEWS_ROUNDUP]', 'journalism', -1, '[MAIL_SENDER_REPORTER_2]', NULL, 'journalism', 32, 0, 0, 0, 0),
  (6, 45721, '[MAIL_NEWS_GOSSIP]', 'journalism', -1, '[MAIL_SENDER_REPORTER_2]', NULL, 'journalism', 32, 0, 0, 0, 1),
  (7, 45722, '[MAIL_NEWS_UNREAD]', 'journalism', -1, '[MAIL_SENDER_REPORTER_2]', NULL, 'journalism', 32, 1, 0, 0, 0);
INSERT INTO Mail_Inbox_Sections VALUES (5, 1, NULL, '[MAIL_NEWS_ROUNDUP_TEXT]', 'TeamPrincipals/team_2_var_1', NULL);
INSERT INTO Mail_Dilemmas_Responses VALUES (2, 1, 0, '[MAIL_DILEMMA_A]', NULL), (2, 2, 0, '[MAIL_DILEMMA_B]', NULL);
INSERT INTO Mail_Dilemmas_ResponseEffects VALUES (2, 1, 1, '[EFFECT]', '2', NULL, 2, NULL, 9, 1, 0.05, 30, 0);
INSERT INTO Mail_Chains VALUES (1, 1, -1, 45735, 60, 0);
INSERT INTO Mail_ChainSequences VALUES (1, 1, -1, 1, 4);
INSERT INTO Mail_Inbox_Attachments VALUES (3, 5, '[MAIL_ATTACHMENT]');
INSERT INTO Mail_Inbox_AttachmentStats VALUES (8, 3, '[STAT]', 2, 0, NULL, NULL), (9, 3, '', 10, 0, NULL, NULL);
INSERT INTO Mail_Inbox_AttachmentStats_Values VALUES (8, 1, 7, 0), (9, 1, 1, 0), (9, 2, -1, 0), (9, 3, 2, 0);
INSERT INTO Mail_Inbox_AttachmentStats_StringValues VALUES (9, 1, '[TeamName_F1_McLaren]');
INSERT INTO Mail_Inbox_Links VALUES (5, 'Staff.Details/1', 0, '[StaffName_FullName:Forename=[StaffName_Forename_Male_Lando]:Surname=[StaffName_Surname_Norris]]', 'helmet');
";

fn fixture(name: &str) -> (PathBuf, Career) {
    let t = temp(name);
    let db_path = t.join("career.db");
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    drop(conn);
    let db = std::fs::read(&db_path).unwrap();
    let path = t.join("save0.sav");
    std::fs::write(&path, career_file([&db, b"older".as_slice(), b"oldest"])).unwrap();
    let career = Career::open(&path).unwrap();
    (t, career)
}

fn data(t: &Path) -> PathBuf {
    t.join("data")
}

fn count(c: &Career, q: &str) -> i64 {
    c.db().conn.query_row(q, [], |r| r.get(0)).unwrap()
}

fn text(c: &Career, q: &str) -> String {
    c.db().conn.query_row(q, [], |r| r.get(0)).unwrap()
}

fn mails(c: &Career) -> i64 {
    count(c, "SELECT count(*) FROM Mail_Inbox")
}

type SenderRow = (String, i64, Option<String>, Option<String>, Option<String>);

fn article() -> Story {
    Story {
        kind: StoryKind::News,
        from: Sender::Staff(3),
        subject: "Norris signs for another year".into(),
        body: vec![Block {
            title: Some("Paddock".into()),
            text: "McLaren kept their man.\n\nThe deal runs to 2027 & beyond.".into(),
            image: Some("TeamPrincipals/team_2_var_1".into()),
            caption: Some("At the factory".into()),
        }],
        heading: Some("The deal".into()),
        cards: vec![
            Card::Person { id: 1, note: None },
            Card::Team {
                id: 2,
                note: Some("Constructors' leaders".into()),
            },
            Card::Track { id: 1 },
            Card::Row {
                label: "Salary".into(),
                value: Value::Money(20_000_000),
                mood: Mood::Good,
                icon: Some("cash".into()),
            },
            Card::Row {
                label: "Fans pleased".into(),
                value: Value::Percent(87.5),
                mood: Mood::Neutral,
                icon: None,
            },
            Card::Text {
                text: "More to come.".into(),
            },
        ],
        links: vec![
            Link {
                to: Target::Person(1),
                label: None,
            },
            Link {
                to: Target::Standings,
                label: Some("The table".into()),
            },
        ],
        ..Story::default()
    }
}

#[test]
fn a_news_article_goes_into_the_inbox_with_its_sender_body_cards_and_links() {
    let (t, mut c) = fixture("news-article");
    let made = c.post(&article(), &data(&t)).unwrap();
    assert_eq!(made[0].edit.table, "Mail_Inbox");
    assert_eq!(made[0].edit.rowid, 8);
    assert_eq!(made[0].did, Did::Insert);
    assert!(made.iter().all(|m| m.did == Did::Insert));
    assert!(made[0].label.contains("Norris signs"), "{}", made[0].label);
    assert_eq!(c.changes().len(), made.len());

    let row: (i64, String, String, i64, Option<String>, i64, i64, i64, i64, i64) = c
        .db()
        .conn
        .query_row(
            "SELECT Day, Subject, Icon, ReferenceID, SenderName, Filters, Unread, BlockType, OnReadTrigger, \
             StretchOddAttachments FROM Mail_Inbox WHERE MailID = 8",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        row,
        (
            45737,
            "[STRING_LITERAL:Value=|Norris signs for another year|]".into(),
            "journalism".into(),
            3,
            None,
            32,
            1,
            0,
            0,
            1
        )
    );
    assert_eq!(
        text(
            &c,
            "SELECT Text FROM Mail_Inbox_Sections WHERE MailID = 8 AND Number = 1"
        ),
        "[STRING_LITERAL:Value=|<p>McLaren kept their man.</p><p>The deal runs to 2027 &amp; beyond.</p>|]"
    );
    assert_eq!(
        text(&c, "SELECT Image FROM Mail_Inbox_Sections WHERE MailID = 8"),
        "TeamPrincipals/team_2_var_1"
    );
    assert_eq!(
        count(
            &c,
            "SELECT AttachmentID FROM Mail_Inbox_Attachments WHERE MailID = 8"
        ),
        4
    );
    let kinds: Vec<(i64, i64, i64)> = c
        .db()
        .conn
        .prepare("SELECT AttachmentStatID, Type, Status FROM Mail_Inbox_AttachmentStats WHERE AttachmentID = 4 ORDER BY 1")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        kinds,
        [
            (10, 10, 0),
            (11, 18, 0),
            (12, 21, 0),
            (13, 5, 2),
            (14, 12, 0),
            (15, 19, 0)
        ]
    );
    assert_eq!(
        count(
            &c,
            "SELECT Value FROM Mail_Inbox_AttachmentStats_Values WHERE AttachmentStatID = 10 AND Number = 3"
        ),
        2,
        "the person card shows them in their F1 team's kit"
    );
    assert_eq!(
        text(
            &c,
            "SELECT Value FROM Mail_Inbox_AttachmentStats_StringValues WHERE AttachmentStatID = 10"
        ),
        "[TeamName_F1_McLaren]"
    );
    assert_eq!(
        count(
            &c,
            "SELECT Value FROM Mail_Inbox_AttachmentStats_Values WHERE AttachmentStatID = 13"
        ),
        20_000_000
    );
    let links: Vec<(String, i64, String)> = c
        .db()
        .conn
        .prepare(
            "SELECT Address, LinkNumber, Icon FROM Mail_Inbox_Links WHERE MailID = 8 ORDER BY LinkNumber",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        links,
        [
            ("Staff.Details/1".into(), 0, "helmet".into()),
            ("Standings.Championship/0".into(), 1, "podium".into())
        ]
    );
    assert_eq!(c.db().broken_links().unwrap(), Vec::new());

    let letter = c.letter(8, &data(&t)).unwrap();
    assert_eq!(letter.mail.subject, "Norris signs for another year");
    assert_eq!(letter.mail.from, "Jo Reporter");
    assert_eq!(letter.mail.from_staff, Some(3));
    assert_eq!(letter.mail.categories, [Category::News]);
    assert_eq!(letter.mail.kept, None);
    assert_eq!(
        letter.sections[0].text,
        "McLaren kept their man.\n\nThe deal runs to 2027 & beyond."
    );
    assert_eq!(letter.heading.as_deref(), Some("The deal"));
    assert_eq!(letter.rows.len(), 6);
    assert_eq!(letter.rows[1].texts, ["Constructors' leaders"]);
    assert_eq!(letter.links[0], ("Staff.Details/1".into(), "Lando Norris".into()));
    assert_eq!(letter.links[1].1, "The table");
    assert!(
        !strings::path(&data(&t), CAREER).exists(),
        "every text fit a literal"
    );
}

#[test]
fn text_a_literal_cant_hold_goes_to_the_data_folder_under_a_career_key() {
    let (t, mut c) = fixture("news-strings");
    let story = Story {
        subject: "Big [news] | today".into(),
        body: vec![Block {
            text: Words::Many(BTreeMap::from([
                ("en".into(), "Hello\n\nworld".into()),
                ("de".into(), "Hallo\n\nWelt".into()),
            ])),
            ..Block::default()
        }],
        ..Story::default()
    };
    c.post(&story, &data(&t)).unwrap();
    let subject = text(&c, "SELECT Subject FROM Mail_Inbox WHERE MailID = 8");
    assert!(subject.starts_with("[SWOFTY_NEWS_14AB3A7D_8_"), "{subject}");
    assert!(subject.ends_with("_0]"));
    let body = text(&c, "SELECT Text FROM Mail_Inbox_Sections WHERE MailID = 8");
    assert!(body.ends_with("_1]"), "{body}");
    let kept = strings::load(&data(&t), CAREER);
    assert_eq!(kept.texts.len(), 2);
    let key = body.trim_matches(['[', ']']);
    assert_eq!(kept.texts[key]["en"], "<p>Hello</p><p>world</p>");
    assert_eq!(kept.texts[key]["de"], "<p>Hallo</p><p>Welt</p>");
    assert_eq!(
        strings::records(&data(&t).join(crate::games::f1_manager_24::addons::GAME_DIR)).len(),
        2
    );

    let letter = c.letter(8, &data(&t)).unwrap();
    assert_eq!(letter.mail.subject, "Big [news] | today");
    assert_eq!(letter.mail.from, "Swofty News");
    assert_eq!(letter.sections[0].text, "Hello\n\nworld");
}

#[test]
fn every_sender_fills_the_columns_the_game_reads() {
    let (t, mut c) = fixture("news-senders");
    let senders = [
        Sender::Team(2),
        Sender::Fia,
        Sender::Board,
        Sender::Swofty,
        Sender::Named {
            name: "Pit Lane Gossip".into(),
            role: Some("Rumours".into()),
            icon: Some("podium".into()),
        },
        Sender::Staff(1),
    ];
    for (i, from) in senders.into_iter().enumerate() {
        let story = Story {
            from,
            subject: format!("Story {i}").as_str().into(),
            body: vec![Block {
                text: "Body".into(),
                ..Block::default()
            }],
            ..Story::default()
        };
        c.post(&story, &data(&t)).unwrap();
    }
    let rows: Vec<SenderRow> = c
        .db()
        .conn
        .prepare("SELECT Icon, ReferenceID, SenderName, SenderSubLabel, SenderIcon FROM Mail_Inbox WHERE MailID > 7 ORDER BY MailID")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let lit = |s: &str| Some(format!("[STRING_LITERAL:Value=|{s}|]"));
    assert_eq!(
        rows,
        [
            (
                "TeamLogos/Standard/McLaren".into(),
                -1,
                Some("[TeamName_F1_McLaren]".into()),
                lit("Official statement"),
                Some("genericTeam".into())
            ),
            (
                "FIA".into(),
                -1,
                lit("FIA"),
                lit("Federation Internationale de l'Automobile"),
                Some("FIA".into())
            ),
            (
                "board".into(),
                -1,
                lit("The Board"),
                Some("[TeamName_F1_McLaren]".into()),
                Some("board".into())
            ),
            (
                "journalism".into(),
                -1,
                lit("Swofty News"),
                lit("Motorsport news"),
                Some("journalism".into())
            ),
            (
                "podium".into(),
                -1,
                lit("Pit Lane Gossip"),
                lit("Rumours"),
                Some("podium".into())
            ),
            ("helmet".into(), 1, None, None, None),
        ]
    );
    let inbox = c.inbox(&data(&t)).unwrap();
    assert_eq!(inbox[0].from, "Lando Norris");
    assert_eq!(inbox[1].from, "Pit Lane Gossip");
    assert_eq!(inbox[5].from, "McLaren");
}

#[test]
fn bad_stories_are_refused_and_change_nothing() {
    let (t, mut c) = fixture("news-bad");
    let before = mails(&c);
    let base = || Story {
        subject: "Fine".into(),
        ..Story::default()
    };
    let bad = [
        (
            Story {
                subject: "  ".into(),
                ..Story::default()
            },
            "headline is empty",
        ),
        (
            Story {
                date: Some("2025-12-01".into()),
                ..base()
            },
            "after the career's today",
        ),
        (
            Story {
                date: Some("2024-01-01".into()),
                ..base()
            },
            "before the career began",
        ),
        (
            Story {
                from: Sender::Staff(99),
                ..base()
            },
            "no person 99",
        ),
        (
            Story {
                body: vec![Block {
                    text: "x".into(),
                    image: Some("url(http://x)".into()),
                    ..Block::default()
                }],
                ..base()
            },
            "not a picture",
        ),
        (
            Story {
                icon: Some("../etc".into()),
                ..base()
            },
            "not an icon",
        ),
        (
            Story {
                cards: vec![Card::Track { id: 77 }],
                ..base()
            },
            "no track 77",
        ),
        (
            Story {
                links: vec![
                    Link {
                        to: Target::Calendar,
                        label: None,
                    },
                    Link {
                        to: Target::Calendar,
                        label: None,
                    },
                ],
                ..base()
            },
            "two links go to",
        ),
        (
            Story {
                links: vec![Link {
                    to: Target::Address("Nowhere/1".into()),
                    label: Some("x".into()),
                }],
                ..base()
            },
            "not a link address",
        ),
    ];
    for (story, why) in bad {
        let e = c.post(&story, &data(&t)).unwrap_err().to_string();
        assert!(e.contains(why), "{why}: {e}");
    }
    assert_eq!(mails(&c), before);
    assert!(c.changes().is_empty());
    let dated = Story {
        date: Some("2025-03-01".into()),
        ..base()
    };
    c.post(&dated, &data(&t)).unwrap();
    assert_eq!(count(&c, "SELECT Day FROM Mail_Inbox WHERE MailID = 8"), 45717);
}

#[test]
fn the_inbox_lists_mail_newest_first_and_keeps_what_the_game_waits_on() {
    let (t, c) = fixture("inbox-list");
    let inbox = c.inbox(&data(&t)).unwrap();
    let ids: Vec<i64> = inbox.iter().map(|m| m.id).collect();
    assert_eq!(ids, [3, 4, 2, 7, 6, 5, 1]);
    let by = |id: i64| inbox.iter().find(|m| m.id == id).unwrap();
    assert_eq!(by(2).waits, Wait::Answer);
    assert_eq!(by(2).answers, 2);
    assert!(by(2).kept.as_deref().unwrap().contains("answer"));
    assert!(by(3).kept.as_deref().unwrap().contains("read"));
    assert!(by(4).kept.as_deref().unwrap().contains("chain"));
    assert_eq!(by(4).from, "Lando Norris");
    assert_eq!(by(5).kept, None);
    assert_eq!(by(5).date, "2025-03-04");
    assert!(by(6).pinned);
    assert_eq!(by(1).categories, [Category::Board]);
    let letter = c.letter(5, &data(&t)).unwrap();
    assert_eq!(letter.rows.len(), 2);
    assert_eq!(letter.rows[1].values, [1.0, -1.0, 2.0]);
}

#[test]
fn mail_is_marked_read_pinned_deleted_and_restored() {
    let (t, mut c) = fixture("inbox-edit");
    let root = data(&t);
    c.mark_read(&[3], true).unwrap();
    assert_eq!(
        count(&c, "SELECT Unread + BlockType FROM Mail_Inbox WHERE MailID = 3"),
        0
    );
    c.mark_read(&[5], false).unwrap();
    assert_eq!(count(&c, "SELECT Unread FROM Mail_Inbox WHERE MailID = 5"), 1);
    c.pin(&[5, 1], true).unwrap();
    assert_eq!(
        count(&c, "SELECT sum(Flagged) FROM Mail_Inbox WHERE MailID IN (1, 5)"),
        2
    );
    c.pin(&[5], false).unwrap();

    for kept in [2, 4] {
        let e = c.delete_mail(&[5, kept], &root).unwrap_err().to_string();
        assert!(e.contains("stays"), "{e}");
    }
    assert_eq!(mails(&c), 7);

    let made = c.delete_mail(&[5], &root).unwrap();
    assert!(made.iter().all(|m| m.did == Did::Delete));
    let gone = made.iter().find(|m| m.edit.table == "Mail_Inbox").unwrap();
    assert_eq!(gone.edit.rowid, 5);
    assert!(
        gone.row
            .contains(&("Subject".into(), Cell::Text("[MAIL_NEWS_ROUNDUP]".into())))
    );
    assert_eq!(made.len(), 11);
    for table in [
        "Mail_Inbox WHERE MailID = 5",
        "Mail_Inbox_Sections WHERE MailID = 5",
        "Mail_Inbox_Links WHERE MailID = 5",
        "Mail_Inbox_Attachments WHERE MailID = 5",
        "Mail_Inbox_AttachmentStats",
        "Mail_Inbox_AttachmentStats_Values",
        "Mail_Inbox_AttachmentStats_StringValues",
    ] {
        assert_eq!(count(&c, &format!("SELECT count(*) FROM {table}")), 0, "{table}");
    }
    assert_eq!(c.db().broken_links().unwrap(), Vec::new());
    let bin = c.bin(&root);
    assert_eq!(bin.len(), 1);
    assert_eq!(bin[0].subject, "Mail news roundup");

    c.post(
        &Story {
            subject: "Takes the next ids".into(),
            cards: vec![Card::Track { id: 2 }],
            ..Story::default()
        },
        &root,
    )
    .unwrap();
    assert_eq!(count(&c, "SELECT max(MailID) FROM Mail_Inbox"), 8);

    c.restore(5, &root).unwrap();
    assert_eq!(
        text(&c, "SELECT Subject FROM Mail_Inbox WHERE MailID = 5"),
        "[MAIL_NEWS_ROUNDUP]"
    );
    assert_eq!(
        count(&c, "SELECT count(*) FROM Mail_Inbox_AttachmentStats_Values"),
        5
    );
    assert_eq!(
        count(
            &c,
            "SELECT count(*) FROM Mail_Inbox_AttachmentStats s JOIN Mail_Inbox_Attachments a USING (AttachmentID) \
             WHERE a.MailID = 5"
        ),
        2
    );
    assert_eq!(c.db().broken_links().unwrap(), Vec::new());
    assert!(c.bin(&root).is_empty());
    assert!(
        c.restore(5, &root)
            .unwrap_err()
            .to_string()
            .contains("not in the bin")
    );
    let letter = c.letter(5, &root).unwrap();
    assert_eq!(letter.rows[1].texts, ["McLaren"]);
}

#[test]
fn clearing_a_category_deletes_its_read_unpinned_mail() {
    let (t, mut c) = fixture("inbox-clear");
    let root = data(&t);
    let made = c.clear(Category::News, &root).unwrap();
    let mails: Vec<i64> = made
        .iter()
        .filter(|m| m.edit.table == "Mail_Inbox")
        .map(|m| m.edit.rowid)
        .collect();
    assert_eq!(mails, [5]);
    let left: Vec<i64> = c.inbox(&root).unwrap().iter().map(|m| m.id).collect();
    assert_eq!(left, [3, 4, 2, 7, 6, 1]);
    assert!(c.clear(Category::Staff, &root).unwrap().is_empty());
}

#[test]
fn a_story_saves_back_and_reads_again() {
    let (t, mut c) = fixture("news-save");
    let root = data(&t);
    c.post(&article(), &root).unwrap();
    c.save(&root).unwrap();
    let again = Career::open(&t.join("save0.sav")).unwrap();
    let inbox = again.inbox(&root).unwrap();
    assert_eq!(inbox[0].subject, "Norris signs for another year");
}

#[test]
fn the_f1_drivers_come_by_team_with_their_names() {
    let (_t, c) = fixture("news-people");
    let people = people(c.db()).unwrap();
    assert_eq!(
        people,
        [Person {
            id: 1,
            name: "Lando Norris".into(),
            team: 2
        }]
    );
}

#[test]
fn a_preview_shows_the_sender_headline_and_date() {
    let (_t, c) = fixture("news-preview");
    let story = Story {
        from: Sender::Team(1),
        subject: "With | a bar".into(),
        date: Some("2025-03-10".into()),
        ..Story::default()
    };
    assert_eq!(
        preview(c.db(), &story).unwrap(),
        ("Ferrari".into(), "With | a bar".into(), "2025-03-10".into())
    );
}

#[test]
fn real_saves_take_a_story_lose_it_and_get_it_back() {
    let Ok(dir) = std::env::var(REAL) else {
        eprintln!("skipped: set {REAL} to a folder of F1 Manager 2024 saves");
        return;
    };
    let t = temp("real-news");
    let root = data(&t);
    for listed in crate::games::f1_manager_24::saves::list(Path::new(&dir)) {
        let path = t.join(listed.path.file_name().unwrap());
        std::fs::copy(&listed.path, &path).unwrap();
        let mut c = Career::open(&path).unwrap();
        let links = c.db().broken_links().unwrap();
        let before = c.inbox(&root).unwrap();
        let staff: i64 = count(
            &c,
            "SELECT c.StaffID FROM Staff_Contracts c JOIN Staff_GameData g USING (StaffID) \
             WHERE g.StaffType = 0 AND c.ContractType = 0 AND c.TeamID = (SELECT TeamID FROM Player) LIMIT 1",
        );
        let team: i64 = count(&c, "SELECT TeamID FROM Player");
        let track: i64 = count(&c, "SELECT TrackID FROM Races_Tracks LIMIT 1");
        let mut story = article();
        story.from = Sender::Staff(staff);
        story.cards = vec![
            Card::Person {
                id: staff,
                note: None,
            },
            Card::Team { id: team, note: None },
            Card::Track { id: track },
            Card::Row {
                label: "Odd | text".into(),
                value: Value::Number(3.5),
                mood: Mood::Warning,
                icon: None,
            },
        ];
        story.links = vec![Link {
            to: Target::Person(staff),
            label: None,
        }];
        let made = c.post(&story, &root).unwrap();
        let id = made[0].edit.rowid;
        let inbox = c.inbox(&root).unwrap();
        assert_eq!(inbox.len(), before.len() + 1, "{}", listed.name);
        assert_eq!(inbox[0].id, id, "{}: the new story is the newest", listed.name);
        assert_eq!(inbox[0].subject, "Norris signs for another year");
        assert_eq!(c.letter(id, &root).unwrap().rows[3].label, "Odd | text");
        assert_eq!(c.db().broken_links().unwrap(), links, "{}", listed.name);

        for m in before.iter().filter(|m| m.kept.is_none()).take(3) {
            c.letter(m.id, &root).unwrap();
            c.delete_mail(&[m.id], &root).unwrap();
            c.restore(m.id, &root).unwrap();
        }
        assert_eq!(c.inbox(&root).unwrap().len(), before.len() + 1);
        assert_eq!(c.db().broken_links().unwrap(), links, "{}", listed.name);
        c.save(&root).unwrap();
        let again = Career::open(&path).unwrap();
        assert_eq!(again.inbox(&root).unwrap()[0].id, id, "{}", listed.name);
    }
    std::fs::remove_dir_all(&t).ok();
}
