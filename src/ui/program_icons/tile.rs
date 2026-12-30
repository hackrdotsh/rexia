//! Program logos on wide squircle tiles, with a light gradient and a bloom around the logo.
//! Tiles are drawn here rather than from GPUI's shapes, which have no squircle or blur.
use crate::ui::text_color::luminance;
use gpui::{AnyElement, IntoElement, RenderImage, img, prelude::*, px};
use resvg::{tiny_skia, usvg};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// A tile's width over its height.
const RATIO: f32 = 1.35;
/// The superellipse's exponent: 2 is an ellipse, and higher is closer to a rectangle.
const SQUIRCLE: f32 = 4.5;
/// How far the gradient goes toward white at the top and black at the bottom.
const GRADIENT: f32 = 0.12;
/// The least Oklab lightness a tile starts from. A gradient on black wouldn't show.
const MIN_LIGHTNESS: f32 = 0.22;
/// Blur radii, as fractions of the tile's height.
const BLOOM_BLUR: f32 = 0.045;
const HALO_BLUR: f32 = 0.13;
/// The heights where a tile is drawn wholly as a small one, and wholly as a large one.
const SMALL: f32 = 16.;
const LARGE: f32 = 32.;
/// Tiles are drawn this many times larger than they show, so they stay smooth between pixels.
const OVERSAMPLE: f32 = 2.;
/// Shell tiles follow their pane's colors, which programs can change endlessly.
const CACHE_LIMIT: usize = 512;

type Rgb = [f32; 3];

pub fn foreground(background: u32) -> u32 {
    let brightness = luminance(background);
    // Prefer a light logomark when it meets non-text contrast; use black on pale fills.
    if 1.05 / (brightness + 0.05) >= 3.0 {
        0xffffff
    } else {
        0x000000
    }
}

/// The width of a tile `height` tall.
pub const fn width(height: f32) -> f32 {
    height * RATIO
}

/// How a tile's logo and light change with its size. At a few pixels, a logo needs the
/// tile's room and a glow only blurs it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Detail {
    /// The most of the tile's height that a logo's width and height take.
    logo_width: f32,
    logo_height: f32,
    bloom: f32,
    halo: f32,
}

impl Detail {
    /// From 0 for a small tile to 100 for a large one, `height` tall on screen.
    fn level(height: f32) -> u8 {
        (((height - SMALL) / (LARGE - SMALL)).clamp(0., 1.) * 100.).round() as u8
    }

    fn at(level: u8) -> Self {
        let between = |small: f32, large: f32| small + (large - small) * f32::from(level) / 100.;
        Self {
            logo_width: between(0.8, 0.63),
            logo_height: between(0.66, 0.42),
            bloom: between(0.2, 0.75),
            halo: between(0.5, 1.),
        }
    }
}

/// The tile in front of another one, which hides part of it.
#[derive(Clone, Copy, Debug)]
pub struct Front {
    pub height: f32,
    /// How far its center is to the right of the other tile's, negative when it's left.
    pub offset: f32,
    /// The space to leave between the two.
    pub gap: f32,
}

pub fn render(name: &'static str, height: f32, background: u32, ink: Option<u32>) -> AnyElement {
    render_behind(name, height, background, ink, None)
}

/// A tile without the part `front` hides, so what's under both shows in the gap.
pub fn render_behind(
    name: &'static str,
    height: f32,
    background: u32,
    ink: Option<u32>,
    front: Option<Front>,
) -> AnyElement {
    let ink = ink.unwrap_or_else(|| foreground(background));
    img(move |window: &mut gpui::Window, _: &mut gpui::App| {
        let scale = window.scale_factor() * OVERSAMPLE;
        let pixels = |length: f32| (length * scale).round() as i32;
        let key = Key {
            name,
            background,
            ink,
            height: (height * scale).round() as u32,
            detail: Detail::level(height),
            front: front.map(|front| {
                let sides = |length: f32| pixels(length + 2. * front.gap);
                [
                    sides(width(front.height)),
                    sides(front.height),
                    pixels(front.offset),
                ]
            }),
        };
        cached(key).map(Ok)
    })
    .flex_none()
    .w(px(width(height)))
    .h(px(height))
    .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    name: &'static str,
    background: u32,
    ink: u32,
    /// In drawn pixels, as are the lengths below.
    height: u32,
    /// Its [`Detail`]'s level.
    detail: u8,
    /// The width, height and offset of the shape to cut out, gap included.
    front: Option<[i32; 3]>,
}

fn cached(key: Key) -> Option<Arc<RenderImage>> {
    thread_local! {
        static TILES: RefCell<HashMap<Key, Option<Arc<RenderImage>>>> = RefCell::default();
    }
    TILES.with_borrow_mut(|tiles| {
        if tiles.len() >= CACHE_LIMIT && !tiles.contains_key(&key) {
            tiles.clear();
        }
        tiles.entry(key).or_insert_with(|| draw(key)).clone()
    })
}

fn draw(key: Key) -> Option<Arc<RenderImage>> {
    let height = key.height.max(1);
    let width = width(height as f32).round() as u32;
    let detail = Detail::at(key.detail);
    let logo = Logo::load(key.name)?.mask(width, height, detail)?;
    let tall = height as f32;
    let bloom = blur(&logo, width as usize, tall * BLOOM_BLUR);
    let halo = blur(&logo, width as usize, tall * HALO_BLUR);

    let [lightness, a, b] = to_oklab(rgb(key.background));
    let back = from_oklab([lightness.max(MIN_LIGHTNESS), a, b]);
    let top = mix(back, [1.; 3], GRADIENT);
    let bottom = mix(back, [0.; 3], GRADIENT);
    let bloom_color = mix(back, [1.; 3], 0.75);
    let halo_color = brighter(back);

    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let gradient = mix(top, bottom, (y as f32 + 0.5) / tall);
        for x in 0..width {
            let index = (y * width + x) as usize;
            let mut lit = over(gradient, halo_color, halo[index] * detail.halo);
            lit = over(lit, bloom_color, bloom[index] * detail.bloom);
            lit = over(lit, rgb(key.ink), logo[index]);
            let [r, g, b] = lit.map(byte);
            let (across, down) = (x as f32 - width as f32 / 2., y as f32 - tall / 2.);
            let mut covered = coverage(across, down, width as f32, tall);
            if let Some([front_width, front_height, offset]) = key.front {
                let across = across - offset as f32;
                covered *= 1. - coverage(across, down, front_width as f32, front_height as f32);
            }
            pixels.extend_from_slice(&[b, g, r, byte(covered)]);
        }
    }
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// How much of a pixel a squircle covers. `across` and `down` lead from the squircle's
/// center to the pixel's top left corner.
fn coverage(across: f32, down: f32, width: f32, height: f32) -> f32 {
    const STEPS: u32 = 4;
    let distance = |from: f32, step: u32, length: f32| {
        let at = from + (step as f32 + 0.5) / STEPS as f32;
        (at.abs() / (length / 2.)).powf(SQUIRCLE)
    };
    let covered = (0..STEPS * STEPS)
        .filter(|step| {
            distance(across, step % STEPS, width) + distance(down, step / STEPS, height) <= 1.
        })
        .count();
    covered as f32 / (STEPS * STEPS) as f32
}

/// A program's logo and where its ink is, so logos with different margins look one size.
struct Logo {
    tree: usvg::Tree,
    /// The ink's center and size, in the logo's own units.
    center: (f32, f32),
    size: (f32, f32),
    /// The side of the square that shows the ink, larger for logos that look heavy.
    side: f32,
}

impl Logo {
    fn load(name: &str) -> Option<Self> {
        const PIXELS: u32 = 256;
        /// A full square looks larger than a circle or a thin logo of the same width.
        const SQUARE_SCALE: f32 = 0.86;

        let svg = super::by_icon(name)?.svg;
        let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
        let unit = tree.size().width().max(tree.size().height()) / PIXELS as f32;
        let mut pixmap = tiny_skia::Pixmap::new(PIXELS, PIXELS)?;
        let transform = tiny_skia::Transform::from_scale(1. / unit, 1. / unit);
        resvg::render(&tree, transform, &mut pixmap.as_mut());

        let (mut left, mut top, mut right, mut bottom) = (PIXELS, PIXELS, 0, 0);
        let mut inked = 0u32;
        for (index, pixel) in (0u32..).zip(pixmap.pixels()) {
            if pixel.alpha() > 127 {
                let (x, y) = (index % PIXELS, index / PIXELS);
                (left, top) = (left.min(x), top.min(y));
                (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
                inked += 1;
            }
        }
        if inked == 0 {
            return None;
        }
        let (width, height) = ((right - left) as f32, (bottom - top) as f32);
        let longer = width.max(height);
        let fullness = inked as f32 / (longer * longer);
        let side = longer / (SQUARE_SCALE / fullness.sqrt()).min(1.);
        Some(Self {
            tree,
            center: (
                (left + right) as f32 / 2. * unit,
                (top + bottom) as f32 / 2. * unit,
            ),
            size: (width * unit, height * unit),
            side: side * unit,
        })
    }

    /// The logo's coverage of each pixel of a tile. Logos much wider than they are tall grow
    /// into its width.
    fn mask(&self, width: u32, height: u32, detail: Detail) -> Option<Vec<f32>> {
        let (ink_width, ink_height) = (self.size.0 / self.side, self.size.1 / self.side);
        let by_width = detail.logo_width / ink_width;
        let by_height = (0.35 / ink_height).max(detail.logo_height);
        let scale = by_width.min(by_height) * height as f32 / self.side;
        let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
        let transform = tiny_skia::Transform::from_row(
            scale,
            0.,
            0.,
            scale,
            width as f32 / 2. - self.center.0 * scale,
            height as f32 / 2. - self.center.1 * scale,
        );
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        let alpha = |pixel: &tiny_skia::PremultipliedColorU8| f32::from(pixel.alpha()) / 255.;
        Some(pixmap.pixels().iter().map(alpha).collect())
    }
}

/// A Gaussian blur of a mask `width` across, with nothing beyond its edges.
fn blur(mask: &[f32], width: usize, radius: f32) -> Vec<f32> {
    let reach = (radius * 3.).ceil() as isize;
    let mut kernel: Vec<f32> = (-reach..=reach)
        .map(|at| (-((at * at) as f32) / (2. * radius * radius)).exp())
        .collect();
    let total: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|weight| *weight /= total);

    let height = mask.len() / width;
    let pass = |source: &[f32], (dx, dy): (isize, isize)| -> Vec<f32> {
        let at = |x: isize, y: isize| {
            let within = x >= 0 && y >= 0 && x < width as isize && y < height as isize;
            if within {
                source[y as usize * width + x as usize]
            } else {
                0.
            }
        };
        (0..source.len())
            .map(|index| {
                let (x, y) = ((index % width) as isize, (index / width) as isize);
                (-reach..=reach)
                    .zip(&kernel)
                    .map(|(step, weight)| at(x + dx * step, y + dy * step) * weight)
                    .sum()
            })
            .collect()
    };
    pass(&pass(mask, (1, 0)), (0, 1))
}

fn rgb(color: u32) -> Rgb {
    [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32 / 255.)
}

fn byte(value: f32) -> u8 {
    (value.clamp(0., 1.) * 255.).round() as u8
}

fn over(under: Rgb, color: Rgb, alpha: f32) -> Rgb {
    [0, 1, 2].map(|i| under[i] + (color[i] - under[i]) * alpha)
}

/// `from`, moved `amount` of the way to `to` in Oklab.
fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    from_oklab(over(to_oklab(from), to_oklab(to), amount))
}

/// The halo's color: `color`, lighter and more vivid.
fn brighter(color: Rgb) -> Rgb {
    let [lightness, a, b] = to_oklab(color);
    from_oklab([lightness + 0.26, a * 1.25, b * 1.25]).map(|channel| channel * 1.15)
}

fn to_oklab(color: Rgb) -> [f32; 3] {
    let [r, g, b] = color.map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_oklab([lightness, a, b]: [f32; 3]) -> Rgb {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
    .map(|c| {
        let c = c.clamp(0., 1.);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_foreground_contrasts_with_flat_backgrounds() {
        for program in super::super::PROGRAMS
            .iter()
            .filter(|program| !program.is_shell())
        {
            let a = luminance(program.background);
            let b = luminance(
                program
                    .foreground
                    .unwrap_or_else(|| foreground(program.background)),
            );
            assert!(
                (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.0,
                "{}",
                program.id
            );
        }
    }

    #[test]
    fn every_logo_draws_inside_its_tile() {
        let (width, height) = (108, 80);
        let details = [Detail::at(0), Detail::at(100)];
        let every = super::super::PROGRAMS.iter();
        for (program, detail) in every.flat_map(|p| details.map(|detail| (p, detail))) {
            let mask = Logo::load(program.icon)
                .and_then(|logo| logo.mask(width, height, detail))
                .unwrap_or_else(|| panic!("{} doesn't draw", program.id));
            assert!(mask.iter().any(|alpha| *alpha > 0.5), "{}", program.id);
            for (index, alpha) in (0u32..).zip(&mask) {
                let (x, y) = (index % width, index / width);
                let margin = x < 8 || y < 8 || x >= width - 8 || y >= height - 8;
                assert!(!margin || *alpha < 0.05, "{} reaches its edge", program.id);
            }
        }
    }

    #[test]
    fn every_logo_is_white() {
        for program in super::super::PROGRAMS.iter().filter(|p| !p.is_shell()) {
            let ink = program
                .foreground
                .unwrap_or_else(|| foreground(program.background));
            assert_eq!(ink, 0xffffff, "{}", program.id);
        }
    }

    #[test]
    fn black_tiles_still_show_their_gradient() {
        let key = Key {
            name: "programs/shell",
            background: 0x000000,
            ink: 0xffffff,
            height: 40,
            detail: Detail::level(20.),
            front: None,
        };
        let tile = draw(key).unwrap();
        let (width, bytes) = (54, tile.as_bytes(0).unwrap());
        let blue = |y: usize| bytes[(y * width + width / 2) * 4];
        assert!(blue(3) > blue(36) + 15, "{} to {}", blue(3), blue(36));
    }

    #[test]
    fn oklab_round_trips() {
        for color in [0x000000, 0xffffff, 0xb96246, 0x2496ed, 0x112233] {
            let back = from_oklab(to_oklab(rgb(color))).map(byte);
            assert_eq!(back, rgb(color).map(byte), "{color:06x}");
        }
    }
}
