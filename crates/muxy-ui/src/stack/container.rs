macro_rules! layout {
    () => {
        pub fn size(self, side: impl Into<Length>) -> Self {
            let side = side.into();
            self.width(side).height(side)
        }

        pub fn truncate(mut self) -> Self {
            self.element = self.element.truncate();
            self
        }

        pub fn no_wrap(mut self) -> Self {
            self.element = self.element.whitespace_nowrap();
            self
        }

        pub fn ellipsis(mut self) -> Self {
            self.element = self.element.text_ellipsis();
            self
        }

        pub fn ellipsis_start(mut self) -> Self {
            self.element = self.element.text_ellipsis_start();
            self
        }

        pub fn line_clamp(mut self, lines: usize) -> Self {
            self.element = self.element.line_clamp(lines.max(1));
            self
        }

        pub fn direction(mut self, direction: Direction) -> Self {
            self.element = match direction {
                Direction::Row => self.element.flex_row(),
                Direction::Column => self.element.flex_col(),
                Direction::RowReverse => self.element.flex_row_reverse(),
                Direction::ColumnReverse => self.element.flex_col_reverse(),
            };
            self
        }

        pub fn fixed(mut self) -> Self {
            self.element = self.element.flex_none();
            self
        }

        pub fn flexible(mut self) -> Self {
            self.element = self.element.flex_1();
            self
        }

        pub fn grow(mut self, factor: f32) -> Self {
            self.element = self.element.flex_grow(factor);
            self
        }

        pub fn basis(mut self, basis: impl Into<Length>) -> Self {
            self.element = self.element.flex_basis(self.style.length(basis));
            self
        }

        pub fn wrap(mut self, wrap: bool) -> Self {
            self.element = if wrap {
                self.element.flex_wrap()
            } else {
                self.element.flex_nowrap()
            };
            self
        }

        pub fn shrink(mut self, factor: f32) -> Self {
            self.element = self.element.flex_shrink(factor);
            self
        }

        pub fn align(mut self, align: Align) -> Self {
            self.element.style().align_items = Some(match align {
                Align::Start => gpui::AlignItems::Start,
                Align::Center => gpui::AlignItems::Center,
                Align::End => gpui::AlignItems::End,
                Align::Stretch => gpui::AlignItems::Stretch,
                Align::Baseline => gpui::AlignItems::Baseline,
            });
            self
        }

        pub fn justify(mut self, justify: Justify) -> Self {
            self.element.style().justify_content = Some(match justify {
                Justify::Start => gpui::JustifyContent::Start,
                Justify::Center => gpui::JustifyContent::Center,
                Justify::End => gpui::JustifyContent::End,
                Justify::SpaceBetween => gpui::JustifyContent::SpaceBetween,
                Justify::SpaceAround => gpui::JustifyContent::SpaceAround,
                Justify::SpaceEvenly => gpui::JustifyContent::SpaceEvenly,
            });
            self
        }

        pub fn gap(mut self, gap: Space) -> Self {
            self.element = self.element.gap(self.style.space(gap));
            self
        }

        pub fn padding(self, padding: Space) -> Self {
            self.padding_on(Sides::ALL, padding)
        }

        pub fn padding_on(mut self, sides: Sides, padding: Space) -> Self {
            set_edges(
                &mut self.element.style().padding,
                sides,
                self.style.space(padding).into(),
            );
            self
        }

        pub fn margin(mut self, sides: Sides, margin: impl Into<Length>) -> Self {
            set_edges(
                &mut self.element.style().margin,
                sides,
                self.style.length(margin),
            );
            self
        }

        pub fn relative(mut self) -> Self {
            self.element = self.element.relative();
            self
        }

        pub fn absolute(mut self) -> Self {
            self.element = self.element.absolute();
            self
        }

        pub fn inset(mut self, sides: Sides, inset: impl Into<Length>) -> Self {
            set_edges(
                &mut self.element.style().inset,
                sides,
                self.style.length(inset),
            );
            self
        }

        pub fn top(self, offset: impl Into<Length>) -> Self {
            self.inset(Sides::TOP, offset)
        }

        pub fn right(self, offset: impl Into<Length>) -> Self {
            self.inset(Sides::RIGHT, offset)
        }

        pub fn bottom(self, offset: impl Into<Length>) -> Self {
            self.inset(Sides::BOTTOM, offset)
        }

        pub fn left(self, offset: impl Into<Length>) -> Self {
            self.inset(Sides::LEFT, offset)
        }

        pub fn clip(mut self, clip: bool) -> Self {
            let overflow = &mut self.element.style().overflow;
            overflow.x = clip.then_some(gpui::Overflow::Hidden);
            overflow.y = clip.then_some(gpui::Overflow::Hidden);
            self
        }

        pub fn occlude(mut self, occlude: bool) -> Self {
            self.options.mouse_blocking = if occlude {
                MouseBlocking::All
            } else {
                MouseBlocking::None
            };
            self
        }

        pub fn order(mut self, order: i32) -> Self {
            self.options.order = Some(order);
            self
        }

        pub fn cursor(mut self, cursor: Cursor) -> Self {
            self.element = self.element.cursor(cursor);
            self
        }
    };
}

macro_rules! interactions {
    () => {
        pub fn group(mut self, name: impl Into<SharedString>) -> Self {
            self.element = self.element.group(name);
            self
        }

        pub fn hover(mut self, build: impl FnOnce(StateStyle) -> StateStyle) -> Self {
            self.element = self.element.hover(state_style(&self.style, build));
            self
        }

        pub fn focused(mut self, build: impl FnOnce(StateStyle) -> StateStyle) -> Self {
            self.element = self.element.focus(state_style(&self.style, build));
            self
        }

        pub fn focus_visible(mut self, build: impl FnOnce(StateStyle) -> StateStyle) -> Self {
            self.element = self.element.focus_visible(state_style(&self.style, build));
            self
        }

        pub fn group_hover(
            mut self,
            name: impl Into<SharedString>,
            build: impl FnOnce(StateStyle) -> StateStyle,
        ) -> Self {
            self.element = self
                .element
                .group_hover(name, state_style(&self.style, build));
            self
        }

        pub fn on_pointer_move(
            mut self,
            handler: impl Fn(&gpui::MouseMoveEvent, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_mouse_move(handler);
            self
        }

        pub fn on_press(
            mut self,
            button: MouseButton,
            handler: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_mouse_down(button, press_handler(handler));
            self
        }

        pub fn on_press_capture(
            mut self,
            handler: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.capture_any_mouse_down(press_handler(handler));
            self
        }

        pub fn on_press_outside(
            mut self,
            handler: impl Fn(&PressInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_mouse_down_out(press_handler(handler));
            self
        }

        pub fn on_release_outside(
            mut self,
            button: MouseButton,
            handler: impl Fn(&(), &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self
                .element
                .on_mouse_up_out(button, move |_, window, cx| handler(&(), window, cx));
            self
        }

        pub fn on_scroll(
            mut self,
            handler: impl Fn(&ScrollInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_scroll(move |event, window, cx| {
                let scroll = ScrollInfo {
                    position: event.position,
                    delta: event.delta,
                    modifiers: event.modifiers,
                    phase: event.touch_phase,
                    source: event.source,
                };
                handler(&scroll, window, cx);
            });
            self
        }

        pub fn on_drag_move<T: 'static>(
            mut self,
            handler: impl Fn(&DragMoveEvent<T>, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_drag_move(handler);
            self
        }

        pub fn on_drop<T: 'static>(
            mut self,
            handler: impl Fn(&T, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_drop(handler);
            self
        }

        pub fn on_drop_paths(
            self,
            handler: impl Fn(&ExternalPaths, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.on_drop(handler)
        }

        pub fn drag_over<T: 'static>(
            mut self,
            build: impl for<'a> Fn(StateStyle<'a>, &T, &mut Window, &mut App) -> StateStyle<'a>
            + 'static,
        ) -> Self {
            let style = self.style.clone();
            self.element = self.element.drag_over(move |element, payload, window, cx| {
                build(
                    StateStyle {
                        style: &style,
                        element,
                    },
                    payload,
                    window,
                    cx,
                )
                .element
            });
            self
        }

        pub fn key_context<C: TryInto<KeyContext>>(mut self, context: C) -> Self
        where
            C::Error: fmt::Display,
        {
            match context.try_into() {
                Ok(context) => {
                    let combined = self
                        .options
                        .key_context
                        .get_or_insert_with(Default::default);
                    combined.extend(&context);
                    self.element = self.element.key_context((**combined).clone());
                }
                Err(error) => {
                    use std::io::Write;
                    let _ = writeln!(std::io::stderr(), "Invalid key context: {error}");
                }
            }
            self
        }

        pub fn contain_focus(self, container: &FocusHandle) -> Self {
            let mut region = self
                .track_focus(container)
                .key_context(crate::form::KEY_CONTEXT);
            region.element = crate::form::traversal(region.element, container);
            region
        }

        pub fn on_action<A: Action>(
            mut self,
            handler: impl Fn(&A, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_action(handler);
            self
        }

        pub fn capture_action<A: Action>(
            mut self,
            handler: impl Fn(&A, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.capture_action(handler);
            self
        }

        pub fn on_key_down(
            mut self,
            handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_key_down(handler);
            self
        }

        pub fn capture_key_down(
            mut self,
            handler: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.capture_key_down(handler);
            self
        }

        pub fn on_key_up(
            mut self,
            handler: impl Fn(&KeyUpEvent, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_key_up(handler);
            self
        }

        pub fn on_modifiers_changed(
            mut self,
            handler: impl Fn(&ModifiersChangedEvent, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_modifiers_changed(handler);
            self
        }

        pub fn window_control_area(mut self, area: WindowControlArea) -> Self {
            self.element = self.element.window_control_area(area);
            self
        }
    };
}

macro_rules! composition {
    () => {
        pub fn child(mut self, child: impl IntoElement) -> Self {
            self.element = self.element.child(child);
            self
        }

        pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
            self.element = self.element.children(children);
            self
        }
    };
}

macro_rules! identified_interactions {
    () => {
        pub fn active(mut self, build: impl FnOnce(StateStyle) -> StateStyle) -> Self {
            self.element = self.element.active(state_style(&self.style, build));
            self
        }

        pub fn tab_group(mut self) -> Self {
            self.element = self.element.tab_group();
            self
        }

        pub fn on_accessible_click(
            mut self,
            handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element =
                crate::accessibility::OnPress::on_press(self.element, click_handler(handler));
            self
        }

        pub fn on_click(
            mut self,
            handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_click(click_handler(handler));
            self
        }

        pub fn on_activate_at(
            mut self,
            handler: impl Fn(&Option<Point<Pixels>>, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = crate::components::activate(self.element, move |event, window, cx| {
                let position = match event {
                    ClickEvent::Keyboard(_) => None,
                    _ => Some(event.position()),
                };
                handler(&position, window, cx);
            });
            self.button_focus()
        }

        pub fn on_activate(
            mut self,
            handler: impl Fn(&ClickInfo, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = crate::components::activate(self.element, click_handler(handler));
            self.button_focus()
        }

        fn button_focus(mut self) -> Self {
            self.options.tab_index = Some(crate::components::BUTTON_TAB_INDEX);
            let tab_stop = self.options.tab_stop.unwrap_or(true);
            self.tab_stop(tab_stop)
                .key_context(crate::components::BUTTON_CONTEXT)
        }

        pub fn on_pointer_leave(
            mut self,
            handler: impl Fn(&(), &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self
                .element
                .hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
                .on_hover(move |hovered, window, cx| {
                    if !*hovered {
                        handler(&(), window, cx);
                    }
                });
            self
        }

        pub fn on_hover(
            mut self,
            handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
        ) -> Self {
            self.element = self.element.on_hover(handler);
            self
        }

        pub fn draggable<T: 'static, V: Render>(
            mut self,
            payload: T,
            preview: impl Fn(&T, Point<Pixels>, &mut Window, &mut App) -> Entity<V> + 'static,
        ) -> Self {
            self.element = self
                .element
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    if let Some(press) = cx.try_global::<SliderPress>() {
                        press.blocks_drag.set(true);
                    }
                })
                .on_drag(payload, preview);
            self
        }

        pub fn tooltip(self, text: impl Into<SharedString>) -> Self {
            let tooltip = crate::components::tooltip(text, &self.style.theme);
            self.tooltip_view(tooltip)
        }

        pub fn tooltip_view(
            mut self,
            build: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
        ) -> Self {
            self.element = self.element.tooltip(build);
            self
        }
    };
}
