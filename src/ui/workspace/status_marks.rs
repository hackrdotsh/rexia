//! What a program's status looks like, in the chosen style: beside text, and on the corner of
//! an icon.
use super::{state_color, status_motion::StatusMotion};
use crate::{
    rex::activity::{BlockedKind, ProgramState},
    settings::{StatusStyle, TabStatusPosition},
    ui::{
        components::{dot, tooltip},
        icons::icon,
        theme::Theme,
    },
};
use gpui::{AnyElement, Div, Hsla, SharedString, Transformation, div, prelude::*, px};

/// A status and its word.
pub type Mark = (ProgramState, &'static str);

/// Across a mark beside text, whatever its status, so the text doesn't move when it changes.
const INLINE_SIZE: f32 = 14.;
const INLINE_DONUT: f32 = 11.;
const INLINE_CIRCLE: f32 = 9.;
const INLINE_DOT: f32 = 7.;
/// Across a mark on an icon's corner, without the ring that sets it off from the icon.
const CORNER_DONUT: f32 = 8.;
const CORNER_DOT: f32 = 5.;
const CORNER_ICON: f32 = 10.;
/// Larger, as it has no disc to fill out its shape.
const CORNER_PLAIN_ICON: f32 = 12.;
const RING: f32 = 1.5;

/// The glyph on a status's icon; none for one that isn't drawn as an icon.
pub(super) fn glyph((state, word): Mark) -> Option<&'static str> {
    match state {
        ProgramState::Idle | ProgramState::Working => None,
        ProgramState::Done => Some("status-check"),
        ProgramState::Error => Some("status-alert"),
        ProgramState::Blocked if word == BlockedKind::Permission.label() => Some("status-lock"),
        ProgramState::Blocked if word == BlockedKind::Auth.label() => Some("status-key"),
        ProgramState::Blocked => Some("status-question"),
    }
}

/// Whether a status waits on the user, and so hops now and then.
fn waits(state: ProgramState) -> bool {
    matches!(state, ProgramState::Blocked | ProgramState::Error)
}

/// A turning donut `size` across.
fn donut(size: f32, tint: Hsla, motion: &StatusMotion) -> impl IntoElement {
    let turn = motion.donut_turn().unwrap_or_default();
    icon("donut")
        .size(px(size))
        .text_color(tint)
        .with_transformation(Transformation::rotate(gpui::radians(
            turn * std::f32::consts::TAU,
        )))
}

/// Three dots that light in turn.
fn dots(size: f32, gap: f32, tint: Hsla, motion: &StatusMotion) -> Div {
    let dots = (0..3).map(|index| {
        let opacity = motion.dot_opacity(index).unwrap_or(0.6);
        dot(tint, size).opacity(opacity)
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(gap))
        .children(dots)
}

/// `name` in a square `size` across: cut into a disc of `tint` in `ink`, or by itself in
/// `tint` when `style` has no disc. None for a style without icons.
fn glyph_mark(
    name: &'static str,
    style: StatusStyle,
    size: f32,
    tint: Hsla,
    ink: Hsla,
) -> Option<Div> {
    match style {
        StatusStyle::Icons => Some(disc(name, size, tint, ink)),
        StatusStyle::PlainIcons => {
            let glyph = icon(name).size(px(size)).text_color(tint);
            Some(div().flex_none().size(px(size)).child(glyph))
        }
        StatusStyle::Circles | StatusStyle::Dots => None,
    }
}

/// `name` cut into a disc of `tint`, in `ink`.
fn disc(name: &'static str, size: f32, tint: Hsla, ink: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .bg(tint)
        .child(icon(name).size(px(size * 0.76)).text_color(ink))
}

/// A mark beside text, with its word if Labels is on. On a row filled with a color of its own, `on` is that fill and the
/// color to draw in over it.
pub(super) fn beside_text(
    mark: Mark,
    on: Option<(Hsla, Hsla)>,
    motion: &StatusMotion,
    theme: &Theme,
) -> AnyElement {
    let (state, word) = mark;
    let (ink, tint) = on.unwrap_or((theme.background, state_color(state, theme)));
    let hop = waits(state).then(|| motion.hop()).flatten();
    let sign = match (motion.style, state) {
        (StatusStyle::Circles, ProgramState::Working) => {
            donut(INLINE_DONUT, tint, motion).into_any_element()
        }
        (_, ProgramState::Working) => {
            let tint = on.map_or(theme.text, |(_, tint)| tint);
            dots(4., 2.5, tint, motion).px(px(2.)).into_any_element()
        }
        (StatusStyle::Circles, _) => dot(tint, INLINE_CIRCLE).into_any_element(),
        (style, _) => glyph(mark)
            .and_then(|name| glyph_mark(name, style, INLINE_SIZE, tint, ink))
            .unwrap_or_else(|| dot(tint, INLINE_DOT))
            .into_any_element(),
    };
    // Its motion says a program is working.
    let labeled = motion.labels && !matches!(state, ProgramState::Working | ProgramState::Idle);
    let holder = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .when_some(hop, |d, hop| d.top(px(-hop)))
        .child(sign);
    if labeled {
        return holder
            // A glyph without a disc has space of its own around it.
            .gap(px(match motion.style {
                StatusStyle::PlainIcons => 2.,
                _ => 4.,
            }))
            .child(div().text_size(px(11.)).text_color(tint).child(word))
            .into_any_element();
    }
    holder
        .id(SharedString::from(format!("status-{word}")))
        .justify_center()
        .min_w(px(INLINE_SIZE))
        .h(px(INLINE_SIZE))
        // Nothing else says what the mark means.
        .tooltip(tooltip(word, None))
        .into_any_element()
}

/// Split a tab's status into the mark on its icon and the one at the end of its row, of which
/// it has one at most.
pub(super) fn on_tab(
    mark: Option<Mark>,
    position: TabStatusPosition,
) -> (Option<Mark>, Option<Mark>) {
    let mark = mark.filter(|(state, _)| *state != ProgramState::Idle);
    match position {
        TabStatusPosition::Icon => (mark, None),
        TabStatusPosition::Right => (None, mark),
    }
}

/// The sign before a status that's spelled out in a line of its own.
pub(super) fn sign(mark: Mark, style: StatusStyle, theme: &Theme) -> Div {
    let tint = state_color(mark.0, theme);
    glyph(mark)
        .and_then(|name| glyph_mark(name, style, 12., tint, theme.background))
        .unwrap_or_else(|| dot(tint, 6.))
}

/// Marks an icon `size` wide with a program's status on its corner, with a hop now and then
/// while it waits. `ring` is the color behind the icon, which sets the mark off from it.
/// `holder` must be `relative`, with the icon at its top left.
pub fn on_corner(
    holder: Div,
    size: f32,
    mark: Option<Mark>,
    ring: Hsla,
    motion: &StatusMotion,
    theme: &Theme,
) -> Div {
    let Some(mark) = mark.filter(|(state, _)| *state != ProgramState::Idle) else {
        return holder;
    };
    let (state, _) = mark;
    let tint = state_color(state, theme);
    // Every mark shares a center, just inside the icon's top right corner.
    let place = |width: f32, height: f32| {
        div()
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .top(px(1.5 - height / 2.))
            .left(px(size - 1.5 - width / 2.))
            .w(px(width))
            .h(px(height))
            .rounded_full()
            .bg(ring)
    };
    let around = |edge: f32| place(edge + 2. * RING, edge + 2. * RING);
    let hop = waits(state).then(|| motion.hop()).flatten();
    let drawn = match (state, motion.style) {
        (ProgramState::Working, StatusStyle::Icons | StatusStyle::PlainIcons) => {
            place(16., 8.).child(dots(3.5, 1., tint, motion))
        }
        (ProgramState::Working, _) => around(CORNER_DONUT).child(donut(CORNER_DONUT, tint, motion)),
        (_, style) => {
            let size = match style {
                StatusStyle::PlainIcons => CORNER_PLAIN_ICON,
                _ => CORNER_ICON,
            };
            match glyph(mark).and_then(|name| glyph_mark(name, style, size, tint, ring)) {
                Some(sign) => around(CORNER_ICON).child(sign),
                None => around(CORNER_DOT).child(dot(tint, CORNER_DOT)),
            }
        }
    };
    holder
        .child(drawn)
        .when_some(hop, |holder, hop| holder.top(px(-hop)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_status_has_its_own_glyph() {
        let blocked = |word| glyph((ProgramState::Blocked, word));
        assert_eq!(glyph((ProgramState::Done, "Done")), Some("status-check"));
        assert_eq!(glyph((ProgramState::Error, "Error")), Some("status-alert"));
        assert_eq!(
            blocked(BlockedKind::Question.label()),
            Some("status-question")
        );
        assert_eq!(blocked("Needs input"), Some("status-question"));
        assert_eq!(
            blocked(BlockedKind::Permission.label()),
            Some("status-lock")
        );
        assert_eq!(blocked(BlockedKind::Auth.label()), Some("status-key"));
        assert_eq!(glyph((ProgramState::Working, "Working")), None);
    }
}
