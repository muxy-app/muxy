use super::{Close, Composer, ComposerEvent, Insert, Submit};
use crate::l10n::{tr, tr_key, translate};
use muxy_app_core::settings::{ComposerPosition, ComposerPresentation};
use muxy_ui::runtime::{
    self, AnyElement, FluentBuilder, FontWeight, MouseButton, Pixels, Point, Size, size,
};
use muxy_ui::runtime::{Context, IntoElement, Role, Window, px};
use muxy_ui::{
    Align, BorderWidth, Cursor, Direction, Justify, Length, LiveRegion, Paint, PressInfo, Radius,
    Sides, Space, Spacer, Stack, TextStyle,
};
use muxy_ui::{
    accessibility,
    components::IconGlyph,
    controls::{self, Style},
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

#[derive(Clone, Copy)]
enum Control {
    Metadata,
    Toolbar,
    Dismiss,
}

#[derive(Clone, Copy)]
struct GlyphButton {
    id: &'static str,
    icon: Icon,
    label: &'static str,
    control: Control,
    enabled: bool,
}

impl Composer {
    fn style(&self) -> Style {
        Style::new(self.theme.clone(), self.metrics)
    }

    pub(crate) fn floating_size(&self, available: Size<Pixels>) -> Size<Pixels> {
        let m = self.metrics;
        let desired = if self.settings.expanded {
            size(m.scaled(880.0), m.scaled(620.0))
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

    fn glyph_button(
        &self,
        button: GlyphButton,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let GlyphButton {
            id,
            icon,
            label,
            control,
            enabled,
        } = button;
        let m = self.metrics;
        let theme = self.theme.clone();
        let (box_size, glyph_size, mut color) = match control {
            Control::Metadata => (m.control_small(), m.font_caption(), theme.fg_dim),
            Control::Toolbar => (m.control_large(), m.font_footnote(), theme.fg_muted),
            Control::Dismiss => (m.font_micro(), m.font_micro(), theme.fg_dim),
        };
        if !enabled {
            color = theme.fg_dim;
        }
        Stack::new(&self.style())
            .align(Align::Center)
            .id(id)
            .group(id)
            .test_selector(move || id.into())
            .role(Role::Button)
            .accessibility_id(id)
            .label(translate(label))
            .disabled(!enabled)
            .fixed()
            .justify(Justify::Center)
            .size(box_size)
            .when(id == "composer-more", |button| {
                button.width(m.control_small())
            })
            .when(id == "composer-more", |button| {
                let anchor = self.menu_anchor.clone();
                button.relative().child(
                    muxy_ui::Measure::new(&self.style(), move |bounds| anchor.set(bounds))
                        .into_element()
                        .inset(Sides::ALL, Length::auto())
                        .fill(),
                )
            })
            .radius(Radius::XL)
            .child(IconGlyph::new(icon, glyph_size, color))
            .tooltip(if id == "composer-close" {
                muxy_ui::shortcuts::tooltip_text(translate(label), &Close, cx)
            } else {
                translate(label)
            })
            .when(enabled, |button| {
                button.on_activate(cx.listener(move |view, _, window, cx| action(view, window, cx)))
            })
            .into_any_element()
    }

    fn header(&self, cx: &Context<Self>) -> AnyElement {
        let placement = self.placement();
        PanelChrome::new(
            tr!("Rich Input"),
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
            move |_, cx| {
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
            move |_, cx| {
                let _ = view.update(cx, |view, cx| action(view, cx));
            },
        )
    }

    fn metadata(&self, cx: &mut Context<Self>) -> AnyElement {
        Stack::new(&self.style())
            .align(Align::Center)
            .fixed()
            .gap(Space::S3)
            .height(Length::scaled(22.0))
            .child(
                Stack::block(&self.style())
                    .size(Length::scaled(6.0))
                    .radius(Radius::FULL)
                    .background(Paint::DiffAdd)
                    .fixed(),
            )
            .child(
                Stack::block(&self.style())
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(TextStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                    .text_paint(Paint::FgMuted)
                    .child(self.context_label.clone()),
            )
            .child(
                Stack::block(&self.style())
                    .fixed()
                    .text_style(TextStyle::CAPTION)
                    .text_paint(Paint::FgDim)
                    .child(tr!("· active pane")),
            )
            .child(Spacer::new(&self.style()))
            .child(self.glyph_button(
                GlyphButton {
                    id: "composer-expand",
                    icon: if self.settings.expanded {
                        Icon::Minimize
                    } else {
                        Icon::Maximize
                    },
                    label: if self.settings.expanded {
                        tr_key!("Collapse Composer")
                    } else {
                        tr_key!("Expand Composer")
                    },
                    control: Control::Metadata,
                    enabled: true,
                },
                |view, _, cx| {
                    view.settings.expanded = !view.settings.expanded;
                    view.preferences(cx);
                },
                cx,
            ))
            .child(self.glyph_button(
                GlyphButton {
                    id: "composer-close",
                    icon: Icon::X,
                    label: tr_key!("Close Composer"),
                    control: Control::Metadata,
                    enabled: true,
                },
                |_, _, cx| cx.emit(ComposerEvent::Close),
                cx,
            ))
            .into_any_element()
    }

    fn enhancing_status(&self) -> AnyElement {
        let m = self.metrics;
        Stack::new(&self.style())
            .align(Align::Center)
            .id("composer-enhancing-status")
            .test_selector(|| "composer-enhancing-status".into())
            .fixed()
            .gap(Space::S3)
            .padding_on(Sides::HORIZONTAL, Space::S4)
            .padding_on(Sides::VERTICAL, Space::S3)
            .radius(Radius::MD)
            .background(Paint::Surface)
            .border_width(Sides::ALL, BorderWidth::Hairline)
            .border_paint(Paint::Border)
            .text_style(TextStyle::CAPTION)
            .text_paint(Paint::FgMuted)
            .child(IconGlyph::new(
                Icon::Sparkles,
                m.font_caption(),
                self.theme.accent,
            ))
            .child(tr!("Rewriting prompt…"))
            .into_any_element()
    }

    fn enhancement_preview_actions(
        &self,
        key: &muxy_app_core::composer::DraftId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let append_key = key.clone();
        let replace_key = key.clone();
        let style = &self.style();
        Stack::new(&self.style())
            .align(Align::Center)
            .fixed()
            .justify(Justify::End)
            .gap(Space::S3)
            .child(
                controls::Button::new(
                    style,
                    "settings-button-composer-enhance-append",
                    &tr!("Append Below"),
                )
                .on_activate(cx.listener(move |_, _, _, cx| {
                    cx.emit(ComposerEvent::AcceptEnhancement {
                        key: append_key.clone(),
                        append: true,
                    });
                })),
            )
            .child(
                controls::Button::new(
                    style,
                    "settings-button-composer-enhance-replace",
                    &tr!("Replace"),
                )
                .kind(controls::ButtonKind::Primary)
                .on_activate(cx.listener(move |_, _, _, cx| {
                    cx.emit(ComposerEvent::AcceptEnhancement {
                        key: replace_key.clone(),
                        append: false,
                    });
                })),
            )
            .into_any_element()
    }

    fn enhancement_preview(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.enhancing {
            return Some(self.enhancing_status());
        }
        let m = self.metrics;
        let (key, preview) = self.enhanced_preview.as_ref()?;
        let discard_key = key.clone();
        Some(
            Stack::new(&self.style())
                .direction(Direction::Column)
                .id("composer-enhance-preview")
                .test_selector(|| "composer-enhance-preview".into())
                .shrink(1.)
                .min_height(Length::ZERO)
                .clip(true)
                .gap(Space::S3)
                .padding(Space::S4)
                .radius(Radius::MD)
                .background(Paint::Surface)
                .border_width(Sides::ALL, BorderWidth::Hairline)
                .border_paint(self.theme.accent.opacity(0.45))
                .child(
                    Stack::new(&self.style())
                        .align(Align::Center)
                        .fixed()
                        .gap(Space::S2)
                        .child(IconGlyph::new(
                            Icon::Sparkles,
                            m.font_caption(),
                            self.theme.accent,
                        ))
                        .child(
                            Stack::block(&self.style())
                                .flexible()
                                .text_style(TextStyle::CAPTION.weight(FontWeight::SEMIBOLD))
                                .text_paint(Paint::FgMuted)
                                .child(tr!("Enhanced Prompt")),
                        )
                        .child(self.glyph_button(
                            GlyphButton {
                                id: "composer-enhance-discard",
                                icon: Icon::X,
                                label: tr_key!("Discard"),
                                control: Control::Dismiss,
                                enabled: true,
                            },
                            move |_, _, cx| {
                                cx.emit(ComposerEvent::DismissEnhancement(discard_key.clone()));
                            },
                            cx,
                        )),
                )
                .child(
                    muxy_ui::Scroll::new(&self.style(), "composer-enhance-preview-text")
                        .block()
                        .flexible()
                        .min_height(Length::ZERO)
                        .max_height(Length::scaled(160.0))
                        .text_style(TextStyle::BODY)
                        .text_paint(Paint::Fg)
                        .child(preview.clone()),
                )
                .child(self.enhancement_preview_actions(key, cx))
                .into_any_element(),
        )
    }

    fn error_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let error = self.error.as_ref()?;
        let m = self.metrics;
        Some(
            Stack::new(&self.style())
                .align(Align::Center)
                .id("composer-error")
                .fixed()
                .gap(Space::S4)
                .height(Length::scaled(26.0))
                .padding_on(Sides::HORIZONTAL, Space::S1)
                .text_style(TextStyle::CAPTION)
                .text_paint(Paint::DiffRemove)
                .label(error.clone())
                .live_region(LiveRegion::Assertive)
                .child(IconGlyph::new(
                    Icon::AlertCircle,
                    m.font_caption(),
                    self.theme.diff_remove,
                ))
                .child(
                    Stack::block(&self.style())
                        .min_width(Length::ZERO)
                        .flexible()
                        .truncate()
                        .child(error.clone()),
                )
                .child(self.glyph_button(
                    GlyphButton {
                        id: "composer-dismiss-error",
                        icon: Icon::X,
                        label: tr_key!("Dismiss Error"),
                        control: Control::Dismiss,
                        enabled: true,
                    },
                    |view, _, cx| {
                        view.error = None;
                        cx.notify();
                    },
                    cx,
                ))
                .into_any_element(),
        )
    }

    fn attachments(&self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.metrics;
        let mut row = muxy_ui::Scroll::new(&self.style(), "composer-attachments")
            .axis(muxy_ui::ScrollAxis::Horizontal)
            .align(Align::Center)
            .fixed()
            .gap(Space::S3)
            .height(Length::scaled(28.0))
            .padding_on(Sides::HORIZONTAL, Space::S1);
        for (index, path) in self.draft.file_attachments.iter().enumerate() {
            let name = std::path::Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let remove = tr!("Remove %@", name.as_str());
            row = row.child(
                Stack::new(&self.style())
                    .align(Align::Center)
                    .fixed()
                    .gap(Space::S2)
                    .padding_on(Sides::HORIZONTAL, Space::S4)
                    .padding_on(Sides::VERTICAL, Space::S2)
                    .radius(Radius::MD)
                    .background(Paint::Surface)
                    .text_paint(Paint::FgMuted)
                    .text_style(TextStyle::XS)
                    .child(IconGlyph::new(Icon::File, m.font_xs(), self.theme.fg_muted))
                    .child(name)
                    .child(
                        Stack::block(&self.style())
                            .id(("composer-remove-file", index))
                            .role(Role::Button)
                            .label(remove)
                            .on_activate(cx.listener(move |view, _, _, cx| {
                                if index < view.draft.file_attachments.len() {
                                    view.draft.file_attachments.remove(index);
                                    cx.emit(ComposerEvent::Changed);
                                    cx.notify();
                                }
                            }))
                            .child(IconGlyph::new(Icon::X, m.font_micro(), self.theme.fg_muted)),
                    ),
            );
        }
        row.into_any_element()
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let m = self.metrics;
        let enabled = !self.sending;
        Stack::new(&self.style())
            .align(Align::Center)
            .fixed()
            .gap(Space::S2)
            .padding_on(Sides::TOP, Space::S4)
            .child(self.glyph_button(
                GlyphButton {
                    id: "composer-attach",
                    icon: Icon::Plus,
                    label: tr_key!("Attach File"),
                    control: Control::Toolbar,
                    enabled: true,
                },
                |_, _, cx| cx.emit(ComposerEvent::Attach),
                cx,
            ))
            .child(self.glyph_button(
                GlyphButton {
                    id: "composer-more",
                    icon: Icon::More,
                    label: tr_key!("More Composer Actions"),
                    control: Control::Toolbar,
                    enabled: true,
                },
                |_, _, cx| cx.emit(ComposerEvent::Menu),
                cx,
            ))
            .child(self.glyph_button(
                GlyphButton {
                    id: "composer-enhance",
                    icon: Icon::Sparkles,
                    label: tr_key!("Enhance Prompt"),
                    control: Control::Toolbar,
                    enabled: !self.enhancing && !self.sending,
                },
                |_, _, cx| cx.emit(ComposerEvent::Enhance),
                cx,
            ))
            .child(
                Stack::block(&self.style())
                    .min_width(Length::ZERO)
                    .truncate()
                    .text_style(TextStyle::XS)
                    .text_paint(Paint::FgDim)
                    .child(accessibility::label(
                        "composer-destination",
                        if self.settings.broadcast {
                            tr!("All split panes")
                        } else {
                            tr!("Active pane")
                        },
                    )),
            )
            .child(Stack::block(&self.style()).flexible().min_width(Space::S4))
            .child(
                Stack::new(&self.style())
                    .align(Align::Center)
                    .id("composer-send")
                    .test_selector(|| "composer-send".into())
                    .role(Role::Button)
                    .accessibility_id("composer-send")
                    .label(tr!("Send"))
                    .disabled(!enabled)
                    .fixed()
                    .justify(Justify::Center)
                    .size(m.control_large())
                    .radius(Radius::XL)
                    .background(Paint::Accent)
                    .child(IconGlyph::new(
                        Icon::ArrowUp,
                        m.font_body(),
                        self.theme.accent_foreground,
                    ))
                    .when(enabled, |button| {
                        button.on_activate(cx.listener(|view, _, _, cx| view.submit(true, cx)))
                    }),
            )
            .into_any_element()
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        Stack::new(&self.style())
            .direction(Direction::Column)
            .id("composer-body")
            .test_selector(|| "composer-body".into())
            .key_context(crate::shortcuts::COMPOSER)
            .fill()
            .min_width(Length::ZERO)
            .min_height(Length::ZERO)
            .padding(Space::scaled(14.0))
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
            .when(
                self.settings.presentation == ComposerPresentation::Floating,
                |body| body.child(self.metadata(cx)),
            )
            .child(
                Stack::new(&self.style())
                    .direction(Direction::Column)
                    .flexible()
                    .min_height(Length::ZERO)
                    .child(
                        Stack::new(&self.style())
                            .direction(Direction::Column)
                            .id("composer-editor")
                            .test_selector(|| "composer-editor".into())
                            .flexible()
                            .min_width(Length::ZERO)
                            .min_height(Length::scaled(48.0))
                            .padding_on(Sides::HORIZONTAL, Space::S1)
                            .padding_on(Sides::VERTICAL, Space::S6)
                            .child(self.input.clone()),
                    )
                    .children(self.enhancement_preview(cx).map(|preview| {
                        Stack::new(&self.style())
                            .direction(Direction::Column)
                            .shrink(1.)
                            .min_height(Length::ZERO)
                            .padding_on(Sides::TOP, Space::S2)
                            .child(preview)
                    }))
                    .children(self.error_row(cx).map(|error| {
                        Stack::block(&self.style())
                            .padding_on(Sides::TOP, Space::S2)
                            .child(error)
                    })),
            )
            .when(!self.draft.file_attachments.is_empty(), |body| {
                body.child(self.attachments(cx))
            })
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
            let metrics = self.metrics;
            self.metrics = metrics.times(scale);
            let mut style = self.input_style;
            style.font_size *= scale;
            style.line_height *= scale;
            self.input
                .update(cx, |input, cx| input.set_style(style, cx));
            let body = self.body(cx);
            let result = self.floating(body, dimensions, cx);
            self.metrics = metrics;
            return result;
        }
        let style = self.input_style;
        self.input
            .update(cx, |input, cx| input.set_style(style, cx));
        let body = self.body(cx);
        let owner = cx.weak_entity();
        PanelFrame::new(
            self.placement(),
            self.sizing(window),
            self.header(cx),
            body,
            move |dimension, _, cx| {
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
            .radius(Radius::scaled(18.0))
            .background(Paint::Raised)
            .shadow(muxy_ui::Elevation::Elevated)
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
                .map(|edge| self.resize_edge(edge, dimensions, cx)),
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

    fn resize_edge(
        &self,
        edge: ResizeEdge,
        dimensions: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
                cx.listener(move |view, event: &PressInfo, _, cx| {
                    view.size_motion = None;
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
        let dimensions = self.floating_size(window.viewport_size());
        self.settings.floating_width = (f32::from(dimensions.width) / scale).max(1.0);
        self.settings.floating_height = (f32::from(dimensions.height) / scale).max(1.0);
        self.preferences(cx);
    }
}
