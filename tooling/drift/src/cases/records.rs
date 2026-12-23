//! The drifts of the records themselves: dependencies, decisions, the
//! repository's own files, agents, personas, the domain model and the
//! finding ledger.

use super::*;

/// The drifts ENG-18 exists to catch: the manifests and the dependency
/// ADRs disagreeing.
pub(super) fn dependency_cases() -> Vec<Case> {
    vec![
        case(
            "a direct dependency no ADR justifies",
            "ENG-18",
            Injection::replace(TEST_STACK, "| `serde_json` |", "| `serde-json` |"),
            scenario("ENG-18"),
            "serde_json is named by 0 accepted ADRs",
        ),
        case(
            "the ADR justifying the test stack removed",
            "ENG-18",
            Injection::remove(TEST_STACK),
            scenario("ENG-18"),
            "cucumber is named by 0 accepted ADRs",
        ),
        case(
            "an ADR still justifying a module the manifests dropped",
            "ENG-18",
            Injection::replace(
                TEST_STACK,
                "| `serde_json`",
                "| `example.com/stale` | p | MIT | m |\n| `serde_json`",
            ),
            scenario("ENG-18"),
            "names example.com/stale, which is not a direct dependency",
        ),
        case(
            "a license off the allow-list",
            "ENG-18",
            Injection::replace(
                TEST_STACK,
                "MIT OR Apache-2.0 | Active; the de-facto Rust",
                "GPL-3.0 | Active; the de-facto Rust",
            ),
            scenario("ENG-18"),
            r#"serde is licensed "GPL-3.0", not on the allow-list"#,
        ),
        case(
            "more shipped dependencies than the target",
            "ENG-18",
            Injection::replace(
                "docs/srs/10-engineering-quality.md",
                "The target is ≤ 13 direct",
                "The target is ≤ 2 direct",
            ),
            scenario("ENG-18"),
            "direct dependencies linked into a shipped executable, want at most 2",
        ),
        case(
            "a fuzz dependency no ADR justifies",
            "ENG-18",
            Injection::replace(FUZZING, "| `libfuzzer-sys` |", "| `libfuzzer_sys` |"),
            scenario("ENG-18"),
            "libfuzzer-sys is named by 0 accepted ADRs",
        ),
        case(
            "a license beyond the allow-list with no exception for its crate",
            "ENG-18",
            Injection::replace(
                "deny.toml",
                r#"  { crate = "libfuzzer-sys", allow = ["NCSA"] },"#,
                "",
            ),
            scenario("ENG-18"),
            r#"libfuzzer-sys is licensed "(MIT OR Apache-2.0) AND NCSA", not on the allow-list"#,
        ),
    ]
}

/// The drifts ENG-26 exists to catch in the decision records.
pub(super) fn decision_cases() -> Vec<Case> {
    vec![
        case(
            "two ADRs sharing an id",
            "ENG-26",
            Injection::copy(TEST_STACK, "docs/adr/ADR-2612221800-copy.md"),
            scenario("ENG-26"),
            "id ADR-2612221800 already used by",
        ),
        case(
            "an ADR superseded without a successor",
            "ENG-26",
            Injection::replace(TEST_STACK, "status: accepted", "status: superseded"),
            scenario("ENG-26"),
            r#"is superseded by "", which is no other ADR"#,
        ),
        case(
            "a superseded ADR left in force beside its successor",
            "ENG-26",
            Injection::replace(OLD_TEST_STACK, "status: superseded", "status: accepted"),
            scenario("ENG-26"),
            r#"ADR-2610101913 names successor ADR-2610142221 but its status is "accepted", not superseded"#,
        ),
        // A citation of a decision that has no record.
        case(
            "the SRS citing an ADR with no file",
            "every_id_named_in_markdown_resolves",
            Injection::replace(
                "docs/srs/01-introduction.md",
                "## 1.1 Purpose\n",
                "## 1.1 Purpose\n\nSee ADR-99.\n",
            ),
            cargo_test("engineering", "ids", "every_id_named_in_markdown_resolves"),
            "ADR-99 does not resolve: no requirement or ADR has that id",
        ),
    ]
}

/// The drifts ENG-30 exists to catch: a license the tool keeps no text
/// for, a canonical text that no longer fits, and CI that no longer runs
/// the check.
pub(super) fn license_text_cases() -> Vec<Case> {
    [license_check_cases(), license_edit_cases()].concat()
}

/// The license cases that edit no source the checks are built from.
pub(super) fn license_check_cases() -> Vec<Case> {
    vec![
        case(
            "a license deny.toml grants with no canonical text",
            "ENG-30",
            Injection::replace(
                "deny.toml",
                r#"{ crate = "libfuzzer-sys", allow = ["NCSA"] },"#,
                r#"{ crate = "libfuzzer-sys", allow = ["NCSA", "WTFPL"] },"#,
            ),
            scenario("ENG-30"),
            "deny.toml grants WTFPL, which the license tool keeps no text for",
        ),
        case(
            "a license text the repository keeps for a linked crate",
            "ENG-30",
            Injection::create("vendor/serde_json/LICENSE-MIT", "MIT"),
            scenario("ENG-30"),
            "the repository keeps a license text at vendor/serde_json/LICENSE-MIT",
        ),
        case(
            "CI no longer runs the license check",
            "ENG-30",
            Injection::replace(
                "scripts/ci-gates.txt",
                "--bin license-check",
                "--bin protection-check",
            ),
            scenario("ENG-30"),
            "the CI workflow does not run license-check with --locked",
        ),
        case(
            "a target's committed license file out of step with the lockfile",
            "ENG-31",
            Injection::replace(
                "licenses/aarch64-unknown-linux-musl/THIRD_PARTY_LICENSES",
                "Third-party licenses of ParleyInn",
                "Third-party licenses of ParleyInn (stale)",
            ),
            scenario("ENG-31"),
            "licenses/aarch64-unknown-linux-musl/THIRD_PARTY_LICENSES differs from its regeneration",
        ),
        case(
            "a release target with no committed license file",
            "ENG-31",
            Injection::remove("licenses/aarch64-apple-darwin/THIRD_PARTY_LICENSES"),
            scenario("ENG-31"),
            "aarch64-apple-darwin has no committed file",
        ),
        case(
            "the release build no longer regenerating the license files",
            "ENG-31",
            Injection::replace(
                BUILD_WORKFLOW,
                "--bin license-check -- --out",
                "--bin license-check -- --write",
            ),
            scenario("ENG-31"),
            "the build workflow does not regenerate the license files",
        ),
        case(
            "the core no longer selecting a target's file",
            "ENG-31",
            Injection::replace(
                "crates/parinn/src/licenses.rs",
                r#"include_str!("../../../licenses/aarch64-apple-darwin/THIRD_PARTY_LICENSES")"#,
                r#"include_str!("../../../licenses/aarch64-unknown-linux-musl/THIRD_PARTY_LICENSES")"#,
            ),
            scenario("ENG-31"),
            "the core does not select licenses/aarch64-apple-darwin/THIRD_PARTY_LICENSES",
        ),
    ]
}

/// The license cases that edit source the checks are built from: the
/// core, and the canonical text compiled into the check.
pub(super) fn license_edit_cases() -> Vec<Case> {
    vec![
        case(
            "the core no longer answering parinn licenses",
            "licenses_is_a_command_that_prints_the_embedded_texts",
            Injection::replace(
                "crates/parinn/src/lib.rs",
                r#"Some("licenses") =>"#,
                r#"Some("licences") =>"#,
            ),
            cargo_lib_test(
                "parinn",
                "tests::licenses_is_a_command_that_prints_the_embedded_texts",
            ),
            "licenses_is_a_command_that_prints_the_embedded_texts",
        ),
        case(
            "a canonical text that no longer fits the license files",
            "ENG-30",
            Injection::replace(
                "tooling/engineering/src/license_texts/canon/MIT.txt",
                "Permission is hereby granted",
                "Permission is not granted",
            ),
            scenario("ENG-30"),
            "declares MIT, but no license file fits MIT",
        ),
    ]
}

/// The drifts the other repository-inspecting scenarios catch.
pub(super) fn repository_cases() -> Vec<Case> {
    vec![
        case(
            "release builds no longer static",
            "ENG-01",
            Injection::replace(
                ".github/workflows/build.yml",
                "    x86_64-unknown-linux-musl:linux-amd64",
                "    x86_64-unknown-linux-gnu:linux-amd64",
            ),
            scenario("ENG-01"),
            r#"the release build does not contain "x86_64-unknown-linux-musl""#,
        ),
        case(
            "release builds keeping the builder's paths",
            "ENG-01",
            Injection::replace(
                ".github/workflows/build.yml",
                "base=\"--remap-path-prefix=$PWD=. --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo\"",
                "base=\"\"",
            ),
            scenario("ENG-01"),
            r#"the release build does not contain "--remap-path-prefix""#,
        ),
        case(
            "the Rust toolchain no longer pinned to a release",
            "ENG-01",
            Injection::replace_line("rust-toolchain.toml", "channel = ", r#"channel = "stable""#),
            scenario("ENG-01"),
            r#"rust-toolchain.toml does not pin an exact release: "stable""#,
        ),
        case(
            "the disclosure policy dropped",
            "ENG-24",
            Injection::replace(
                "SECURITY.md",
                "We follow a 90-day coordinated disclosure policy.",
                "We follow a disclosure policy.",
            ),
            scenario("ENG-24"),
            r#"does not contain "90-day coordinated disclosure""#,
        ),
        case(
            "S6's finding dropped from OQ-01",
            "ASM-09",
            Injection::replace(
                "docs/srs/13-open-questions-and-risks.md",
                "every automatic one (ASM-09)",
                "every automatic one",
            ),
            scenario("ASM-09"),
            "OQ-01 does not record that exit status 2 blocks every compaction (ASM-09)",
        ),
        case(
            "the drift suite dropped from CI",
            "ENG-27",
            Injection::replace(
                ".github/workflows/ci.yml",
                "scripts/ci-gate.sh drift",
                "true",
            ),
            scenario("ENG-27"),
            r#"does not contain "cargo test --locked -p drift --test suite -- --ignored""#,
        ),
    ]
}

/// The drifts the changelog's entry files exist to catch: an entry back
/// in the file every pull request shares, and one a release cannot join.
pub(super) fn changelog_cases() -> Vec<Case> {
    const GATE: &str = "the_changelog_s_entries_each_sit_in_their_own_file";
    let check = || cargo_test("engineering", "checkout", GATE);
    vec![
        case(
            "a changelog entry under CHANGELOG.md's unreleased heading",
            GATE,
            Injection::replace(
                "CHANGELOG.md",
                "## Unreleased\n",
                "## Unreleased\n\n- An entry in the shared file.\n",
            ),
            check(),
            "`## Unreleased` holds an entry",
        ),
        case(
            "a changelog entry file with no bullet for a release to join",
            GATE,
            Injection::create(
                "docs/changelog/2601010000-drifted.md",
                "---\nsummary: Drifted.\n---\n# Drifted\n",
            ),
            check(),
            "docs/changelog/2601010000-drifted.md: holds no `- ` bullet",
        ),
    ]
}

/// The drifts the step gate catches: a step definition no running row
/// uses, the list of those drifting from the definitions, and the rows
/// of an outline that run ([`outline_cases`]).
pub(super) fn step_gate_cases() -> Vec<Case> {
    let mut cases = vec![
        case(
            "a step definition no row of a scenario that runs uses",
            "every_step_definition_has_a_running_row",
            Injection::replace(
                "tooling/scenario/tests/bdd/administration_verify.rs",
                "/// An all-zero digest, as text.",
                "#[given(regex = r\"^a step no row uses$\")]\nfn drifted(_w: &mut World) {}\n\n/// An all-zero digest, as text.",
            ),
            cargo_test(
                "scenario",
                "gate",
                "every_step_definition_has_a_running_row",
            ),
            "administration_verify.rs drifted: no row of a scenario that runs uses this step definition",
        ),
        case(
            "a step definition taken off the list of those no running row uses",
            "every_step_definition_has_a_running_row",
            Injection::replace_line(UNRUN_STEPS, "administration_verify.rs landmark_altered", ""),
            cargo_test(
                "scenario",
                "gate",
                "every_step_definition_has_a_running_row",
            ),
            "administration_verify.rs landmark_altered: no row of a scenario that runs uses this step definition",
        ),
        case(
            "the list naming a step definition that was deleted",
            "every_step_definition_has_a_running_row",
            Injection::replace_line(
                UNRUN_STEPS,
                "administration_verify.rs landmark_altered",
                "administration_verify.rs deleted_step",
            ),
            cargo_test(
                "scenario",
                "gate",
                "every_step_definition_has_a_running_row",
            ),
            "administration_verify.rs deleted_step: listed, but no step definition has that name",
        ),
        case(
            "the list naming a step definition a running row now uses",
            "every_step_definition_has_a_running_row",
            Injection::replace_line(
                UNRUN_STEPS,
                "administration_verify.rs landmark_altered",
                "administration_verify.rs landmark_altered\nrecord_store.rs sized_results",
            ),
            cargo_test(
                "scenario",
                "gate",
                "every_step_definition_has_a_running_row",
            ),
            "record_store.rs sized_results: listed, but a row that runs now uses it",
        ),
    ];
    cases.extend(outline_cases());

    cases
}

/// The step gate's cases on the rows of an outline that run: a block
/// held pending in a scenario that runs, and a block tagged to run in a
/// pending scenario.
fn outline_cases() -> Vec<Case> {
    vec![
        case(
            "an outline's row moved to an Examples block held pending, its step definition unlisted",
            "every_step_definition_has_a_running_row",
            Injection::replace(
                "features/assumptions.feature",
                "      | partial compaction | a \"compact_boundary\" line is appended                                       |",
                "\n    @pending\n    Examples:\n      | flow               | shape                                 |\n      | partial compaction | a \"compact_boundary\" line is appended |",
            ),
            cargo_test(
                "scenario",
                "gate",
                "every_step_definition_has_a_running_row",
            ),
            "assumptions.rs line_appended: no row of a scenario that runs uses this step definition",
        ),
        case(
            "a pending outline's Examples block no longer tagged to run, its step definitions unlisted",
            "every_step_definition_has_a_running_row",
            Injection::replace("features/engineering.feature", "    @runs", ""),
            cargo_test(
                "scenario",
                "gate",
                "every_step_definition_has_a_running_row",
            ),
            "engineering_boundary.rs confined: no row of a scenario that runs uses this step definition",
        ),
    ]
}

/// The drifts the gate tests and mdsmith catch between the SRS, the
/// scenarios and the generated sections.
pub(super) fn gate_cases() -> Vec<Case> {
    vec![
        case(
            "Markdown naming a requirement that does not exist",
            "every_id_named_in_markdown_resolves",
            Injection::create("docs/dangling.md", "Closes REC-99.\n"),
            cargo_test("engineering", "ids", "every_id_named_in_markdown_resolves"),
            "docs/dangling.md:1: REC-99 does not resolve",
        ),
        case(
            "a requirement left without its scenario",
            "specification_and_features_agree",
            Injection::replace(
                "features/engineering.feature",
                "@ENG-25 @P1 @pending",
                "@ENG-99 @P1 @pending",
            ),
            cargo_test("scenario", "gate", "specification_and_features_agree"),
            "ENG-25: no scenario under features/",
        ),
        case(
            "a scenario's priority off its requirement's",
            "specification_and_features_agree",
            Injection::replace(
                "features/engineering.feature",
                "@ENG-25 @P1 @pending",
                "@ENG-25 @P0 @pending",
            ),
            cargo_test("scenario", "gate", "specification_and_features_agree"),
            r#"ENG-25: scenario priority "P0", requirement says "P1""#,
        ),
        case(
            "a requirement demoted without Appendix B's count",
            "appendix_b_matches_the_traces",
            Injection::replace(
                "docs/srs/10-engineering-quality.md",
                "### ENG-25\n\n- Pri: P1\n",
                "### ENG-25\n\n- Pri: P2\n",
            ),
            cargo_test("srs", "gates", "appendix_b_matches_the_traces"),
            "Appendix B's requirement counts",
        ),
        case(
            "an ADR edited without regenerating DEPENDENCIES.md",
            "mdsmith check",
            Injection::replace(
                TEST_STACK,
                "serde_json reads and writes JSON in the tooling",
                "serde_json reads and writes JSON in tooling",
            ),
            mdsmith(),
            "generated section is out of date",
        ),
    ]
}

/// The drifts the parse gates catch: the specification or a decision
/// record no longer reading cleanly.
pub(super) fn parse_cases() -> Vec<Case> {
    vec![
        case(
            "a requirement id defined twice",
            "specification_parses",
            Injection::replace(
                "docs/srs/10-engineering-quality.md",
                "### ENG-25\n",
                "### ENG-24\n",
            ),
            cargo_test("srs", "gates", "specification_parses"),
            "ENG-24 already defined at",
        ),
        case(
            "a decision record whose front matter no longer reads",
            "decision_records_parse",
            Injection::replace(TEST_STACK, "id: ADR-2612221800", "id ADR-2612221800"),
            cargo_test("adr", "records", "decision_records_parse"),
            "malformed front matter",
        ),
    ]
}

/// The drift the parse gate catches across sections: a requirement
/// written as a block in a new section, with an id §10 defines, fails
/// the gate as a second one in §10 would.
pub(super) fn block_parse_cases() -> Vec<Case> {
    vec![case(
        "a requirement block redefining another section's id",
        "specification_parses",
        Injection::create(
            "docs/srs/10b-drift.md",
            "# Drift\n\n## ENG-25\n\n- Pri: P1\n- Ver: T\n\nA second ENG-25.\n",
        ),
        cargo_test("srs", "gates", "specification_parses"),
        "10b-drift.md:3: ENG-25 already defined at",
    )]
}

/// The drift the parse gate catches when a requirement goes back to a
/// table's row: a requirement table in a new section fails the gate,
/// which reads a requirement only as a block.
pub(super) fn table_parse_cases() -> Vec<Case> {
    vec![case(
        "a requirement written as a table's row",
        "specification_parses",
        Injection::create(
            "docs/srs/10b-drift.md",
            "# Drift\n\n| ID | Pri | Requirement | Ver |\n| --- | --- | --- | --- |\n| ENG-99 | P1 | A row. | T |\n",
        ),
        cargo_test("srs", "gates", "specification_parses"),
        "10b-drift.md:3: a requirement table",
    )]
}

/// A requirement written as a block before the heading of §10.4: its
/// heading, its two fields and 45 lines of text, 51 lines with the
/// blank line after them, one past the cap.
const LONG_BLOCK: &str = concat!(
    "\n### ENG-99\n\n- Pri: P1\n- Ver: T\n\n",
    "Line 1.\nLine 2.\nLine 3.\nLine 4.\nLine 5.\n",
    "Line 6.\nLine 7.\nLine 8.\nLine 9.\nLine 10.\n",
    "Line 11.\nLine 12.\nLine 13.\nLine 14.\nLine 15.\n",
    "Line 16.\nLine 17.\nLine 18.\nLine 19.\nLine 20.\n",
    "Line 21.\nLine 22.\nLine 23.\nLine 24.\nLine 25.\n",
    "Line 26.\nLine 27.\nLine 28.\nLine 29.\nLine 30.\n",
    "Line 31.\nLine 32.\nLine 33.\nLine 34.\nLine 35.\n",
    "Line 36.\nLine 37.\nLine 38.\nLine 39.\nLine 40.\n",
    "Line 41.\nLine 42.\nLine 43.\nLine 44.\nLine 45.\n",
    "\n## 10.4 Process\n",
);

/// The drift mdsmith's cap on a requirement's length catches: a
/// requirement written as a block grown past 50 lines.
pub(super) fn block_length_cases() -> Vec<Case> {
    vec![case(
        "a requirement block grown past 50 lines",
        "mdsmith check",
        Injection::replace(
            "docs/srs/10-engineering-quality.md",
            "\n## 10.4 Process\n",
            LONG_BLOCK,
        ),
        mdsmith(),
        "section \"### ENG-99\" too long (51 > 50)",
    )]
}

/// The drift mdsmith's line length for the srs kind catches, stern as
/// it is: a sentence run on past 80 columns, with a space past them to
/// wrap at. A line may pass them only with no space past them.
pub(super) fn line_length_cases() -> Vec<Case> {
    vec![case(
        "a sentence of the SRS run on past 80 columns",
        "mdsmith check",
        Injection::replace(
            "docs/srs/09a-command-line-interface.md",
            "on a room its\nprincipal has no member seat in",
            "on a room its principal has no member seat in",
        ),
        mdsmith(),
        "line too long",
    )]
}

/// The drift Appendix B's gate catches in its list: the item of an
/// invariant dropping a requirement whose Traces name it.
pub(super) fn coverage_list_cases() -> Vec<Case> {
    vec![case(
        "a requirement dropped from Appendix B's item for I3",
        "appendix_b_matches_the_traces",
        Injection::replace(
            "docs/srs/appendix-b-invariant-coverage.md",
            "- **I3**: INJ-01, INJ-02, INJ-05,",
            "- **I3**: INJ-01, INJ-05,",
        ),
        cargo_test("srs", "gates", "appendix_b_matches_the_traces"),
        "for I3, the traces give",
    )]
}

/// The drift the recall scenario's reader of §9.2 catches: a parameter
/// the list gives a tool that the tool does not declare.
pub(super) fn tool_list_cases() -> Vec<Case> {
    vec![case(
        "a parameter §9.2 gives event_get that event_get does not declare",
        "RCL-01",
        Injection::replace(
            "docs/srs/09-interfaces.md",
            "  - Parameters: `address` (RCL-08), `scope` (default `run`), `room`, `cursor`\n",
            "  - Parameters: `address` (RCL-08), `scope` (default `run`), `room`, `cursor`,\n    `limit`\n",
        ),
        scenario("RCL-01"),
        "event_get does not declare limit, which section 9.2 specifies",
    )]
}

/// The drifts mdsmith's schema for the srs kind catches in a
/// requirement written as a block before the heading of §10.4: each a
/// shape the srs crate reads, broken.
pub(super) fn block_shape_cases() -> Vec<Case> {
    let shape = |name, block, want| {
        case(
            name,
            "mdsmith check",
            Injection::replace(
                "docs/srs/10-engineering-quality.md",
                "\n## 10.4 Process\n",
                block,
            ),
            mdsmith(),
            want,
        )
    };
    vec![
        shape(
            "a requirement block whose text runs on from its fields",
            "\n### ENG-99\n\n- Pri: P1\n- Ver: T\nIt MUST hold.\n\n## 10.4 Process\n",
            "missing required content \"paragraph\"",
        ),
        shape(
            "a requirement block with a table under its text",
            "\n### ENG-99\n\n- Pri: P1\n- Ver: T\n\nIt MUST hold.\n\n\
             | A   |\n| --- |\n| a   |\n\n## 10.4 Process\n",
            "unexpected content \"table\"",
        ),
        shape(
            "a requirement block at its section's level",
            "\n## ENG-99\n\n- Pri: P1\n- Ver: T\n\nIt MUST hold.\n\n## 10.4 Process\n",
            "ENG-99: got h2, expected h3",
        ),
        shape(
            "a requirement block whose fields are a loose list",
            "\n### ENG-99\n\n- Pri: P1\n\n- Ver: T\n\nIt MUST hold.\n\n## 10.4 Process\n",
            "section \"### ENG-99\" has too many paragraphs (3 > 1)",
        ),
        shape(
            "a requirement block whose fields are marked with asterisks",
            "\n### ENG-99\n\n* Pri: P1\n* Ver: T\n\nIt MUST hold.\n\n## 10.4 Process\n",
            "unordered list uses asterisk; configured style is dash",
        ),
        shape(
            "a requirement block whose fields are numbered",
            "\n### ENG-99\n\n1. Pri: P1\n2. Ver: T\n\nIt MUST hold.\n\n## 10.4 Process\n",
            "list ordered=true does not match required ordered=false",
        ),
    ]
}

/// The drifts the persona gates catch between §2.5, Appendix C and the
/// persona agents.
pub(super) fn persona_cases() -> Vec<Case> {
    const APPENDIX_C: &str = "docs/srs/appendix-c-persona-coverage.md";
    let appendix_c_check = || cargo_test("srs", "gates", "appendix_c_covers_every_requirement");
    let agents_check = || cargo_test("srs", "gates", "personas_match_the_agents");
    vec![
        case(
            "a requirement serving no persona",
            "appendix_c_covers_every_requirement",
            Injection::replace(APPENDIX_C, "| SEC-17, ENG-29", "| SEC-17"),
            appendix_c_check(),
            "ENG-29 serves no persona in Appendix C",
        ),
        case(
            "Appendix C listing an id that is no requirement",
            "appendix_c_covers_every_requirement",
            Injection::replace(APPENDIX_C, "SEC-17, ENG-29", "SEC-17, ENG-29, ENG-98"),
            appendix_c_check(),
            "Appendix C lists ENG-98, which is no requirement",
        ),
        case(
            "Appendix C naming a persona §2.5 does not define",
            "appendix_c_covers_every_requirement",
            Injection::replace(
                "docs/srs/02-context.md",
                "\n| U9  | Agent",
                "\n\n| U9  | Agent",
            ),
            appendix_c_check(),
            "Appendix C names U9, which §2.5 does not define",
        ),
        case(
            "a persona agent with no persona",
            "personas_match_the_agents",
            Injection::copy(
                ".claude/agents/persona-agent.md",
                ".claude/agents/persona-stray.md",
            ),
            agents_check(),
            "persona-stray",
        ),
        case(
            "a persona whose agent file is gone",
            "personas_match_the_agents",
            Injection::remove(".claude/agents/persona-reviewer.md"),
            agents_check(),
            "persona-reviewer",
        ),
    ]
}

/// The drifts mdsmith's agent schemas catch: a reviewing agent given a
/// tool beyond reading, and the domain-model agent losing one of its
/// required sections.
pub(super) fn agent_cases() -> Vec<Case> {
    vec![
        case(
            "a reviewing agent granted a write tool",
            "mdsmith check",
            Injection::replace(
                ".claude/agents/persona-reviewer.md",
                "tools: Read, Grep, Glob",
                "tools: Read, Grep, Glob, Edit",
            ),
            mdsmith(),
            "tools: got",
        ),
        case(
            "the domain-model agent losing a required section",
            "mdsmith check",
            Injection::replace(
                ".claude/agents/domain-model.md",
                "## How you report",
                "## Reporting",
            ),
            mdsmith(),
            "How you report",
        ),
    ]
}

/// The drifts mdsmith's domain-model schemas catch: the hub losing one
/// of the sections that span every concept group, and a concept file
/// losing the summary the hub's catalog reads.
pub(super) fn domain_model_cases() -> Vec<Case> {
    vec![
        case(
            "the domain-model hub losing a required section",
            "mdsmith check",
            Injection::replace(
                "docs/domain-model/index.md",
                "## Not ParleyInn concepts",
                "## Excluded terms",
            ),
            mdsmith(),
            "Not ParleyInn concepts",
        ),
        case(
            "a domain-model concept file losing its summary",
            "mdsmith check",
            Injection::replace("docs/domain-model/places.md", "summary: >-", "abstract: >-"),
            mdsmith(),
            "summary",
        ),
    ]
}

/// The drift the finding ledger's check exists to catch: a closed
/// domain-model finding whose closing sentence leaves the text.
pub(super) fn ledger_cases() -> Vec<Case> {
    vec![case(
        "a closed finding's sentence trimmed from the model",
        "finding_ledger_is_carried",
        Injection::replace(
            "docs/domain-model/components-and-surfaces.md",
            "What shows rooms to a person: the browser, through the",
            "What shows rooms to a person: the",
        ),
        cargo_test("finding-ledger", "carried", "finding_ledger_is_carried"),
        "closed findings no longer carried in the text",
    )]
}
