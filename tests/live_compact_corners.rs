//! Compact panes follow the window's corners and are square where they meet, against a real
//! Rex server named by REXIA_TEST_SERVER.
mod common;

use common::{Harness, Sessions, differing, focused_text};
use gpui::{Bounds, point, px, size};
use rexia::{compositor::WindowRadius, settings::PaneStyle};
use serde_json::json;

#[test]
fn compact_panes_follow_only_the_windows_corners() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let sessions = Sessions::create(&control, "rexia-compact-corners");
    let mut settings = common::test_settings(&address);
    settings.interface.pane_style = PaneStyle::Compact;
    settings.interface.sidebar = false;
    settings.interface.animation = rexia::settings::AnimationStyle::Off;
    let state = common::test_state(&sessions.ids[0]);
    let mut h = Harness::open_with(settings, state, 900., 600.);
    let first = h.wait("a prompt", |m| {
        let block = m.view()?.active_window()?.focused_block_id.clone()?;
        (!focused_text(m).trim().is_empty()).then_some(block)
    });
    common::request(
        &control,
        "session.new_split",
        json!({"session_id": sessions.ids[0], "anchor_id": first, "direction": "horizontal",
            "side": "after", "layout": rexia::rex::host::shell_layout()}),
    )
    .unwrap();
    h.wait("two panes", |m| {
        (m.view()?.active_window()?.panes().len() == 2).then_some(())
    });
    std::thread::sleep(std::time::Duration::from_millis(500));
    h.pump();

    let area = h.workspace(|ws| ws.pane_area());
    let mut shot = |radius: f32, name: &str| {
        h.cx.update(|cx| {
            cx.set_global(WindowRadius(Some(px(radius))));
            cx.refresh_windows();
        });
        h.pump();
        h.screenshot(name)
    };
    let square = shot(0., "compact-corners-square");
    let round = shot(22., "compact-corners-round");

    let corner = size(px(20.), px(20.));
    let at = |x, y| differing(&square, &round, Bounds::new(point(x, y), corner));
    let bottom = area.bottom() - corner.height;
    let outer = [
        at(area.left(), bottom),
        at(area.right() - corner.width, bottom),
    ];
    let seam = area.center().x - corner.width / 2.;
    let inner = [at(seam, area.top()), at(seam, bottom)];
    println!("window corners differ by {outer:?} pixels, where panes meet by {inner:?}");
    assert!(outer.iter().all(|&count| count > 20));
    assert_eq!(inner, [0, 0]);
}
