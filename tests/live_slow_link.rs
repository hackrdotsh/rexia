//! Mouse input over a slow connection, against a real Rex server named by
//! REXIA_TEST_SERVER (a Unix socket): a program that follows the mouse hears every click,
//! key and scrolled line in order, and moving the pointer doesn't hold them up.
mod common;

use common::{Harness, Sessions, focused_text};
use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput,
    Point, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px,
};
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

/// How long the link takes each way.
const DELAY: Duration = Duration::from_millis(100);

/// Carry bytes one way, each arriving `DELAY` after it was sent, however many are under way.
fn carry(mut from: UnixStream, mut to: UnixStream) {
    let (sender, receiver) = mpsc::channel::<(Instant, Vec<u8>)>();
    std::thread::spawn(move || {
        for (due, bytes) in receiver {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            if to.write_all(&bytes).is_err() {
                break;
            }
        }
        let _ = to.shutdown(std::net::Shutdown::Both);
    });
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            if sender
                .send((Instant::now() + DELAY, buffer[..read].to_vec()))
                .is_err()
            {
                break;
            }
        }
    });
}

/// Listen at `path` and pass connections on to `server`, slowly.
fn slow_link(path: &Path, server: String) {
    let listener = UnixListener::bind(path).unwrap();
    std::thread::spawn(move || {
        for near in listener.incoming().flatten() {
            let far = UnixStream::connect(&server).unwrap();
            carry(near.try_clone().unwrap(), far.try_clone().unwrap());
            carry(far, near);
        }
    });
}

fn moved(h: &mut Harness, to: Point<Pixels>) {
    h.input(PlatformInput::MouseMove(MouseMoveEvent {
        position: to,
        pressed_button: None,
        modifiers: Modifiers::default(),
    }));
}

fn click(h: &mut Harness, at: Point<Pixels>) {
    h.input(PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    }));
    h.input(PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
    }));
}

fn scroll_down(h: &mut Harness, at: Point<Pixels>) {
    h.input(PlatformInput::Scroll(ScrollEvent {
        position: at,
        delta: ScrollDelta::Lines(point(0., -1.)),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        source: ScrollSource::Pointer,
    }));
}

/// SGR mouse reports in `log`, as button code, column and whether it's a press or motion;
/// typed text comes through as itself with no column.
fn reports(log: &str) -> Vec<(String, u16, bool)> {
    let mut found = Vec::new();
    let mut rest = log;
    while !rest.is_empty() {
        if let Some(report) = rest.strip_prefix("\x1b[<") {
            let Some(end) = report.find(['M', 'm']) else {
                break;
            };
            let mut fields = report[..end].split(';');
            let code = fields.next().unwrap().to_owned();
            let column = fields.next().unwrap().parse().unwrap();
            found.push((code, column, report.as_bytes()[end] == b'M'));
            rest = &report[end + 1..];
        } else {
            let c = rest.chars().next().unwrap();
            found.push((c.to_string(), 0, true));
            rest = &rest[c.len_utf8()..];
        }
    }
    found
}

#[test]
fn the_mouse_stays_quick_over_a_slow_link() {
    let Some(address) = common::server() else {
        return;
    };
    let socket = address.trim_start_matches("unix://").to_owned();
    let dir = std::env::temp_dir().join(format!("rexia-slow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (link, log) = (dir.join("rex.sock"), dir.join("log"));
    slow_link(&link, socket);

    let control = common::connect(&address);
    let sessions = Sessions::create(&control, "rexia-slow-link");
    let mut h = Harness::open(
        &format!("unix://{}", link.display()),
        &sessions.ids[0],
        1280.,
        800.,
    );
    h.wait("a prompt", |m| {
        (!focused_text(m).trim().is_empty()).then_some(())
    });
    // Record everything the program hears, with all pointer motion reported. The login
    // shell may not be a POSIX one.
    h.type_text(&format!(
        "sh -c 'stty raw -echo; printf \"\\033[?1049h\\033[?1003h\\033[?1006h\"; exec cat > {}'",
        log.display()
    ));
    h.press("enter");
    h.wait("the program to follow the mouse", |m| {
        let block = m.view()?.active_window()?.focused_block_id.clone()?;
        let frame = m.panes.get(&block)?.snapshot().frame?;
        frame.mouse_tracking.then_some(())
    });

    let (y, start) = (px(400.), px(600.));
    let started = Instant::now();
    for step in 0..300 {
        moved(&mut h, point(start + px(step as f32), y));
    }
    for _ in 0..3 {
        scroll_down(&mut h, point(px(700.), y));
    }
    for _ in 0..2 {
        scroll_down(&mut h, point(px(1000.), y));
    }
    click(&mut h, point(px(800.), y));
    h.press("z");
    let sent = Instant::now();

    let heard = loop {
        h.pump();
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let heard = reports(&text);
        if heard.last().is_some_and(|(code, ..)| code == "z") {
            break heard;
        }
        assert!(
            sent.elapsed() < Duration::from_secs(10),
            "the key never arrived: {heard:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    };
    let wait = sent.elapsed();
    println!(
        "sent for {:?}, last key heard after {wait:?}, {} reports",
        sent - started,
        heard.len()
    );
    assert!(wait < DELAY * 5, "the key waited {wait:?} behind the mouse");

    let wheel: Vec<u16> = heard
        .iter()
        .filter(|(code, ..)| code == "65")
        .map(|(_, column, _)| *column)
        .collect();
    assert_eq!(wheel.len(), 5, "every scrolled line: {heard:?}");
    assert!(
        wheel[0] == wheel[2] && wheel[2] < wheel[3] && wheel[3] == wheel[4],
        "each over its own cell, in order: {wheel:?}"
    );
    let tail: Vec<_> = heard[heard.len() - 3..]
        .iter()
        .map(|(code, _, down)| (code.as_str(), *down))
        .collect();
    assert_eq!(tail, [("0", true), ("0", false), ("z", true)]);
    let motions: Vec<u16> = heard
        .iter()
        .filter(|(code, ..)| code == "35")
        .map(|(_, column, _)| *column)
        .collect();
    assert!(!motions.is_empty(), "the program follows the pointer");
    assert!(
        motions.windows(2).all(|pair| pair[0] < pair[1]),
        "no cell is reported twice: {motions:?}"
    );
    drop(sessions);
    let _ = std::fs::remove_dir_all(dir);
}
