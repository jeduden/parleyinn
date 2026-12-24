use super::*;
use testkit::TempDir;

/// The code that defines the type, as the check wants it.
const DEFINED: &str = "\
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QualifyingPins(Vec<Pin>);
impl Deref for QualifyingPins {
    type Target = [Pin];
    fn deref(&self) -> &[Pin] { &self.0 }
}
pub fn qualifying(acts: &[Recorded]) -> Result<QualifyingPins, AdminError> {
    Ok(QualifyingPins(by_acts(acts)))
}
fn by_acts(acts: &[Recorded]) -> Vec<Pin> { Vec::new() }
";

/// A public function that takes qualifying pins and a private one that
/// takes pins.
const BUILT: &str = "\
pub fn pin_lines(pins: &QualifyingPins) -> PinLines { within(pins) }
fn within(pins: &[Pin]) -> PinLines { todo() }
";

/// The problems of a checkout whose two files hold `builder` and
/// `definition`.
fn problems(builder: &str, definition: &str) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    for (file, text) in [(BUILDER, builder), (DEFINITION, definition)] {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    unguarded(&Checkout::new(dir.path()))
}

#[test]
fn qualifying_pins_made_by_their_one_function_and_taken_by_the_builder_pass() {
    assert_eq!(problems(BUILT, DEFINED), Vec::<String>::new());
}

#[test]
fn a_public_builder_function_that_takes_any_pins_is_named_by_file_and_line() {
    for signature in ["f(pins: &[Pin])", "f<P: AsRef<[Pin]>>(pins: P)"] {
        let got = problems(&format!("{BUILT}pub fn {signature} {{}}\n"), DEFINED);

        assert_eq!(
            got,
            [
                "crates/restore_block/src/lib.rs:3: f names Pin, which any pin is, qualifying or not: take the pins of a restore block as &QualifyingPins"
            ],
            "{signature}"
        );
    }
}

#[test]
fn a_public_field_is_refused() {
    let public = DEFINED.replace("(Vec<Pin>);", "(pub Vec<Pin>);");

    let got = problems(BUILT, &public);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].contains(":1: QualifyingPins is not defined as"),
        "{got:?}"
    );
}

#[test]
fn another_derive_is_refused() {
    let read = DEFINED.replace("Debug, ", "Debug, Deserialize, ");

    let got = problems(BUILT, &read);

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].contains(":2: QualifyingPins has attributes other than"),
        "{got:?}"
    );
}

#[test]
fn a_construction_outside_the_one_function_is_refused() {
    let more = "pub fn of(pins: Vec<Pin>) -> QualifyingPins { QualifyingPins(pins) }\n";

    let got = problems(BUILT, &format!("{DEFINED}{more}"));

    assert_eq!(
        got,
        [
            "crates/administration/src/pin/qualifying.rs:11: QualifyingPins is made outside qualifying(), so nothing says its pins qualify"
        ]
    );
}

#[test]
fn without_the_one_function_every_construction_is_refused() {
    let got = problems(BUILT, &DEFINED.replace("pub fn qualifying(", "fn other("));

    assert_eq!(got.len(), 1, "{got:?}");
    assert!(
        got[0].contains(":8: QualifyingPins is made outside"),
        "{got:?}"
    );
}

#[test]
fn an_impl_block_but_deref_is_refused() {
    for header in [
        "impl QualifyingPins",
        "impl From<Vec<Pin>> for QualifyingPins",
        "impl DerefMut for QualifyingPins",
    ] {
        let got = problems(BUILT, &format!("{DEFINED}{header} {{}}\n"));

        assert_eq!(
            got,
            [
                "crates/administration/src/pin/qualifying.rs:11: QualifyingPins has an impl block other than Deref, which could make one or change its pins"
            ],
            "{header}"
        );
    }
}

#[test]
fn a_checkout_without_the_files_is_a_problem_for_each() {
    let dir = TempDir::new().unwrap();

    let got = unguarded(&Checkout::new(dir.path()));

    assert_eq!(got.len(), 2, "{got:?}");
}

#[test]
fn the_repository_itself_restores_qualifying_pins_alone() {
    let c = Checkout::new(&testkit::repo_root());

    assert_eq!(unguarded(&c), Vec::<String>::new());
}
