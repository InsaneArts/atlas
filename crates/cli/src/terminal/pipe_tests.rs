use super::*;
use crate::terminal::viewport::Viewport;

/// A window at a quarter across and half down a 1000 × 800 picture of a
/// 2000 × 1600-point display, half as wide and a quarter as tall.
fn shown() -> Shown {
    Shown {
        key: "frame".into(),
        projection: Viewport::default()
            .with_region(Some((0.25, 0.5, 0.5, 0.25)))
            .projection((1000, 800)),
        display: (2000.0, 1600.0),
        points: false,
    }
}

#[test]
fn a_fraction_of_the_picture_is_that_point_of_the_window_on_the_display() {
    let shown = shown();
    assert_eq!(shown.point(0.0, 0.0), Some((500.0, 800.0)));
    assert_eq!(shown.point(1.0, 1.0), Some((1500.0, 1200.0)));
    assert_eq!(shown.point(0.5, 0.5), Some((1000.0, 1000.0)));
    assert_eq!(shown.point(1.01, 0.5), None);
    assert_eq!(shown.point(0.5, -0.01), None);
    assert_eq!(shown.point(f64::NAN, 0.5), None);
}

#[test]
fn with_input_only_a_position_is_a_point_of_the_display() {
    let shown = Shown {
        points: true,
        ..shown()
    };
    assert_eq!(shown.point(0.0, 0.0), Some((0.0, 0.0)));
    assert_eq!(shown.point(1234.5, 99.25), Some((1234.5, 99.25)));
    assert_eq!(shown.point(2000.0, 1600.0), Some((2000.0, 1600.0)));
    assert_eq!(shown.point(2000.5, 10.0), None);
    assert_eq!(shown.point(10.0, -1.0), None);
    assert_eq!(shown.point(f64::NAN, 10.0), None);
    let line = |text: &str| action(&serde_json::from_str(text).unwrap(), &shown);
    assert_eq!(
        line(r#"{"pointer":{"x":700,"y":30.5,"phase":"down"}}"#),
        Some(
            json!({"type":"pointer","x":700.0,"y":30.5,"button":"left","modifiers":[],"phase":"down"})
        )
    );
}

#[test]
fn input_lines_become_atlas_actions_at_display_points() {
    let shown = shown();
    let line = |text: &str| action(&serde_json::from_str(text).unwrap(), &shown);
    assert_eq!(
        line(
            r#"{"pointer":{"x":0.5,"y":0.5,"phase":"down","button":"right","modifiers":["cmd"]}}"#
        ),
        Some(
            json!({"type":"pointer","x":1000.0,"y":1000.0,"button":"right","modifiers":["cmd"],"phase":"down"})
        )
    );
    assert_eq!(
        line(r#"{"move":{"x":0,"y":0}}"#),
        Some(json!({"type":"move","x":500.0,"y":800.0}))
    );
    assert_eq!(
        line(r#"{"scroll":{"x":1,"y":1,"dy":99}}"#),
        Some(json!({"type":"scroll","x":1500.0,"y":1200.0,"dx":0,"dy":20}))
    );
    assert_eq!(
        line(r#"{"key":"cmd+k"}"#),
        Some(json!({"type":"key","key":"cmd+k"}))
    );
    assert_eq!(
        line(r#"{"text":"გამარჯობა"}"#),
        Some(json!({"type":"type","text":"გამარჯობა"}))
    );
    assert_eq!(line(r#"{"text":""}"#), None);
    assert_eq!(line(r#"{"pointer":{"x":2,"y":0.5,"phase":"down"}}"#), None);
    assert_eq!(
        line(r#"{"pointer":{"x":0.5,"y":0.5,"phase":"drag"}}"#),
        None
    );
}

#[test]
fn a_message_is_its_header_length_its_header_and_its_payload() {
    let mut out = Vec::new();
    send(&mut out, &json!({"type":"frame","bytes":3}), &[1, 2, 3]).unwrap();
    let header = br#"{"bytes":3,"type":"frame"}"#;
    let length = u32::try_from(header.len()).unwrap().to_be_bytes();
    assert_eq!(out, [&length[..], header, &[1, 2, 3]].concat());
}

#[test]
fn a_press_a_key_or_text_takes_control_and_hovering_or_scrolling_does_not() {
    assert!(takes_control(&json!({"type":"pointer","phase":"down"})));
    assert!(takes_control(&json!({"type":"key","key":"return"})));
    assert!(takes_control(&json!({"type":"type","text":"a"})));
    assert!(!takes_control(&json!({"type":"pointer","phase":"up"})));
    assert!(!takes_control(&json!({"type":"move"})));
    assert!(!takes_control(&json!({"type":"scroll"})));
}
