//! Each style of program status, picked from its card in Settings, against a real Rex server
//! named by REXIA_TEST_SERVER.
mod common;

use common::{Harness, Sessions, differing, focused_text};
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
use rexia::settings::StatusStyle;

fn click(h: &mut Harness, key: &str) {
    let position = h.wait_ui(key, |ws| ws.element_bounds(key)).center();
    h.input(PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    }));
    h.input(PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position,
        click_count: 1,
        ..Default::default()
    }));
}

#[test]
fn a_style_picked_in_settings_marks_programs() {
    let Some(address) = common::server() else {
        return;
    };
    let sessions = Sessions::create(&common::connect(&address), "rexia-status-styles");
    let mut settings = common::test_settings(&address);
    // Marks stand still, so only their style tells the pictures apart.
    settings.interface.animation = rexia::settings::AnimationStyle::Off;
    let state = common::test_state(&sessions.ids[0]);
    let mut h = Harness::open_with(settings, state, 1100., 760.);
    let block = h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty())
            .then(|| m.view()?.active_window()?.focused_block_id.clone())
            .flatten()
    });
    h.type_text(
        "sh -c 'printf \"\\033]7501;state=blocked:kind=question:app=claude\\033\\\\\\\\\"; sleep 120'",
    );
    h.press("enter");
    h.wait_ui("the tab's mark", |ws| {
        (ws.tab_marks() == [Some("Question")]).then_some(())
    });

    let mut shots = Vec::new();
    for (style, label) in [
        (StatusStyle::Circles, "Circles"),
        (StatusStyle::Icons, "Icons"),
        (StatusStyle::Dots, "Dots"),
    ] {
        h.press("ctrl-,");
        click(&mut h, &format!("status-style:{label}"));
        assert_eq!(h.workspace(|ws| ws.settings.interface.status_style), style);
        h.screenshot(&format!("status-style-settings-{label}"));
        h.press("escape");
        let header = h.wait_ui("the header", |ws| {
            ws.element_bounds(&format!("header:{block}"))
        });
        shots.push((h.screenshot(&format!("status-style-{label}")), header));
    }
    let [(circles, narrow), (icons, _), (dots, wide)] = &shots[..] else {
        unreachable!()
    };
    assert!(narrow.size.width < wide.size.width, "circles have no words");
    assert!(differing(icons, dots, *wide) > 50, "an icon, not a dot");
    assert!(differing(circles, dots, *wide) > 50);
}
