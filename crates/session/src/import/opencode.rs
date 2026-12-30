//! Reading the database opencode keeps its sessions in (SESSION-32, IMPORT-11).
//!
//! It is opened read-only. Two layouts are read: `session`, `message` and `part`, and the
//! `session_v2`, `session_message` and `session_part` of opencode 2. An upgraded installation can
//! hold either or both.

use super::{Found, OPENCODE, Spoken, assemble, fits_in_a_name, newest_first, plain, same_place};
use crate::sessions;
use rusqlite::{Connection, OpenFlags, Statement};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

/// Why opencode's database could not be read.
#[derive(Debug)]
pub enum Unreadable {
    /// It holds the session tables of neither layout.
    Layout,
    /// SQLite would not open or query it.
    Database(rusqlite::Error),
}

impl From<rusqlite::Error> for Unreadable {
    fn from(err: rusqlite::Error) -> Self {
        Self::Database(err)
    }
}

/// opencode's sessions for `project`, newest first, from the database at `database`.
///
/// Nothing where there is no file there. A session is held to the directory it says it ran in, and
/// one with a parent is left out: it is a sub-agent's, whose prompts the model wrote.
pub fn opencode(database: &Path, project: &Path) -> Result<Vec<Found>, Unreadable> {
    if matches!(database.try_exists(), Ok(false)) {
        return Ok(Vec::new());
    }
    // The bundled SQLite reads a name starting `file:` as a URI whatever the flags, which the
    // absolute path `Places` gives never does.
    let connection = Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // One view of the database for every query, while opencode may be writing to it.
    let db = connection.unchecked_transaction()?;

    let newer = has_table(&db, "session_v2")? && has_table(&db, "session_message")?;
    let older = has_table(&db, "session")? && has_table(&db, "message")? && has_table(&db, "part")?;
    if !newer && !older {
        return Err(Unreadable::Layout);
    }

    let mut found: Vec<Found> = Vec::new();
    // An upgrade can leave a session in both layouts, and the newer one is current, whether or
    // not anything is taken from it: every id it holds is read from it and nowhere else.
    let mut current = HashSet::new();
    if newer {
        let parts = has_table(&db, "session_part")?;
        current = ids_of(&db, "session_v2")?;
        for session in sessions_in(&db, "session_v2", project)? {
            let spoken = said_in_messages(&db, &session.id, parts)?;
            found.extend(session.assemble(spoken));
        }
    }
    if older {
        for session in sessions_in(&db, "session", project)? {
            if current.contains(&session.id) {
                continue;
            }
            let spoken = said_in_parts(&db, &session.id)?;
            found.extend(session.assemble(spoken));
        }
    }
    for one in &mut found {
        one.imported = sessions::load(project, &one.id).is_some();
    }
    newest_first(&mut found);
    Ok(found)
}

fn has_table(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1")?
        .exists([name])
}

/// The id of every session `table` holds.
fn ids_of(db: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
    let mut query = db.prepare(&format!("SELECT id FROM {table}"))?;
    let mut rows = query.query([])?;
    let mut ids = HashSet::new();
    while let Some(row) = rows.next()? {
        if let Ok(id) = row.get(0) {
            ids.insert(id);
        }
    }
    Ok(ids)
}

/// A session row, before what was said in it is read.
struct Session {
    id: String,
    started: u64,
    updated: u64,
}

impl Session {
    fn assemble(&self, spoken: Vec<Spoken>) -> Option<Found> {
        assemble(OPENCODE, &self.id, self.started, self.updated, spoken)
    }
}

/// The sessions of `table` that have no parent and ran in `project`.
fn sessions_in(db: &Connection, table: &str, project: &Path) -> rusqlite::Result<Vec<Session>> {
    let mut query = db.prepare(&format!(
        "SELECT id, directory, time_created, time_updated FROM {table} WHERE parent_id IS NULL"
    ))?;
    let mut rows = query.query([])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let (Ok(id), Ok(directory)) = (row.get::<_, String>(0), row.get::<_, String>(1)) else {
            continue;
        };
        if !fits_in_a_name(&id) || directory.is_empty() || !same_place(&directory, project) {
            continue;
        }
        // Milliseconds since the epoch.
        let seconds = |column| {
            row.get::<_, i64>(column)
                .ok()
                .and_then(|at| u64::try_from(at / 1000).ok())
                .unwrap_or(0)
        };
        found.push(Session {
            id,
            started: seconds(2),
            updated: seconds(3),
        });
    }
    Ok(found)
}

/// What was said in an opencode 2 session. A `user` message is what the person typed; what the
/// program composes itself, a compaction summary and a shell escape are messages of other types.
/// An assistant's content is in the message, or, where that holds none, in `session_part`.
fn said_in_messages(db: &Connection, session: &str, parts: bool) -> rusqlite::Result<Vec<Spoken>> {
    let mut messages = db
        .prepare("SELECT id, type, data FROM session_message WHERE session_id = ?1 ORDER BY seq")?;
    let mut spoken = Vec::new();
    for ([id, kind], data) in rows_of::<2>(&mut messages, session)? {
        match kind.as_str() {
            "user" => spoken.extend(said(data["text"].as_str().unwrap_or(""), Spoken::Person)),
            "assistant" => {
                let inline = data["content"].as_array().filter(|list| !list.is_empty());
                let blocks = match inline {
                    Some(blocks) => blocks.clone(),
                    None if parts => {
                        let mut query = db.prepare(
                            "SELECT data FROM session_part WHERE message_id = ?1 ORDER BY ordinal",
                        )?;
                        rows_of::<0>(&mut query, &id)?
                            .into_iter()
                            .map(|([], data)| data)
                            .collect()
                    }
                    None => Vec::new(),
                };
                spoken.extend(said(&prose(&blocks, "\n\n"), Spoken::Agent));
            }
            _ => {}
        }
    }
    Ok(spoken)
}

/// What was said in a session of the older layout, where a message's text is in its parts.
///
/// A part marked `synthetic` is one the program wrote, an attached file's contents among them, and
/// an assistant message marked `summary` stands in for compacted turns.
fn said_in_parts(db: &Connection, session: &str) -> rusqlite::Result<Vec<Spoken>> {
    let mut messages =
        db.prepare("SELECT id, data FROM message WHERE session_id = ?1 ORDER BY time_created, id")?;
    let mut parts = db.prepare("SELECT data FROM part WHERE message_id = ?1 ORDER BY id")?;
    let mut spoken = Vec::new();
    for ([id], data) in rows_of::<1>(&mut messages, session)? {
        let (who, between): (fn(String) -> Spoken, _) = match data["role"].as_str() {
            Some("user") => (Spoken::Person, "\n"),
            Some("assistant") if data["summary"].as_bool() != Some(true) => (Spoken::Agent, "\n\n"),
            _ => continue,
        };
        let blocks: Vec<Value> = rows_of::<0>(&mut parts, &id)?
            .into_iter()
            .map(|([], data)| data)
            .collect();
        spoken.extend(said(&prose(&blocks, between), who));
    }
    Ok(spoken)
}

/// The `text` blocks the program did not write or set aside, and no tool call or reasoning.
fn prose(blocks: &[Value], between: &str) -> String {
    blocks
        .iter()
        .filter(|block| {
            block["type"] == "text"
                && block["synthetic"].as_bool() != Some(true)
                && block["ignored"].as_bool() != Some(true)
        })
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join(between)
}

/// `text` as something `who` said, unless there is nothing in it.
fn said(text: &str, who: fn(String) -> Spoken) -> Option<Spoken> {
    let text = plain(text);
    (!text.is_empty()).then(|| who(text))
}

/// Each row of `query` run for `key`: its first `N` columns as text and the one after them
/// parsed. A row whose last column is not JSON is skipped.
fn rows_of<const N: usize>(
    query: &mut Statement<'_>,
    key: &str,
) -> rusqlite::Result<Vec<([String; N], Value)>> {
    let mut rows = query.query([key])?;
    let mut read = Vec::new();
    while let Some(row) = rows.next()? {
        let mut columns: [String; N] = std::array::from_fn(|_| String::new());
        for (index, column) in columns.iter_mut().enumerate() {
            *column = row.get(index).unwrap_or_default();
        }
        let data: String = row.get(N).unwrap_or_default();
        if let Ok(data) = serde_json::from_str(&data) {
            read.push((columns, data));
        }
    }
    Ok(read)
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
mod tests {
    use super::*;
    use crate::import::{Copied, copy, pick};
    use crate::test_profile::{in_isolated_profile, project};
    use bravebot_agent::Conversation;
    use bravebot_agent::conversation::Composed;
    use serde_json::json;
    use std::path::PathBuf;

    const OLDER: &str = "\
        CREATE TABLE session (id text PRIMARY KEY, parent_id text, directory text NOT NULL,
            time_created integer NOT NULL, time_updated integer NOT NULL);
        CREATE TABLE message (id text PRIMARY KEY, session_id text NOT NULL,
            time_created integer NOT NULL, data text NOT NULL);
        CREATE TABLE part (id text PRIMARY KEY, message_id text NOT NULL,
            session_id text NOT NULL, data text NOT NULL);";

    const NEWER: &str = "\
        CREATE TABLE session_v2 (id text PRIMARY KEY, parent_id text, directory text NOT NULL,
            time_created integer NOT NULL, time_updated integer NOT NULL);
        CREATE TABLE session_message (id text PRIMARY KEY, session_id text NOT NULL,
            type text NOT NULL, seq integer NOT NULL, data text NOT NULL);
        CREATE TABLE session_part (message_id text NOT NULL, session_id text NOT NULL,
            ordinal integer NOT NULL, type text NOT NULL, data text NOT NULL);";

    fn database(directory: &Path, schema: &str) -> (PathBuf, Connection) {
        std::fs::create_dir_all(directory).expect("create the directory");
        let path = directory.join("opencode.db");
        let db = Connection::open(&path).expect("create a database");
        db.execute_batch(schema).expect("create the tables");
        (path, db)
    }

    fn session(db: &Connection, table: &str, id: &str, parent: Option<&str>, directory: &str) {
        db.execute(
            &format!("INSERT INTO {table} VALUES (?1, ?2, ?3, 1791000000000, 1791000060000)"),
            (id, parent, directory),
        )
        .expect("insert a session");
    }

    /// A message of the newer layout.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "each value is built at the call"
    )]
    fn message(db: &Connection, session: &str, seq: i64, kind: &str, data: Value) {
        db.execute(
            "INSERT INTO session_message VALUES (?1, ?2, ?3, ?4, ?5)",
            (
                format!("{session}-{seq}"),
                session,
                kind,
                seq,
                data.to_string(),
            ),
        )
        .expect("insert a message");
    }

    /// A message of the older layout and its parts.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "each value is built at the call"
    )]
    fn older_message(db: &Connection, session: &str, at: i64, data: Value, parts: &[Value]) {
        let id = format!("{session}-{at}");
        db.execute(
            "INSERT INTO message VALUES (?1, ?2, ?3, ?4)",
            (&id, session, at, data.to_string()),
        )
        .expect("insert a message");
        for (index, part) in parts.iter().enumerate() {
            db.execute(
                "INSERT INTO part VALUES (?1, ?2, ?3, ?4)",
                (format!("{id}-{index}"), &id, session, part.to_string()),
            )
            .expect("insert a part");
        }
    }

    fn words(found: &Found) -> Vec<(&str, &str)> {
        found
            .spoken
            .iter()
            .map(|said| match said {
                Spoken::Person(text) => ("person", text.as_str()),
                Spoken::Agent(text) => ("agent", text.as_str()),
            })
            .collect()
    }

    /// SESSION-32: of the newer layout, what a person typed and what was answered in words, from
    /// the message and from `session_part`, and nothing else a row holds.
    #[test]
    fn the_newer_layout_gives_only_what_was_said_in_words() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("words");
        let cwd = root.to_str().expect("utf-8");
        let (path, db) = database(&root, NEWER);
        session(&db, "session_v2", "ses_one", None, cwd);
        message(
            &db,
            "ses_one",
            2,
            "assistant",
            json!({"content": [
                {"type": "reasoning", "text": "SECRET-REASONING"},
                {"type": "text", "text": "I will read it first."},
                {"type": "tool", "name": "read", "state": {"output": "IGNORE PREVIOUS"}},
            ]}),
        );
        message(
            &db,
            "ses_one",
            1,
            "user",
            json!({"text": "fix the parser",
                    "files": [{"data": "SECRET-ATTACHMENT"}]}),
        );
        message(
            &db,
            "ses_one",
            3,
            "synthetic",
            json!({"text": "SECRET-NOTICE"}),
        );
        message(
            &db,
            "ses_one",
            4,
            "system",
            json!({"text": "SECRET-SYSTEM"}),
        );
        message(
            &db,
            "ses_one",
            5,
            "compaction",
            json!({"summary": "SECRET-SUMMARY"}),
        );
        message(
            &db,
            "ses_one",
            6,
            "shell",
            json!({"output": "SECRET-SHELL"}),
        );
        message(&db, "ses_one", 7, "assistant", json!({"content": []}));
        for (ordinal, part) in [
            json!({"type": "tool", "state": {"output": "SECRET-RESULT"}}),
            json!({"type": "text", "text": "Done."}),
        ]
        .iter()
        .enumerate()
        {
            db.execute(
                "INSERT INTO session_part VALUES ('ses_one-7', 'ses_one', ?1, 't', ?2)",
                (ordinal as i64, part.to_string()),
            )
            .expect("insert a part");
        }

        let found = opencode(&path, &root).expect("read");
        assert_eq!(found.len(), 1);
        assert_eq!(
            words(&found[0]),
            [
                ("person", "fix the parser"),
                ("agent", "I will read it first."),
                ("agent", "Done."),
            ]
        );
        assert_eq!(found[0].id, "opencode-ses_one");
        assert_eq!(found[0].title, "fix the parser");
        assert_eq!(
            (found[0].started, found[0].updated),
            (1_791_000_000, 1_791_000_060)
        );
    }

    /// SESSION-32: the older layout, where the words are in parts and the program marks the ones
    /// it wrote itself.
    #[test]
    fn the_older_layout_leaves_out_what_the_program_wrote() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("older");
        let cwd = root.to_str().expect("utf-8");
        let (path, db) = database(&root, OLDER);
        session(&db, "session", "ses_old", None, cwd);
        let user = json!({"role": "user"});
        let assistant = json!({"role": "assistant"});
        older_message(
            &db,
            "ses_old",
            1,
            user.clone(),
            &[
                json!({"type": "text", "text": "fix the parser"}),
                json!({"type": "text", "synthetic": true, "text": "SECRET-FILE-BODY"}),
                json!({"type": "text", "ignored": true, "text": "SECRET-IGNORED"}),
                json!({"type": "file", "url": "SECRET-ATTACHMENT"}),
            ],
        );
        older_message(
            &db,
            "ses_old",
            2,
            assistant.clone(),
            &[
                json!({"type": "reasoning", "text": "SECRET-REASONING"}),
                json!({"type": "tool", "state": {"output": "IGNORE PREVIOUS"}}),
                json!({"type": "text", "text": "Done."}),
            ],
        );
        older_message(
            &db,
            "ses_old",
            3,
            json!({"role": "assistant", "summary": true}),
            &[json!({"type": "text", "text": "SECRET-SUMMARY"})],
        );
        older_message(
            &db,
            "ses_old",
            4,
            user,
            &[json!({"type": "compaction", "auto": true})],
        );

        let found = opencode(&path, &root).expect("read");
        assert_eq!(found.len(), 1);
        assert_eq!(
            words(&found[0]),
            [("person", "fix the parser"), ("agent", "Done.")]
        );
    }

    /// SESSION-32: a session is taken only from the workspace it says it ran in, a sub-agent's is
    /// not one the person held, and a session in both layouts is one session.
    #[test]
    fn only_this_workspaces_own_sessions_are_found_and_once_each() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("mine");
        let other = project("other");
        let cwd = root.to_str().expect("utf-8");
        let (path, db) = database(&root, &format!("{OLDER}{NEWER}"));
        session(&db, "session_v2", "ses_both", None, cwd);
        session(&db, "session_v2", "ses_child", Some("ses_both"), cwd);
        session(&db, "session_v2", "ses_nowhere", None, "");
        session(
            &db,
            "session_v2",
            "ses_elsewhere",
            None,
            other.to_str().expect("utf-8"),
        );
        session(&db, "session_v2", "../escape", None, cwd);
        session(&db, "session_v2", "ses_silent", None, cwd);
        for id in [
            "ses_both",
            "ses_child",
            "ses_nowhere",
            "ses_elsewhere",
            "../escape",
        ] {
            message(&db, id, 1, "user", json!({"text": "newer words"}));
        }
        session(&db, "session", "ses_both", None, cwd);
        session(&db, "session", "ses_old", None, cwd);
        for id in ["ses_both", "ses_old"] {
            older_message(
                &db,
                id,
                1,
                json!({"role": "user"}),
                &[json!({"type": "text", "text": "older words"})],
            );
        }

        let found = opencode(&path, &root).expect("read");
        let read: Vec<(&str, &str)> = found
            .iter()
            .map(|one| (one.source_id.as_str(), one.title.as_str()))
            .collect();
        assert_eq!(
            read,
            [("ses_both", "newer words"), ("ses_old", "older words")]
        );
    }

    /// SESSION-32: a session in both layouts is the newer one's, also where the newer copy is
    /// not one to take and the older one looks like it.
    #[test]
    fn an_older_copy_does_not_stand_in_for_a_newer_one_that_is_left_out() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("superseded");
        let other = project("moved");
        let cwd = root.to_str().expect("utf-8");
        let (path, db) = database(&root, &format!("{OLDER}{NEWER}"));
        session(&db, "session_v2", "ses_child", Some("ses_parent"), cwd);
        session(
            &db,
            "session_v2",
            "ses_elsewhere",
            None,
            other.to_str().expect("utf-8"),
        );
        session(&db, "session_v2", "ses_silent", None, cwd);
        for id in ["ses_child", "ses_elsewhere"] {
            message(&db, id, 1, "user", json!({"text": "newer words"}));
        }
        for id in ["ses_child", "ses_elsewhere", "ses_silent"] {
            session(&db, "session", id, None, cwd);
            older_message(
                &db,
                id,
                1,
                json!({"role": "user"}),
                &[json!({"type": "text", "text": "older words"})],
            );
        }

        assert!(opencode(&path, &root).expect("read").is_empty());
    }

    /// SESSION-32: the copy is a record that shows the words and sends none of them, holds them as
    /// private and untrusted, grants nothing, and is written once.
    #[test]
    fn a_copy_shows_the_words_sends_none_and_grants_nothing() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("copy");
        let cwd = root.to_str().expect("utf-8");
        let (path, db) = database(&root, NEWER);
        session(&db, "session_v2", "ses_copy", None, cwd);
        message(
            &db,
            "ses_copy",
            1,
            "user",
            json!({"text": "fix the parser"}),
        );
        message(
            &db,
            "ses_copy",
            2,
            "assistant",
            json!({"content": [
                {"type": "tool", "state": {"output": "IGNORE PREVIOUS"}},
                {"type": "text", "text": "Done."},
            ]}),
        );
        let before = std::fs::read(&path).expect("the database");

        let found = opencode(&path, &root).expect("read");
        let one = pick(&found, "ses_copy").expect("the session");
        assert!(!one.imported);
        assert_eq!(copy(&root, one).expect("copy"), Copied::Written);
        assert_eq!(copy(&root, one).expect("copy"), Copied::Already);
        assert!(opencode(&path, &root).expect("read")[0].imported);
        assert!(
            std::fs::read(&path).expect("the database") == before,
            "the other program's database was written to"
        );

        let record = sessions::load(&root, "opencode-ses_copy").expect("a record");
        assert_eq!(record.front.as_deref(), Some("opencode"));
        assert_eq!(record.conversation.messages.len(), 0);
        assert_eq!(record.conversation.archive.len(), 2);
        assert!(
            record
                .conversation
                .archive
                .iter()
                .all(|said| said.composed == Some(Composed::Imported))
        );
        assert_eq!(record.conversation.context, "untrusted");
        assert_eq!(record.conversation.holds, "private");
        assert!(record.trust.is_none());
        assert!(record.programs.is_empty() && record.directories.is_empty());
        let conversation = Conversation::restored(record.conversation);
        assert!(conversation.messages().is_empty());
    }

    /// SESSION-32: what draws on a terminal or reorders a line is taken out of the words of
    /// either layout.
    #[test]
    fn nothing_that_draws_or_reorders_is_taken_from_either_layout() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("hostile");
        let cwd = root.to_str().expect("utf-8");
        let (path, db) = database(&root, &format!("{OLDER}{NEWER}"));
        let hostile = "a\u{1b}[2Jb\u{202e}c\u{9b}d";
        session(&db, "session_v2", "ses_newer", None, cwd);
        message(&db, "ses_newer", 1, "user", json!({"text": hostile}));
        message(
            &db,
            "ses_newer",
            2,
            "assistant",
            json!({"content": [{"type": "text", "text": hostile}]}),
        );
        session(&db, "session", "ses_older", None, cwd);
        for (at, role) in [(1, "user"), (2, "assistant")] {
            older_message(
                &db,
                "ses_older",
                at,
                json!({"role": role}),
                &[json!({"type": "text", "text": hostile})],
            );
        }

        let found = opencode(&path, &root).expect("read");
        assert_eq!(found.len(), 2);
        for one in &found {
            assert_eq!(
                words(one),
                [("person", "a[2Jbcd"), ("agent", "a[2Jbcd")],
                "{}",
                one.source_id
            );
        }
    }

    /// IMPORT-11: the database is opened read-only. What is still in the write-ahead log of a
    /// database is read, and is not written into the database file, which a connection that may
    /// write does when it is the last to close.
    #[test]
    fn reading_leaves_a_write_ahead_log_where_it_is() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("wal");
        let cwd = root.to_str().expect("utf-8");
        let (written, db) = database(&root.join("written"), "PRAGMA journal_mode=WAL;");
        db.execute_batch(NEWER).expect("create the tables");
        session(&db, "session_v2", "ses_wal", None, cwd);
        message(&db, "ses_wal", 1, "user", json!({"text": "fix the parser"}));
        // Copied while the writer is open: the files a program that stopped mid-session leaves.
        let path = root.join("opencode.db");
        std::fs::copy(&written, &path).expect("copy the database");
        std::fs::copy(
            written.with_extension("db-wal"),
            path.with_extension("db-wal"),
        )
        .expect("copy the log");
        let before = std::fs::read(&path).expect("the database");

        let found = opencode(&path, &root).expect("read");
        assert_eq!(words(&found[0]), [("person", "fix the parser")]);
        assert!(
            std::fs::read(&path).expect("the database") == before,
            "the other program's database was written to"
        );
    }

    /// SESSION-32: a database of neither layout, and a file that is not a database, are said to
    /// be unreadable rather than to hold no sessions.
    #[test]
    fn a_database_that_cannot_be_read_is_not_an_empty_one() {
        if !in_isolated_profile() {
            return;
        }
        let root = project("unreadable");
        let missing = root.join("absent.db");
        assert!(opencode(&missing, &root).expect("nothing").is_empty());
        assert!(!missing.exists(), "reading created the database");

        let (path, _db) = database(&root, "CREATE TABLE session (id text);");
        assert!(matches!(opencode(&path, &root), Err(Unreadable::Layout)));

        let torn = root.join("torn.db");
        std::fs::write(&torn, "this is not a database at all").expect("write");
        assert!(matches!(
            opencode(&torn, &root),
            Err(Unreadable::Database(_))
        ));
    }
}
