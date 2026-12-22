use super::{Close, Composer, ComposerEvent, Insert, Submit};
use crate::l10n::{tr, tr_key, translate};
use muxy_app_core::composer::DraftId;
use muxy_app_core::settings::{ComposerPosition, ComposerPresentation};
use muxy_ui::runtime::{
    self, AnyElement, App, FluentBuilder, Focusable, MouseButton, Pixels, Point, Size, size,
};
use muxy_ui::runtime::{Context, IntoElement, Window, px};
use muxy_ui::{
    Align, ClickInfo, Cursor, Direction, Identified, Justify, Length, LiveRegion, Paint, PressInfo,
    Sides, Space, Stack, TextStyle,
};
use muxy_ui::{
    accessibility,
    components::IconGlyph,
    composer::{NoticeTone, Tool, ToolSize, attachment, input_area, notice, send_button, target},
    controls::{self, ControlSize, Style},
    drag::Pointer,
    icon::Icon,
    panel::{PanelAction, PanelChrome, PanelControl, PanelFrame, PanelStyle},
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum ResizeEdge {
    Leading,
    Trailing,
    Bottom,
}

pub(super) struct SizeMotion {
    start: Size<Pixels>,
    target: Size<Pixels>,
    began: std::time::Instant,
}

const EXPANDED_HEIGHT: f32 = 620.0;
const PREVIEW_TEXT: f32 = 160.0;
const PREVIEW_FRAME: f32 = 74.0;
const PREVIEW_FRAME_TIGHT: f32 = 52.0;

impl Composer {
    fn style(&self) -> Style {
        Style::new(self.theme.clone(), self.metrics)
    }

    pub(super) fn needed_height(&self, tight: bool) -> Pixels {
        let m = self.metrics;
        let line = self.input_style.line_height;
        let previewing = self.enhanced_preview.is_some();
        let editor = if tight && previewing {
            line
        } else {
            (line + m.scaled(24.0)).max(m.scaled(48.0))
        };
        let preview = if previewing {
            let shown = m.scaled(self.preview_height.unwrap_or_default().clamp(16.0, 32.0));
            if tight {
                m.scaled(PREVIEW_FRAME_TIGHT + 16.0)
            } else {
                m.scaled(PREVIEW_FRAME) + shown
            }
        } else if self.enhancing {
            m.scaled(34.0)
        } else {
            px(0.0)
        };
        let row = |shown: bool, height: f32| m.scaled(if shown { height } else { 0.0 });
        m.scaled(68.0 + 22.0)
            + row(!self.draft.file_attachments.is_empty(), 28.0)
            + row(self.error.is_some(), 30.0)
            + editor
            + preview
    }

    fn body_height(&self, window: &Window) -> Pixels {
        let viewport = window.viewport_size();
        if self.settings.presentation == ComposerPresentation::Floating {
            return self.floating_size(viewport).height;
        }
        let outer = if self.settings.position == ComposerPosition::Bottom {
            px(self.sizing(window).layout().dimension())
        } else {
            viewport.height - self.metrics.title_bar_height() - self.metrics.status_bar_height()
        };
        outer - self.metrics.scaled(super::PANEL_HEADER)
    }

    pub(crate) fn floating_size(&self, available: Size<Pixels>) -> Size<Pixels> {
        let m = self.metrics;
        let mut target = self.chosen_floating_size(available);
        if self.enhanced_preview.is_some() {
            let text = self.preview_height.unwrap_or_default().min(PREVIEW_TEXT);
            let grown = target.height + m.scaled(PREVIEW_FRAME + text);
            target.height = target.height.max(grown.min(m.scaled(EXPANDED_HEIGHT)));
        }
        target.height = target
            .height
            .max(self.needed_height(false))
            .min((available.height - m.scaled(40.0)).max(px(0.0)));
        target
    }

    fn chosen_floating_size(&self, available: Size<Pixels>) -> Size<Pixels> {
        let m = self.metrics;
        let desired = if self.settings.expanded {
            size(m.scaled(880.0), m.scaled(EXPANDED_HEIGHT))
        } else {
            size(
                m.scaled(self.settings.floating_width),
                m.scaled(self.settings.floating_height),
            )
        };
        size(
            desired
                .width
                .max(m.scaled(360.0))
                .min((available.width - m.scaled(40.0)).max(px(0.0))),
            desired
                .height
                .max(m.scaled(180.0))
                .min((available.height - m.scaled(40.0)).max(px(0.0))),
        )
    }

    fn return_keyboard(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    fn typing_action<F: Fn(&mut Self, &mut Context<Self>) + 'static>(
        action: F,
        cx: &Context<Self>,
    ) -> impl Fn(&ClickInfo, &mut Window, &mut App) + use<F> {
        let view = cx.weak_entity();
        move |_, window, cx| {
            let _ = view.update(cx, |view, cx| {
                view.return_keyboard(window, cx);
                action(view, cx);
            });
        }
    }

    fn header(&self, cx: &Context<Self>) -> AnyElement {
        let placement = self.placement();
        PanelChrome::new(
            tr!("Composer"),
            Some(
                IconGlyph::new(
                    Icon::Keyboard,
                    self.metrics.font_footnote(),
                    self.theme.fg_muted,
                )
                .into_any_element(),
            ),
            self.header_focus[0].clone(),
            self.panel_control(
                "composer-position",
                PanelControl::Move(placement.position),
                1,
                cx,
            ),
            self.panel_control("composer-pin", PanelControl::Mode(placement.mode), 2, cx),
            self.panel_control("composer-close", PanelControl::Close, 3, cx),
            PanelStyle::new(self.theme.clone(), self.metrics),
        )
        .with_trailing_action(
            self.panel_action(
                "composer-broadcast",
                tr_key!("Broadcast to Split Panes"),
                if self.settings.broadcast {
                    Icon::Radio
                } else {
                    Icon::BroadcastOff
                },
                4,
                |view, cx| {
                    view.settings.broadcast = !view.settings.broadcast;
                    view.preferences(cx);
                },
                cx,
            )
            .selected(self.settings.broadcast),
        )
        .with_trailing_action(self.panel_action(
            "composer-floating",
            tr_key!("Use Floating Composer"),
            Icon::Copy,
            5,
            |view, cx| {
                view.settings.presentation = ComposerPresentation::Floating;
                view.preferences(cx);
            },
            cx,
        ))
        .into_any_element()
    }

    fn panel_control(
        &self,
        id: &'static str,
        control: PanelControl,
        index: usize,
        cx: &Context<Self>,
    ) -> PanelAction {
        let view = cx.weak_entity();
        PanelAction::control(
            id,
            control,
            self.header_focus[index].clone(),
            move |window, cx| {
                let _ = view.update(cx, |view, cx| {
                    match control {
                        PanelControl::Close => {
                            cx.emit(ComposerEvent::Close);
                            return;
                        }
                        PanelControl::Move(_) => {
                            view.settings.position =
                                if view.settings.position == ComposerPosition::Right {
                                    ComposerPosition::Bottom
                                } else {
                                    ComposerPosition::Right
                                };
                        }
                        PanelControl::Mode(_) => view.settings.pinned = !view.settings.pinned,
                        PanelControl::Detach(_) => return,
                    }
                    view.return_keyboard(window, cx);
                    view.preferences(cx);
                });
            },
        )
        .shortcut(
            matches!(control, PanelControl::Close)
                .then(|| muxy_ui::shortcuts::key_for(&Close, cx))
                .flatten(),
        )
    }

    fn panel_action(
        &self,
        id: &'static str,
        label: &'static str,
        icon: Icon,
        index: usize,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> PanelAction {
        let view = cx.weak_entity();
        PanelAction::icon(
            id,
            translate(label),
            icon,
            self.header_focus[index].clone(),
            move |window, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.return_keyboard(window, cx);
                    action(view, cx);
                });
            },
        )
    }

    fn metadata(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.style();
        let (icon, label) = if self.settings.expanded {
            (Icon::Minimize, tr!("Collapse Composer"))
        } else {
            (Icon::Maximize, tr!("Expand Composer"))
        };
        let close = tr!("Close Composer");
        let floating = self.settings.presentation == ComposerPresentation::Floating;
        let destination = if self.context_label.is_empty() {
            self.target_label.clone()
        } else {
            format!("· {}", self.target_label)
        };
        Stack::new(style)
            .align(Align::Center)
            .fixed()
            .gap(Space::S3)
            .height(Length::scaled(22.0))
            .child(
                target(style, self.context_label.clone(), destination)
                    .id("composer-destination")
                    .test_selector(|| "composer-destination".into())
                    .label(tr!("Sends to %@", self.target_label.as_str())),
            )
            .when(floating, |row| {
                row.child(
                    Tool::new(style, "composer-expand", label, icon, ToolSize::Compact)
                        .on_activate(Self::typing_action(
                            |view, cx| {
                                view.settings.expanded = !view.settings.expanded;
                                view.preferences(cx);
                            },
                            cx,
                        )),
                )
                .child(
                    Tool::new(
                        style,
                        "composer-close",
                        close.clone(),
                        Icon::X,
                        ToolSize::Compact,
                    )
                    .tooltip(muxy_ui::shortcuts::tooltip_text(close, &Close, cx))
                    .on_activate(cx.listener(|_, _, _, cx| cx.emit(ComposerEvent::Close))),
                )
            })
            .into_any_element()
    }

    fn enhancement_preview_actions(
        &self,
        key: &DraftId,
        cx: &mut Context<Self>,
    ) -> [Stack<Identified>; 2] {
        let style = &self.style();
        let accept = |append: bool| {
            let key = key.clone();
            Self::typing_action(
                move |_, cx| {
                    cx.emit(ComposerEvent::AcceptEnhancement {
                        key: key.clone(),
                        append,
                    });
                },
                cx,
            )
        };
        [
            controls::Button::new(
                style,
                "settings-button-composer-enhance-append",
                &tr!("Append Below"),
            )
            .size(ControlSize::Small)
            .preserve_focus()
            .test_selector(|| "composer-enhance-append".into())
            .on_activate(accept(true)),
            controls::Button::new(
                style,
                "settings-button-composer-enhance-replace",
                &tr!("Replace"),
            )
            .size(ControlSize::Small)
            .kind(controls::ButtonKind::Primary)
            .preserve_focus()
            .test_selector(|| "composer-enhance-replace".into())
            .on_activate(accept(false)),
        ]
    }

    fn enhancement_preview(&self, tight: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let style = &self.style();
        if self.enhancing {
            let cancel = Tool::new(
                style,
                "composer-enhance-cancel",
                tr!("Cancel Rewrite"),
                Icon::X,
                ToolSize::Dismiss,
            )
            .on_activate(Self::typing_action(
                |_, cx| cx.emit(ComposerEvent::CancelEnhancement),
                cx,
            ));
            return Some(
                notice(
                    style,
                    "composer-enhancing-status",
                    NoticeTone::Pending,
                    tr!("Rewriting prompt…"),
                    Some(cancel),
                )
                .into_any_element(),
            );
        }
        let (key, preview) = self.enhanced_preview.as_ref()?;
        let discard_key = key.clone();
        let discard = Tool::new(
            style,
            "composer-enhance-discard",
            tr!("Discard"),
            Icon::X,
            ToolSize::Dismiss,
        )
        .on_activate(Self::typing_action(
            move |_, cx| cx.emit(ComposerEvent::DismissEnhancement(discard_key.clone())),
            cx,
        ));
        let actions = self.enhancement_preview_actions(key, cx);
        let (heading, footer) = if tight {
            (actions.into_iter().chain([discard]).collect(), None)
        } else {
            let footer = Stack::new(style)
                .align(Align::Center)
                .fixed()
                .justify(Justify::End)
                .gap(Space::S3)
                .children(actions);
            (vec![discard], Some(footer))
        };
        let scale = self.metrics.multiplier();
        let owner = cx.weak_entity();
        let known = self.preview_height.map(|height| px(height * scale));
        let measure = muxy_ui::Measure::height_changes(style, known, move |height, cx| {
            let _ = owner.update(cx, |view, cx| {
                view.preview_height = Some(f32::from(height) / scale);
                cx.notify();
            });
        });
        Some(
            notice(
                style,
                "composer-enhance-preview",
                NoticeTone::Preview,
                tr!("Enhanced Prompt"),
                heading,
            )
            .child(
                muxy_ui::Scroll::new(style, "composer-enhance-preview-text")
                    .block()
                    .flexible()
                    .min_height(Length::ZERO)
                    .max_height(Length::scaled(PREVIEW_TEXT))
                    .text_style(TextStyle::BODY)
                    .text_paint(Paint::Fg)
                    .child(
                        Stack::block(style)
                            .relative()
                            .child(preview.clone())
                            .child(measure),
                    ),
            )
            .children(footer)
            .into_any_element(),
        )
    }

    fn error_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let error = self.error.as_ref()?;
        let style = &self.style();
        let dismiss = Tool::new(
            style,
            "composer-dismiss-error",
            tr!("Dismiss Error"),
            Icon::X,
            ToolSize::Dismiss,
        )
        .on_activate(Self::typing_action(
            |view, cx| {
                view.error = None;
                cx.notify();
            },
            cx,
        ));
        Some(
            notice(
                style,
                "composer-error",
                NoticeTone::Error,
                error.clone(),
                Some(dismiss),
            )
            .label(error.clone())
            .live_region(LiveRegion::Assertive)
            .into_any_element(),
        )
    }

    fn attachments(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.style();
        let mut row = muxy_ui::Scroll::new(style, "composer-attachments")
            .axis(muxy_ui::ScrollAxis::Horizontal)
            .align(Align::Center)
            .fixed()
            .gap(Space::S3)
            .height(Length::scaled(28.0));
        for (index, path) in self.draft.file_attachments.iter().enumerate() {
            let name = std::path::Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let remove = Tool::new(
                style,
                format!("composer-remove-file-{index}"),
                tr!("Remove %@", name.as_str()),
                Icon::X,
                ToolSize::Tag,
            )
            .on_activate(Self::typing_action(
                move |view, cx| {
                    if index < view.draft.file_attachments.len() {
                        view.draft.file_attachments.remove(index);
                        cx.emit(ComposerEvent::Changed);
                        cx.notify();
                    }
                },
                cx,
            ));
            row = row.child(attachment(style, name, remove));
        }
        row.into_any_element()
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.style();
        let tool = |id, label, icon| Tool::new(style, id, label, icon, ToolSize::Toolbar);
        let anchor = self.menu_anchor.clone();
        let selection = !self.input.read(cx).selected_text().trim().is_empty();
        let status = if self.sending {
            Some(tr!("Sending…"))
        } else if selection && !self.draft.file_attachments.is_empty() {
            Some(tr!("Sends only the selection, without attached files"))
        } else if selection {
            Some(tr!("Sends only the selection"))
        } else {
            None
        };
        let send = if selection {
            tr!("Send Selection")
        } else {
            tr!("Send")
        };
        Stack::new(style)
            .align(Align::Center)
            .fixed()
            .gap(Space::S1)
            .padding_on(Sides::TOP, Space::S4)
            .child(
                tool("composer-attach", tr!("Attach File"), Icon::Plus).on_activate(
                    Self::typing_action(|_, cx| cx.emit(ComposerEvent::Attach), cx),
                ),
            )
            .child(
                tool("composer-more", tr!("More Composer Actions"), Icon::More)
                    .open(self.menu_open)
                    .on_activate(Self::typing_action(
                        |_, cx| cx.emit(ComposerEvent::Menu),
                        cx,
                    ))
                    .child(
                        muxy_ui::Measure::new(style, move |bounds| anchor.set(bounds))
                            .into_element()
                            .inset(Sides::ALL, Length::auto())
                            .fill(),
                    ),
            )
            .child(
                tool("composer-enhance", tr!("Enhance Prompt"), Icon::Sparkles)
                    .enabled(!self.enhancing && !self.sending)
                    .on_activate(Self::typing_action(
                        |_, cx| cx.emit(ComposerEvent::Enhance),
                        cx,
                    )),
            )
            .child(
                Stack::block(style)
                    .min_width(Length::ZERO)
                    .truncate()
                    .padding_on(Sides::LEFT, Space::S2)
                    .text_style(TextStyle::FOOTNOTE)
                    .text_paint(Paint::Color(muxy_ui::composer::muted_text(&self.theme)))
                    .children(status.map(|status| accessibility::label("composer-status", status))),
            )
            .child(Stack::block(style).flexible().min_width(Space::S4))
            .child(send_button(
                style,
                "composer-send",
                &send,
                !self.sending,
                cx.listener(|view, _, _, cx| view.submit(true, cx)),
            ))
            .into_any_element()
    }

    fn body(&self, tight: bool, cx: &mut Context<Self>) -> AnyElement {
        let style = &self.style();
        let squeezed = tight && self.enhanced_preview.is_some();
        let floating = self.settings.presentation == ComposerPresentation::Floating;
        input_area(style, "composer-body", &self.input)
            .key_context(crate::shortcuts::COMPOSER)
            .fill()
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .padding(Space::scaled(if floating { 13.0 } else { 14.0 }))
            .on_action(cx.listener(|view, _: &Submit, _, cx| view.submit(true, cx)))
            .on_action(cx.listener(|view, _: &Insert, _, cx| view.submit(false, cx)))
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(ComposerEvent::Close)))
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::IncreaseFontSize, _, cx| view.zoom(1.0, cx),
            ))
            .on_action(cx.listener(
                |view, _: &crate::views::workspace::DecreaseFontSize, _, cx| view.zoom(-1.0, cx),
            ))
            .on_drop(cx.listener(|_, paths: &runtime::ExternalPaths, _, cx| {
                cx.emit(ComposerEvent::Files(paths.paths().to_vec()));
            }))
            .child(self.metadata(cx))
            .child(
                Stack::new(style)
                    .direction(Direction::Column)
                    .flexible()
                    .min_height(Length::ZERO)
                    .clip(true)
                    .child(
                        Stack::new(style)
                            .direction(Direction::Column)
                            .id("composer-editor")
                            .test_selector(|| "composer-editor".into())
                            .flexible()
                            .min_width(Length::ZERO)
                            .min_height(if squeezed {
                                self.input_style.line_height.into()
                            } else {
                                Length::scaled(48.0)
                            })
                            .when(!squeezed, |editor| {
                                editor.padding_on(Sides::VERTICAL, Space::S6)
                            })
                            .child(self.input.clone()),
                    )
                    .children(self.enhancement_preview(tight, cx).map(|preview| {
                        Stack::new(style)
                            .direction(Direction::Column)
                            .shrink(1.)
                            .min_height(Length::ZERO)
                            .padding_on(Sides::TOP, Space::S2)
                            .child(preview)
                    }))
                    .children(self.error_row(cx).map(|error| {
                        Stack::block(style)
                            .padding_on(Sides::TOP, Space::S2)
                            .child(error)
                    })),
            )
            .children((!self.draft.file_attachments.is_empty()).then(|| self.attachments(cx)))
            .child(self.toolbar(cx))
            .into_any_element()
    }

    pub(super) fn render_composer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.settings.presentation == ComposerPresentation::Floating {
            let progress = self.visibility.sample(window);
            let scale = 0.98 + progress * 0.02;
            let dimensions = self.animated_size(window, cx);
            let dimensions = size(dimensions.width * scale, dimensions.height * scale);
            let tight = self.body_height(window) < self.needed_height(false);
            let metrics = self.metrics;
            self.metrics = metrics.times(scale);
            let mut style = self.input_style;
            style.font_size *= scale;
            style.line_height *= scale;
            self.input
                .update(cx, |input, cx| input.set_style(style, cx));
            let body = self.body(tight, cx);
            let result = self.floating(body, dimensions, cx);
            self.metrics = metrics;
            return result;
        }
        let style = self.input_style;
        self.input
            .update(cx, |input, cx| input.set_style(style, cx));
        let tight = self.body_height(window) < self.needed_height(false);
        let body = self.body(tight, cx);
        let owner = cx.weak_entity();
        let sizing = self.sizing(window);
        let shown = sizing.layout().dimension();
        PanelFrame::new(
            self.placement(),
            sizing,
            self.header(cx),
            body,
            move |dimension, _, cx| {
                if (dimension - shown).abs() < 0.5 {
                    return;
                }
                let _ = owner.update(cx, |view, cx| {
                    let dimension = dimension / view.metrics.multiplier();
                    if view.settings.position == ComposerPosition::Right {
                        view.settings.width = dimension;
                    } else {
                        view.settings.height = dimension;
                    }
                    view.preferences(cx);
                });
            },
            PanelStyle::new(self.theme.clone(), self.metrics),
        )
        .into_any_element()
    }

    fn floating(
        &mut self,
        body: AnyElement,
        dimensions: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Stack::new(&self.style())
            .direction(Direction::Column)
            .id("floating-composer-card")
            .test_selector(|| "floating-composer-card".into())
            .relative()
            .width(dimensions.width)
            .height(dimensions.height)
            .floating_card()
            .on_press(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .move_drag(
                {
                    let owner = cx.weak_entity();
                    move |_, cx| {
                        owner
                            .upgrade()
                            .is_some_and(|entity| entity.read(cx).floating_resize.is_some())
                    }
                },
                cx.processor(Self::resize_pointer),
            )
            .child(body)
            .children(
                [
                    ResizeEdge::Leading,
                    ResizeEdge::Trailing,
                    ResizeEdge::Bottom,
                ]
                .into_iter()
                .map(|edge| self.resize_edge(edge, cx)),
            )
            .into_any_element()
    }

    fn animated_size(&mut self, window: &Window, cx: &Context<Self>) -> Size<Pixels> {
        let now = cx.background_executor().now();
        let target = self.floating_size(window.viewport_size());
        if self.floating_dimensions != Some(target) {
            if let Some(start) = self.floating_dimensions {
                self.size_motion = self.floating_resize.is_none().then_some(SizeMotion {
                    start,
                    target,
                    began: now,
                });
            }
            self.floating_dimensions = Some(target);
        }
        let Some(motion) = &self.size_motion else {
            return target;
        };
        let progress = (now.duration_since(motion.began).as_secs_f32() / 0.14).min(1.0);
        if progress >= 1.0 {
            self.size_motion = None;
            return target;
        }
        let eased = 1.0 - (1.0 - progress).powi(3);
        window.request_animation_frame();
        size(
            motion.start.width + (motion.target.width - motion.start.width) * eased,
            motion.start.height + (motion.target.height - motion.start.height) * eased,
        )
    }

    fn resize_pointer(
        &mut self,
        pointer: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some((start, dimensions, edge)) = self.floating_resize {
            match pointer {
                Pointer::Moved(at) => self.resize_floating(start, dimensions, edge, at, window, cx),
                Pointer::Released(_) | Pointer::Lost => self.floating_resize = None,
            }
        }
        false
    }

    fn resize_edge(&self, edge: ResizeEdge, cx: &mut Context<Self>) -> AnyElement {
        let m = self.metrics;
        let handle = Stack::block(&self.style())
            .id(match edge {
                ResizeEdge::Leading => "composer-resize-leading",
                ResizeEdge::Trailing => "composer-resize-trailing",
                ResizeEdge::Bottom => "composer-resize-bottom",
            })
            .absolute()
            .on_press(
                MouseButton::Left,
                cx.listener(move |view, event: &PressInfo, window, cx| {
                    view.size_motion = None;
                    let dimensions = view.chosen_floating_size(window.viewport_size());
                    view.floating_resize = Some((event.position, dimensions, edge));
                    cx.stop_propagation();
                }),
            );
        match edge {
            ResizeEdge::Leading => handle
                .top(Length::ZERO)
                .bottom(Length::ZERO)
                .left(Length::ZERO)
                .width(m.resize_handle_hit_area())
                .cursor(Cursor::ResizeLeftRight),
            ResizeEdge::Trailing => handle
                .top(Length::ZERO)
                .bottom(Length::ZERO)
                .right(Length::ZERO)
                .width(m.resize_handle_hit_area())
                .cursor(Cursor::ResizeLeftRight),
            ResizeEdge::Bottom => handle
                .bottom(Length::ZERO)
                .left(Length::ZERO)
                .right(Length::ZERO)
                .height(m.resize_handle_hit_area())
                .cursor(Cursor::ResizeUpDown),
        }
        .into_any_element()
    }

    fn resize_floating(
        &mut self,
        start: Point<Pixels>,
        dimensions: Size<Pixels>,
        edge: ResizeEdge,
        current: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let scale = self.metrics.multiplier();
        self.settings.expanded = false;
        self.settings.floating_width = f32::from(dimensions.width) / scale;
        self.settings.floating_height = f32::from(dimensions.height) / scale;
        match edge {
            ResizeEdge::Leading => {
                self.settings.floating_width -= 2.0 * f32::from(current.x - start.x) / scale;
            }
            ResizeEdge::Trailing => {
                self.settings.floating_width += 2.0 * f32::from(current.x - start.x) / scale;
            }
            ResizeEdge::Bottom => {
                self.settings.floating_height += 2.0 * f32::from(current.y - start.y) / scale;
            }
        }
        let dimensions = self.chosen_floating_size(window.viewport_size());
        self.settings.floating_width = (f32::from(dimensions.width) / scale).max(1.0);
        self.settings.floating_height = (f32::from(dimensions.height) / scale).max(1.0);
        self.preferences(cx);
    }
}
