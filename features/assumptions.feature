Feature: Assumptions register (ASM)

  The scenarios for SRS §2.3, one per assumption, tagged with its id. The
  assumptions carry neither priority nor traces, so a scenario here
  carries its id alone. Each is a contract test (ENG-17) that replays
  hook inputs and transcripts recorded from Claude Code by the M0 spike
  named in the assumption's "Verified in" field. As ENG-17 says, it is
  re-run on each supported Claude Code release that records its flow, and
  at least one must record it. A scenario still tagged @pending is
  declared but not yet written: its steps are bound when the spike's
  recorded fixtures land.

  @ASM-01
  Scenario Outline: hook inputs carry the documented fields (S1)
    Given the hook inputs recorded from Claude Code "supported" in the "<flow>" flow
    When the "<Event>" hook inputs are read
    Then each carries "session_id", "transcript_path", "cwd" and "hook_event_name"
    And the last carries <extra>
    And the last one's "session_id" is <identity> the "startup" flow's

    Examples:
      | flow     | Event            | extra                                                  | identity     |
      | startup  | SessionStart     | "source" set to "startup"                              | the same as  |
      | resume   | SessionStart     | "source" set to "resume"                               | the same as  |
      | continue | SessionStart     | "source" set to "resume"                               | the same as  |
      | fork     | SessionStart     | "source" set to "fork"                                 | other than   |
      | clear    | SessionStart     | "source" set to "clear"                                | other than   |
      | compact  | SessionStart     | "source" set to "compact"                              | the same as  |
      | compact  | PreCompact       | "trigger" set to "manual" and "custom_instructions"    | the same as  |
      | compact  | PostCompact      | "trigger" set to "manual" and "compact_summary"        | the same as  |
      | resume   | UserPromptSubmit | "prompt"                                               | the same as  |

  @ASM-02
  Scenario Outline: additionalContext reaches the model from SessionStart, UserPromptSubmit and PostToolUse, and compaction hooks' output is echoed (S1)
    Given the transcripts recorded from Claude Code "supported" with every hook answering "additionalContext"
    When each line of the recordings is read
    Then the "<Event>" hook's additional context <context> as a hook context attachment
    And the "<Event>" hook's output <echo> in a compact command's output
    And on exit status 1 the "<Event>" hook's stderr shows <stderr>
    And on exit status 0 every hook's stderr shows only in its own hook attachment
    And a harness resume drops a "SessionStart" additional context equal to one since the last compaction, and records it again after one

    Examples:
      | Event            | context     | echo        | stderr                            |
      | SessionStart     | shows       | never shows | only in its own hook attachment   |
      | UserPromptSubmit | shows       | never shows | only in its own hook attachment   |
      | PostToolUse      | shows       | never shows | only in its own hook attachment   |
      | PreCompact       | never shows | shows       | in a compact command's output     |
      | PostCompact      | never shows | shows       | in a compact command's output     |

  @ASM-03
  Scenario: transcripts are one JSONL file per harness session with subagents nested (S3)
    Given a recorded "~/.claude/projects" tree for Claude Code "supported"
    When the recorded tree is walked
    Then each harness session yields one JSONL transcript under "~/.claude/projects/<transcript-dir>/"
    And each subagent transcript lies under "<session_id>/subagents/"
    And each subagent transcript has a ".meta.json" beside it naming its agent type

  @ASM-04
  Scenario Outline: a rewind or a partial compaction appends to the transcript and never rewrites it (S3)
    Given a recorded transcript before and after a "<flow>" flow for Claude Code "supported"
    When the two recordings are compared
    Then the earlier recording is a byte prefix of the later one
    And <shape>

    Examples:
      | flow               | shape                                                                       |
      | rewind             | the first line appended continues from a line before the earlier one's last |
      | partial compaction | a "compact_boundary" line is appended                                       |

  @ASM-05
  Scenario: the harness deletes transcripts after cleanupPeriodDays, but not on a schedule ParleyInn controls (S3)
    Given a recorded "~/.claude/projects" listing before and after harness starts with "cleanupPeriodDays" of 30 for Claude Code "supported"
    When the two trees are compared
    Then a transcript older than 30 days was deleted
    And a transcript older than 30 days was kept
    And no transcript younger than 30 days was deleted

  @ASM-06
  Scenario Outline: compaction hooks carry the main agent's identity whichever agent compacts, and name the compacting agent nowhere until they return (S1, S13)
    Given a recorded hook input for Claude Code "supported"
    And the hook input was captured during <case> compaction
    When the hook "<Event>" runs with the recorded hook input
    Then its "session_id" and "transcript_path" are the main agent's harness session's
    And it carries <extra>
    And it carries no subagent-specific field
    And the additional context of the "SessionStart" hook that follows it lands in the compacting agent's transcript, where the model reads it, and in no other
    And <timing>

    Examples:
      | case                                               | Event        | extra                     | timing                                                                                 |
      | a foreground subagent's                            | PreCompact   | "trigger" set to "auto"   | the compaction's boundary lies in the compacting agent's transcript                    |
      | a foreground subagent's                            | SessionStart | "source" set to "compact" | the compaction's boundary lies in the compacting agent's transcript                    |
      | a foreground subagent's                            | PostCompact  | "trigger" set to "auto"   | the compaction's boundary lies in the compacting agent's transcript                    |
      | a background subagent's                            | PreCompact   | "trigger" set to "auto"   | no transcript of the harness session held the compaction's boundary when its hooks ran |
      | a background subagent's                            | SessionStart | "source" set to "compact" | no transcript of the harness session held the compaction's boundary when its hooks ran |
      | a background subagent's                            | PostCompact  | "trigger" set to "auto"   | no transcript of the harness session held the compaction's boundary when its hooks ran |
      | the main agent's, while a background subagent ran, | PreCompact   | "trigger" set to "auto"   | no transcript of the harness session held the compaction's boundary when its hooks ran |
      | the main agent's, while a background subagent ran, | SessionStart | "source" set to "compact" | no transcript of the harness session held the compaction's boundary when its hooks ran |
      | the main agent's, while a background subagent ran, | PostCompact  | "trigger" set to "auto"   | no transcript of the harness session held the compaction's boundary when its hooks ran |

  @ASM-07
  Scenario Outline: a plugin bundling hooks and an MCP server loads on each target (S4)
    Given the stub ParleyInn plugin recorded for Claude Code "supported", bundling ParleyInn's hooks and a stub MCP server
    When it is installed on "<target>"
    Then the recorded harness session shows every hook the stub plugin registers firing
    And the recorded harness session lists the stub plugin's MCP tools

    Examples:
      | target           |
      | workstation      |
      | runner image     |
      | Agent SDK worker |

  @ASM-08 @pending
  Scenario: self-hosted runners seed ~/.claude into each harness session under one OS user (S4)
    Given a recorded self-hosted runner harness session for Claude Code "supported"
    When the harness session's HOME directory and the OS user of its process are inspected
    Then the harness session's "~/.claude/" was seeded from the runner host's "~/.claude/"
    And every harness session on the runner ran as the same one OS user

  @ASM-09
  Scenario Outline: a PreCompact hook handler exiting 2 blocks compaction, manual and automatic, up to the full context window (S6)
    Given a recorded hook input for Claude Code "supported"
    And a PreCompact hook whose handler exits 2, recorded in the "<recording>" recording
    When compaction is triggered <how>
    Then every "PreCompact" hook input of the recording carries "trigger" set to "<trigger>"
    And no transcript of the recording holds a "compact_boundary" line
    And no "PostCompact" hook fired, nor a "SessionStart" hook with "source" set to "compact"
    And the words the PreCompact handler wrote to stderr <reach>
    And <outcome>
    And OQ-01 in SRS §13 records what ASM-09's recordings showed

    Examples:
      | recording   | how                                          | trigger | reach                                                                             | outcome                                                                                                |
      | manual      | manually, by "/compact"                      | manual  | reached the model in the command's output, and the next model reply repeated them | the model replied to the next prompt without a compaction                                              |
      | full window | automatically, on to the full context window | auto    | reached no transcript                                                             | each prompt at the full context window was refused with "Prompt is too long", and no "Stop" hook fired |

  @ASM-10
  Scenario Outline: each hook's harness timeout is its own, and SessionEnd's defaults to about 1.5 s (S1)
    Given the hook timeouts measured on Claude Code "supported"
    When the "<Event>" handler sleeps past its harness timeout in <mode> mode with <timeout>
    Then the harness terminated the handler after about <limit> s
    And no "SessionEnd" handler started in a print-mode harness session whose "Stop" handler reached its harness timeout

    Examples:
      | Event            | mode        | timeout         | limit |
      | SessionStart     | print       | a 4 s timeout   | 4     |
      | UserPromptSubmit | print       | a 4 s timeout   | 4     |
      | PostToolUse      | print       | a 4 s timeout   | 4     |
      | Stop             | print       | a 4 s timeout   | 4     |
      | SessionEnd       | print       | a 4 s timeout   | 4     |
      | SessionEnd       | print       | a 10 s timeout  | 10    |
      | SessionEnd       | print       | no timeout      | 1.5   |
      | SessionEnd       | interactive | a 10 s timeout  | 10    |
      | SessionEnd       | interactive | no timeout      | 1.5   |

  @ASM-11
  Scenario: context the harness adds is written as attachment lines (S3)
    Given a recorded transcript for Claude Code "supported" from a worktree with a CLAUDE.md file, an MCP server and a skill
    When each line of the recording is read
    Then the CLAUDE.md file, the MCP server instructions and the skill listing appear as "attachment" lines
    And each of those lines carries "attachment.type" and "renderedRole"

  @ASM-12
  Scenario: one API message spans several lines, one content block each (S3)
    Given a recorded transcript for Claude Code "supported" with an assistant reply carrying two tool calls
    When each line of the recording is read
    Then each assistant line carries exactly one content block
    And the reply's lines share one "message.id" and repeat its "usage"

  @ASM-13
  Scenario: a tool-result line repeats the output and names its call (S3)
    Given a recorded transcript for Claude Code "supported" with a Bash tool call and its tool result
    When each line of the recording is read
    Then the tool-result line carries the output in "message.content" and again in "toolUseResult"
    And its "sourceToolAssistantUUID" names the line carrying the Bash tool call

  @ASM-14
  Scenario Outline: some transcript line types carry no uuid or no timestamp (S3)
    Given a recorded transcript for Claude Code "supported"
    When each line of the recording is read
    Then every line of type "<type>" carries <missing>

    Examples:
      | type                  | missing                        |
      | last-prompt           | neither "uuid" nor "timestamp" |
      | queue-operation       | no "uuid"                      |
      | ai-title              | neither "uuid" nor "timestamp" |
      | atis-latch            | neither "uuid" nor "timestamp" |
      | cost-state            | neither "uuid" nor "timestamp" |
      | mode                  | neither "uuid" nor "timestamp" |
      | permission-mode       | neither "uuid" nor "timestamp" |
      | file-history-snapshot | neither "uuid" nor "timestamp" |

  @ASM-15
  Scenario: thinking blocks keep their signature but not their text (S3)
    Given a recorded transcript for Claude Code "supported" with extended thinking enabled
    When each line of the recording is read
    Then every thinking block carries a signature and empty thinking text

  @ASM-16
  Scenario: how working directories map to transcript directories is recorded (S3)
    Given a recorded "~/.claude/projects" tree for Claude Code "supported" after one harness session in each of "/w/my_app", "/w/my.app" and "/w/my-app"
    When the recorded tree is walked
    Then the three harness sessions share the transcript directory "-w-my-app"

  @ASM-17 @pending
  Scenario: transcript lines are appended within 1 s of their event while an agent runs (S9)
    Given a recorded harness session from Claude Code "supported" with the time of each hook event
    When the recorded transcript is replayed with the write time of each line
    Then each transcript line was appended within 1 s of its event

  @ASM-18 @pending
  Scenario: the harness prompt stays answerable during PermissionRequest and accepts no decision (S9)
    Given a recorded hook input for Claude Code "supported"
    When the hook "PermissionRequest" runs with a handler that waits and then returns no decision
    Then the recorded harness kept its own permission prompt answerable while the handler waited
    And the recorded harness accepted the handler's exit without a decision and left the choice to its prompt

  @ASM-19 @pending
  Scenario Outline: each agent harness exposes inputs for steer, interrupt and stop (S10)
    Given the recorded input interface of "<harness>"
    When its inputs are listed
    Then it exposes an input for steer, one for interrupt and one for stop

    Examples:
      | harness          |
      | Agent SDK        |
      | ACP              |
      | Codex app-server |

  @ASM-20 @pending
  Scenario: a clone's root commit, HEAD, refs and trees are obtainable inside the core, with no socket and no program start (S11)
    Given a recorded git clone
    When ParleyInn reads the clone with process creation and the network forbidden
    Then it resolves the root commit, HEAD, every ref and the tree of every ref
    And no process was started and no connection was opened

  @ASM-21 @pending
  Scenario: the harness session's MCP server keeps its main run's and its subagents' run-seat keys outside the model's context (S4)
    Given a recorded plugin launch of Claude Code "supported" with its MCP server
    When the harness session's main run starts a subagent
    Then one MCP server serves both runs and keeps the run-seat keys of the main run and the subagent's run
    And each key reached it through a channel the harness keeps out of the model's context
    And no transcript line, hook input or tool result of either run carries a private key

  @ASM-22
  Scenario Outline: the harness puts its attended mark only in its hook handlers' environment, and only in its own terminal interface (S4)
    Given the stub ParleyInn plugin's recording "<recording>" for Claude Code "supported"
    When the environment its hook handlers and its MCP server saw is read
    Then every hook handler saw "CLAUDE_CODE_SESSION_ATTENDED" set to "<attended>" and "CLAUDE_CODE_ENTRYPOINT" set to "<entrypoint>"
    And the MCP server saw "CLAUDE_CODE_SESSION_ATTENDED" <server>

    Examples:
      | recording        | attended | entrypoint | server       |
      | interactive      | 1        | cli        | unset        |
      | workstation      | 0        | sdk-cli    | unset        |
      | Agent SDK worker | 0        | sdk-ts     | unset        |
      | forged-env       | 0        | sdk-cli    | set to "1"   |

  @ASM-23
  Scenario: a harness session's start and end hooks bracket its tool calls, but a call run in the background (S1, S13)
    Given the recorded hook flows of Claude Code "supported"
    When the hook inputs of each harness session are read in the order they fired
    Then no "PreToolUse" of a harness session comes before its "SessionStart", and none after its "SessionEnd"
    And a "SessionEnd" with "reason" "clear" ends one harness session before the next one's "SessionStart"
    And a resumed harness session records "SessionStart" again before its first "PreToolUse", and each later end of it records "SessionEnd" again
    And a recorded call run in the background either ends before its harness session's "SessionEnd" or is named as outliving it
    And no line the model reads after a "SessionEnd" hook that wrote nothing and exited 0 carries anything of that hook

  @ASM-24
  Scenario: an "Agent" tool result names its subagent, and a foreground subagent lies between that call and its result (S1, S3)
    Given the recorded harness session "subagent" of Claude Code "supported" with its transcripts
    When its hook inputs and transcript lines are read
    Then the parent's "Agent" tool result names "toolUseResult.agentId", which each line of the subagent's transcript carries
    And every hook input of the subagent's tool calls carries its "agent_id", and no hook input of the main run's does
    And each of the subagent's tool calls fires after the parent's "PreToolUse" of "Agent", and each one not run in the background is answered before the parent's "PostToolUse" of "Agent"
    And a recorded background "Agent" call's tool result says "isAsync" and "status" "async_launched"
    And a recorded foreground "Agent" call's tool result says "status" "completed" and no "isAsync", or is an error that says neither
    And a continued subagent writes no line after its parent's tool result unless another tool result names its agent id again
    And in the recorded harness session "subagent-continue" of Claude Code 2.1.337, the "SendMessage" tool result names the subagent by one of "resumedAgentId" and "revivedAgentId" (it names it by both), not "toolUseResult.agentId", the subagent writes lines after its parent's "Agent" tool result, and its end is a background-end line whose task id is its agent id and whose tool-use id is the "SendMessage" call's
    And the message that "SendMessage" call sends reaches the subagent's transcript as a "user" line with "origin.kind" "coordinator"

  @ASM-25
  Scenario: only the harness writes a background-end line, its opening fields before any text the model wrote (S13)
    Given the recorded transcripts "-w-bg" of Claude Code "supported"
    When their lines are read
    Then each background-end line carries "promptSource" "system" and "origin.kind" "task-notification", and its content opens with "<task-id>" and "<tool-use-id>" before the model-written summary
    And no typed or SDK prompt line carries an "origin" field
    And a "queue-operation" "enqueue" line carries a typed prompt in the same shape as a background-end line's content, so it cannot tell them apart
    And the recordings hold a background-end line only for a background "Agent" call, none yet for a background "Bash" call
