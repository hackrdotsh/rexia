use super::{Workspace, overlay::Overlay, sidebar::checkbox};
use crate::{
    rex::{
        host::HostCommand,
        prompt::{Picker, Prompt, Request},
    },
    ui::{
        icons::icon,
        input::{InputEvent, TextInput},
        theme::Theme,
    },
};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, FontWeight, Pixels, ScrollHandle,
    Subscription, Window, div, prelude::*, px,
};
use serde_json::{Value, json};

/// The space between the panel's sides and its field, rows and buttons.
const EDGE: Pixels = px(10.);
/// The space inside a row, before its text.
const ROW_PADDING: Pixels = px(12.);

pub(super) struct ScriptPrompt {
    host: String,
    request: Request,
    input: Entity<TextInput>,
    previous: Option<Overlay>,
    previous_focus: Option<FocusHandle>,
    shown: Vec<usize>,
    selected: usize,
    checked: Vec<bool>,
    scroll: ScrollHandle,
    answering: bool,
    _subscription: Subscription,
}

impl ScriptPrompt {
    fn filter(&mut self, text: &str) {
        self.shown.clear();
        if let Prompt::Pick(picker) = &self.request.prompt {
            let query = text.to_lowercase();
            self.shown
                .extend(picker.items.iter().enumerate().filter_map(|(index, item)| {
                    let fields = [
                        Some(item.title()),
                        item.subtitle.as_deref(),
                        item.detail.as_deref(),
                        Some(item.id.as_str()),
                    ];
                    fields
                        .into_iter()
                        .flatten()
                        .any(|field| field.to_lowercase().contains(&query))
                        .then_some(index)
                }));
        }
        self.selected = 0;
        self.scroll.scroll_to_item(0);
    }
}

impl Workspace {
    pub(super) fn sync_script_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Overlay::ScriptPrompt(prompt)) = &self.overlay {
            let open = self
                .hosts
                .iter()
                .find(|host| host.config.id == prompt.host)
                .is_some_and(|host| {
                    host.handle
                        .snapshot()
                        .prompt
                        .is_some_and(|request| request.call_id == prompt.request.call_id)
                });
            if open {
                return;
            }
            if let Some(Overlay::ScriptPrompt(prompt)) = self.overlay.take() {
                self.overlay = prompt.previous;
                if let Some(focus) = prompt.previous_focus {
                    window.focus(&focus, cx);
                } else {
                    self.refocus(window, cx);
                }
                cx.notify();
            }
        }
        // Only the host on screen may ask, and never over one of rexia's own dialogs: a
        // host could otherwise put a look-alike over a confirmation, or ask from the
        // background, and take the keys typed into it. Others wait until they can.
        if matches!(
            self.overlay,
            Some(Overlay::Dialog(_) | Overlay::ScriptPrompt(_))
        ) {
            return;
        }
        let asking = self.hosts_on_screen().into_iter().find_map(|host| {
            let host = &self.hosts[host];
            Some((host, host.handle.snapshot().prompt?))
        });
        let Some((host, request)) = asking else {
            return;
        };
        let host = host.config.id.clone();
        let fields = request.prompt.fields();
        let value = fields.value.clone();
        let input = cx.new(|cx| {
            let mut input = match &request.prompt {
                Prompt::Input(_) => TextInput::new(fields.placeholder.clone(), cx).compact(),
                Prompt::Pick(picker) => TextInput::new(pick_placeholder(picker), cx).search(),
            };
            input.set_text(value.clone(), cx);
            input
        });
        let subscription = cx.subscribe_in(&input, window, |ws, _, event, window, cx| {
            ws.script_prompt_input(event, window, cx);
        });
        let checked = match &request.prompt {
            Prompt::Pick(picker) => picker
                .items
                .iter()
                .map(|item| picker.multiple && item.selected)
                .collect(),
            Prompt::Input(_) => Vec::new(),
        };
        let mut prompt = ScriptPrompt {
            host,
            request,
            input,
            checked,
            previous: self.overlay.take(),
            previous_focus: window.focused(cx),
            shown: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            answering: false,
            _subscription: subscription,
        };
        prompt.filter(&value);
        let focus = prompt.input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.overlay = Some(Overlay::ScriptPrompt(Box::new(prompt)));
        cx.notify();
    }

    fn script_prompt_input(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Cancel => self.close_overlay(window, cx),
            InputEvent::Changed(text) => {
                if let Some(Overlay::ScriptPrompt(prompt)) = &mut self.overlay {
                    prompt.filter(text);
                    cx.notify();
                }
            }
            InputEvent::Navigate(step) => {
                if let Some(Overlay::ScriptPrompt(prompt)) = &mut self.overlay {
                    let last = prompt.shown.len().saturating_sub(1);
                    prompt.selected = prompt
                        .selected
                        .saturating_add_signed(*step as isize)
                        .min(last);
                    prompt.scroll.scroll_to_item(prompt.selected);
                    cx.notify();
                }
            }
            InputEvent::Submit { primary, .. } => self.submit_script_prompt(*primary, window, cx),
            InputEvent::Tab => {}
        }
    }

    fn submit_script_prompt(&mut self, confirm: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Overlay::ScriptPrompt(prompt)) = &mut self.overlay else {
            return;
        };
        if prompt.answering {
            return;
        }
        let text = prompt.input.read(cx).text();
        let result = match &prompt.request.prompt {
            Prompt::Input(_) => json!({"text": text}),
            Prompt::Pick(picker) if picker.multiple && confirm => {
                let ids: Vec<_> = picker
                    .items
                    .iter()
                    .zip(&prompt.checked)
                    .filter_map(|(item, checked)| checked.then_some(&item.id))
                    .collect();
                json!({"ids": ids})
            }
            Prompt::Pick(picker) => match prompt.shown.get(prompt.selected).copied() {
                Some(index) if picker.multiple => {
                    prompt.checked[index] = !prompt.checked[index];
                    cx.notify();
                    return;
                }
                Some(index) if !confirm || !picker.allow_other => {
                    json!({"ids": [&picker.items[index].id]})
                }
                _ if picker.allow_other => json!({"text": text}),
                _ => return,
            },
        };
        self.answer_script_prompt(result, window, cx);
    }

    pub(super) fn answer_script_prompt(
        &mut self,
        result: Value,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Overlay::ScriptPrompt(prompt)) = &mut self.overlay else {
            return;
        };
        if !prompt.answering
            && let Some(host) = self.hosts.iter().find(|host| host.config.id == prompt.host)
        {
            prompt.answering = true;
            host.handle.send(HostCommand::PromptReply {
                call_id: prompt.request.call_id.clone(),
                result,
            });
            cx.notify();
        }
    }

    pub fn script_prompt_title(&self) -> Option<&str> {
        match &self.overlay {
            Some(Overlay::ScriptPrompt(prompt)) => Some(&prompt.request.prompt.fields().title),
            _ => None,
        }
    }

    pub(super) fn render_script_prompt(
        &self,
        prompt: &ScriptPrompt,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fields = prompt.request.prompt.fields();
        // The server writes the rest; this line is rexia's, so it says who's asking.
        let asker = self
            .hosts
            .iter()
            .find(|host| host.config.id == prompt.host)
            .map_or_else(|| prompt.host.clone(), |host| host.config.label.clone());
        let text = prompt.input.read(cx).text().to_owned();
        let mut body = div()
            .flex()
            .flex_col()
            .min_h_0()
            // The title lines up with the rows' text, inside their padding.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(2.))
                    .px(EDGE + ROW_PADDING)
                    .pt(px(14.))
                    .pb(px(10.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.text_muted)
                            .child(format!("{asker} asks")),
                    )
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fields.title.clone()),
                    ),
            )
            .child(div().flex_none().px(EDGE).child(prompt.input.clone()));
        let submit = match &prompt.request.prompt {
            Prompt::Input(_) => Some((
                fields.confirm.clone().unwrap_or_else(|| "Use Text".into()),
                "Enter",
            )),
            Prompt::Pick(picker) if picker.multiple => Some((
                format!(
                    "{} ({})",
                    fields.confirm.as_deref().unwrap_or("Choose"),
                    prompt.checked.iter().filter(|value| **value).count()
                ),
                "Ctrl+Enter",
            )),
            Prompt::Pick(picker) if picker.allow_other && !text.is_empty() => Some((
                format!("Use “{text}”"),
                if prompt.shown.is_empty() {
                    "Enter"
                } else {
                    "Ctrl+Enter"
                },
            )),
            Prompt::Pick(_) => None,
        };
        if let Prompt::Pick(picker) = &prompt.request.prompt {
            let rows: Vec<_> = prompt
                .shown
                .iter()
                .enumerate()
                .map(|(position, index)| {
                    self.script_prompt_row(prompt, picker, position, *index, theme, cx)
                })
                .collect();
            let empty = (rows.is_empty() && (picker.multiple || !picker.allow_other)).then(|| {
                div()
                    .px(ROW_PADDING)
                    .py(px(8.))
                    .text_size(px(13.))
                    .text_color(theme.text_muted)
                    .child("No matches")
            });
            // Without buttons below, the rows stop short of the panel's rounded corners.
            let below = if submit.is_some() {
                px(0.)
            } else {
                theme.corner_clearance(EDGE).max(EDGE)
            };
            body = body.child(
                div()
                    .id("script-prompt-list")
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .min_h_0()
                    .px(EDGE)
                    .mt(px(8.))
                    .mb(below)
                    .overflow_y_scroll()
                    .track_scroll(&prompt.scroll)
                    .children(rows)
                    .children(empty),
            );
        }
        // While Enter picks the highlighted row, using the typed text is the lesser choice.
        let quiet = matches!(&prompt.request.prompt, Prompt::Pick(picker) if !picker.multiple)
            && !prompt.shown.is_empty();
        let (fill, on_fill) = if quiet {
            (theme.overlay(0.08), theme.text)
        } else {
            (theme.primary, theme.on_primary)
        };
        body.children(submit.map(|(label, key)| {
            let button = |id: &'static str| {
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .px(px(12.))
                    .rounded(theme.radius())
                    .text_size(px(13.))
                    .cursor_pointer()
            };
            div()
                .flex()
                .flex_none()
                .justify_end()
                .gap(px(6.))
                .p(EDGE)
                .child(
                    button("cancel-script-prompt")
                        .flex_none()
                        .text_color(theme.text_muted)
                        .hover(|d| d.bg(theme.overlay(0.06)))
                        .child("Cancel")
                        .on_click(cx.listener(|ws, _, window, cx| ws.close_overlay(window, cx))),
                )
                .child(
                    button("submit-script-prompt")
                        .min_w_0()
                        .bg(fill)
                        .text_color(on_fill)
                        .hover(|d| d.opacity(0.9))
                        .child(div().min_w_0().truncate().child(label))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(on_fill.opacity(0.7))
                                .child(key),
                        )
                        .on_click(cx.listener(|ws, _, window, cx| {
                            ws.submit_script_prompt(true, window, cx)
                        })),
                )
        }))
        .into_any_element()
    }

    /// One choice, drawn like a row of rexia's own lists.
    fn script_prompt_row(
        &self,
        prompt: &ScriptPrompt,
        picker: &Picker,
        position: usize,
        index: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item = &picker.items[index];
        let selected = position == prompt.selected;
        let (fg, muted) = if selected {
            (theme.on_primary, theme.on_primary.opacity(0.75))
        } else {
            (theme.text, theme.text_muted)
        };
        let small = |text: &String| {
            div()
                .truncate()
                .text_size(px(11.))
                .text_color(muted)
                .child(text.clone())
        };
        div()
            .id(("script-prompt-item", position))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .min_h(px(30.))
            .px(ROW_PADDING)
            .py(px(5.))
            .rounded(theme.radius())
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(fg)
            .when(selected, |row| row.bg(theme.primary))
            .when(!selected, |row| row.hover(|d| d.bg(theme.overlay(0.06))))
            .when(picker.multiple, |row| {
                let checked = prompt.checked[index];
                row.child(if selected {
                    // The usual box would vanish into the selected row's own color.
                    let mut inverse = theme.clone();
                    std::mem::swap(&mut inverse.primary, &mut inverse.on_primary);
                    checkbox(checked, &inverse).border_color(theme.on_primary)
                } else {
                    checkbox(checked, theme)
                })
            })
            .children(
                item.icon
                    .as_deref()
                    .and_then(prompt_icon)
                    .map(|glyph| icon(glyph).flex_none().size(px(16.)).text_color(muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(item.title().to_owned()))
                    .children(item.subtitle.as_ref().map(small)),
            )
            .children(item.detail.as_ref().map(|text| small(text).flex_none()))
            .on_click(cx.listener(move |ws, _, window, cx| {
                if let Some(Overlay::ScriptPrompt(prompt)) = &mut ws.overlay {
                    prompt.selected = position;
                }
                ws.submit_script_prompt(false, window, cx);
            }))
            .into_any_element()
    }
}

/// The field's hint when the script doesn't give one.
fn pick_placeholder(picker: &Picker) -> String {
    if !picker.fields.placeholder.is_empty() {
        picker.fields.placeholder.clone()
    } else if picker.allow_other && !picker.multiple {
        "Filter, or type another answer".into()
    } else {
        "Filter".into()
    }
}

fn prompt_icon(name: &str) -> Option<&'static str> {
    Some(match name {
        "folder" => "folder",
        "document" | "code" => "file-code",
        "branch" => "brand-git",
        "terminal" => "terminal-2",
        "server" | "database" => "server",
        "globe" => "world",
        "link" => "plug-connected",
        "gear" => "settings",
        "plus" => "plus",
        "package" => "layout-grid",
        "person" => "device-desktop",
        "tag" => "key",
        "clock" => "refresh",
        "star" => "circle-check",
        _ => return None,
    })
}
