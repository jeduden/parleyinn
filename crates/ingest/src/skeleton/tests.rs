use super::*;
use serde_json::json;

fn skeleton(line: &str) -> Skeleton {
    Skeleton::read(&mut line.as_bytes()).unwrap()
}

fn value(line: &str) -> Value {
    serde_json::from_str(&skeleton(line).text).unwrap_or(Value::Null)
}

#[test]
fn a_line_of_short_strings_reads_as_itself() {
    let line = " {\"a\":\"x\\u0041\",  \"b\": [1, 2.5, true, null]} \n";

    let got = skeleton(line);

    assert_eq!(
        got.text,
        " {\"a\":\"x\\u0041\", \"b\": [1, 2.5, true, null]}"
    );
    assert_eq!(got.digest, Digest::of(&[line.as_bytes()]));
    assert!(got.utf8);
}

#[test]
fn a_string_past_the_bound_is_cut_to_its_start_and_its_digest() {
    let long = "é".repeat(BOUND);
    let line = json!({"type": "user", "text": long, "uuid": "u1"}).to_string();

    let cut = value(&line);

    let text = cut["text"].as_str().unwrap();
    let kept = "é".repeat(PREFIX / 2);
    assert!(
        text.starts_with(&format!("{kept}\u{0}cut:")),
        "{}",
        text.len()
    );
    assert_eq!(text.len(), PREFIX + "\u{0}cut:".len() + 64);
    assert!(text.ends_with(&Digest::of(&[long.as_bytes()]).to_hex()));
    assert_eq!(
        (cut["type"].as_str(), cut["uuid"].as_str()),
        (Some("user"), Some("u1"))
    );
    // Another string is another skeleton, though it starts alike.
    let other = json!({"type": "user", "text": format!("{long}z"), "uuid": "u1"}).to_string();
    assert_ne!(skeleton(&other).text, skeleton(&line).text);
}

#[test]
fn a_string_that_spells_a_cut_never_reads_as_the_string_it_names() {
    let long = "é".repeat(BOUND);
    let cut = value(&json!({"text": long}).to_string());
    // What the cut reads as, written out as a line's own string, and what
    // that one is cut to, written out in turn.
    let spelled = cut.to_string();
    let twice = value(&spelled).to_string();

    let texts = [
        &json!({"text": long}).to_string(),
        &spelled,
        &twice,
        &json!({"text": "\u{0}cut:"}).to_string(),
        &json!({"text": "\u{0}cut"}).to_string(),
    ]
    .map(|line| value(line)["text"].clone());

    for (i, text) in texts.iter().enumerate() {
        assert!(!texts[..i].contains(text), "{i}");
    }
    assert_eq!(texts[4], "\u{0}cut", "a string that spells no cut is kept");
}

#[test]
fn a_cut_keeps_the_marker_of_command_output_wherever_the_string_holds_it() {
    let before = "a".repeat(BOUND + 1);
    for at in [0, PREFIX, BOUND - 5, BOUND + READ - 3, BOUND + 3 * READ] {
        let mut long = "a".repeat(at);
        long.push_str(COMMAND_OUTPUT[1]);
        long.push_str(&before);

        let cut = value(&json!({"c": long}).to_string());

        assert!(
            cut["c"].as_str().unwrap().contains(COMMAND_OUTPUT[1]),
            "{at}"
        );
        assert!(!cut["c"].as_str().unwrap().contains(COMMAND_OUTPUT[0]));
    }
}

#[test]
fn strings_past_the_budget_are_cut_at_their_start() {
    let each = "b".repeat(BOUND - 1);
    let line = json!([each, each, each, "c".repeat(PREFIX + 1), "short"]).to_string();

    let cut = value(&line);

    let lengths: Vec<usize> = (0..5).map(|i| cut[i].as_str().unwrap().len()).collect();
    assert_eq!(&lengths[..3], [BOUND - 1; 3]);
    assert_eq!(lengths[3], PREFIX + "\u{0}cut:".len() + 64);
    assert_eq!(cut[4], "short");
}

#[test]
fn a_line_that_is_no_json_or_has_too_much_structure_has_no_skeleton() {
    let long = "x".repeat(BOUND + 1);
    for line in [
        "{\"a\":".to_owned(),
        "{\"a\":1} {}".to_owned(),
        "1 2".to_owned(),
        format!("{{\"a\":\"{long}\\q\"}}"),
        format!("{{\"a\":\"{long}\t\"}}"),
        format!("{{\"a\":\"{long}"),
        format!("[{}1]", "1,".repeat(VALUES)),
        format!("[{}1]", "1".repeat(LENGTH)),
        format!("{}{}", "[".repeat(200), "]".repeat(200)),
    ] {
        let got = skeleton(&line);
        assert_eq!(got.text, "", "{}", &line[..line.len().min(40)]);
        assert_eq!(comparable(&got), format!("digest:{}", got.digest));
    }
    assert_eq!(comparable(&skeleton("{}")), "{}");
}

#[test]
fn bytes_that_are_no_utf8_are_found_wherever_a_read_splits_them() {
    let mut line = vec![b'"'; 1];
    line.extend("a".repeat(READ - 2).into_bytes());
    line.extend("é\"".as_bytes());
    assert!(Skeleton::read(&mut &line[..]).unwrap().utf8);

    line[READ] = b'a';
    assert!(!Skeleton::read(&mut &line[..]).unwrap().utf8);
    assert!(!Skeleton::read(&mut &b"\xc3"[..]).unwrap().utf8);
}

#[test]
fn a_cut_string_ends_before_a_character_the_cut_would_split() {
    for pad in ["", "x"] {
        let line = format!("{{\"a\":\"{pad}{}\"}}", "é".repeat(BOUND));

        let got = value(&line);

        let kept = format!("{pad}{}\u{0}cut:", "é".repeat((PREFIX - pad.len()) / 2));
        assert!(got["a"].as_str().is_some_and(|a| a.starts_with(&kept)));
    }
}

#[test]
fn bytes_past_the_first_that_is_not_utf8_change_nothing() {
    let mut line = vec![b'x'; 200_000];
    line[0] = 0xff;

    assert!(!Skeleton::read(&mut line.as_slice()).unwrap().utf8);
}

#[test]
fn a_step_with_no_string_open_or_none_cut_does_nothing() {
    let mut builder = Builder::default();
    assert_eq!(builder.inside(b"ab"), b"ab");
    builder.close();
    assert_eq!(builder.finish(), None);

    let mut text = Text {
        decoder: StringDecoder::default(),
        raw: Vec::new(),
        decoded: b"x".to_vec(),
        cut: None,
        markers: Default::default(),
    };
    text.mark(0);
    assert!(text.cut.is_none() && !text.markers.contains(&true));
}
