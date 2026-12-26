//! Hook observations and prompt commitments (REC-19, PRV-08): the state
//! the hook handlers keep beside the record. Until a run's MCP server
//! holds its run-seat key, a hook handler appends nothing for the run:
//! it holds what it observed at the transcript's ingest marker, at the
//! offset where its hook fired, for whoever appends the run next. A
//! `SessionStart` hook observation is the harness session's session
//! binding; one no MCP server took within 30 s is counted once.
//!
//! A prompt commitment is kept here alone, never in a segment, and is
//! used up by the first line carrying its `prompt_id`.
//!
//! A tool call's hook observation is its worktree match (REC-27); its
//! REC-27 fields sit in a table of their own, made when the first one is
//! held: a store made before it holds none, and reads as it did.

use record::commitment::{Commitment, CommitmentKey};
use record::id::{Address, WriterId};
use rusqlite::{Connection, OptionalExtension, Params, TransactionBehavior, params};

use crate::{NewEvent, Out, Store, StoreError, sql};

/// The tables of hook observations and prompt commitments, part of the
/// store's schema.
pub(crate) const SCHEMA: &str = "
CREATE TABLE hook_observations (
    id INTEGER PRIMARY KEY,
    hook TEXT NOT NULL,
    harness_session TEXT NOT NULL,
    transcript_path TEXT NOT NULL,
    cwd TEXT NOT NULL,
    byte_offset INTEGER,
    source TEXT,
    prompt_id TEXT,
    attended INTEGER NOT NULL,
    harnesses INTEGER,
    nested INTEGER,
    harness_process INTEGER,
    at INTEGER NOT NULL,
    appended INTEGER NOT NULL,
    binding_counted INTEGER NOT NULL,
    taken INTEGER NOT NULL
) STRICT;
CREATE INDEX hook_observations_session ON hook_observations (harness_session);
CREATE TABLE prompt_commitments (
    harness_session TEXT NOT NULL,
    prompt_id TEXT NOT NULL,
    commitment_key TEXT NOT NULL,
    commitment TEXT NOT NULL,
    used INTEGER NOT NULL,
    PRIMARY KEY (harness_session, prompt_id)
) STRICT;
";

/// Erases every prompt commitment with its key: the rollback journal
/// stays in memory, as one on disk would hold the keys, and SQLite
/// overwrites what it deletes.
const ERASE_PROMPT_COMMITMENTS: &str = "PRAGMA journal_mode = MEMORY;
PRAGMA synchronous = OFF;
PRAGMA secure_delete = ON;
DELETE FROM prompt_commitments;";

/// The table of worktree matches (REC-27): a tool call's hook
/// observation, `observation` naming it, is its worktree match, and its
/// REC-27 fields sit here, in a table of their own made when the first
/// is held. It keeps only those structural fields (PRV-08).
pub(crate) const WORKTREE_MATCHES: &str = "
CREATE TABLE IF NOT EXISTS worktree_matches (
    observation INTEGER PRIMARY KEY,
    tool_use_id TEXT NOT NULL,
    side TEXT NOT NULL,
    commit_id TEXT,
    tree_id TEXT,
    state TEXT NOT NULL
) STRICT;
";

/// The table of hook observations' fields REC-27 and REC-28 added after
/// their tables were made: a worktree match's `agent_id`, the hook order
/// of a start observation, an end observation or a worktree match, and
/// the worktree digest of a start observation or a worktree match.
/// Made when the first is held, so a store made before it holds none,
/// and reads as it did. It keeps only structural fields (PRV-08).
pub(crate) const OBSERVATION_FIELDS: &str = "
CREATE TABLE IF NOT EXISTS hook_observation_fields (
    observation INTEGER PRIMARY KEY,
    agent_id TEXT,
    hook_order INTEGER,
    worktree_digest TEXT,
    digest_key TEXT
) STRICT;
";

/// The last hook order taken on this node (REC-28): one row, made when
/// the first is taken, raised inside the transaction that holds each
/// observation that keeps one, so under the store's write lock across
/// the home's processes. It only grows: no purge or rebuild lowers it,
/// so no hook order is used twice.
pub(crate) const HOOK_ORDERS: &str = "
CREATE TABLE IF NOT EXISTS hook_orders (last INTEGER NOT NULL) STRICT;
";

/// Takes the next hook order inside the holding transaction.
const NEXT_ORDER: &str = "INSERT INTO hook_orders (last) SELECT 0
    WHERE NOT EXISTS (SELECT 1 FROM hook_orders);
UPDATE hook_orders SET last = last + 1;";

/// The address of the hook observation event that records each
/// appended worktree match (REC-27), or an observation keeping REC-28's
/// fields, a start or end observation's among them, made when the first
/// is appended, so a purge erases the matches and fields of the events
/// it purges and no other (ADM-07).
pub(crate) const WORKTREE_MATCH_ADDRESSES: &str = "
CREATE TABLE IF NOT EXISTS worktree_match_addresses (
    observation INTEGER PRIMARY KEY,
    writer TEXT NOT NULL,
    seq INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS worktree_match_addresses_event
    ON worktree_match_addresses (writer, seq);
";

/// Keeps the address `?2`, `?3` of hook observation `?1`'s event when
/// the observation holds a worktree match.
const ADDRESS_MATCH: &str =
    "INSERT OR IGNORE INTO worktree_match_addresses (observation, writer, seq)
     SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM worktree_matches WHERE observation = ?1)";

/// Keeps the address `?2`, `?3` of hook observation `?1`'s event when
/// the observation keeps REC-28's fields.
const ADDRESS_FIELDS: &str =
    "INSERT OR IGNORE INTO worktree_match_addresses (observation, writer, seq)
     SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM hook_observation_fields WHERE observation = ?1)";

/// Whether the store has made the table of worktree matches.
const HAS_MATCHES: &str = "SELECT count(*) FROM sqlite_master WHERE name = 'worktree_matches'";

/// Whether the store has made the table of hook observations' fields.
const HAS_FIELDS: &str =
    "SELECT count(*) FROM sqlite_master WHERE name = 'hook_observation_fields'";

/// How many session bindings were taken (`?1` is 1) or not (0).
const COUNT_BINDINGS: &str =
    "SELECT count(*) FROM hook_observations WHERE hook = 'SessionStart' AND taken = ?1";

/// The columns a hook observation is read from.
const OBSERVATION: &str = "SELECT id, hook, harness_session, transcript_path, cwd, byte_offset,
    source, prompt_id, attended, harnesses, nested, harness_process, at, appended, taken";

/// The columns its worktree match is read from.
const MATCHED: &str = ", m.tool_use_id, m.side, m.commit_id, m.tree_id, m.state";

/// The same columns, none, in a store with no worktree match.
const UNMATCHED: &str = ", NULL, NULL, NULL, NULL, NULL";

/// The columns of its later fields.
const FIELDS: &str = ", f.agent_id, f.hook_order, f.worktree_digest, f.digest_key";

/// The same columns, none, in a store with no such field.
const NO_FIELDS: &str = ", NULL, NULL, NULL, NULL";

/// Where its worktree match is read from.
const MATCHES_FROM: &str = " LEFT JOIN worktree_matches m ON m.observation = hook_observations.id";

/// Where its later fields are read from.
const FIELDS_FROM: &str =
    " LEFT JOIN hook_observation_fields f ON f.observation = hook_observations.id";

/// What one hook handler observed: only the hook input's structural
/// fields, never a prompt's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// The hook it answered.
    pub hook: String,
    pub harness_session: String,
    /// The transcript path the hook input named: with the harness
    /// session id, the session binding.
    pub transcript_path: String,
    /// The working directory the hook input named: the run's worktree.
    pub cwd: String,
    /// The transcript's size when the hook fired, when it lies within
    /// the transcript roots: where it is held.
    pub offset: Option<u64>,
    /// How the harness session started (`SessionStart`).
    pub source: Option<String>,
    pub prompt_id: Option<String>,
    /// Whether the handler found the attended mark (PRV-04).
    pub attended: bool,
    /// The harness processes among the handler's ancestors, and whether
    /// that makes the harness session nested; none when unread.
    pub ancestry: Option<(u64, bool)>,
    /// The nearest harness process among them, by its process id: with
    /// `SessionStart`, the harness process whose MCP server takes this
    /// session binding (REC-13).
    pub harness: Option<u32>,
    /// When it was held, in seconds since the Unix epoch.
    pub at: u64,
    /// A tool call's hook observation is its worktree match: its REC-27
    /// fields, which sit in a table of their own; none for any other hook.
    pub worktree_match: Option<WorktreeMatch>,
    /// Its place among the hook observations this node's hook handlers
    /// recorded, taken as it is held (REC-28): a start observation's, an
    /// end observation's and a worktree match's; none for any other, and
    /// for one held before the store took hook orders. Holding one sets
    /// it, whatever it was.
    pub hook_order: Option<u64>,
    /// The worktree digest of the worktree its harness session's `cwd`
    /// resolves to, a start observation's and a worktree match's: none
    /// when it resolves to no worktree, or not within the hook budget
    /// (REC-28).
    pub worktree_digest: Option<WorktreeDigest>,
}

/// LANE-02's keyed digest of a worktree's resolved root path, never the
/// path, with the fingerprint of the device key whose derived secret
/// keys it (REC-28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeDigest {
    /// The digest, in hex.
    pub digest: String,
    /// The device key's fingerprint, in hex.
    pub key: String,
}

/// Which side of its tool call a worktree match was read on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Before the call (`PreToolUse`).
    Before,
    /// After it (`PostToolUse`).
    After,
}

impl Side {
    /// `before` or `after`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::After => "after",
        }
    }

    /// The side `name` names.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Before, Self::After]
            .into_iter()
            .find(|s| s.as_str() == name)
    }
}

/// Whether a worktree matched its checked-out commit (REC-27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeMatchState {
    Matches,
    Differs,
    /// Not decided, or the call runs in the background: never read as
    /// `matches`.
    Unknown,
}

impl WorktreeMatchState {
    /// `matches`, `differs` or `unknown`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Matches => "matches",
            Self::Differs => "differs",
            Self::Unknown => "unknown",
        }
    }

    /// The state `name` names.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Matches, Self::Differs, Self::Unknown]
            .into_iter()
            .find(|s| s.as_str() == name)
    }
}

/// A worktree match (REC-27): only its structural fields, never the
/// command, a path, a branch name or the tool response (PRV-08).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeMatch {
    /// The tool call's tool-use id, a plain id.
    pub tool_use_id: String,
    pub side: Side,
    /// The checked-out commit's id, when it was read.
    pub commit_id: Option<String>,
    /// Its tree's id, when it was read.
    pub tree_id: Option<String>,
    pub state: WorktreeMatchState,
    /// The harness's agent id of the subagent that made the call, from
    /// its hook input; none for a call of the main run (REC-27, ASM-24).
    pub agent_id: Option<String>,
}

/// A hook observation the store holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub id: i64,
    pub observation: Observation,
    /// Whether it reached the record.
    pub appended: bool,
    /// Whether an MCP server took it as its session binding (REC-13).
    pub taken: bool,
}

/// A prompt commitment (PRV-08).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptCommitment {
    pub harness_session: String,
    pub prompt_id: String,
    pub key: CommitmentKey,
    pub commitment: Commitment,
    /// Whether a line carrying its `prompt_id` used it up.
    pub used: bool,
}

/// What the store keeps of a prompt commitment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptState {
    Held(PromptCommitment),
    /// A purge erased it with its key, so nothing matches it any more;
    /// whether a line had used it up (SEC-31).
    Erased {
        used: bool,
    },
}

/// Erases every prompt commitment from `copy`, a copy of the store: its
/// key is kept only on this node, outside every backup (PRV-08). The
/// caller syncs the file, which nothing here does.
pub(crate) fn erase_prompt_commitments(copy: &Connection) -> Result<(), StoreError> {
    Ok(copy.execute_batch(ERASE_PROMPT_COMMITMENTS)?)
}

/// A count, offset or time SQLite holds, which is never negative.
fn count(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}

/// A count, offset or time as SQLite stores it.
fn sql_count(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// One hook observation row as SQLite returns it.
type Row = (
    i64,
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
    Option<String>,
    bool,
    Option<i64>,
    Option<bool>,
    Option<i64>,
    i64,
    bool,
    bool,
);

/// A worktree match row as SQLite returns it, its agent id last: none
/// of it for a hook observation that holds none.
type MatchRow = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// A hook observation's later fields as SQLite returns them, beside its
/// worktree match's agent id: its hook order and its worktree digest
/// with its key.
type Fields = (Option<i64>, Option<String>, Option<String>);

/// The worktree match `row` holds, if any.
///
/// # Errors
///
/// [`StoreError::Corrupt`] for a side or a state that does not parse.
fn worktree_match(row: MatchRow) -> Result<Option<WorktreeMatch>, StoreError> {
    let (Some(tool_use_id), side, commit, tree, state, agent_id) = row else {
        return Ok(None);
    };
    let corrupt = |what: &str, value: Option<String>| StoreError::Corrupt {
        address: None,
        what: format!("worktree match {what} {:?}", value.unwrap_or_default()),
    };
    let side = match side.as_deref().and_then(Side::parse) {
        Some(side) => side,
        None => return Err(corrupt("side", side)),
    };
    let state = match state.as_deref().and_then(WorktreeMatchState::parse) {
        Some(state) => state,
        None => return Err(corrupt("state", state)),
    };

    Ok(Some(WorktreeMatch {
        tool_use_id,
        side,
        commit_id: commit,
        tree_id: tree,
        state,
        agent_id,
    }))
}

fn held((row, matched, fields): (Row, MatchRow, Fields)) -> Result<Held, StoreError> {
    let (order, digest, key) = fields;
    let (id, hook, session, path, cwd, offset, source, prompt_id, attended) = (
        row.0, row.1, row.2, row.3, row.4, row.5, row.6, row.7, row.8,
    );
    let (harnesses, nested, harness, at, appended, taken) =
        (row.9, row.10, row.11, row.12, row.13, row.14);

    Ok(Held {
        id,
        observation: Observation {
            hook,
            harness_session: session,
            transcript_path: path,
            cwd,
            offset: offset.map(count),
            source,
            prompt_id,
            attended,
            ancestry: harnesses.zip(nested).map(|(h, n)| (count(h), n)),
            harness: harness.and_then(|h| u32::try_from(h).ok()),
            at: count(at),
            worktree_match: worktree_match(matched)?,
            hook_order: order.map(count),
            worktree_digest: digest
                .zip(key)
                .map(|(digest, key)| WorktreeDigest { digest, key }),
        },
        appended,
        taken,
    })
}

/// The hook observations `filter`, bound to `params`, selects, each
/// with its worktree match, in the order they were held.
fn observations(
    conn: &Connection,
    filter: &str,
    params: impl Params,
) -> Result<Vec<Held>, StoreError> {
    let has = |table| conn.query_row(table, [], |r| r.get::<_, bool>(0));
    let (matched, matches_from) = if has(HAS_MATCHES)? {
        (MATCHED, MATCHES_FROM)
    } else {
        (UNMATCHED, "")
    };
    let (fields, fields_from) = if has(HAS_FIELDS)? {
        (FIELDS, FIELDS_FROM)
    } else {
        (NO_FIELDS, "")
    };
    let mut statement = conn.prepare(&format!(
        "{OBSERVATION}{matched}{fields} FROM hook_observations{matches_from}{fields_from} \
         {filter} ORDER BY hook_observations.id"
    ))?;
    let rows = statement.query_map(params, |r| {
        let row: Row = (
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
            r.get(10)?,
            r.get(11)?,
            r.get(12)?,
            r.get(13)?,
            r.get(14)?,
        );
        let matched: MatchRow = (
            r.get(15)?,
            r.get(16)?,
            r.get(17)?,
            r.get(18)?,
            r.get(19)?,
            r.get(20)?,
        );
        Ok((row, matched, (r.get(21)?, r.get(22)?, r.get(23)?)))
    })?;
    let rows: Vec<(Row, MatchRow, Fields)> = rows.collect::<Result<_, _>>()?;

    rows.into_iter().map(held).collect()
}

/// The next hook order, taken inside the holding transaction `tx` under
/// a savepoint, so a take that fails leaves the last order as it was.
fn next_order(tx: &Connection) -> Result<i64, StoreError> {
    tx.execute_batch("SAVEPOINT hook_order")?;
    let taken = tx
        .execute_batch(HOOK_ORDERS)
        .and_then(|()| tx.execute_batch(NEXT_ORDER))
        .and_then(|()| tx.query_row("SELECT last FROM hook_orders", [], |r| r.get(0)));
    let ended = match taken {
        Ok(_) => "RELEASE hook_order",
        Err(_) => "ROLLBACK TO hook_order; RELEASE hook_order",
    };
    tx.execute_batch(ended)?;
    Ok(taken?)
}

/// Holds the later fields of the observation `o`, held as `id`, inside
/// its holding transaction `tx`: its worktree match's agent id, its
/// worktree digest, and the next hook order when it keeps one (REC-27,
/// REC-28). One whose hook order cannot be taken keeps none, and the
/// cause is given back to be counted and audited (I6).
fn hold_fields(
    tx: &Connection,
    id: i64,
    o: &Observation,
    ordered: bool,
) -> Result<Option<StoreError>, StoreError> {
    let ordered = ordered
        && (matches!(o.hook.as_str(), "SessionStart" | "SessionEnd") || o.worktree_match.is_some());
    let (order, unordered) = match ordered.then(|| next_order(tx)) {
        Some(Ok(order)) => (Some(order), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    let agent_id = o.worktree_match.as_ref().and_then(|m| m.agent_id.as_ref());
    let digest = o.worktree_digest.as_ref();
    if agent_id.is_some() || order.is_some() || digest.is_some() {
        tx.execute_batch(OBSERVATION_FIELDS)?;
        tx.execute(
            "INSERT INTO hook_observation_fields
                 (observation, agent_id, hook_order, worktree_digest, digest_key)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                id,
                agent_id,
                order,
                digest.map(|d| &d.digest),
                digest.map(|d| &d.key)
            ],
        )?;
    }

    Ok(unordered)
}

impl Store {
    /// Holds `observation` at its transcript's ingest marker, and
    /// `commitment` beside it when given, in one transaction (REC-19).
    /// A second commitment for the same harness session and `prompt_id`
    /// leaves the first. Gives back its id and, when its hook order could
    /// not be taken, why: it is held with none then (REC-28).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does; nothing is held then.
    pub fn hold_observation(
        &mut self,
        observation: &Observation,
        commitment: Option<&PromptCommitment>,
    ) -> Result<(i64, Option<StoreError>), StoreError> {
        self.hold_at(observation, commitment, true)
    }

    /// Holds `observation` with no hook order: one that could not take
    /// its own while its hook ran, as the store stayed locked past the
    /// hook budget, is held later and orders nothing (REC-28).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does; nothing is held then.
    pub fn hold_unordered(&mut self, observation: &Observation) -> Result<i64, StoreError> {
        self.hold_at(observation, None, false).map(|(id, _)| id)
    }

    fn hold_at(
        &mut self,
        observation: &Observation,
        commitment: Option<&PromptCommitment>,
        ordered: bool,
    ) -> Result<(i64, Option<StoreError>), StoreError> {
        let o = observation;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO hook_observations (hook, harness_session, transcript_path, cwd,
                 byte_offset, source, prompt_id, attended, harnesses, nested, harness_process,
                 at, appended, binding_counted, taken)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, 0, 0)",
            params![
                o.hook,
                o.harness_session,
                o.transcript_path,
                o.cwd,
                o.offset.map(sql_count),
                o.source,
                o.prompt_id,
                o.attended,
                o.ancestry.map(|(h, _)| sql_count(h)),
                o.ancestry.map(|(_, n)| n),
                o.harness,
                sql_count(o.at),
            ],
        )?;
        let id = tx.last_insert_rowid();
        if let Some(c) = commitment {
            tx.execute(
                "INSERT OR IGNORE INTO prompt_commitments
                     (harness_session, prompt_id, commitment_key, commitment, used)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![
                    c.harness_session,
                    c.prompt_id,
                    c.key.to_hex(),
                    c.commitment.to_string()
                ],
            )?;
        }
        if let Some(m) = &o.worktree_match {
            tx.execute_batch(WORKTREE_MATCHES)?;
            tx.execute(
                "INSERT INTO worktree_matches
                     (observation, tool_use_id, side, commit_id, tree_id, state)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    m.tool_use_id,
                    m.side.as_str(),
                    m.commit_id,
                    m.tree_id,
                    m.state.as_str()
                ],
            )?;
        }
        let unordered = hold_fields(&tx, id, o, ordered)?;
        tx.commit()?;

        Ok((id, unordered))
    }

    /// Whether a hook observation the store holds waits to be appended
    /// (ENG-42): the query stops at the first one it finds, but with no
    /// index on `appended` it reads every observation the store holds
    /// while none waits (NFR-05).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn has_pending_observation(&self) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM hook_observations WHERE appended = 0)",
            [],
            |r| r.get(0),
        )?)
    }

    /// Every hook observation the store holds, appended or not, in the
    /// order they were held.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn hook_observations(&self) -> Result<Vec<Held>, StoreError> {
        observations(&self.conn, "", [])
    }

    /// The latest `SessionStart` hook observation of `harness_session`
    /// an MCP server took as its session binding (REC-13): its `cwd`
    /// names the run's worktree (SEC-18). One no server took, which any
    /// process able to run a hook handler could forge, is none.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn taken_session_start(&self, harness_session: &str) -> Result<Option<Held>, StoreError> {
        let mut bound = observations(
            &self.conn,
            "WHERE hook = 'SessionStart' AND taken = 1 AND harness_session = ?1",
            [harness_session],
        )?;

        Ok(bound.pop())
    }

    /// The prompt commitment of `prompt_id` in `harness_session`.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does or a row does not parse.
    pub fn prompt_commitment(
        &self,
        harness_session: &str,
        prompt_id: &str,
    ) -> Result<Option<PromptState>, StoreError> {
        let row: Option<(String, String, bool)> = self
            .conn
            .query_row(
                "SELECT commitment_key, commitment, used FROM prompt_commitments
                 WHERE harness_session = ?1 AND prompt_id = ?2",
                params![harness_session, prompt_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let corrupt = |what: String| StoreError::Corrupt {
            address: None,
            what: format!("prompt commitment of {prompt_id:?}: {what}"),
        };
        row.map(|(key, commitment, used)| {
            if key.is_empty() {
                return Ok(PromptState::Erased { used });
            }

            Ok(PromptState::Held(PromptCommitment {
                harness_session: harness_session.to_owned(),
                prompt_id: prompt_id.to_owned(),
                key: CommitmentKey::from_hex(&key).map_err(|e| corrupt(e.to_string()))?,
                commitment: Commitment::from_text(&commitment)
                    .map_err(|e| corrupt(e.to_string()))?,
                used,
            }))
        })
        .transpose()
    }

    /// Appends `new_events`, then each event of `observed`, to
    /// `writer`'s log in one transaction, as [`append`](Self::append)
    /// does, marking the hook observation each event of `observed`
    /// records, the id beside it, appended, and the prompt commitments
    /// `used`, each a harness session and `prompt_id`, used up in the
    /// same transaction. A worktree match keeps its event's address
    /// (REC-27, ADM-07).
    ///
    /// # Errors
    ///
    /// As [`append`](Self::append); nothing changes then.
    pub fn append_observed(
        &mut self,
        writer: WriterId,
        new_events: &[NewEvent],
        observed: &[(NewEvent, i64)],
        used: &[(String, String)],
    ) -> Result<Vec<Address>, StoreError> {
        let to = Out {
            payloads: &self.payloads,
            threshold: self.threshold,
        };
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let events: Vec<NewEvent> = new_events
            .iter()
            .chain(observed.iter().map(|(event, _)| event))
            .cloned()
            .collect();
        let out = if events.is_empty() {
            Vec::new()
        } else {
            to.append_chunk(&tx, writer, &events, true)?
        };
        let matched = tx.query_row(HAS_MATCHES, [], |r| r.get::<_, bool>(0))?;
        let fielded = tx.query_row(HAS_FIELDS, [], |r| r.get::<_, bool>(0))?;
        if matched || fielded {
            tx.execute_batch(WORKTREE_MATCH_ADDRESSES)?;
        }
        for ((_, id), address) in observed.iter().zip(out.iter().skip(new_events.len())) {
            tx.execute(
                "UPDATE hook_observations SET appended = 1 WHERE id = ?1",
                [id],
            )?;
            let at = params![id, address.writer.to_string(), sql(address.seq)];
            if matched {
                tx.execute(ADDRESS_MATCH, at)?;
            }
            if fielded {
                tx.execute(ADDRESS_FIELDS, at)?;
            }
        }
        for (session, prompt_id) in used {
            tx.execute(
                "UPDATE prompt_commitments SET used = 1
                 WHERE harness_session = ?1 AND prompt_id = ?2",
                params![session, prompt_id],
            )?;
        }
        tx.commit()?;

        Ok(out)
    }

    /// Every `SessionStart` hook observation held before `before`, in
    /// seconds since the Unix epoch, whose session binding no MCP server
    /// took and whose failure is not counted yet (REC-19).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn untaken_bindings(&self, before: u64) -> Result<Vec<Held>, StoreError> {
        observations(
            &self.conn,
            &format!(
                "WHERE hook = 'SessionStart' AND binding_counted = 0 AND taken = 0 AND at < {}",
                sql_count(before)
            ),
            [],
        )
    }

    /// How many `SessionStart` session bindings an MCP server took, and
    /// how many it did not (REC-13, REC-19).
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn binding_counts(&self) -> Result<(u64, u64), StoreError> {
        let count = |taken: u8| -> Result<u64, StoreError> {
            let n: i64 = self.conn.query_row(COUNT_BINDINGS, [taken], |r| r.get(0))?;

            Ok(u64::try_from(n).unwrap_or_default())
        };

        Ok((count(1)?, count(0)?))
    }

    /// Takes every session binding the `SessionStart` hook handlers of
    /// the harness process `harness` recorded that no MCP server took,
    /// marking each taken in one transaction, so no other MCP server
    /// takes it and none is counted untaken (REC-13, REC-19). Returns
    /// them in the order they were held.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does; nothing is taken then.
    pub fn take_bindings(&mut self, harness: u32) -> Result<Vec<Held>, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let filter =
            format!("WHERE hook = 'SessionStart' AND taken = 0 AND harness_process = {harness}");
        let mut taken = observations(&tx, &filter, [])?;
        tx.execute(
            &format!("UPDATE hook_observations SET taken = 1 {filter}"),
            [],
        )?;
        tx.commit()?;
        for held in &mut taken {
            held.taken = true;
        }

        Ok(taken)
    }

    /// Marks the session binding of hook observation `id` counted as a
    /// failure; returns whether this call did, so of every reader only
    /// one counts it.
    ///
    /// # Errors
    ///
    /// Fails when SQLite does.
    pub fn count_binding(&mut self, id: i64) -> Result<bool, StoreError> {
        let changed = self.conn.execute(
            "UPDATE hook_observations SET binding_counted = 1
             WHERE id = ?1 AND binding_counted = 0",
            [id],
        )?;

        Ok(changed == 1)
    }
}

#[cfg(test)]
mod tests;
