//! The first icon stays whole; later icons peek out behind it in narrow strips.
mod common;

use gpui::{
    Bounds, Context, HeadlessAppContext, IntoElement, Pixels, Render, Window, canvas, div,
    prelude::*, px, size,
};
use rexia::{
    settings::ShellIconTheme,
    ui::{
        icons::Assets,
        theme::{Theme, color},
        titles::Program,
        workspace::tab_icons::{TabIcon, render_icons},
    },
};
use std::sync::Arc;

const TILE: f32 = 40.;
const WIDTH: f32 = TILE * 1.35;
const COLORS: [u32; 5] = [0xd03030, 0x20b060, 0x2060e0, 0xe09020, 0xb040c0];

struct Stacks {
    bounds: Vec<Option<Bounds<Pixels>>>,
}

impl Render for Stacks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::from_noctalia(&Default::default());
        let mut page = div().size_full().relative().bg(color(0x102030));
        for row in 0..10 {
            let count = row % 5 + 1;
            let colored = row < 5;
            let items: Vec<_> = COLORS[..count]
                .iter()
                .map(|bg| TabIcon {
                    program: Program::Shell,
                    colored,
                    terminal_colors: Some((0xffffff, *bg)),
                })
                .collect();
            let entity = cx.entity();
            let tracker = canvas(
                move |bounds, _, cx| {
                    entity.update(cx, |gallery, _| gallery.bounds[row] = Some(bounds));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();
            page = page.child(
                div()
                    .absolute()
                    .left(px(12.))
                    .top(px(row as f32 * 48. + 8.))
                    .flex()
                    .child(
                        div()
                            .flex_none()
                            .relative()
                            .children(render_icons(
                                &items,
                                ShellIconTheme::Default,
                                color(0xffffff),
                                TILE - 1.5,
                                &theme,
                            ))
                            .child(tracker),
                    ),
            );
        }
        page
    }
}

#[test]
fn icon_stacks_keep_the_front_whole_and_show_small_rear_slices() {
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("DM Sans")),
        Arc::new(Assets),
        gpui_platform::current_headless_renderer,
    );
    let window = cx
        .open_window(size(px(280.), px(488.)), |_, cx| {
            cx.new(|_| Stacks {
                bounds: vec![None; 10],
            })
        })
        .unwrap();
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).unwrap();
    let scale = image.width() as f32 / 280.;
    let bounds = cx.update(|cx| window.read(cx).unwrap().bounds.clone());
    let pixel = |row: usize, x: f32, y: f32| {
        let at = bounds[row].unwrap().origin;
        image
            .get_pixel(
                ((f32::from(at.x) + x) * scale) as u32,
                ((f32::from(at.y) + y) * scale) as u32,
            )
            .0
    };
    let rgb = |color: u32| [(color >> 16) as u8, (color >> 8) as u8, color as u8, 255];
    let near = |actual: [u8; 4], expected: u32| {
        let expected = rgb(expected);
        actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.abs_diff(b) <= 24)
    };
    let middle = TILE / 2.;
    assert!(
        near(pixel(2, WIDTH - 4., middle), COLORS[0]),
        "the first icon is in front"
    );
    let reveal = |index: usize| match index {
        0 => 0.,
        _ => WIDTH * (0.185 + (index - 1) as f32 * 0.15),
    };
    for (row, bounds) in bounds.iter().enumerate() {
        let expected = WIDTH + reveal(row % 5);
        assert!(
            (f32::from(bounds.unwrap().size.width) - expected).abs() <= 0.5,
            "row {row}: expected stack width {expected}, got {bounds:?}"
        );
    }
    for (index, color) in COLORS.iter().enumerate().skip(1) {
        let edge = WIDTH + reveal(index);
        let shown = pixel(index, edge - 3., middle);
        assert!(near(shown, *color), "icon {index} shows {shown:?}");
        let above = pixel(index, edge - 3., TILE * 0.05 * index as f32 - 1.);
        assert!(near(above, 0x102030), "icon {index} is too tall: {above:?}");
    }
    assert!(
        near(pixel(1, WIDTH + 0.5, middle), 0x102030),
        "a gap separates the front icon from the one behind it"
    );
    // Transparent monochrome glyphs must not show through the leading icon either.
    for row in 6..10 {
        for y in 5..35 {
            for x in 5..49 {
                assert_eq!(
                    pixel(row, x as f32, y as f32),
                    pixel(5, x as f32, y as f32),
                    "rear glyph leaked into the front at {x},{y}"
                );
            }
        }
    }
    let path = common::shot_dir().join("tab-icon-overlap.png");
    image.save(&path).unwrap();
    println!("saved {}", path.display());
}
