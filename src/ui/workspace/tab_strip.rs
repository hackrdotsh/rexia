//! The tabs above the panes, when the sidebar down a side lists sessions only, as herdr
//! lays them out: the selected session's name, which opens Switch Session, its tabs across
//! one row that scrolls sideways, and New Tab. The tabs are the sidebar's own tab rows, so
//! they select, close, drag and open their menus and hover cards the same way. The strip is
//! always there, or, on hover, floats down over the panes when the pointer nears their top.
use super::{SIDEBAR_HOVER, Workspace, motion, overlay, reveal::Slide};
use crate::{
    rex::host::HostModel,
    settings::SidebarBehavior,
    ui::{components::small_icon_button, theme::Theme},
};
use gpui::{AnimationExt as _, AnyElement, Context, Pixels, Point, Window, div, prelude::*, px};
use std::time::Duration;

/// How far past the floating strip the pointer can stray before it hides.
const SLACK: f32 = 12.;

impl Workspace {
    /// The tab strip floats over the panes, shown when the pointer nears their top.
    pub(super) fn tab_strip_floats(&self) -> bool {
        self.tabs_above() && self.settings.interface.tab_strip_behavior != SidebarBehavior::Always
    }

    /// Whether the floating tab strip is showing, for tests.
    pub fn tab_strip_revealed(&self) -> bool {
        self.reveal.strip
    }

    /// The floating strip is drawn: showing, or still sliding away.
    pub(super) fn tab_strip_drawn(&self) -> bool {
        self.reveal.strip
            || self
                .reveal
                .strip_slide
                .is_some_and(|slide| !slide.showing && slide.running())
    }

    /// The pointer is where the floating strip rests, or near it.
    fn pointer_on_strip(&self, at: Point<Pixels>) -> bool {
        let area = self.area;
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        let (left, top) = (f32::from(area.left()), f32::from(area.top()));
        let right = f32::from(area.right());
        x >= left && x <= right && y >= top - SLACK && y <= top + self.sidebar_bar_height() + SLACK
    }

    /// Something in the floating strip is in use, so it stays while the pointer is away.
    fn strip_held(&self) -> bool {
        self.moving.is_some()
            || self.context_menu.is_some()
            || self
                .reveal
                .strip_slide
                .is_some_and(|slide| slide.showing && slide.running())
    }

    /// The pointer moved: near the panes' top, a strip shown on hover floats in; once the
    /// pointer leaves it, it goes.
    pub(super) fn track_strip_pointer(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.tab_strip_floats() {
            if self.reveal.strip {
                self.reveal.strip = false;
                self.reveal.strip_slide = None;
                cx.notify();
            }
            return;
        }
        if self.reveal.strip {
            if !self.pointer_on_strip(at) && !self.strip_held() {
                self.set_strip(false, cx);
            }
            return;
        }
        let area = self.area;
        let near = f32::from(at.y - area.top());
        let reach = self.settings.interface.reveal_distance.max(1.);
        if at.x >= area.left() && at.x <= area.right() && (0. ..=reach).contains(&near) {
            self.set_strip(true, cx);
        }
    }

    /// Float the strip in or out, sliding from or to the panes' top.
    fn set_strip(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.reveal.strip == shown {
            return;
        }
        self.reveal.strip = shown;
        self.reveal.strip_slide = self.next_slide(shown, cx);
        if let Some(slide) = self.reveal.strip_slide {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(slide.duration + Duration::from_millis(20))
                    .await;
                let _ = this.update(cx, |ws, cx| {
                    if ws.reveal.strip_slide.is_some_and(|s| s.key == slide.key) {
                        ws.reveal.strip_slide = None;
                        cx.notify();
                    }
                    // A pointer that left while it slid in, and stayed away, hides it now.
                    let pointer = ws.reveal.pointer;
                    if slide.showing
                        && ws.reveal.strip
                        && !ws.pointer_on_strip(pointer)
                        && !ws.strip_held()
                    {
                        ws.set_strip(false, cx);
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// The strip floating over the top of the panes, sliding down into place and fading in.
    pub(super) fn render_floating_tab_strip(
        &self,
        model: &HostModel,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strip = div()
            .id("tab-strip-float")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .bg(self.sidebar_surface(theme))
            .border_b_1()
            .border_color(theme.overlay(0.14))
            .shadow_lg()
            .child(self.render_tab_strip(model, window, theme, cx));
        let Some(slide) = self.reveal.strip_slide.filter(Slide::running) else {
            return strip.into_any_element();
        };
        let height = self.sidebar_bar_height();
        let style = self.settings.interface.animation;
        strip
            .with_animation(
                ("tab-strip-slide", slide.key as usize),
                gpui::Animation::new(slide.duration).with_easing(motion::easing(style)),
                move |el, t| {
                    let shown = if slide.showing { t } else { 1. - t };
                    el.top(px(-height * (1. - shown))).opacity(shown)
                },
            )
            .into_any_element()
    }

    pub(super) fn render_tab_strip(
        &self,
        model: &HostModel,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (session_text, _, tab_height) = self.settings.interface.sidebar_text_size.metrics();
        let label = model
            .view()
            .map(|view| view.label.clone())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| "No session".into());
        let tabs = match (&model.selected, model.view()) {
            (Some(session), Some(view)) => self.tab_rows(
                self.active,
                session,
                view,
                model,
                true,
                true,
                window,
                theme,
                cx,
            ),
            _ => Vec::new(),
        };
        let session = div()
            .id("tab-strip-session")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .max_w(px(200.))
            .h(px(tab_height))
            .px(px(8.))
            .rounded(theme.radius())
            .cursor_pointer()
            .hover(|d| d.bg(theme.overlay(SIDEBAR_HOVER)))
            .text_size(px(session_text))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(self.track_bounds("tab-strip-session".into(), cx))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(label),
            )
            .tooltip(self.tip("session.switch", None))
            .on_click(cx.listener(|ws, _, window, cx| {
                ws.open_list(overlay::ListKind::Sessions, window, cx)
            }));
        let new_tab = small_icon_button(
            "tab-strip-new-tab",
            "plus",
            theme.text_muted,
            theme,
            cx.listener(|ws, _, _, cx| ws.new_tab(cx)),
        )
        .flex_none()
        .relative()
        .child(self.track_bounds("tab-strip-new-tab".into(), cx))
        .tooltip(self.tip("client.tab.new", None));
        div()
            .id("tab-strip")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(self.sidebar_bar_height()))
            .px(px(10.))
            .child(self.track_bounds("tab-strip".into(), cx))
            .child(session)
            .child(
                div()
                    .id("tab-strip-tabs")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(2.))
                    .overflow_x_scroll()
                    .children(tabs)
                    .child(new_tab),
            )
            .into_any_element()
    }
}
