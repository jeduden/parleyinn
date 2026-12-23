//! SEC-01's core row, SEC-15, SEC-17, SEC-19 and ENG-22 against the
//! repository itself. The SEC-01 scenario stays pending until the B1
//! components of M7 have their evidence; these gate tests prove its
//! core row in every `cargo test`. SEC-15 is a bound scenario whose
//! steps call the same checks. SEC-17, SEC-19 and ENG-22 stay pending:
//! their checks here are partial tripwires, each short of its row as
//! phase 15's findings say (no recorded review or release gate; the
//! widening act and a reach test unchecked; statements found by phrase,
//! and a cited test only shown to exist and not be ignored).

use engineering::review_workflow::{self, Workflow};
use engineering::{
    Checkout, boundary, confinement, privacy, product_crates, static_analysis, telemetry,
    threat_model,
};

fn checkout() -> Checkout {
    Checkout::new(&testkit::repo_root())
}

/// The workspace's `cargo metadata`, read with `PARINN_HOME` in a
/// temporary directory (ENG-14).
fn metadata() -> Result<String, String> {
    let home = testkit::TempDir::new().map_err(|e| e.to_string())?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = testkit::repo_root().join("Cargo.toml");

    engineering::dependencies::cargo_metadata(&cargo, &manifest, home.path())
}

fn ci(c: &Checkout) -> Workflow {
    review_workflow::parse(&c.read(static_analysis::CI_WORKFLOW).unwrap_or_default())
}

/// Every component, process and protocol sits in one boundary; every
/// B1 to B3 row is off by default; every process the repository builds
/// is listed; the evidence of each is present (SEC-19).
#[test]
fn the_boundary_register_assigns_each_component_once_and_the_core_keeps_its_evidence() {
    let c = checkout();

    let problems = boundary::check(&c, &ci(&c), &metadata().unwrap());

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The core opens no socket and starts no program but its own kernel
/// worker: its clippy bans and its reach test are in place, CI gates on
/// them, and every product crate keeps its bans (SEC-01).
#[test]
fn the_core_opens_no_socket_and_starts_no_program_but_its_kernel_worker() {
    let c = checkout();

    let mut problems = static_analysis::core_reach_evidence(&c, &ci(&c));
    problems.extend(product_crates::crates_keep_their_bans(&c));
    problems.extend(confinement::unconfined_starts(&c));

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Every process the repository builds runs as the core, in B0, so no
/// core process runs or starts a component behind B1 to B3 (SEC-01).
#[test]
fn only_the_core_is_built_and_it_sits_in_b0() {
    let c = checkout();
    let rows = boundary::register(&c).unwrap();

    let found = boundary::executables(&metadata().unwrap()).unwrap();

    assert_eq!(found, ["parinn"]);
    assert!(
        rows.iter()
            .filter(|r| r.component == "core")
            .all(|r| r.boundary == "B0"),
        "a row of the core is outside B0"
    );
}

/// No telemetry, crash report or update check is linked or written
/// (SEC-15).
#[test]
fn no_telemetry_crash_report_or_update_check_ships() {
    let c = checkout();

    let mut problems = telemetry::check(&c);
    problems.extend(confinement::unconfined_starts(&c));

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The threat model covers the register and compares ParleyInn with
/// Zed Delta (SEC-17).
#[test]
fn the_threat_model_covers_the_register_and_compares_with_zed_delta() {
    let problems = threat_model::check(&checkout());

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Every privacy or data-flow statement cites a test that exists
/// (ENG-22).
#[test]
fn every_privacy_statement_cites_a_test_that_exists() {
    let c = checkout();
    let scenarios = privacy::scenario_states(&c.root.join("features")).unwrap();

    let problems = privacy::proven(&c, &scenarios);

    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The result receipt action starts `parinn` with an environment of its
/// own, so no credential the job holds reaches it (ENG-22, ENG-44). The
/// whole command is compared, so nothing can be added to it.
#[test]
fn the_action_gives_parinn_no_job_variable() {
    let action = checkout()
        .read("actions/result-receipt/action.yml")
        .unwrap();
    let script = action.replace("\\\n", " ");

    let starts: Vec<String> = script
        .lines()
        .filter(|l| l.contains("parinn-linux-amd64\" \"${args[@]}\""))
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();

    assert_eq!(
        starts,
        [concat!(
            r#"env -i PATH=/usr/bin:/bin PARINN_HOME="$DIR/home" HOME="$DIR/home" "#,
            r#""$DIR/parinn-linux-amd64" "${args[@]}" > "$report" || status=$?"#
        )]
    );
}
