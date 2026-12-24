//! The buttons at the end of sidebar rows, against a real Rex server named by
//! REXIA_TEST_SERVER: out of the way until the pointer is on the row, then slid in.
mod common;

use common::{Harness, Sessions, focused_text};
use gpui::{Modifiers, MouseMoveEvent, Pixels, PlatformInput, Point, point, px};
use rexia::settings::SidebarTabs;

fn move_to(h: &mut Harness, position: Point<Pixels>) {
    h.input(PlatformInput::MouseMove(MouseMoveEvent {
        position,
        pressed_button: None,
        modifiers: Modifiers::default(),
    }));
}

#[test]
fn a_rows_buttons_slide_in_under_the_pointer() {
    let Some(address) = common::server() else {
        return;
    };
    let sessions = Sessions::create(&common::connect(&address), "rexia-row-actions");
    let session = &sessions.ids[0];
    let mut settings = common::test_settings(&address);
    settings.interface.sidebar_tabs = SidebarTabs::Above;
    settings.interface.animation = rexia::settings::AnimationStyle::Natural;
    let mut h = Harness::open_with(settings, common::test_state(session), 1100., 760.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    h.type_text(
        "sh -c 'printf \"\\033]7501;state=blocked:kind=question:app=claude\\033\\\\\\\\\"; sleep 120'",
    );
    h.press("enter");
    h.wait_ui("the tab's mark", |ws| {
        (ws.tab_marks() == [Some("Question")]).then_some(())
    });

    let (row_key, add_key) = (
        format!("session:0:{session}"),
        format!("session-new-tab:0:{session}"),
    );
    let row = h.wait_ui("the row", |ws| ws.element_bounds(&row_key));
    let resting = h
        .wait_ui("the button", |ws| ws.element_bounds(&add_key))
        .left();
    assert!(resting >= row.right() - px(8.), "no room kept for buttons");
    h.screenshot("row-actions-resting");

    move_to(&mut h, row.center());
    let mut places = Vec::new();
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.pump();
        places.push(
            h.workspace(|ws| ws.element_bounds(&add_key))
                .unwrap()
                .left(),
        );
    }
    let settled = *places.last().unwrap();
    assert_eq!(settled, row.right() - px(48.), "both buttons are in");
    assert!(
        places.iter().any(|x| *x < resting && *x > settled),
        "they slide rather than jump: {places:?}"
    );
    h.screenshot("row-actions-hover");

    move_to(&mut h, point(px(700.), px(400.)));
    h.wait_ui("the buttons slide back out", |ws| {
        (ws.element_bounds(&add_key)?.left() == resting).then_some(())
    });
}
