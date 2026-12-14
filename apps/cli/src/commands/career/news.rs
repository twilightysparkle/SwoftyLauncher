//! `swofty --game f1_manager_24 career news ...`: the News desk and the inbox manager. Write your own mail or news
//! article into a save, read the inbox, mark mail read, pin, delete into the bin, restore, and clear a category.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use swofty_core::games::f1_manager_24::career::inbox::{Letter, Mail, Wait};
use swofty_core::games::f1_manager_24::career::news::{
    Block, Card, Category, Link, Sender, Story, StoryKind, Target, Words, pictures, preview,
};
use swofty_core::games::f1_manager_24::career::{Career, strings};

use super::{locate, write};

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum NewsCommand {
    #[command(
        about = "Write a mail or news article into a save (from --story <file.json>, or the flags) and write the save back after a backup"
    )]
    Post {
        save: String,
        #[arg(long, help = "A story as JSON; `career news example` prints one")]
        story: Option<PathBuf>,
        #[arg(long, help = "The headline")]
        subject: Option<String>,
        #[arg(long, help = "The body; a blank line starts a new paragraph")]
        body: Option<String>,
        #[arg(
            long,
            default_value = "swofty",
            help = "Who sent it: swofty, fia, board, team:<TeamID>, staff:<StaffID> or name:<any name>"
        )]
        from: String,
        #[arg(long, help = "File it as a news article")]
        news: bool,
        #[arg(long, help = "The day it arrived, YYYY-MM-DD (default: today)")]
        date: Option<String>,
        #[arg(long, help = "The game waits for it to be read before the days go on")]
        important: bool,
        #[arg(
            long,
            help = "A picture of the game's for the body, such as TeamPrincipals/team_3_var_1"
        )]
        image: Option<String>,
        #[arg(long, help = "A person's card, by StaffID")]
        person: Vec<i64>,
        #[arg(long, help = "A team's card, by TeamID")]
        team: Vec<i64>,
        #[arg(long, help = "A link button to a person's page, by StaffID")]
        link: Vec<i64>,
        #[arg(long, help = "Show what it would look like and write nothing")]
        dry_run: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Print a story as JSON, every field used, for `post --story`")]
    Example,
    #[command(about = "List the pictures of the game a story's body can show")]
    Pictures,
    #[command(about = "List a save's mail, newest first")]
    Inbox {
        save: String,
        #[arg(
            long,
            help = "Only mail filed under this category: board, car, contracts, finances, hq, news, ..."
        )]
        category: Option<String>,
        #[arg(long, help = "Print JSON")]
        json: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Read a mail whole")]
    Read {
        save: String,
        id: i64,
        #[arg(long, help = "Print JSON")]
        json: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Mark mail read (or --unread) and write the save back after a backup")]
    Mark {
        save: String,
        ids: Vec<i64>,
        #[arg(long)]
        unread: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Pin mail (the game's flag), or unpin it with --off, and write the save back after a backup"
    )]
    Pin {
        save: String,
        ids: Vec<i64>,
        #[arg(long)]
        off: bool,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Delete mail into the bin and write the save back after a backup")]
    Delete {
        save: String,
        ids: Vec<i64>,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "List the mail deleted from a save's career")]
    Bin {
        save: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(about = "Put a deleted mail back and write the save back after a backup")]
    Restore {
        save: String,
        id: i64,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "Delete every read, unpinned mail of a category the game doesn't wait on, and write the save back after a backup"
    )]
    Clear {
        save: String,
        category: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    #[command(
        about = "List the careers whose saves are all gone but whose texts or deleted mail the editor still keeps; with --yes, move those files to career-strings/removed/<date>/"
    )]
    Cleanup {
        #[arg(long, help = "Move the files aside")]
        yes: bool,
        #[arg(
            long,
            help = "Saves folder (default: the game's, found through Steam or %LOCALAPPDATA%)"
        )]
        dir: Option<PathBuf>,
    },
}

fn category(name: &str) -> Result<Category> {
    serde_json::from_value(serde_json::Value::String(
        name.trim().to_lowercase().replace([' ', '-'], "_"),
    ))
    .with_context(|| {
        let all: Vec<String> = Category::ALL
            .iter()
            .map(|c| serde_json::to_value(c).map(|v| v.as_str().unwrap_or_default().to_owned()))
            .collect::<Result<_, _>>()
            .unwrap_or_default();
        format!("{name} is not a category; one of {}", all.join(", "))
    })
}

fn sender(from: &str) -> Result<Sender> {
    let id = |s: &str| {
        s.trim()
            .parse::<i64>()
            .with_context(|| format!("{s} is not an id"))
    };
    Ok(match from.split_once(':') {
        None => match from.trim().to_lowercase().as_str() {
            "swofty" => Sender::Swofty,
            "fia" => Sender::Fia,
            "board" => Sender::Board,
            other => {
                bail!("{other} is not a sender: swofty, fia, board, team:<id>, staff:<id> or name:<name>")
            }
        },
        Some(("team", t)) => Sender::Team(id(t)?),
        Some(("staff", s)) => Sender::Staff(id(s)?),
        Some(("name", n)) => Sender::Named {
            name: Words::One(n.to_owned()),
            role: None,
            icon: None,
        },
        Some((kind, _)) => bail!("{kind} is not a sender kind: team, staff or name"),
    })
}

fn example() -> Story {
    let w = |s: &str| Words::One(s.to_owned());
    Story {
        kind: StoryKind::News,
        from: Sender::Named {
            name: w("Paddock Insider"),
            role: Some(w("Motorsport news")),
            icon: Some("journalism".into()),
        },
        subject: w("Silly season starts early"),
        body: vec![Block {
            title: Some(w("Rumours")),
            text: w("A top team is said to be talking to a rookie.\n\nNothing is signed yet."),
            image: Some("TeamPrincipals/team_3_var_1".into()),
            caption: Some(w("The paddock this morning")),
        }],
        heading: Some(w("Who is involved")),
        cards: vec![
            Card::Person { id: 1, note: None },
            Card::Team { id: 3, note: None },
        ],
        links: vec![Link {
            to: Target::Person(1),
            label: None,
        }],
        date: None,
        important: false,
        flagged: false,
        icon: None,
        categories: Vec::new(),
    }
}

fn mail_line(m: &Mail) -> String {
    let mut marks = String::new();
    marks.push(if m.unread { '*' } else { ' ' });
    marks.push(if m.pinned { 'P' } else { ' ' });
    marks.push(match m.waits {
        Wait::Nothing => ' ',
        Wait::Reading => '!',
        Wait::Answer => '?',
    });
    let cats: Vec<&str> = m.categories.iter().map(|c| c.name()).collect();
    format!(
        "{:>6} {marks} {}  {:28}  {}  [{}]",
        m.id,
        m.date,
        m.from.chars().take(28).collect::<String>(),
        m.subject,
        cats.join(", ")
    )
}

fn letter_text(l: &Letter) -> String {
    let mut out = format!("{}\n{}\nfrom {}", mail_line(&l.mail), l.mail.subject, l.mail.from);
    if let Some(role) = &l.role {
        out.push_str(&format!(" ({role})"));
    }
    out.push('\n');
    for s in &l.sections {
        if let Some(t) = &s.title {
            out.push_str(&format!("\n## {t}\n"));
        }
        out.push_str(&format!("\n{}\n", s.text));
        if let Some(i) = &s.image {
            out.push_str(&format!("[picture {i}]"));
            if let Some(c) = &s.caption {
                out.push_str(&format!(" {c}"));
            }
            out.push('\n');
        }
    }
    if !l.rows.is_empty() {
        out.push_str(&format!("\n{}\n", l.heading.as_deref().unwrap_or("Attachments")));
        for r in &l.rows {
            let values: Vec<String> = r.values.iter().map(f64::to_string).collect();
            out.push_str(&format!(
                "  [type {}] {} {} {}\n",
                r.kind,
                r.label,
                values.join(" "),
                r.texts.join(" ")
            ));
        }
    }
    for (address, label) in &l.links {
        out.push_str(&format!("  -> {label} ({address})\n"));
    }
    if let Some(why) = &l.mail.kept {
        out.push_str(&format!("kept: {why}\n"));
    }
    out
}

pub(super) fn run(cmd: NewsCommand, root: &Path) -> Result<()> {
    match cmd {
        NewsCommand::Post {
            save,
            story,
            subject,
            body,
            from,
            news,
            date,
            important,
            image,
            person,
            team,
            link,
            dry_run,
            dir,
        } => {
            let story = match story {
                Some(file) => {
                    let text = std::fs::read_to_string(&file)
                        .with_context(|| format!("reading {}", file.display()))?;
                    serde_json::from_str(&text)
                        .with_context(|| format!("{} is not a story", file.display()))?
                }
                None => {
                    let subject = subject.context("give --subject, or a whole story with --story")?;
                    Story {
                        kind: if news { StoryKind::News } else { StoryKind::Mail },
                        from: sender(&from)?,
                        subject: Words::One(subject),
                        body: body
                            .map(|b| Block {
                                text: Words::One(b.replace("\\n", "\n")),
                                image,
                                ..Block::default()
                            })
                            .into_iter()
                            .collect(),
                        cards: person
                            .into_iter()
                            .map(|id| Card::Person { id, note: None })
                            .chain(team.into_iter().map(|id| Card::Team { id, note: None }))
                            .collect(),
                        links: link
                            .into_iter()
                            .map(|id| Link {
                                to: Target::Person(id),
                                label: None,
                            })
                            .collect(),
                        date,
                        important,
                        ..Story::default()
                    }
                }
            };
            let path = locate(&save, dir)?;
            let mut career = Career::open(&path)?;
            let (who, headline, day) = preview(career.db(), &story)?;
            println!("{day}  from {who}: {headline}");
            if dry_run {
                return Ok(());
            }
            let made = career.post(&story, root)?;
            println!("mail {}", made.first().map_or(0, |c| c.edit.rowid));
            write(root, &mut career, &made)?;
        }
        NewsCommand::Example => println!("{}", serde_json::to_string_pretty(&example())?),
        NewsCommand::Pictures => {
            for (path, what) in pictures() {
                println!("{path:40} {what}");
            }
        }
        NewsCommand::Inbox {
            save,
            category: only,
            json,
            dir,
        } => {
            let career = Career::open(&locate(&save, dir)?)?;
            let mut mail = career.inbox(root)?;
            if let Some(c) = only.as_deref().map(category).transpose()? {
                mail.retain(|m| m.categories.contains(&c));
            }
            match json {
                true => println!("{}", serde_json::to_string_pretty(&mail)?),
                false => {
                    println!(
                        "{} mail · * unread, P pinned, ! waits to be read, ? waits for an answer",
                        mail.len()
                    );
                    for m in &mail {
                        println!("{}", mail_line(m));
                    }
                }
            }
        }
        NewsCommand::Read { save, id, json, dir } => {
            let career = Career::open(&locate(&save, dir)?)?;
            let letter = career.letter(id, root)?;
            match json {
                true => println!("{}", serde_json::to_string_pretty(&letter)?),
                false => print!("{}", letter_text(&letter)),
            }
        }
        NewsCommand::Mark {
            save,
            ids,
            unread,
            dir,
        } => {
            let path = locate(&save, dir)?;
            let mut career = Career::open(&path)?;
            let made = career.mark_read(&ids, !unread)?;
            write(root, &mut career, &made)?;
        }
        NewsCommand::Pin { save, ids, off, dir } => {
            let path = locate(&save, dir)?;
            let mut career = Career::open(&path)?;
            let made = career.pin(&ids, !off)?;
            write(root, &mut career, &made)?;
        }
        NewsCommand::Delete { save, ids, dir } => {
            let path = locate(&save, dir)?;
            let mut career = Career::open(&path)?;
            let made = career.delete_mail(&ids, root)?;
            write(root, &mut career, &made)?;
        }
        NewsCommand::Bin { save, dir } => {
            let career = Career::open(&locate(&save, dir)?)?;
            let bin = career.bin(root);
            if bin.is_empty() {
                println!("the bin is empty");
            }
            for b in bin {
                println!(
                    "{:>6} {}  {:28}  {}",
                    b.id,
                    swofty_core::games::f1_manager_24::career::names::date(b.day),
                    b.from,
                    b.subject
                );
            }
        }
        NewsCommand::Restore { save, id, dir } => {
            let path = locate(&save, dir)?;
            let mut career = Career::open(&path)?;
            let made = career.restore(id, root)?;
            write(root, &mut career, &made)?;
        }
        NewsCommand::Cleanup { yes, dir } => {
            let saves = super::folder(dir)?;
            let gone = strings::orphans(root, &saves);
            if gone.is_empty() {
                println!(
                    "every career the editor keeps texts for has a save in {}",
                    saves.display()
                );
                return Ok(());
            }
            for o in &gone {
                println!("{}  {} texts, {} deleted mails", o.career, o.texts, o.binned);
            }
            match yes {
                true => println!("moved to {}", strings::cleanup(root, &gone)?.display()),
                false => println!(
                    "no save left for these careers in {}; --yes moves their files aside",
                    saves.display()
                ),
            }
        }
        NewsCommand::Clear {
            save,
            category: c,
            dir,
        } => {
            let path = locate(&save, dir)?;
            let mut career = Career::open(&path)?;
            let made = career.clear(category(&c)?, root)?;
            if made.is_empty() {
                println!("nothing to clear");
                return Ok(());
            }
            write(root, &mut career, &made)?;
        }
    }
    Ok(())
}
