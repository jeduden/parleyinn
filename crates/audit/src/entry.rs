//! One audit entry (OPS-02): what happened, the counter it feeds, and
//! its place in the log's hash chain. Its line is the RFC 8785
//! encoding of its fields (§8.3); its hash is SHA-256 over the encoding
//! of every field but the hash, the previous entry's hash among them.

use std::num::NonZeroUsize;

use record::canonical;
use record::digest::Digest;
use record::id::Address;
use serde_json::{Map, Value, json};

use crate::AuditError;

mod detail;

use detail::{act_of, fixed, residue, shown};

mod unfinished;

pub use unfinished::UnfinishedEntry;
use unfinished::unfinished_fields;

mod kind;

pub use kind::Kind;

mod purged;

use purged::behind_it;
pub use purged::{Chosen, Erased};

/// The fields of an entry, the hash included; `counter` only on an
/// entry that feeds one, `act` only on one that notes a principal act or
/// a purge, and `cases` only on one that stands for many like cases of one
/// second.
const FIELDS: [&str; 10] = [
    "act",
    "cases",
    "counter",
    "detail",
    "entry",
    "hash",
    "kind",
    "operation",
    "prev_hash",
    "time",
];

/// A named counter (OPS-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counter {
    HookRejected,
    HookPanicked,
    McpPanicked,
    /// A settings layer failed validation, or the accepted configuration
    /// could not be read (ADM-04, I6).
    SettingsLayerInvalid,
    /// A repository configuration key that does more than tighten was
    /// ignored (SEC-11).
    RepositoryConfigurationKeyIgnored,
    /// A settings layer's trust policy key was ignored (PRV-05).
    TrustPolicyKeyIgnored,
    /// A key only managed policy may set was ignored in the principal's
    /// configuration (OWN-22, SEC-22).
    ConfigurationKeyIgnored,
    /// Managed policy is writable by the principal, or does not parse
    /// or validate (ADM-04).
    ManagedPolicyInvalid,
    /// A principal act was refused: no terminal (OWN-12), a widening act
    /// OWN-22 or managed policy does not permit (SEC-22), or an ask that
    /// names no run or room a join could be recorded for (LANE-23).
    PrincipalActRefused,
    /// A room act was refused: no terminal (OWN-12), or a room title the
    /// text bounds or redaction refuse. A run's refused join is counted in
    /// [`JoinRefused`](Self::JoinRefused) alone, and a refused ask for one
    /// in [`PrincipalActRefused`](Self::PrincipalActRefused).
    RoomActRefused,
    /// A run's join was refused, as its principal asked for none, could
    /// not be recorded, or had not taken effect while the ask or the run's
    /// join request waited; or a join, or an act that may ask for one,
    /// could not be read (LANE-23, I6).
    JoinRefused,
    /// A secret or harness account identifier was redacted before it
    /// was written, once per redaction (SEC-08).
    Redacted,
    /// A principal's redaction pattern did not compile, or compiled past
    /// the size limit, and was refused (SEC-08).
    RedactionPatternRefused,
    /// A text's redaction reached its scan limit, so none of the text
    /// was written and a marker stands for it; once per text (SEC-08,
    /// I9, I6).
    RedactionScanLimited,
    /// A hook input exceeded 1 MiB and was refused (SEC-05).
    HookInputTooLarge,
    /// A hook input nested deeper than 64 levels and was refused
    /// (SEC-05).
    HookInputTooDeep,
    /// A path outside every allowed root was refused (SEC-18).
    PathOutsideAllowedRoots,
    /// A structured log line could not be written (ENG-05, I6).
    LogLineDropped,
    /// An append to the audit log was cut short, by a crash or a full
    /// disk: the log keeps what was written of the entry and continues in
    /// its next file (OPS-02, I6).
    AuditEntryUnfinished,
    /// An ingest was refused while the principal's configuration or the
    /// repository configuration failed, so the redaction patterns it
    /// needs were unknown; the transcript stays for a later ingest
    /// (SEC-08, I1).
    IngestRefusedSettingsInvalid,
    /// A transcript line was stored as an `unparsed` event: it cannot be
    /// parsed, or its type is one no supported version records (REC-05).
    EventsUnparsed,
    /// A transcript line's shape differed from the one recorded for its
    /// harness version (REC-26).
    FormatDrift,
    /// The node identity changed, and a new device key and device seat
    /// replaced the old (REC-24).
    NodeIdentityChanged,
    /// The device key is missing from the key store beside this node's
    /// record (SEC-10, PRV-17).
    DeviceKeyMissing,
    /// The key store is locked or cannot be read (PRV-17).
    KeyStoreUnavailable,
    /// A stored key or signature was refused: it names no signature
    /// algorithm, or one not registered or not implemented, or its
    /// signature list lacks one (ADR-2612061900, I6).
    AlgorithmRefused,
    /// The node could not start, for a cause with no counter of its own:
    /// its store could not be opened or read, say, or holds no device
    /// seat the node's device key certified (OPS-01, I6).
    NodeStartFailed,
    /// A key event in the record is void, or a node identity change
    /// event does not check (PRV-12, PRV-18, I6).
    KeyEventVoid,
    /// A transcript source shrank or its consumed prefix changed, and a
    /// new transcript generation started (REC-07).
    NewTranscriptGeneration,
    /// A transcript line repeated another source's `uuid` with other
    /// content, and was recorded as its own event (REC-04).
    RepeatConflicts,
    /// No fork observation named the owner of repeated lines, so the run
    /// that first recorded them owns them (REC-04).
    RepeatOwnerChosen,
    /// An ingest marker began to hold a harness fork's repeated lines
    /// until their owner's transcript is ingested (REC-04).
    RepeatHeld,
    /// Held repeated lines were released into their own run's writer,
    /// after 30 s or once their owner's transcript was gone (REC-04).
    RepeatReleased,
    /// A repeated line whose `uuid` names a purged event was refused,
    /// never recorded (REC-04, REC-17, SEC-31).
    RepeatOfPurgedRefused,
    /// A recall result ParleyInn's own MCP server returned names a purged
    /// event: its line was refused, never recorded (SEC-31).
    RecallResultOfPurgedRefused,
    /// A line was recorded with no kept `uuid` and the byte length of a
    /// purged line kept without one: it may repeat that line, and was
    /// not checked against it (REC-07).
    RepeatOfPurgedUnchecked,
    /// An event that names a purged event in an envelope, without being
    /// a recall result of it, was kept by an ingest or a purge: it may
    /// hold a copy, which a principal can purge by the address its entry
    /// gives (SEC-31).
    PossibleCopyOfPurgedKept,
    /// A live ingest left a rewritten transcript source waiting for
    /// `parinn ingest`: a purge erased a line of it that kept no `uuid`,
    /// which a new transcript generation cannot refuse (REC-07).
    TranscriptGenerationWaits,
    /// A transcript source disappeared before it was fully ingested
    /// (REC-08).
    TranscriptSourceLost,
    /// A field of a hook input a handler uses failed the schema
    /// (SEC-16).
    HookInputRejected,
    /// A hook handler ran past its hook budget and answered empty
    /// (NFR-02).
    HookBudgetExceeded,
    /// A hook handler failed to record its hook observation (I6).
    HookFailed,
    /// A hook answered no restore block it should have, or one that may
    /// lack a room's pins: the record or a run's join could not be read,
    /// the injection could not be audited, or the answer could not be
    /// written (I6, INJ-01, INJ-02, INJ-04).
    RestoreFailed,
    /// A qualifying pin was left out of a restore block because its
    /// text no longer passes the pin bounds, or because its room id does not
    /// read; the entry's detail says which (PIN-10, I3, I6).
    RestorePinRefused,
    /// The pin budget left pins out of a restore block, which names
    /// them; once per pin, in one entry as a block omits them
    /// together (PIN-08, I6).
    RestorePinOmitted,
    /// A restore block after an ambiguous compaction names the pins that
    /// qualify for only some of its candidate runs, restoring none of
    /// them; once per pin, in one entry (INJ-05, I6).
    RestoreRunAmbiguous,
    /// A restore block was over its total limit with nothing left that
    /// the limit may remove, and was kept whole; once per block (INJ-07,
    /// I6).
    RestoreOverLimit,
    /// A start marker was left behind by a hook handler the harness
    /// stopped before it finished (NFR-02).
    HookUnfinished,
    /// No MCP server took a harness session's session binding within
    /// 30 s of its `SessionStart` hook observation (REC-19).
    SessionBindingNotTaken,
    /// A prompt commitment was dropped while a settings layer failed,
    /// its redaction patterns unknown (PRV-08, SEC-08).
    PromptCommitmentDropped,
    /// A line carried the `prompt_id` of a prompt commitment already
    /// used up (PRV-08).
    PromptMatchConflicts,
    /// A matched `user` event's hook handler found no attended mark in
    /// deployment mode `interactive` (PRV-04).
    HarnessSessionNotAttended,
    /// The MCP server stopped short of a transcript's end, leaving the
    /// rest past its ingest marker: no failure, as `parinn ingest` or the
    /// next MCP server resumes it (REC-13).
    IngestRemainderLeft,
    /// A witnessed line repeating another transcript's event was
    /// recorded as its own event, never a repeat reference (REC-04).
    WitnessedRepeatRecorded,
    /// A tool call carried no tool-use id, so its run was not found and
    /// it was refused (PRV-14).
    ToolCallWithoutToolUseId,
    /// No transcript line carried a tool call's tool-use id within 2 s,
    /// and the call was refused (PRV-14).
    ToolCallRunNotFound,
    /// Transcript lines of two runs carried a tool call's tool-use id, or
    /// may have, as some were still unread after 2 s, and the call was
    /// refused (PRV-14).
    ToolCallRunAmbiguous,
    /// The MCP server failed to ingest a transcript of its harness
    /// session; the next read tries again (REC-13, I6).
    LiveIngestFailed,
    /// `parinn ingest` failed to read or record a transcript whole
    /// (REC-22, I6).
    IngestFailed,
    /// The MCP server could not write its start marker, so no ask names a
    /// run seat it holds; its next poll tries again (LANE-23, I6).
    StartMarkerUnwritten,
    /// Whether capture is on could not be read: a hook handler then holds
    /// nothing, an MCP server goes by what it read last and records nothing
    /// before it read it once, and `parinn install` says so (ADM-02, I6).
    CaptureUnread,
    /// A search ran past its deadline and was cancelled (SEC-04).
    QueryCancelled,
    /// The search index leaves out the events of a writer whose slot a
    /// smaller writer id holds (REC-11, I6).
    SearchIndexWriterUnindexed,
    /// The search index leaves out the events of a writer from seq 2^28
    /// on (REC-11, I6).
    SearchIndexSeqBeyondLimit,
    /// A backup could not be written, or what was written does not pass
    /// `parinn verify` (ADM-06, I6).
    BackupFailed,
    /// A backup restore was refused, once per cause, or failed: the copy
    /// could not be read or does not pass `parinn verify`, or the home
    /// would not pass it with the copy reinstated (ADM-06, I6).
    BackupRestoreFailed,
    /// A history held two different events at one (writer, seq): the
    /// later head was refused, the first kept (PEER-10, REC-21).
    ForkConflict,
    /// The search index's unreported gaps could not be looked up after
    /// an ingest recorded its events (REC-11, I6).
    SearchIndexGapLookupFailed,
    /// The identity a directory's repository resolves to changed since
    /// it was bound; no room's branch link is relinked for it (LANE-02,
    /// I6).
    RepositoryIdentityChanged,
    /// A worktree was bound after the node's device key was replaced (a
    /// node identity change, a rotation or a key minted anew): its kept
    /// names went with the old key, so a worktree bound before and one
    /// never bound are told apart by neither. A structural event, not a
    /// widening principal act (LANE-02, I6).
    RepositoryIdentityRebound,
    /// A clone's git data could not be read, so its repository identity
    /// stays as it was (LANE-02, I6).
    RepositoryReadFailed,
    /// The identity of a clone could not be bound: the record or the
    /// random source failed, not the clone (LANE-02, I6).
    RepositoryBindFailed,
    /// A look at a clone ran out of its time, so its identity stays as it
    /// was and the next look tries again (LANE-02, ENG-03, I6).
    RepositoryReadTimedOut,
    /// A recall tool stopped at its per-call cap and returned a
    /// continuation cursor (RCL-03).
    RecallTruncated,
    /// A recall call's event could not be appended to the record, so the
    /// call went unrecorded (RCL-07, I6).
    RecallNotRecorded,
    /// A recall call was refused: its scope was not served, the record
    /// holds a gap inside the range it asked for, the writer labels could
    /// not be read or assigned, or the search index, the quarantine set
    /// or the record could not be read (RCL-04, RCL-05, RCL-06, RCL-08,
    /// I6).
    RecallRefused,
    /// A search was served without an event its text matched, whose trust
    /// level or quarantine could not be derived, so its hits may fall
    /// short; once per search (RCL-02, RCL-06, I6).
    RecallHitLeftOut,
    /// A recall by a run passed over a join that names no ask of this
    /// node's principal for its run and room, nor, a subagent's, a main
    /// run's seat that joined that room on one, or whose seat this node's
    /// device key did not certify as a run seat; each such join once per
    /// recall (LANE-23, I6, I8).
    RecallJoinLeftOut,
    /// A pin candidate an agent proposed was refused, or its event could
    /// not be appended to the record (PIN-02, PIN-03, I6).
    PinCandidateRefused,
    /// A pin act was recorded, but the pins could not be read after it,
    /// so whether a quarantine keeps its pin version out of a restore
    /// block went unsaid (SEC-12, I6).
    PinsUnread,
    /// An install was refused: the harness's managed settings are in
    /// force, or a settings file could not be read or written (ADM-02,
    /// ADM-03, I6).
    InstallRefused,
    /// An artifact stayed in place after `parinn uninstall`, on the
    /// principal's say or because it could not be removed (ADM-02, I6).
    UninstallLeft,
    /// A purge of a range was refused: the range holds an event a purge
    /// keeps, none that holds content, or lies in a run with a pending
    /// ingest marker (ADM-07, I6).
    PurgeRefused,
    /// A purge erased what it was asked to, but a step after its
    /// transaction could not finish: the residue stays journalled for the
    /// next attempt, each one counted (ADM-07, SEC-14, SEC-31, I6).
    PurgeUnfinished,
    /// A purge a principal asked for failed before its transaction
    /// committed: it erased nothing (ADM-07, I6).
    PurgeFailed,
    /// A purge could not read an event to look for a copy of what it
    /// purged, or for a prompt id (SEC-31, I6).
    PurgeEventUnread,
    /// A purge could not read a transcript to recompute its source's
    /// consumed-prefix hash, which then confirms nothing (SEC-31, I6).
    TranscriptPrefixUnconfirmed,
    /// A transcript beside the one an ingest read could not be read to
    /// learn its `uuid`s, so a repeated line may have been recorded as its
    /// own event; the ingest went on without it (REC-04, I6).
    IngestSourceUnread,
    /// A purge under a retention policy erased a range, prompt
    /// commitments or payload files (REC-15, SEC-22).
    RetentionPurged,
    /// Applying the retention policies failed: the store or the random
    /// source did; the next ingest tries again (SEC-22, I6).
    RetentionFailed,
    /// The deferred merge of closed segments failed: the store did; the
    /// next merge tries again (REC-25, I6).
    SegmentMergeFailed,
    /// `parinn verify` ran out of time deriving the search index again:
    /// the index was left unchecked, neither passed nor failed (ADM-09,
    /// ENG-03, I6).
    VerifyTimedOut,
    /// `parinn landmark list` passed its deadline before it had read the
    /// record, and listed no span (LMK-01, I6).
    LandmarkListTimedOut,
    /// `parinn landmark list` found no record or could not read it, and
    /// listed no span (LMK-01, I6).
    LandmarkListFailed,
    /// A command refused a stored chain digest whose hash it does not
    /// know or that the store does not record (REC-31, I6).
    DigestRefused,
    /// A command refused a store of another schema version, or of a
    /// header field set or encoding this parinn does not write (ADM-05,
    /// I6).
    StoreFormatRefused,
    SegmentRefused,
    /// `parinn result-receipt check` refused a result receipt, once per
    /// reason (ENG-44, I6).
    ResultReceiptRefused,
    /// `parinn result-receipt check` found a check, or the review
    /// outcome, the receipt does not answer: a gap for the forge's CI to
    /// run (ENG-44, I6).
    ResultReceiptGap,
    /// `parinn result-receipt make` was given an earlier result receipt
    /// it reuses nothing from: one that does not read, that another key
    /// signed or that does not verify (ENG-42, I6).
    ResultReceiptNotReused,
    /// `parinn result-receipt make` signed a check's result as `claim`
    /// because the record does not prove the tree it ran on clean: its
    /// result is `unbound`, for its check to be run again (REC-27,
    /// ENG-42, I6).
    ResultReceiptUnbound,
    /// A worktree match before or after a planned check's tool call was
    /// recorded `unknown`: its state could not be decided, or the call
    /// runs in the background (REC-27, I6).
    WorktreeMatchUnknown,
    /// A start observation or worktree match keeps no worktree digest
    /// because its worktree or the device key could not be read, or not
    /// within the hook budget (REC-28, I6).
    WorktreeDigestNotKept,
    /// A start observation, end observation or worktree match is held
    /// with no hook order, as the store could not take one (REC-28, I6).
    HookOrderNotTaken,
    /// `parinn result-receipt make` left out a check's result the record
    /// binds to another commit's tree: it is no result of this commit
    /// (ENG-42, I6).
    ResultReceiptOtherTree,
    /// `parinn result-receipt make` could not read part of the record it
    /// compares: its store, or an event or line whose fields do not read,
    /// which it leaves out so it can only leave a result unbound or a gap
    /// (ENG-42, REC-29, I6).
    ResultReceiptRecordUnread,
    /// `parinn landmark list` or an MCP server left out a recorded run
    /// end that does not read, so it closes no span (LMK-01, I6).
    RunEndUnread,
}

impl Counter {
    /// Its name.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "a flat table of counter names")]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HookRejected => "hook_rejected",
            Self::HookPanicked => "hook_panicked",
            Self::McpPanicked => "mcp_panicked",
            Self::SettingsLayerInvalid => "settings_layer_invalid",
            Self::RepositoryConfigurationKeyIgnored => "repository_configuration_key_ignored",
            Self::TrustPolicyKeyIgnored => "trust_policy_key_ignored",
            Self::ConfigurationKeyIgnored => "configuration_key_ignored",
            Self::ManagedPolicyInvalid => "managed_policy_invalid",
            Self::PrincipalActRefused => "principal_act_refused",
            Self::RoomActRefused => "room_act_refused",
            Self::JoinRefused => "join_refused",
            Self::Redacted => "redactions",
            Self::RedactionPatternRefused => "redaction_pattern_refused",
            Self::RedactionScanLimited => "redaction_scan_limited",
            Self::HookInputTooLarge => "hook_input_too_large",
            Self::HookInputTooDeep => "hook_input_too_deep",
            Self::PathOutsideAllowedRoots => "path_outside_allowed_roots",
            Self::LogLineDropped => "log_line_dropped",
            Self::AuditEntryUnfinished => "audit_entry_unfinished",
            Self::IngestRefusedSettingsInvalid => "ingest_refused_settings_invalid",
            Self::EventsUnparsed => "events_unparsed",
            Self::FormatDrift => "format_drift",
            Self::NodeIdentityChanged => "node_identity_changed",
            Self::DeviceKeyMissing => "device_key_missing",
            Self::KeyStoreUnavailable => "key_store_unavailable",
            Self::AlgorithmRefused => "algorithm_refused",
            Self::NodeStartFailed => "node_start_failed",
            Self::KeyEventVoid => "key_event_void",
            Self::NewTranscriptGeneration => "new_transcript_generation",
            Self::RepeatConflicts => "repeat_conflicts",
            Self::RepeatOwnerChosen => "repeat_owner_chosen",
            Self::RepeatHeld => "repeat_held",
            Self::RepeatReleased => "repeat_released",
            Self::RepeatOfPurgedRefused => "repeat_of_purged_refused",
            Self::RecallResultOfPurgedRefused => "recall_result_of_purged_refused",
            Self::RepeatOfPurgedUnchecked => "repeat_of_purged_unchecked",
            Self::PossibleCopyOfPurgedKept => "possible_copy_of_purged_kept",
            Self::TranscriptGenerationWaits => "transcript_generation_waits",
            Self::TranscriptSourceLost => "transcript_source_lost",
            Self::HookInputRejected => "hook_input_rejected",
            Self::HookBudgetExceeded => "hook_budget_exceeded",
            Self::HookFailed => "hook_failed",
            Self::RestoreFailed => "restore_failed",
            Self::RestorePinRefused => "restore_pin_refused",
            Self::RestorePinOmitted => "restore_pin_omitted",
            Self::RestoreRunAmbiguous => "restore_run_ambiguous",
            Self::RestoreOverLimit => "restore_over_limit",
            Self::HookUnfinished => "hook_unfinished",
            Self::SessionBindingNotTaken => "session_binding_not_taken",
            Self::PromptCommitmentDropped => "prompt_commitment_dropped",
            Self::PromptMatchConflicts => "prompt_match_conflicts",
            Self::HarnessSessionNotAttended => "harness_session_not_attended",
            Self::IngestRemainderLeft => "ingest_remainder_left",
            Self::WitnessedRepeatRecorded => "witnessed_repeat_recorded",
            Self::ToolCallWithoutToolUseId => "tool_call_without_tool_use_id",
            Self::ToolCallRunNotFound => "tool_call_run_not_found",
            Self::ToolCallRunAmbiguous => "tool_call_run_ambiguous",
            Self::LiveIngestFailed => "live_ingest_failed",
            Self::IngestFailed => "ingest_failed",
            Self::StartMarkerUnwritten => "start_marker_unwritten",
            Self::CaptureUnread => "capture_unread",
            Self::QueryCancelled => "query_cancelled",
            Self::SearchIndexWriterUnindexed => "search_index_writer_unindexed",
            Self::SearchIndexSeqBeyondLimit => "search_index_seq_beyond_limit",
            Self::ForkConflict => "fork_conflict",
            Self::SearchIndexGapLookupFailed => "search_index_gap_lookup_failed",
            Self::RepositoryIdentityChanged => "repository_identity_changed",
            Self::RepositoryIdentityRebound => "repository_identity_rebound",
            Self::RepositoryReadFailed => "repository_read_failed",
            Self::RepositoryBindFailed => "repository_bind_failed",
            Self::RepositoryReadTimedOut => "repository_read_timed_out",
            Self::RecallTruncated => "recall_truncated",
            Self::RecallNotRecorded => "recall_not_recorded",
            Self::RecallRefused => "recall_refused",
            Self::RecallHitLeftOut => "recall_hit_left_out",
            Self::RecallJoinLeftOut => "recall_join_left_out",
            Self::PinCandidateRefused => "pin_candidate_refused",
            Self::PinsUnread => "pins_unread",
            Self::InstallRefused => "install_refused",
            Self::UninstallLeft => "uninstall_left",
            Self::PurgeRefused => "purge_refused",
            Self::PurgeUnfinished => "purge_unfinished",
            Self::PurgeFailed => "purge_failed",
            Self::PurgeEventUnread => "purge_event_unread",
            Self::TranscriptPrefixUnconfirmed => "transcript_prefix_unconfirmed",
            Self::IngestSourceUnread => "ingest_source_unread",
            Self::RetentionPurged => "retention_purged",
            Self::RetentionFailed => "retention_failed",
            Self::SegmentMergeFailed => "segment_merge_failed",
            Self::VerifyTimedOut => "verify_timed_out",
            Self::LandmarkListTimedOut => "landmark_list_timed_out",
            Self::LandmarkListFailed => "landmark_list_failed",
            Self::DigestRefused => "digest_refused",
            Self::StoreFormatRefused => "store_format_refused",
            Self::SegmentRefused => "segment_refused",
            Self::BackupFailed => "backup_failed",
            Self::BackupRestoreFailed => "backup_restore_failed",
            Self::ResultReceiptRefused => "result_receipt_refused",
            Self::ResultReceiptGap => "result_receipt_gap",
            Self::ResultReceiptNotReused => "result_receipt_not_reused",
            Self::ResultReceiptUnbound => "result_receipt_unbound",
            Self::WorktreeMatchUnknown => "worktree_match_unknown",
            Self::WorktreeDigestNotKept => "worktree_digest_not_kept",
            Self::HookOrderNotTaken => "hook_order_not_taken",
            Self::ResultReceiptOtherTree => "result_receipt_other_tree",
            Self::ResultReceiptRecordUnread => "result_receipt_record_unread",
            Self::RunEndUnread => "run_end_unread",
        }
    }
}

/// What one entry reports. Every field is text ParleyInn ships, a
/// settings key's name or a backup's path, so no record content or
/// secret can reach the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occurrence<'a> {
    Degraded {
        kind: Kind,
        counter: Counter,
        operation: &'static str,
        detail: &'static str,
    },
    /// An operation degraded over one settings key: its detail is
    /// `detail` followed by `key`, a settings key's name, a provenance
    /// class or a format drift's description, shown only when it holds
    /// nothing but the characters those can.
    Keyed {
        kind: Kind,
        counter: Counter,
        operation: &'static str,
        detail: &'static str,
        key: &'a str,
    },
    /// Many like cases of one operation degraded in the same second, such
    /// as the pins one restore block omits: its detail is `count` followed
    /// by `detail`, and the entry's one time is the time of every case.
    /// Cases of different seconds take an entry each second, so that no
    /// case's time is lost (OPS-01, I6).
    Counted {
        kind: Kind,
        counter: Counter,
        operation: &'static str,
        count: NonZeroUsize,
        detail: &'static str,
    },
    /// The principal act recorded at `act` was taken, such as
    /// acknowledging the counters; it feeds no counter (OPS-07). Its
    /// texts are ones ParleyInn ships, shown only when they hold nothing
    /// but the characters those do, as they come from the outbox.
    PrincipalAct {
        act: Address,
        operation: &'a str,
        detail: &'a str,
    },
    /// A recall call whose scope extends past the calling run was served
    /// (RCL-05); it feeds no counter, as nothing degraded.
    RecallExtended {
        operation: &'static str,
        detail: &'static str,
    },
    /// A restore block was injected on a path that is off until turned
    /// on (INJ-04); it feeds no counter, as nothing degraded.
    Injected {
        operation: &'static str,
        detail: &'static str,
    },
    /// One residue a pending purge has not cleared (SEC-31, I6): `why`,
    /// `what` is left and, where it is known, `at` which range or address.
    PurgeResidue {
        operation: &'static str,
        why: &'static str,
        what: &'static str,
        at: Option<&'a str>,
    },
    /// A pending purge finished and left no residue (SEC-31); it feeds no
    /// counter, as nothing degraded.
    PurgeFinished { operation: &'static str },
    /// A backup of the home is about to be written to `destination`,
    /// recorded first so that none goes unrecorded, which a purge
    /// lists as a copy it did not erase (ADM-06, SEC-31); it feeds no
    /// counter, as nothing degraded. The path is the principal's own; the
    /// caller refuses one redaction changes or [`holds_path`] does not
    /// take.
    BackupStarted { destination: &'a str },
    /// A backup restore starts from the copy at `copy`, recorded before
    /// anything is reinstated, so that a purge lists the copy as a
    /// backup it did not erase, whichever node made it (ADM-06, SEC-31);
    /// it feeds no counter, as nothing degraded. The caller refuses a
    /// path as it does one of [`BackupStarted`](Self::BackupStarted).
    BackupRestoreStarted { copy: &'a str },
    /// A backup that failed was removed from `destination` again, so a
    /// purge no longer lists it; the entry is of the same operation as
    /// the start it undoes. Its failure has an entry of its own, which
    /// feeds the counter.
    BackupRemoved { destination: &'a str },
    /// A purge erased `what`, for `reason`, `by` the principal act or the
    /// retention policies `behind` it; a retention policy's purge feeds
    /// `counter` (ADM-07, SEC-22, SEC-31). The entry names no content.
    Purged {
        what: Erased<'a>,
        reason: &'static str,
        by: &'static str,
        /// The act's address, or the settings key of each policy.
        behind: &'a [&'a str],
        /// The address of the principal act behind it, when one is.
        act: Option<Address>,
        /// Which of the store's purges it is, for one with no act.
        number: Option<u64>,
        /// How the purge came to it, when it was not named itself.
        chosen: Option<Chosen<'a>>,
        counter: Option<Counter>,
    },
    /// The log continued after the unfinished `entries`, oldest first,
    /// which it keeps as they are (OPS-02). The detail gives each one's
    /// file, length and hash, never its bytes.
    UnfinishedEntries { entries: &'a [UnfinishedEntry] },
}

impl Occurrence<'_> {
    /// The principal act it notes; none for any other occurrence.
    fn act(&self) -> Option<Address> {
        match *self {
            Self::PrincipalAct { act, .. } => Some(act),
            Self::Purged { act, .. } => act,
            _ => None,
        }
    }

    /// What its entry's detail or act says that no other act's or purge's
    /// entry does; none for one that may recur alike.
    pub(crate) fn identity(&self) -> Option<String> {
        match *self {
            Self::Purged {
                act: None,
                number: Some(number),
                ..
            } => Some(purged::numbered(number)),
            _ => self.act().map(|act| act.to_string()),
        }
    }

    /// How many like cases it stands for; none for an occurrence of one.
    fn cases(&self) -> Option<u64> {
        match *self {
            Self::Counted { count, .. } => Some(count.get() as u64),
            _ => None,
        }
    }
}

/// The kind of an entry noting a principal act.
pub const PRINCIPAL_ACT: &str = "principal_act";

/// The kind of an entry noting a recall whose scope extends past the
/// calling run.
pub const RECALL_EXTENDED: &str = "recall_extended";

/// The kind of an entry noting an injected restore block.
pub const INJECTION: &str = "injection";

/// The kind of an entry recording a backup, a backup restore, or that a
/// failed backup was removed.
pub const BACKUP: &str = "backup";

/// The operation of each backup entry, and what its detail says before
/// the path it names.
const BACKUP_STARTED: (&str, &str) = ("backup create", "backup started at ");
const BACKUP_REMOVED: (&str, &str) = ("backup create", "failed backup removed from ");
const BACKUP_RESTORE: (&str, &str) = ("backup restore", "backup restore started from ");

/// The kind of an entry noting a purge.
pub const PURGE: &str = "purge";

/// The kind of an entry noting that a pending purge finished.
pub const PURGE_FINISHED: &str = "purge_finished";
/// How an entry counts a residue of a pending purge.
const UNFINISHED: (Kind, Counter) = (Kind::Failed, Counter::PurgeUnfinished);
const NO_RESIDUE: &str = "a pending purge finished: no residue remains";

/// Whether a backup entry holds `path` as it is: a line of at most 4096
/// bytes. An entry shows a fixed phrase in place of any other, which
/// names no backup a person could find.
#[must_use]
pub fn holds_path(path: &str) -> bool {
    !path.is_empty() && path.len() <= 4096 && !path.chars().any(char::is_control)
}

/// A backup entry's kind, no counter, its `operation` and its detail,
/// which says `said` of `path`.
fn backup_fields(
    (operation, said): (&'static str, &str),
    path: &str,
) -> (&'static str, Option<&'static str>, &'static str, String) {
    let shown = if holds_path(path) {
        path
    } else {
        "a path an entry does not hold"
    };

    (BACKUP, None, operation, format!("{said}{shown}"))
}

/// The kind, counter, operation and detail of an entry that notes a
/// degraded operation.
fn degraded(
    (kind, counter): (Kind, Counter),
    operation: &'static str,
    detail: String,
) -> (&'static str, Option<&'static str>, &'static str, String) {
    (kind.as_str(), Some(counter.as_str()), operation, detail)
}

/// The kind, no counter, the operation and the detail of an entry that
/// notes a principal act.
fn act_fields<'a>(
    operation: &'a str,
    detail: &str,
) -> (&'static str, Option<&'static str>, &'a str, String) {
    (
        PRINCIPAL_ACT,
        None,
        fixed(operation),
        fixed(detail).to_owned(),
    )
}

/// One entry of the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub number: u64,
    pub time: u64,
    pub kind: String,
    pub counter: Option<String>,
    /// How many like cases it stands for, all of them at `time`; none on an
    /// entry of one case.
    pub cases: Option<u64>,
    /// The principal act it notes (OPS-07, ADM-07).
    pub act: Option<Address>,
    pub operation: String,
    pub detail: String,
    pub prev_hash: Digest,
    pub hash: Digest,
}

impl Entry {
    /// The entry numbered `number` reporting `occurrence` at `time`
    /// (seconds since the Unix epoch), chained to `prev_hash`.
    ///
    /// # Errors
    ///
    /// Fails when `number` or `time` lies past the integers the
    /// canonical encoding takes.
    pub fn next(
        occurrence: &Occurrence<'_>,
        number: u64,
        time: u64,
        prev_hash: Digest,
    ) -> Result<Self, AuditError> {
        let (kind, counter, operation, detail) = match *occurrence {
            Occurrence::Degraded {
                kind,
                counter,
                operation,
                detail,
            } => degraded((kind, counter), operation, detail.to_owned()),
            Occurrence::Keyed {
                kind,
                counter,
                operation,
                detail,
                key,
            } => {
                let detail = format!("{detail} {}", shown(key));
                degraded((kind, counter), operation, detail)
            }
            Occurrence::Counted {
                kind,
                counter,
                operation,
                count,
                detail,
            } => degraded((kind, counter), operation, format!("{count} {detail}")),
            Occurrence::PrincipalAct {
                operation, detail, ..
            } => act_fields(operation, detail),
            Occurrence::RecallExtended { operation, detail } => {
                (RECALL_EXTENDED, None, operation, detail.to_owned())
            }
            Occurrence::Injected { operation, detail } => {
                (INJECTION, None, operation, detail.to_owned())
            }
            Occurrence::PurgeResidue {
                operation,
                why,
                what,
                at,
            } => degraded(UNFINISHED, operation, residue(why, what, at)),
            Occurrence::PurgeFinished { operation } => {
                (PURGE_FINISHED, None, operation, NO_RESIDUE.to_owned())
            }
            Occurrence::BackupStarted { destination } => backup_fields(BACKUP_STARTED, destination),
            Occurrence::BackupRestoreStarted { copy } => backup_fields(BACKUP_RESTORE, copy),
            Occurrence::BackupRemoved { destination } => backup_fields(BACKUP_REMOVED, destination),
            Occurrence::Purged {
                what,
                reason,
                by,
                behind,
                number,
                chosen,
                counter,
                ..
            } => (
                PURGE,
                counter.map(Counter::as_str),
                "purge",
                format!(
                    "purge of {what} ({reason}) by {by} {}",
                    behind_it(behind, chosen, number)
                ),
            ),
            Occurrence::UnfinishedEntries { entries } => unfinished_fields(entries),
        };
        let mut entry = Self {
            number,
            time,
            kind: kind.to_owned(),
            counter: counter.map(str::to_owned),
            cases: occurrence.cases(),
            act: occurrence.act(),
            operation: operation.to_owned(),
            detail,
            prev_hash,
            hash: Digest::ZERO,
        };
        entry.hash = entry.digest()?;

        Ok(entry)
    }

    /// Whether it is the entry that notes unfinished entries (OPS-02).
    #[must_use]
    pub fn notes_unfinished(&self) -> bool {
        self.counter.as_deref() == Some(Counter::AuditEntryUnfinished.as_str())
    }

    /// Whether it notes the unfinished `entries`, all of them and as the
    /// log keeps them.
    #[must_use]
    pub fn notes(&self, entries: &[UnfinishedEntry]) -> bool {
        let note = Occurrence::UnfinishedEntries { entries };

        Self::next(&note, self.number, self.time, self.prev_hash).is_ok_and(|e| e == *self)
    }

    /// The path of the backup this entry records a start at: the
    /// destination of one that is written, or the copy a backup restore
    /// started from; none for any other entry.
    #[must_use]
    pub fn started_backup(&self) -> Option<&str> {
        self.backup(BACKUP_STARTED)
            .or_else(|| self.backup(BACKUP_RESTORE))
    }

    /// The destination this entry records a failed backup as removed
    /// from; none for any other entry.
    #[must_use]
    pub fn removed_backup(&self) -> Option<&str> {
        self.backup(BACKUP_REMOVED)
    }

    /// The path a backup entry's detail names after `said`.
    fn backup(&self, (_, said): (&str, &str)) -> Option<&str> {
        (self.kind == BACKUP)
            .then(|| self.detail.strip_prefix(said))
            .flatten()
    }

    /// Its line: the canonical encoding of its fields, its hash among
    /// them, with no line break.
    ///
    /// # Errors
    ///
    /// Fails when it has no canonical encoding.
    pub fn line(&self) -> Result<String, AuditError> {
        let mut value = self.body();
        value.insert("hash".to_owned(), json!(self.hash.to_hex()));

        canonical::encode(&Value::Object(value)).map_err(AuditError::Encode)
    }

    /// The entry `line` holds, its hash checked.
    ///
    /// # Errors
    ///
    /// Fails, saying why, on a line that is not the canonical encoding
    /// of a whole entry, or whose hash does not match.
    pub fn parse(line: &str) -> Result<Self, &'static str> {
        let value: Value = serde_json::from_str(line).map_err(|_| "not JSON")?;
        let entry = Self::from_value(&value).ok_or("not an entry")?;
        if canonical::encode(&value).ok().as_deref() != Some(line) {
            return Err("not canonical JSON");
        }
        if entry.digest().ok() != Some(entry.hash) {
            return Err("hash does not match");
        }

        Ok(entry)
    }

    /// The entry `value` spells, every field present and typed, and no
    /// other.
    fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let fields = object.keys().all(|k| FIELDS.contains(&k.as_str()));
        let text = |k: &str| object.get(k)?.as_str().map(str::to_owned);
        let digest = |k: &str| Digest::from_hex(object.get(k)?.as_str()?).ok();
        let counter = match object.get("counter") {
            None => None,
            Some(c) => Some(c.as_str()?.to_owned()),
        };
        let act = match object.get("act") {
            None => None,
            Some(a) => Some(act_of(a.as_str()?)?),
        };
        let cases = match object.get("cases") {
            None => None,
            Some(n) => Some(n.as_u64().filter(|n| *n > 0)?),
        };
        let number = object.get("entry")?.as_u64().filter(|n| *n > 0)?;
        let kind = text("kind")?;
        let names_an_act = act.is_none() || [PRINCIPAL_ACT, PURGE].contains(&kind.as_str());
        let counts = cases.is_none() || counter.is_some();

        (fields && names_an_act && counts).then_some(Self {
            number,
            time: object.get("time")?.as_u64()?,
            kind,
            counter,
            cases,
            act,
            operation: text("operation")?,
            detail: text("detail")?,
            prev_hash: digest("prev_hash")?,
            hash: digest("hash")?,
        })
    }

    /// Every field but the hash.
    fn body(&self) -> Map<String, Value> {
        let mut body = Map::new();
        body.insert("entry".to_owned(), json!(self.number));
        body.insert("time".to_owned(), json!(self.time));
        body.insert("kind".to_owned(), json!(self.kind));
        if let Some(counter) = &self.counter {
            body.insert("counter".to_owned(), json!(counter));
        }
        if let Some(cases) = &self.cases {
            body.insert("cases".to_owned(), json!(cases));
        }
        if let Some(act) = &self.act {
            body.insert("act".to_owned(), json!(act.to_string()));
        }
        body.insert("operation".to_owned(), json!(self.operation));
        body.insert("detail".to_owned(), json!(self.detail));
        body.insert("prev_hash".to_owned(), json!(self.prev_hash.to_hex()));

        body
    }

    /// SHA-256 over the canonical encoding of every field but the hash.
    fn digest(&self) -> Result<Digest, AuditError> {
        let encoded = canonical::encode(&Value::Object(self.body())).map_err(AuditError::Encode)?;

        Ok(Digest::of(&[encoded.as_bytes()]))
    }
}

#[cfg(test)]
mod tests;
