//! The buttons at the end of the sidebar's rows. They take no room until the pointer is on the
//! row, so its status sits at the row's end, then slide in and move the status over.
use super::{Workspace, motion::HoverFade};
use crate::ui::components::SMALL_ICON_BUTTON_WIDTH;
use gpui::{App, Context, Div, Stateful, Window, div, prelude::*, px};
use std::time::Instant;

/// The room a row leaves between what's last in it and its buttons while they're hidden,
/// on top of the row's own padding.
pub(super) const REST_GAP: f32 = 4.;

/// How a row lays out its buttons.
#[derive(Clone, Copy)]
pub(super) struct RowEnd {
    /// The row's gap between its elements.
    pub gap: f32,
    /// Keep the buttons' room while they're hidden: a row as wide as its contents would
    /// otherwise push its neighbors along under the pointer.
    pub reserve: bool,
}

impl Workspace {
    /// Have `row` slide its buttons in while the pointer is on it.
    pub(super) fn track_row_hover(
        &self,
        row: Stateful<Div>,
        key: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        row.on_hover(cx.listener(move |ws, over: &bool, _, cx| ws.hover_row(&key, *over, cx)))
    }

    fn hover_row(&mut self, key: &str, over: bool, cx: &mut Context<Self>) {
        let now = Instant::now();
        let from = self.row_level(key, cx).0;
        // The pointer is on one row at a time, and one that goes from under it never hears it
        // leave.
        self.row_hovers.retain(|_, hover| !(over && hover.over));
        self.row_hovers.insert(
            key.to_owned(),
            HoverFade {
                over,
                from,
                started: now,
            },
        );
        cx.notify();
    }

    fn row_level(&self, key: &str, cx: &App) -> (f32, bool) {
        self.hover_level(self.row_hovers.get(key).copied(), cx)
    }

    /// The buttons at the end of the row tracked as `key`, as far in as they are now.
    pub(super) fn row_actions<E: IntoElement>(
        &self,
        key: &str,
        end: RowEnd,
        buttons: impl IntoIterator<Item = E>,
        window: &Window,
        cx: &App,
    ) -> Div {
        let (shown, moving) = self.row_level(key, cx);
        if moving {
            window.request_animation_frame();
        }
        // Nothing else reacts to the pointer while a row is dragged.
        let shown = if self.dragging().is_some() { 0. } else { shown };
        let buttons: Vec<_> = buttons
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect();
        let full = buttons.len() as f32 * SMALL_ICON_BUTTON_WIDTH;
        let room = if end.reserve { 1. } else { shown };
        div()
            .flex_none()
            .w(px(full * room))
            .ml(px((REST_GAP - end.gap) * (1. - room)))
            .overflow_hidden()
            .opacity(shown)
            .when(shown == 0., |d| d.invisible())
            .child(div().flex().w(px(full)).children(buttons))
    }
}
