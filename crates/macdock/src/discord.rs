//! Discord's badge counts every account signed in, also those only connected
//! in the background. What each has unread is in Discord's own files, which
//! are only read here. Their format is private and may change: whatever is not
//! as expected leaves Discord's number as it is.

use anyhow::Context as _;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The app's key in the dock.
pub const KEY: &str = "discord";

type Stamp = Vec<Option<SystemTime>>;

pub struct Unread {
    root: PathBuf,
    seen: Option<Stamp>,
    mentions: Option<i64>,
}

impl Unread {
    pub fn new() -> Self {
        Self::at(crate::settings::config_dir().join("discord/phoenix"))
    }

    fn at(root: PathBuf) -> Self {
        Self { root, seen: None, mentions: None }
    }

    /// Has another look if Discord wrote something. True if the number changed.
    pub fn refresh(&mut self) -> bool {
        let account = active_account(&self.root);
        let stamp = self.stamp(account.as_ref().ok().and_then(|a| a.as_deref()));
        if self.seen.as_ref() == Some(&stamp) {
            return false;
        }
        let first = self.seen.is_none();
        self.seen = Some(stamp);
        let found = account.and_then(|a| a.map(|a| mentions(&store(&self.root, &a))).transpose());
        let new = found.unwrap_or_else(|error| {
            if first || self.mentions.is_some() {
                log::warn!("Discord's badge is for all accounts: {error:#}");
            }
            // It may have been busy: look again next time.
            self.seen = None;
            None
        });
        std::mem::replace(&mut self.mentions, new) != new
    }

    /// What to show when Discord says `sent`, which includes the account in use.
    pub fn count(&self, sent: Option<i64>) -> Option<i64> {
        sent.map(|sent| self.mentions.map_or(sent, |own| own.min(sent)))
    }

    fn stamp(&self, account: Option<&str>) -> Stamp {
        let store = account.map(|a| store(&self.root, a));
        let log = store.as_ref().map(|s| s.with_extension("sqlite-wal"));
        [Some(self.root.join("session.json")), Some(self.root.join("accounts.json")), store, log]
            .into_iter()
            .map(|path| std::fs::metadata(path?).and_then(|m| m.modified()).ok())
            .collect()
    }
}

fn store(root: &Path, account: &str) -> PathBuf {
    root.join("store").join(account).join("cache.sqlite")
}

/// The account in use. None if it is the only one, or this Discord keeps no
/// such files: its badge is right then.
fn active_account(root: &Path) -> anyhow::Result<Option<String>> {
    let json = |name: &str| -> anyhow::Result<serde_json::Value> {
        let text = std::fs::read_to_string(root.join(name)).context(name.to_string())?;
        serde_json::from_str(&text).context(name.to_string())
    };
    if !root.join("accounts.json").exists() {
        return Ok(None);
    }
    if json("accounts.json")?.as_array().context("no list of accounts")?.len() < 2 {
        return Ok(None);
    }
    let session = json("session.json")?;
    let id = session["user_id"].as_str().context("no account in use")?;
    // It becomes part of a path.
    anyhow::ensure!(!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()), "a strange account id");
    Ok(Some(id.to_string()))
}

/// Unread direct messages and mentions, as in the red numbers in Discord.
fn mentions(store: &Path) -> anyhow::Result<i64> {
    let db = Connection::open_with_flags(store, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(Duration::from_millis(250))?;
    // Channels go by "server:channel", read states by the channel alone. Pages of
    // a server's guide (flag 128) are not in its list of channels, and Discord
    // does not count what is unread there.
    let sql = "WITH states AS (
                   SELECT k, json_extract(CAST(v AS TEXT), '$.mention_count') AS n FROM read_states)
               SELECT count(*), count(n), coalesce(sum(n) FILTER (WHERE n > 0 AND k NOT IN (
                   SELECT substr(k, instr(k, ':') + 1) FROM channels
                   WHERE json_extract(CAST(v AS TEXT), '$.flags') & 128)), 0)
               FROM states";
    let (rows, known, sum): (i64, i64, i64) =
        db.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    anyhow::ensure!(rows == 0 || known > 0, "no counts in its store");
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, account: &str, rows: &[&str]) {
        let path = store(root, account);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let db = Connection::open(path).unwrap();
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS read_states (k TEXT PRIMARY KEY NOT NULL, v BLOB NOT NULL) WITHOUT ROWID;
             CREATE TABLE IF NOT EXISTS channels (k TEXT PRIMARY KEY NOT NULL, v BLOB NOT NULL) WITHOUT ROWID;
             DELETE FROM read_states;
             DELETE FROM channels;",
        )
        .unwrap();
        for (k, v) in rows.iter().enumerate() {
            db.execute("INSERT INTO read_states VALUES (?1, ?2)", (k.to_string(), v.as_bytes())).unwrap();
        }
    }

    #[test]
    fn counts_the_account_in_use_only() {
        let root = std::env::temp_dir().join("macdock-discord-test");
        std::fs::create_dir_all(&root).unwrap();
        let file = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        write(&root, "11", &[r#"{"mention_count":4}"#, r#"{"mention_count":3}"#, r#"{"mention_count":0}"#]);
        write(&root, "22", &[r#"{"mention_count":2}"#]);
        file("accounts.json", r#"[{"id":"11"},{"id":"22"}]"#);
        file("session.json", r#"{"user_id":"11"}"#);
        let look = || {
            let mut unread = Unread::at(root.clone());
            unread.refresh();
            unread
        };
        let mut unread = look();
        assert_eq!(unread.count(Some(10)), Some(7));
        assert!(!unread.refresh());
        // Never more than Discord says, and nothing when it hides the badge.
        assert_eq!((unread.count(Some(5)), unread.count(None)), (Some(5), None));
        file("session.json", r#"{"user_id":"22"}"#);
        assert_eq!(look().count(Some(10)), Some(2));
        write(&root, "22", &[r#"{"mention_count":0}"#]);
        assert_eq!(look().count(Some(10)), Some(0));

        // A page of a server's guide does not count, other channels do.
        write(&root, "22", &[r#"{"mention_count":1}"#, r#"{"mention_count":5}"#]);
        let db = Connection::open(store(&root, "22")).unwrap();
        for (k, v) in [("9:0", r#"{"flags":33554560}"#), ("9:1", r#"{"flags":33554432}"#), ("9:2", "{}")] {
            db.execute("INSERT INTO channels VALUES (?1, ?2)", (k, v.as_bytes())).unwrap();
        }
        drop(db);
        assert_eq!(look().count(Some(10)), Some(5));

        // A format it does not know, and a single account: Discord's number.
        write(&root, "22", &[r#"{"other":1}"#]);
        assert_eq!(look().count(Some(10)), Some(10));
        file("session.json", r#"{"user_id":"../11"}"#);
        assert_eq!(look().count(Some(10)), Some(10));
        file("session.json", r#"{"user_id":"11"}"#);
        file("accounts.json", r#"[{"id":"11"}]"#);
        assert_eq!(look().count(Some(10)), Some(10));
        assert_eq!(Unread::at(root.join("missing")).count(Some(10)), Some(10));
    }
}
