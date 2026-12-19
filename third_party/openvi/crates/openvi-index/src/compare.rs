//! What changed between two indexes: two versions of the game, or two copies of it.

use std::path::Path;

use anyhow::{Result, ensure};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;

use crate::Index;

/// Most changes of one kind that are listed; the counts say how many there are.
const LISTED: usize = 5_000;

/// What became of a named resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Added,
    Removed,
    /// Same name, type and archive, another size.
    Resized,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    pub change: Change,
    pub archive: String,
    pub name: String,
    pub type_name: String,
    /// Bytes before and after; none where the resource is not.
    pub before: Option<u64>,
    pub after: Option<u64>,
}

/// An archive in both, or in one.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveChange {
    pub archive: String,
    /// Resources before and after, named or not.
    pub before: u64,
    pub after: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub added: u64,
    pub removed: u64,
    pub resized: u64,
    /// Added, removed, resized: each kind by archive and name, cut at a limit.
    pub changes: Vec<Changed>,
    /// Archives whose number of resources differs.
    pub archives: Vec<ArchiveChange>,
}

/// The biggest resource of each name, type and archive of schema `db`: copies of one resource count once.
fn named(db: &str) -> String {
    format!(
        "SELECT a.path AS archive, r.name AS name, r.type_name AS type_name, max(r.size) AS size
         FROM {db}.resources r JOIN {db}.archives a ON a.id = r.archive_id
         WHERE r.name IS NOT NULL GROUP BY a.path, r.name, r.type_name"
    )
}

impl Index {
    /// What changed from the index at `before` (opened read only) to this one. Only archives indexed in both are
    /// compared by name: one not indexed yet would read as emptied.
    pub fn compare(&self, before: &Path) -> Result<Comparison> {
        ensure!(before.is_file(), "there is no index at {}", before.display());
        // A file that is not an index is refused before it is attached.
        let other = Connection::open_with_flags(before, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = other.pragma_query_value(None, "user_version", |row| row.get(0))?;
        ensure!(
            version == crate::SCHEMA_VERSION,
            "that index is from another version of OpenVI: index that folder again"
        );
        drop(other);
        self.connection
            .execute("ATTACH DATABASE ?1 AS before", [before.to_string_lossy()])?;
        let result = self.compare_attached();
        self.connection.execute("DETACH DATABASE before", [])?;
        result
    }

    fn compare_attached(&self) -> Result<Comparison> {
        let db = &self.connection;
        db.execute_batch(&format!(
            "DROP TABLE IF EXISTS temp.old; DROP TABLE IF EXISTS temp.new;
             CREATE TEMP TABLE old AS {} ; CREATE TEMP TABLE new AS {} ;
             DELETE FROM temp.old WHERE archive NOT IN (SELECT path FROM main.archives);
             DELETE FROM temp.new WHERE archive NOT IN (SELECT path FROM before.archives);
             CREATE INDEX temp.old_key ON old(name, archive, type_name);
             CREATE INDEX temp.new_key ON new(name, archive, type_name);",
            named("before"),
            named("main")
        ))?;
        let mut comparison = Comparison {
            added: 0,
            removed: 0,
            resized: 0,
            changes: Vec::new(),
            archives: Vec::new(),
        };
        let same = "o.name = n.name AND o.archive = n.archive AND o.type_name = n.type_name";
        let parts = [
            (
                Change::Added,
                format!(
                    "SELECT n.archive, n.name, n.type_name, NULL, n.size FROM temp.new n
                     WHERE NOT EXISTS (SELECT 1 FROM temp.old o WHERE {same})"
                ),
            ),
            (
                Change::Removed,
                format!(
                    "SELECT o.archive, o.name, o.type_name, o.size, NULL FROM temp.old o
                     WHERE NOT EXISTS (SELECT 1 FROM temp.new n WHERE {same})"
                ),
            ),
            (
                Change::Resized,
                format!(
                    "SELECT n.archive, n.name, n.type_name, o.size, n.size FROM temp.new n JOIN temp.old o ON {same}
                     WHERE o.size <> n.size"
                ),
            ),
        ];
        for (change, sql) in parts {
            let count: i64 = db.query_row(&format!("SELECT count(*) FROM ({sql})"), [], |row| row.get(0))?;
            match change {
                Change::Added => comparison.added = count as u64,
                Change::Removed => comparison.removed = count as u64,
                Change::Resized => comparison.resized = count as u64,
            }
            let mut statement = db.prepare(&format!("{sql} ORDER BY 1, 2 LIMIT {LISTED}"))?;
            let rows = statement.query_map([], |row| {
                Ok(Changed {
                    change,
                    archive: row.get(0)?,
                    name: row.get(1)?,
                    type_name: row.get(2)?,
                    before: row.get::<_, Option<i64>>(3)?.map(|size| size as u64),
                    after: row.get::<_, Option<i64>>(4)?.map(|size| size as u64),
                })
            })?;
            comparison.changes.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        let mut statement = db.prepare(
            "WITH counts AS (
                SELECT path, count(*) AS before, 0 AS after FROM before.archives a
                  JOIN before.resources r ON r.archive_id = a.id GROUP BY path
                UNION ALL
                SELECT path, 0, count(*) FROM main.archives a
                  JOIN main.resources r ON r.archive_id = a.id GROUP BY path)
             SELECT path, sum(before), sum(after) FROM counts GROUP BY path
             HAVING sum(before) <> sum(after) ORDER BY path",
        )?;
        comparison.archives = statement
            .query_map([], |row| {
                Ok(ArchiveChange {
                    archive: row.get(0)?,
                    before: row.get::<_, i64>(1)? as u64,
                    after: row.get::<_, i64>(2)? as u64,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        db.execute_batch("DROP TABLE temp.old; DROP TABLE temp.new;")?;
        Ok(comparison)
    }
}
