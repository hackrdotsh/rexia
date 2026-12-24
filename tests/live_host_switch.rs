//! Switching hosts shows the other host's tab at once, against a real Rex server named by
//! REXIA_TEST_SERVER, added as two hosts.
mod common;

use common::{Harness, Sessions, focused_text};
use rexia::settings::HostConfig;
use std::time::{Duration, Instant};

#[test]
fn switching_hosts_never_waits_for_a_tab() {
    let Some(address) = common::server() else {
        return;
    };
    let sessions = Sessions::create(&common::connect(&address), "rexia-host-switch");
    let mut config = common::test_settings(&address);
    config.interface.host_spaces = true;
    config.hosts.push(HostConfig {
        id: "other".into(),
        label: "metagross".into(),
        endpoint: address.clone(),
    });
    let mut h = Harness::open_with(config, common::test_state(&sessions.ids[0]), 1100., 700.);
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    // The other host's tab streams before it's first shown.
    let other = h.workspace(|ws| ws.hosts[1].handle.clone());
    let deadline = Instant::now() + Duration::from_secs(5);
    while focused_text(&other.snapshot()).trim().is_empty() {
        assert!(Instant::now() < deadline, "the other host's tab never drew");
        h.pump();
        std::thread::sleep(Duration::from_millis(20));
    }

    // What's drawn right after each switch, before either host sends anything more.
    let window = h.window;
    let waits: Vec<bool> = [1, 0, 1, 0]
        .into_iter()
        .map(|host| {
            h.cx.update(|cx| {
                window
                    .update(cx, |ws, _, cx| ws.switch_host(host, cx))
                    .unwrap()
            });
            h.workspace(|ws| {
                assert_eq!(ws.active, host);
                ws.waiting_for_tab()
            })
        })
        .collect();
    println!("loading card after each switch: {waits:?}");
    assert_eq!(waits, [false; 4]);
}
