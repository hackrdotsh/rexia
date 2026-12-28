//! Tabs above the panes, against a real Rex server named by REXIA_TEST_SERVER: with the
//! sidebar down a side listing sessions only, as in herdr, the selected session's tabs run
//! across the top of the panes, a click on a session in the sidebar picks it, and the
//! session's name above the tabs opens Switch Session.
mod common;

use common::{Harness, Sessions, focused_text};
use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput,
    Point, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px,
};
use rexia::{
    rex::host::HostModel,
    settings::{Settings, SidebarBehavior, SidebarEdge, SidebarTabs},
};
use serde_json::{Value, json};

fn click(h: &mut Harness, key: &str) {
    let key = key.to_owned();
    let what = key.clone();
    let at = h.wait_ui(&what, move |ws| ws.element_bounds(&key)).center();
    for down in [true, false] {
        h.input(if down {
            PlatformInput::MouseDown(MouseDownEvent {
                position: at,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                position: at,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            })
        });
    }
    h.pump();
}

/// Press at `from`, move to `to` with the button held, and let go there.
fn drag(h: &mut Harness, from: Point<Pixels>, to: Point<Pixels>) {
    h.input(PlatformInput::MouseDown(MouseDownEvent {
        position: from,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    }));
    for step in 1..=6 {
        let t = step as f32 / 6.;
        h.input(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }));
        h.pump();
    }
    h.input(PlatformInput::MouseUp(MouseUpEvent {
        position: to,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }));
    h.pump();
}

fn pointer(h: &mut Harness, at: Point<Pixels>) {
    h.input(PlatformInput::MouseMove(MouseMoveEvent {
        position: at,
        pressed_button: None,
        modifiers: Modifiers::default(),
    }));
    h.pump();
}

/// Let animations run for about `ms` milliseconds of frames, with the test's clock along.
fn frames(h: &mut Harness, ms: u64) {
    for _ in 0..ms / 16 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        h.cx.advance_clock(std::time::Duration::from_millis(16));
        h.pump();
    }
}

fn tabs_of(m: &HostModel, session: &str) -> Vec<String> {
    m.views
        .get(session)
        .map(|v| v.windows.iter().map(|w| w.id().to_owned()).collect())
        .unwrap_or_default()
}

fn settings(h: &mut Harness, change: impl FnOnce(&mut Settings) + 'static) {
    let window = h.window;
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| ws.update_settings(change, cx))
            .unwrap()
    });
    h.pump();
}

fn open_tabs(h: &mut Harness, session: &str, count: usize) -> Vec<String> {
    for _ in 1..count {
        h.run("client.tab.new", Value::Null);
    }
    h.wait("the tabs", |m| {
        let tabs = tabs_of(m, session);
        (tabs.len() == count).then_some(tabs)
    })
}

fn select_session(h: &mut Harness, session: &str) {
    h.run("session.select", json!({"session_id": session}));
    h.wait("the session selected", |m| {
        (m.selected.as_deref() == Some(session)).then_some(())
    });
}

fn wait_tab_in_strip(h: &mut Harness, tab: &str) {
    let key = format!("side-tab:{tab}");
    h.wait_ui(&format!("{key} within the strip"), move |ws| {
        let strip = ws.tab_strip_viewport();
        let tab = ws.element_bounds(&key)?;
        (tab.left() >= strip.left() && tab.right() <= strip.right()).then_some(())
    });
}

fn wait_new_tab_in_strip(h: &mut Harness) {
    h.wait_ui("New Tab within the strip", |ws| {
        let strip = ws.tab_strip_viewport();
        let new_tab = ws.element_bounds("tab-strip-new-tab")?;
        (new_tab.right() <= strip.right()).then_some(())
    });
}

fn scroll_strip(h: &mut Harness, by: f32) {
    let strip = h.wait_ui("the tab strip", |ws| ws.element_bounds("tab-strip"));
    h.input(PlatformInput::Scroll(ScrollEvent {
        position: strip.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(by))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    }));
    frames(h, 100);
}

fn tab_before_strip(h: &mut Harness, tab: &str) -> bool {
    let key = format!("side-tab:{tab}");
    h.workspace(|ws| {
        let strip = ws.tab_strip_viewport();
        ws.element_bounds(&key).unwrap().right() < strip.left()
    })
}

#[test]
fn the_selected_tab_scrolls_into_the_strip() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let mut sessions = Sessions::create(&control, "rexia-above-scroll");
    let session = sessions.ids[0].clone();
    let mut h = Harness::open(&address, &session, 900., 500.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    let tabs = open_tabs(&mut h, &session, 9);
    settings(&mut h, |s| s.interface.sidebar_tabs = SidebarTabs::Above);

    wait_tab_in_strip(&mut h, &tabs[8]);
    assert!(tab_before_strip(&mut h, &tabs[0]));

    h.run("client.tab.goto", json!({"index": 1}));
    wait_tab_in_strip(&mut h, &tabs[0]);
    h.run("client.tab.goto", json!({"index": 9}));
    wait_tab_in_strip(&mut h, &tabs[8]);
    wait_new_tab_in_strip(&mut h);

    let other = sessions.add("rexia-above-scroll-two");
    h.wait("the other session", |m| {
        m.sessions
            .iter()
            .any(|s| s.session_id == other)
            .then_some(())
    });
    select_session(&mut h, &other);
    let theirs = open_tabs(&mut h, &other, 9);
    h.run("client.tab.goto", json!({"index": 1}));
    wait_tab_in_strip(&mut h, &theirs[0]);
    select_session(&mut h, &session);
    wait_tab_in_strip(&mut h, &tabs[8]);

    // The user scrolls the last tab out of view and back, then the strip gets narrower.
    scroll_strip(&mut h, 2400.);
    scroll_strip(&mut h, -2400.);
    settings(&mut h, |s| s.interface.sidebar_width += 150.);
    wait_tab_in_strip(&mut h, &tabs[8]);
    wait_new_tab_in_strip(&mut h);

    // When the first tab closes, the fifth tab moves out of view at the left edge of the strip.
    h.run("client.tab.goto", json!({"index": 5}));
    wait_tab_in_strip(&mut h, &tabs[4]);
    common::request(
        &control,
        "session.close_window",
        json!({"session_id": session, "window_id": tabs[0]}),
    )
    .unwrap();
    h.wait("the first tab closed", |m| {
        (!tabs_of(m, &session).contains(&tabs[0])).then_some(())
    });
    wait_tab_in_strip(&mut h, &tabs[4]);

    h.run("client.tab.goto", json!({"index": 2}));
    h.run("client.tab.goto", json!({"index": 1}));
    wait_tab_in_strip(&mut h, &tabs[1]);
    scroll_strip(&mut h, -2400.);
    assert!(tab_before_strip(&mut h, &tabs[1]));

    // Rex selects the previously selected tab, which gets the position of the closed tab.
    common::request(
        &control,
        "session.close_window",
        json!({"session_id": session, "window_id": tabs[1]}),
    )
    .unwrap();
    h.wait("the next tab selected", |m| {
        (m.view()?.active_window_id.as_ref() == Some(&tabs[2])).then_some(())
    });
    wait_tab_in_strip(&mut h, &tabs[2]);
}

#[test]
fn the_selected_tab_is_visible_when_the_strip_returns() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let sessions = Sessions::create(&control, "rexia-above-return");
    let session = sessions.ids[0].clone();
    let mut h = Harness::open(&address, &session, 900., 500.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    let tabs = open_tabs(&mut h, &session, 9);

    settings(&mut h, |s| {
        s.interface.sidebar_tabs = SidebarTabs::Above;
        s.interface.sidebar = false;
    });
    wait_tab_in_strip(&mut h, &tabs[8]);
    scroll_strip(&mut h, 2400.);
    let window = h.window;
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.new_workspace(Some("rexia-above-return".into()), cx)
            })
            .unwrap()
    });
    h.wait_ui("the workspace", |ws| ws.workspace_open().then_some(()));
    frames(&mut h, 100);
    h.run("session.select", json!({"session_id": session}));
    h.wait_ui("the session", |ws| (!ws.workspace_open()).then_some(()));
    wait_tab_in_strip(&mut h, &tabs[8]);

    h.run("client.tab.goto", json!({"index": 1}));
    settings(&mut h, |s| {
        s.interface.sidebar = true;
        s.interface.tab_strip_behavior = SidebarBehavior::Hover;
    });
    frames(&mut h, 500);
    let area = h.workspace(|ws| ws.pane_area());
    pointer(&mut h, point(area.center().x, area.top() + px(1.)));
    wait_tab_in_strip(&mut h, &tabs[0]);
    frames(&mut h, 500);
    pointer(&mut h, area.center());
    h.wait_ui("the strip hidden", |ws| {
        ws.element_bounds("tab-strip").is_none().then_some(())
    });
    settings(&mut h, |s| s.interface.sidebar_edge = SidebarEdge::Right);
    h.run("client.tab.goto", json!({"index": 9}));
    h.wait("the last tab selected", |m| {
        (m.view()?.active_window_id.as_ref() == Some(&tabs[8])).then_some(())
    });
    let area = h.workspace(|ws| ws.pane_area());
    pointer(&mut h, point(area.center().x, area.top() + px(1.)));
    wait_tab_in_strip(&mut h, &tabs[8]);

    frames(&mut h, 500);
    scroll_strip(&mut h, 2400.);
    pointer(&mut h, area.center());
    h.wait_ui("the strip hidden", |ws| {
        ws.element_bounds("tab-strip").is_none().then_some(())
    });
    pointer(&mut h, point(area.center().x, area.top() + px(1.)));
    wait_tab_in_strip(&mut h, &tabs[8]);
}

#[test]
fn sliding_the_sidebar_keeps_manual_scrolling() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let mut sessions = Sessions::create(&control, "rexia-above-slide");
    let session = sessions.ids[0].clone();
    let other = sessions.add("rexia-above-slide-two");
    let mut h = Harness::open(&address, &session, 900., 500.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    let tabs = open_tabs(&mut h, &session, 9);
    settings(&mut h, |s| s.interface.sidebar_tabs = SidebarTabs::Above);
    h.run("client.tab.goto", json!({"index": 1}));
    wait_tab_in_strip(&mut h, &tabs[0]);
    scroll_strip(&mut h, -2400.);
    for shown in [false, true] {
        settings(&mut h, move |s| s.interface.sidebar = shown);
        frames(&mut h, 500);
        assert!(tab_before_strip(&mut h, &tabs[0]));
    }

    // The user visits a session with one tab while the sidebar slides.
    h.run("client.tab.goto", json!({"index": 9}));
    wait_tab_in_strip(&mut h, &tabs[8]);
    settings(&mut h, |s| s.interface.sidebar = false);
    select_session(&mut h, &other);
    select_session(&mut h, &session);
    wait_tab_in_strip(&mut h, &tabs[8]);
}

#[test]
fn the_selected_tab_stays_visible_after_a_drag_without_a_new_order() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let sessions = Sessions::create(&control, "rexia-above-drag");
    let session = sessions.ids[0].clone();
    let mut h = Harness::open(&address, &session, 930., 500.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    let tabs = open_tabs(&mut h, &session, 4);
    settings(&mut h, |s| s.interface.sidebar_tabs = SidebarTabs::Above);
    wait_tab_in_strip(&mut h, &tabs[3]);
    let first = format!("side-tab:{}", tabs[0]);
    let first = h.wait_ui("the first tab", |ws| ws.element_bounds(&first));
    let from = point(first.right() - px(20.), first.center().y);
    drag(&mut h, from, point(from.x + px(60.), from.y));
    frames(&mut h, 500);
    wait_tab_in_strip(&mut h, &tabs[3]);
    wait_new_tab_in_strip(&mut h);
}

#[test]
fn sessions_in_the_sidebar_and_their_tabs_above_the_panes() {
    let Some(address) = common::server() else {
        return;
    };
    let control = common::connect(&address);
    let mut sessions = Sessions::create(&control, "rexia-above-one");
    let other = sessions.add("rexia-above-two");
    let first = sessions.ids[0].clone();
    let mut h = Harness::open(&address, &first, 1280., 800.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    h.run("client.tab.new", Value::Null);
    let session = first.clone();
    h.wait("two tabs", move |m| {
        (tabs_of(m, &session).len() == 2).then_some(())
    });
    let window = h.window;
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(|s| s.interface.sidebar_tabs = SidebarTabs::Above, cx)
            })
            .unwrap()
    });
    h.pump();

    // The tabs run across a strip above the panes.
    let strip = h.wait_ui("the tab strip", |ws| ws.element_bounds("tab-strip"));
    let session = first.clone();
    let tabs = h.wait_ui("the tabs in the strip", move |ws| {
        let tabs = tabs_of(&ws.model(), &session);
        let bounds: Option<Vec<_>> = tabs
            .iter()
            .map(|t| ws.element_bounds(&format!("side-tab:{t}")))
            .collect();
        bounds.filter(|b| b.len() == 2)
    });
    let area = h.workspace(|ws| ws.pane_area());
    println!("strip {strip:?}, tabs {tabs:?}, panes {area:?}");
    assert!(tabs[1].left() > tabs[0].right() - px(1.), "tabs run across");
    assert!(
        tabs.iter().all(|t| strip.contains(&t.center())),
        "in the strip"
    );
    assert!(strip.bottom() <= area.top() + px(1.), "above the panes");
    assert!(strip.left() >= px(250.), "beside the sidebar");
    // Snug around its tabs, which are all one width, and with the sidebar beside the
    // panes, it doesn't name the session the sidebar shows.
    assert!(
        strip.size.height <= tabs[0].size.height + px(8.),
        "little room around the tabs: {strip:?}"
    );
    assert_eq!(tabs[0].size.width, tabs[1].size.width, "tabs all one width");
    assert!(h.workspace(|ws| ws.element_bounds("tab-strip-session").is_none()));

    // The sidebar lists sessions alone: the other session's tabs aren't drawn anywhere.
    let theirs = h.wait("the other session's tabs", {
        let other = other.clone();
        move |m| {
            let tabs = tabs_of(m, &other);
            (!tabs.is_empty()).then_some(tabs)
        }
    });
    assert!(h.workspace(move |ws| {
        ws.element_bounds(&format!("side-tab:{}", theirs[0]))
            .is_none()
    }));
    h.screenshot("tabs-above");

    // A tab dragged across the strip moves before the one it's dropped on.
    let order = h.workspace({
        let first = first.clone();
        move |ws| tabs_of(&ws.model(), &first)
    });
    let to = point(tabs[0].left() + px(6.), tabs[0].center().y);
    drag(&mut h, tabs[1].center(), to);
    let session = first.clone();
    let moved = h.wait("the tabs reordered", move |m| {
        let tabs = tabs_of(m, &session);
        (tabs.first() == order.get(1)).then_some(tabs)
    });
    println!("tabs after dragging the second first: {moved:?}");
    std::thread::sleep(std::time::Duration::from_millis(500));
    h.pump();

    // A click on the other session picks it, and its tabs take the strip.
    click(&mut h, &format!("session:0:{other}"));
    let picked = other.clone();
    h.wait("the other session selected", move |m| {
        (m.selected.as_deref() == Some(picked.as_str())).then_some(())
    });
    let mine = h.workspace({
        let first = first.clone();
        move |ws| tabs_of(&ws.model(), &first)
    });
    h.wait_ui("the first session's tabs gone from the strip", move |ws| {
        ws.element_bounds(&format!("side-tab:{}", mine[0]))
            .is_none()
            .then_some(())
    });

    // On hover, the strip floats down over the panes when the pointer nears their top,
    // and goes when it leaves. Its setting's shortcut switches it back to always.
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(
                    |s| s.interface.tab_strip_behavior = SidebarBehavior::Hover,
                    cx,
                )
            })
            .unwrap()
    });
    h.pump();
    let area = h.wait_ui("the panes reaching the top", |ws| {
        let area = ws.pane_area();
        (area.top() < px(20.)).then_some(area)
    });
    assert!(!h.workspace(|ws| ws.tab_strip_revealed()));
    // Nearing the top, it glows there first.
    pointer(&mut h, point(area.center().x, area.top() + px(60.)));
    let glow = h.workspace(|ws| ws.tab_strip_glow());
    assert!(
        glow > 0. && glow < 1.,
        "the top glows as the pointer nears: {glow}"
    );
    pointer(&mut h, point(area.center().x, area.top() + px(10.)));
    assert!(
        h.workspace(|ws| ws.tab_strip_revealed()),
        "near the top it floats in"
    );
    // It slides down from above the panes into place.
    frames(&mut h, 32);
    let sliding = h.wait_ui("the strip sliding in", |ws| ws.element_bounds("tab-strip"));
    assert!(sliding.top() < area.top(), "it starts above: {sliding:?}");
    frames(&mut h, 500);
    let floating = h.wait_ui("the floating strip", |ws| ws.element_bounds("tab-strip"));
    assert!(floating.top() <= area.top() + px(1.), "over the panes' top");
    h.screenshot("tabs-above-hover");
    // Translucent, it shows the panes behind it blurred.
    let window_handle = h.window;
    let set_opacity = |h: &mut Harness, opacity: f32| {
        h.cx.update(|cx| {
            window_handle
                .update(cx, |ws, _, cx| {
                    ws.update_settings(move |s| s.interface.sidebar_opacity = opacity, cx)
                })
                .unwrap()
        });
        frames(h, 100);
    };
    gpui_wgpu::set_backdrop_blur_style(Some(gpui_wgpu::BlurStyle {
        passes: 3,
        offset: 3.,
        noise: 0.,
        saturation: 1.,
        brightness: 1.,
        contrast: 1.,
    }));
    set_opacity(&mut h, 0.5);
    let blurred = h.screenshot("tabs-above-hover-blurred");
    gpui_wgpu::set_backdrop_blur_style(None);
    set_opacity(&mut h, 0.5);
    let clear = h.screenshot("tabs-above-hover-clear");
    let (a, b) = (
        image::open(&blurred).unwrap().to_rgba8(),
        image::open(&clear).unwrap().to_rgba8(),
    );
    let scale = a.width() as f32 / 1280.;
    let strip_rows =
        (f32::from(floating.top()) * scale) as u32..(f32::from(floating.bottom()) * scale) as u32;
    let differing = strip_rows
        .flat_map(|y| (0..a.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            a.get_pixel(x, y)
                .0
                .iter()
                .zip(b.get_pixel(x, y).0)
                .any(|(p, q)| p.abs_diff(q) > 8)
        })
        .count();
    println!("blur: {differing} pixels differ in the strip");
    assert!(differing > 500, "the panes behind the strip are blurred");
    set_opacity(&mut h, 1.);
    pointer(&mut h, point(area.center().x, area.top() + px(400.)));
    assert!(
        !h.workspace(|ws| ws.tab_strip_revealed()),
        "leaving it lets it go"
    );
    // With the sidebar on hover too, one floats at a time: over the floating sidebar the
    // strip stays away, and either coming sends the other away.
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(
                    |s| s.interface.sidebar_behavior = SidebarBehavior::Hover,
                    cx,
                )
            })
            .unwrap()
    });
    frames(&mut h, 200);
    let shown =
        |h: &mut Harness| h.workspace(|ws| (ws.sidebar_revealed(), ws.tab_strip_revealed()));
    pointer(&mut h, point(px(10.), px(400.)));
    assert_eq!(shown(&mut h), (true, false), "the sidebar floats in");
    frames(&mut h, 400);
    pointer(&mut h, point(px(150.), px(10.)));
    assert_eq!(
        shown(&mut h),
        (true, false),
        "over the sidebar, the strip stays away"
    );
    // Away from both, then nearing the top corner: the sidebar's edge swells, then the
    // strip comes over it.
    pointer(&mut h, point(px(600.), px(400.)));
    frames(&mut h, 600);
    assert_eq!(shown(&mut h), (false, false));
    pointer(&mut h, point(px(60.), px(60.)));
    frames(&mut h, 300);
    // Not on the pane header there, but above it.
    pointer(&mut h, point(px(60.), px(20.)));
    assert_eq!(
        shown(&mut h),
        (false, false),
        "the header's title is left alone"
    );
    pointer(&mut h, point(px(60.), px(4.)));
    assert_eq!(
        shown(&mut h),
        (false, true),
        "the strip comes, and the sidebar goes"
    );
    // The sidebar edge's glow and bend dissipate under it, so nothing bends the strip.
    frames(&mut h, 1500);
    let swell = h.workspace(|ws| ws.sidebar_swell());
    assert!(swell < 0.01, "the sidebar's edge stops swelling: {swell}");
    h.screenshot("tabs-above-strip-in-the-corner");
    pointer(&mut h, point(px(10.), px(400.)));
    assert_eq!(shown(&mut h), (true, false), "and the other way around");
    frames(&mut h, 1500);
    let swell = h.workspace(|ws| ws.tab_strip_swell());
    assert!(swell < 0.01, "the panes' top stops swelling: {swell}");
    h.screenshot("tabs-above-one-at-a-time");
    frames(&mut h, 600);
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(
                    |s| s.interface.sidebar_behavior = SidebarBehavior::Always,
                    cx,
                )
            })
            .unwrap()
    });
    frames(&mut h, 200);
    pointer(&mut h, point(area.center().x, area.top() + px(400.)));

    h.run("client.setting.interface.tab_strip_behavior", Value::Null);
    assert_eq!(
        h.workspace(|ws| ws.settings.interface.tab_strip_behavior),
        SidebarBehavior::Always
    );
    h.run("client.setting.interface.tab_strip_behavior", Value::Null);
    assert_eq!(
        h.workspace(|ws| ws.settings.interface.tab_strip_behavior),
        SidebarBehavior::Hover,
        "the shortcut toggles the two"
    );
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(
                    |s| s.interface.tab_strip_behavior = SidebarBehavior::Always,
                    cx,
                )
            })
            .unwrap()
    });
    h.pump();

    // With the sidebar hidden, the strip names the session, and the name opens Switch
    // Session.
    h.cx.update(|cx| {
        window
            .update(cx, |ws, _, cx| {
                ws.update_settings(|s| s.interface.sidebar = false, cx)
            })
            .unwrap()
    });
    h.pump();
    click(&mut h, "tab-strip-session");
    let titles = h.wait_ui("Switch Session", |ws| {
        let titles = ws.list_titles();
        (titles.len() >= 2).then_some(titles)
    });
    println!("switch session lists {titles:?}");
    assert!(titles.iter().any(|t| t.contains("rexia-above-one")));
    assert!(titles.iter().any(|t| t.contains("rexia-above-two")));
    h.press("escape");
    drop(sessions);
}
