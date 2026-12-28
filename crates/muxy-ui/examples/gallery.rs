use muxy_ui::activity::{LampSize, Spinners, lamp, progress_ring};
use muxy_ui::assets::Assets;
use muxy_ui::bars::{
    StatusItem, fact, split_action, split_button, split_chevron, split_status, status_text,
};
use muxy_ui::command_palette::{Command, CommandPalette, CommandPaletteEvent, Registry};
use muxy_ui::components::{IconGlyph, Separator, covering_tooltip};
use muxy_ui::composer::{NoticeTone, Tool, ToolSize, attachment, input_area, notice, send_button};
use muxy_ui::controls::{
    self, Button, ButtonKind, Checkbox, Choice, ControlSize, Glyph, IconButton, PickerTrigger,
    SliderDrag, Switch, TextField, collection,
};
use muxy_ui::field::PickerAnchor;
use muxy_ui::find::{self, ToolbarButton};
use muxy_ui::floating;
use muxy_ui::form::Form;
use muxy_ui::grouped_list::{self, ActionState, RowState};
use muxy_ui::icon::Icon;
use muxy_ui::menu::{Checkmark, Host, Item, Menu, Popup};
use muxy_ui::motion::{Animate, Easing};
use muxy_ui::navigation::State;
use muxy_ui::panel::{
    PaneHeader, PanelAction, PanelChrome, PanelControl, PanelMode, PanelPosition,
};
use muxy_ui::picker::{
    DropdownWidth, Picker, PickerConfig, PickerEvent, PickerItem, PickerRow, PickerTab,
};
use muxy_ui::popover::{self, Popover, PopoverAnchor};
use muxy_ui::runtime::{
    self, AppContext, Context, Entity, FluentBuilder, FocusHandle, Focusable, FontWeight,
    IntoElement, Point, Render, Window, WindowOptions, application, px,
};
use muxy_ui::scrollbar::{ScrollGrab, Scrollbar};
use muxy_ui::tabs::{self, TabDrag, TabState};
use muxy_ui::text_input::TextInput;
use muxy_ui::theme::{Metrics, Theme};
use muxy_ui::toast::{Banner, ToastKind};
use muxy_ui::webview::{Covers, Grips, SurfaceRegions};
use muxy_ui::{
    Align, Direction, Drawing, Grid, Length, Measure, Paint, Scroll, ScrollAxis, ScrollState,
    Sides, Space, Spacer, Stack, Style, TextStyle, empty_state, navigation, setup, shortcuts,
};
use std::cell::Cell;
use std::io::Write;
use std::rc::Rc;
use std::time::Duration;

type Themes = Vec<(String, Rc<Theme>)>;

fn themes(assets: &Assets) -> runtime::Result<Themes> {
    let schemes = assets.themes()?;
    let mut themes = Vec::new();
    for name in [
        "GitHub Light Default",
        "GitHub Dark Default",
        "Nord",
        "Catppuccin Latte",
    ] {
        if let Some((_, scheme)) = schemes.iter().find(|(key, _)| key == name) {
            themes.push((name.to_owned(), Rc::new(Theme::from_scheme(scheme))));
        }
    }
    if themes.is_empty() {
        return Err(std::io::Error::other("Gallery themes are missing").into());
    }
    Ok(themes)
}

#[derive(Clone, Copy)]
enum ViewAction {
    Theme(usize),
    ToggleSize,
    Reset,
}

enum GalleryPicker {
    Branches(Entity<Picker>),
    Commands(Entity<CommandPalette<usize>>),
}

struct Gallery {
    themes: Themes,
    theme: usize,
    huge: bool,
    focus: FocusHandle,
    menu_focus: FocusHandle,
    menu: Option<Menu<ViewAction>>,
    name: Entity<TextInput>,
    password: Entity<TextInput>,
    port: Entity<TextInput>,
    switches: [bool; 4],
    search: Entity<TextInput>,
    notes: Entity<TextInput>,
    compose: Entity<TextInput>,
    address: Entity<TextInput>,
    find: Entity<TextInput>,
    checks: [bool; 2],
    recording: bool,
    mode: runtime::SharedString,
    branch: runtime::SharedString,
    branch_anchor: PickerAnchor,
    picker: Option<GalleryPicker>,
    return_focus: Option<FocusHandle>,
    dialog: Option<FocusHandle>,
    panel_focus: [FocusHandle; 4],
    step: usize,
    drag: SliderDrag,
    level: f32,
    progress: u8,
    spinners: Spinners,
    covers: Covers,
    activations: usize,
    place: usize,
    expanded: [bool; 2],
    drawing: Box<dyn Fn(&Style) -> Stack>,
}

impl Host<ViewAction> for Gallery {
    fn menu(&mut self) -> Option<&mut Menu<ViewAction>> {
        self.menu.as_mut()
    }

    fn finish(&mut self, action: Option<ViewAction>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.take() else { return };
        match action {
            Some(ViewAction::Theme(index)) => self.theme = index,
            Some(ViewAction::ToggleSize) => self.set_size(!self.huge, window),
            Some(ViewAction::Reset) => {
                self.theme = 0;
                self.set_size(false, window);
            }
            None => {}
        }
        if let Some(focus) = menu.returns_focus_to.and_then(|focus| focus.upgrade()) {
            focus.focus(window, cx);
        }
        cx.notify();
    }
}

impl Gallery {
    fn new(themes: Themes, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let style = Style::new(themes[0].1.clone(), Metrics::of_window(window));
        let medium = ControlSize::Medium.input_style(&style);
        let name = cx.new(|cx| {
            TextInput::new(medium, cx)
                .with_placeholder("Server name")
                .with_text("Build server")
        });
        let notes = cx.new(|cx| {
            TextInput::new(medium, cx)
                .multiline()
                .with_placeholder("Enter a description…")
                .with_text("Keep local changes.\nReview the diff before committing.")
        });
        cx.subscribe(&notes, |_, _, _: &muxy_ui::text_input::InputEvent, cx| {
            cx.notify();
        })
        .detach();
        name.update(cx, TextInput::select_all_text);
        name.focus_handle(cx).focus(window, cx);
        Self {
            themes,
            theme: 0,
            huge: false,
            focus: cx.focus_handle(),
            menu_focus: cx.focus_handle(),
            menu: None,
            name,
            password: cx.new(|cx| {
                TextInput::new(medium, cx)
                    .secure()
                    .with_placeholder("Password")
                    .with_text("example")
            }),
            port: cx.new(|cx| {
                TextInput::new(ControlSize::Small.input_style(&style), cx).with_placeholder("Port")
            }),
            switches: [true, false, true, false],
            search: cx.new(|cx| TextInput::new(medium, cx).with_placeholder("Search servers…")),
            notes,
            address: cx.new(|cx| {
                TextInput::new(find::input_style(&style.theme, &style.metrics), cx)
                    .with_text("https://docs.example.org/reference")
            }),
            find: cx.new(|cx| {
                TextInput::new(find::input_style(&style.theme, &style.metrics), cx)
                    .with_text("reference")
            }),
            compose: cx.new(|cx| {
                TextInput::new(medium, cx)
                    .multiline()
                    .with_placeholder("Type or speak…")
            }),
            checks: [true, false],
            recording: false,
            mode: "local".into(),
            branch: "main".into(),
            branch_anchor: PickerAnchor::new(cx),
            picker: None,
            return_focus: None,
            dialog: None,
            panel_focus: std::array::from_fn(|_| cx.focus_handle()),
            step: 1,
            drag: SliderDrag::default(),
            level: 0.4,
            progress: 0,
            spinners: Spinners::default(),
            covers: Covers::default(),
            activations: 0,
            place: 0,
            expanded: [true; 2],
            drawing: Box::new(drawing_demo()),
        }
    }

    fn header(&self, style: &Style, cx: &Context<Self>) -> Stack {
        row(style)
            .child(
                Stack::block(style)
                    .text_style(TextStyle::DISPLAY.weight(FontWeight::SEMIBOLD))
                    .child("Controls"),
            )
            .child(Spacer::new(style))
            .child(
                Button::new(style, "theme", &self.themes[self.theme].0)
                    .icon(if style.theme.bg.l >= 0.5 {
                        Icon::Sun
                    } else {
                        Icon::Moon
                    })
                    .preserve_focus()
                    .on_activate(cx.listener(|gallery, _, _, cx| {
                        gallery.theme = (gallery.theme + 1) % gallery.themes.len();
                        cx.notify();
                    }))
                    .tooltip("Next theme"),
            )
            .child(
                Button::new(style, "scale", if self.huge { "Huge" } else { "Regular" })
                    .kind(ButtonKind::Outlined)
                    .preserve_focus()
                    .on_activate(cx.listener(|gallery, _, window, cx| {
                        gallery.set_size(!gallery.huge, window);
                        cx.notify();
                    }))
                    .tooltip("Change interface size"),
            )
            .child(self.menu_button(style, cx))
    }

    fn set_size(&mut self, huge: bool, window: &mut Window) {
        self.huge = huge;
        Metrics::new(if huge { 1.4 } else { 1.0 }).apply_to_window(window);
    }

    fn menu_button(&self, style: &Style, cx: &Context<Self>) -> Stack<muxy_ui::Identified> {
        let anchor = Rc::new(Cell::new(None));
        let measured = anchor.clone();
        Button::new(style, "view", "View")
            .icon(Icon::ChevronDown)
            .test_selector(|| "view".into())
            .on_activate(cx.listener(move |gallery, _, window, cx| {
                let themes = gallery
                    .themes
                    .iter()
                    .enumerate()
                    .map(|(index, (name, theme))| {
                        Item::action(name.clone(), ViewAction::Theme(index))
                            .checked_if(index == gallery.theme)
                            .swatch(theme.accent)
                    })
                    .collect();
                let items = vec![
                    Item::heading("Appearance"),
                    Item::submenu("Theme", themes),
                    Item::action("Huge interface", ViewAction::ToggleSize)
                        .checkmark(Checkmark::Checkbox)
                        .checked_if(gallery.huge),
                    Item::action("Restore defaults", ViewAction::Reset)
                        .separated_if(true)
                        .enabled(gallery.huge || gallery.theme != 0),
                ];
                let mut menu = Menu::new(items, Point::default()).highlight_first();
                menu.drops_from = anchor.get();
                menu.returns_focus_to = window.focused(cx).map(|focus| focus.downgrade());
                gallery.menu = Some(menu);
                gallery.menu_focus.focus(window, cx);
                cx.notify();
            }))
            .expanded(self.menu.is_some())
            .child(Measure::new(style, move |bounds| {
                measured.set(Some(bounds));
            }))
    }

    fn menu_layer(&self, style: &Style, window: &Window, cx: &Context<Self>) -> Option<Stack> {
        let menu = self.menu.as_ref()?;
        let popup = Popup {
            theme: &style.theme,
            metrics: style.metrics,
            focus: &self.menu_focus,
        };
        let mark = || {
            let covers = self.covers.clone();
            Some(
                Measure::new(style, move |bounds| {
                    covers.borrow_mut().push((None, bounds.into()));
                })
                .into_any_element(),
            )
        };
        Some(
            Stack::block(style)
                .absolute()
                .inset(Sides::ALL, Length::ZERO)
                .occlude(true)
                .on_press(
                    runtime::MouseButton::Left,
                    cx.listener(|gallery, _, window, cx| {
                        window.prevent_default();
                        gallery.finish(None, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(popup.render(menu, 180.0, |_, _| None, mark, window, cx)),
        )
    }

    fn count(&mut self, _: &muxy_ui::ClickInfo, _: &mut Window, cx: &mut Context<Self>) {
        self.activations += 1;
        cx.notify();
    }

    fn buttons(style: &Style, cx: &Context<Self>) -> Stack {
        let mut rows = column(style);
        for (name, size, enabled) in [
            ("Standard", ControlSize::Medium, true),
            ("Small", ControlSize::Small, true),
            ("Disabled", ControlSize::Medium, false),
        ] {
            let mut buttons = row(style).child(label(style, name));
            for (kind, text) in [
                (ButtonKind::Primary, "Save"),
                (ButtonKind::Secondary, "Cancel"),
                (ButtonKind::Danger, "Delete"),
                (ButtonKind::Outlined, "Edit"),
            ] {
                buttons = buttons.child(
                    Button::new(style, format!("{name}-{text}"), text)
                        .kind(kind)
                        .size(size)
                        .enabled(enabled)
                        .on_activate(cx.listener(Self::count)),
                );
            }
            rows = rows.child(buttons);
        }
        rows.child(
            row(style)
                .child(label(style, "With icons"))
                .child(
                    Button::new(style, "add", "Add server")
                        .kind(ButtonKind::Primary)
                        .size(ControlSize::Large)
                        .icon(Icon::Plus)
                        .on_activate(cx.listener(Self::count)),
                )
                .child(
                    Button::new(style, "browse", "Browse…")
                        .icon(Icon::Folder)
                        .on_activate(cx.listener(Self::count)),
                )
                .child(
                    Button::new(style, "remove", "")
                        .kind(ButtonKind::Danger)
                        .named("Remove")
                        .icon(Icon::Trash)
                        .on_activate(cx.listener(Self::count))
                        .tooltip("Remove"),
                ),
        )
    }

    fn icons(style: &Style, cx: &Context<Self>) -> Stack {
        let mut actions = row(style).child(label(style, "Icon actions"));
        for (name, icon, size) in [
            ("Add", Icon::Plus, ControlSize::Medium),
            ("Refresh", Icon::Refresh, ControlSize::Small),
            ("Dismiss", Icon::X, ControlSize::ExtraSmall),
        ] {
            actions = actions.child(
                IconButton::glyph(
                    style,
                    name,
                    name,
                    Glyph::new(icon, size.icon()),
                    size.height(),
                    None,
                )
                .on_activate(cx.listener(Self::count)),
            );
        }
        actions.child(
            IconButton::glyph(
                style,
                "unavailable",
                "Unavailable",
                Glyph::new(Icon::Pencil, ControlSize::Small.icon()).enabled(false),
                ControlSize::Small.height(),
                None,
            )
            .on_activate(cx.listener(Self::count)),
        )
    }

    fn fields(&self, style: &Style) -> Stack {
        column(style)
            .child(
                row(style)
                    .child(label(style, "Name"))
                    .child(TextField::new(style, "name", &self.name)),
            )
            .child(
                row(style)
                    .child(label(style, "Password"))
                    .child(TextField::new(style, "password", &self.password)),
            )
            .child(
                row(style).child(label(style, "Port")).child(
                    TextField::new(style, "port", &self.port)
                        .size(ControlSize::Small)
                        .width(style.metrics.scaled(96.0)),
                ),
            )
    }

    fn switches(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let mut switches = row(style).child(label(style, "Switches"));
        for (index, label) in ["Autosave", "Sync", "Locked", "Unavailable"]
            .into_iter()
            .enumerate()
        {
            let checked = self.switches[index];
            switches = switches.child(
                Stack::new(style)
                    .align(Align::Center)
                    .gap(Space::S3)
                    .child(
                        Switch::new(style, label, label, checked)
                            .enabled(index < 2)
                            .on_activate(cx.listener(move |gallery, _, _, cx| {
                                gallery.switches[index] = !checked;
                                cx.notify();
                            })),
                    )
                    .child(label),
            );
        }
        switches
    }

    fn choices(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let all = self.checks.iter().all(|value| *value);
        let mut checks = row(style)
            .child(label(style, "Servers"))
            .child(
                Checkbox::new(style, "all", "All", all)
                    .mixed(!all && self.checks.contains(&true))
                    .on_activate(cx.listener(move |gallery, _, _, cx| {
                        gallery.checks.fill(!all);
                        cx.notify();
                    })),
            )
            .child("All");
        for (index, name) in ["Build", "Test"].into_iter().enumerate() {
            checks = checks
                .child(
                    Checkbox::new(style, name, name, self.checks[index]).on_activate(cx.listener(
                        move |gallery, _, _, cx| {
                            gallery.checks[index] = !gallery.checks[index];
                            cx.notify();
                        },
                    )),
                )
                .child(name);
        }
        checks = checks
            .child(
                Checkbox::new(style, "locked", "Locked", true)
                    .enabled(false)
                    .on_activate(|_, _, _| {}),
            )
            .child("Locked");
        let mut locked = Choice::new("managed", "Managed");
        locked.enabled = false;
        column(style)
            .child(checks)
            .child(
                row(style)
                    .child(label(style, "Location"))
                    .child(controls::segmented(
                        style,
                        ControlSize::Medium,
                        "location",
                        "Location",
                        &[
                            Choice::new("local", "Local"),
                            Choice::new("remote", "Remote"),
                            locked,
                        ],
                        &self.mode,
                        cx.listener(|gallery, value: &runtime::SharedString, _, cx| {
                            gallery.mode = value.clone();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                row(style)
                    .id("level")
                    .slider_drag(
                        &self.drag,
                        cx.listener(|gallery, fraction: &f32, _, cx| {
                            gallery.level = *fraction;
                            cx.notify();
                        }),
                        |(), _, _| {},
                    )
                    .child(label(style, "Opacity"))
                    .child(controls::slider(
                        style,
                        "opacity",
                        "Opacity",
                        self.level,
                        (0.0, 1.0),
                        cx.listener(|gallery, grab: &controls::Grab, _, cx| {
                            gallery.level = gallery.drag.start(grab);
                            cx.notify();
                        }),
                        cx.listener(|gallery, value: &f32, _, cx| {
                            gallery.level = *value;
                            cx.notify();
                        }),
                    ))
                    .child(format!("{:.0}%", self.level * 100.0)),
            )
    }

    fn collections(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let all = self.checks.iter().all(|selected| *selected);
        let mut list = Stack::block(style);
        for (index, (name, address)) in [("Build", "dev@build"), ("Test", "dev@test")]
            .into_iter()
            .enumerate()
        {
            let selected = self.checks[index];
            list = list.child(
                collection::selectable_row(style, selected)
                    .id(("server", index))
                    .child(
                        Checkbox::new(style, ("select", index), name, selected).on_activate(
                            cx.listener(move |gallery, _, _, cx| {
                                gallery.checks[index] = !selected;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        collection::labels(style)
                            .flexible()
                            .child(collection::title(style).child(name))
                            .child(collection::description(style).child(address)),
                    )
                    .child(controls::badge(style, selected).child(if selected {
                        "Selected"
                    } else {
                        "Available"
                    })),
            );
        }
        let recording = self.recording;
        column(style)
            .child(
                collection::row(style)
                    .child(collection::heading(style).child("Collections and shortcuts"))
                    .child(Spacer::new(style))
                    .child(
                        Button::new(
                            style,
                            "toggle-all",
                            if all { "Clear selection" } else { "Select all" },
                        )
                        .kind(ButtonKind::Link)
                        .on_activate(cx.listener(
                            move |gallery, _, _, cx| {
                                gallery.checks.fill(!all);
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(list)
            .child(
                collection::row(style)
                    .child(collection::title(style).child("Recording preview"))
                    .child(Spacer::new(style))
                    .child(
                        Button::recorder(
                            style,
                            "preview-shortcut",
                            "Record Shortcut…",
                            "Cancel Recording",
                            recording,
                        )
                        .on_activate(cx.listener(
                            move |gallery, _, _, cx| {
                                gallery.recording = !recording;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        Button::new(style, "reset-preview", "Reset")
                            .enabled(recording)
                            .on_activate(cx.listener(|gallery, _, _, cx| {
                                gallery.recording = false;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn navigation(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let expanded = self.expanded[0];
        let category = |index: usize, name: &'static str| {
            navigation::item(
                style,
                ("category", index),
                name,
                self.place == index,
                cx.listener(move |gallery, _, _, cx| {
                    gallery.place = index;
                    cx.notify();
                }),
            )
        };
        let toggle = navigation::disclosure(
            style,
            "sections",
            expanded,
            cx.listener(|gallery, _, _, cx| {
                gallery.expanded[0] = !gallery.expanded[0];
                cx.notify();
            }),
        );
        let tree = Stack::new(style)
            .direction(Direction::Column)
            .flexible()
            .gap(Space::S1)
            .child(category(0, "Appearance").child(toggle).child("Appearance"))
            .when(expanded, |tree| {
                tree.child(
                    navigation::subitem(
                        style,
                        "fonts",
                        "Fonts",
                        self.place == 2,
                        cx.listener(|gallery, _, _, cx| {
                            gallery.place = 2;
                            cx.notify();
                        }),
                    )
                    .child("Fonts"),
                )
            })
            .child(category(1, "Keyboard").child("Keyboard"));
        column(style)
            .child(
                Stack::new(style)
                    .align(Align::Start)
                    .gap(Space::S8)
                    .child(tree)
                    .child(project_rows(style))
                    .child(worktree_rows(style)),
            )
            .child(project_tiles(style, cx))
    }

    fn grouped_list(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let expanded = self.expanded[1];
        let idle = grouped_list::counts(style).child(grouped_list::count(
            style,
            lamp(style, LampSize::Small, Paint::FgDim),
            2,
            Paint::FgMuted,
        ));
        let heading = grouped_list::heading(
            style,
            "grouped-heading",
            "Muxy",
            (!expanded).then(|| idle.into_any_element()),
            expanded,
            RowState::default(),
        )
        .on_activate(cx.listener(|gallery, _, _, cx| {
            gallery.expanded[1] = !gallery.expanded[1];
            cx.notify();
        }));
        let rows = Stack::new(style)
            .direction(Direction::Column)
            .flexible()
            .gap(Space::S1)
            .child(heading)
            .when(expanded, |rows| rows.children(grouped_rows(style)))
            .child(grouped_list::section(
                style,
                "grouped-section",
                "Previous 7 days",
            ))
            .child(
                grouped_list::notices(style)
                    .child(grouped_list::notice(
                        style,
                        "grouped-limit",
                        "Some history exceeds the scan limit.",
                        Paint::FgMuted,
                    ))
                    .child(grouped_list::notice(
                        style,
                        "grouped-error",
                        "Could not read some Codex sessions.",
                        style.theme.warning,
                    )),
            );
        let actions = grouped_actions().map(|(name, state)| {
            grouped_list::action(
                style,
                format!("grouped-action-{name}"),
                name,
                Icon::ListFilter,
                state,
            )
            .on_activate(cx.listener(Self::count))
        });
        let reset = Button::new(style, "grouped-reset", "Reset filters")
            .size(ControlSize::Small)
            .on_activate(cx.listener(Self::count));
        let empty = grouped_list::empty(
            style,
            "grouped-empty",
            "No matching sessions",
            Some(reset.into_any_element()),
        );
        Stack::new(style)
            .align(Align::Start)
            .fixed()
            .gap(Space::S8)
            .child(rows)
            .child(
                column(style)
                    .flexible()
                    .child(row(style).children(actions))
                    .child(empty),
            )
    }

    fn indicators(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let busy = (1..100).contains(&self.progress);
        let covers = self.covers.clone();
        let advance = Button::new(
            style,
            "advance",
            if busy { "Advance" } else { "Update all" },
        )
        .kind(ButtonKind::Primary)
        .on_activate(cx.listener(|gallery, _, _, cx| {
            gallery.progress = gallery.progress % 100 + 25;
            cx.notify();
        }))
        .tooltip_view(covering_tooltip(
            "Advance the update by one step. The spinner stops when the update finishes.",
            &style.theme,
            Rc::new(move |bounds| covers.borrow_mut().push((None, bounds.into()))),
        ));
        let mut progress = row(style)
            .child(label(style, "Progress"))
            .child(if busy {
                advance
            } else {
                advance.child(controls::count_on_accent(style, 3))
            })
            .child(progress_ring(
                style,
                Length::ICON_LG,
                f32::from(self.progress) / 100.,
                Paint::Accent,
            ))
            .child(format!("{}%", self.progress));
        if busy {
            progress = progress.child(self.spinners.glyph(
                style,
                "updating",
                Length::ICON_MD,
                Paint::Accent,
            ));
        }
        column(style)
            .child(
                row(style)
                    .child(label(style, "Shortcuts"))
                    .child(shortcuts::KeyHint::new(style, "1", style.metrics.icon_md()))
                    .child(shortcuts::KeyHint::new(
                        style,
                        "F12",
                        style.metrics.control_small(),
                    ))
                    .child(Separator::themed(style).height(Length::CONTROL_SMALL))
                    .child(
                        IconButton::glyph(
                            style,
                            "hint",
                            "Search",
                            Glyph::new(Icon::Search, Length::ICON_MD),
                            ControlSize::Small.height(),
                            Some("⌘K".into()),
                        )
                        .on_activate(cx.listener(Self::count)),
                    ),
            )
            .child(
                row(style)
                    .child(label(style, "Status"))
                    .child(controls::badge(style, false).child("Unpacked"))
                    .child(controls::badge(style, true).child("Connected"))
                    .child(controls::compact_tag(style, "PRIMARY"))
                    .child(lamp(style, LampSize::Small, Paint::Warning))
                    .child("Waiting")
                    .child(progress_ring(style, Length::ICON_MD, 0.6, Paint::Danger))
                    .child("Failed"),
            )
            .child(progress)
    }

    fn bars(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let item = |id: &'static str, name: &'static str| {
            StatusItem::new(style, id, name)
                .label(name)
                .on_activate(cx.listener(Self::count))
        };
        let separator = || Separator::themed(style);
        let status = Stack::new(style)
            .align(Align::Center)
            .wrap(true)
            .gap(Space::S1)
            .child(item("status-branch", "main").icon(Icon::Branch))
            .child(separator().height(Length::CONTROL_SMALL))
            .child(
                item("status-changes", "3 Changes")
                    .icon(Icon::ArrowUpDown)
                    .tone(Paint::Warning)
                    .open(self.menu.is_some()),
            )
            .child(separator().height(Length::CONTROL_SMALL))
            .child(split_status(
                style,
                PopoverAnchor::default(),
                item("status-commit", "Commit").icon(Icon::Commit),
                StatusItem::new(style, "status-provider", "Choose provider")
                    .on_activate(cx.listener(Self::count)),
            ))
            .child(separator().height(Length::CONTROL_SMALL))
            .child(
                item("status-offline", "PR #42")
                    .icon(Icon::PullRequest)
                    .enabled(false),
            )
            .child(separator().height(Length::CONTROL_SMALL))
            .child(status_text(style).child("Updating main"));
        let launcher = split_button(
            style,
            PopoverAnchor::default(),
            split_action(style, "launch", "Open in editor", false)
                .on_activate(cx.listener(Self::count))
                .child(IconGlyph::new(
                    Icon::Code,
                    style.metrics.icon_md(),
                    style.theme.fg,
                )),
            split_action(style, "launch-menu", "Choose editor", false)
                .on_activate(cx.listener(Self::count))
                .child(split_chevron(style, "launch-menu", false)),
        );
        column(style)
            .child(status)
            .child(row(style).child(label(style, "Launcher")).child(launcher))
            .child(fact(style, "Checks", "2 failing", Paint::Danger))
    }

    fn tabs(style: &Style, cx: &Context<Self>) -> Stack {
        let theme = &style.theme;
        let glyph = |color| {
            IconGlyph::new(Icon::Terminal, style.metrics.icon_md(), color).into_any_element()
        };
        let strip = Scroll::new(style, "gallery-tabs")
            .axis(ScrollAxis::Horizontal)
            .width(Length::FULL)
            .height(Length::px(32.0))
            .children(tab_states(theme).map(|(name, state)| {
                let id = format!("gallery-tab-{name}");
                let icon = glyph(style.paint(state.foreground()));
                tabs::tab(style, id.clone(), name, 132.0, state)
                    .on_activate(cx.listener(Self::count))
                    .child(tabs::tab_label(
                        style,
                        icon,
                        Some(name.into()),
                        &muxy_ui::Truncation::default(),
                    ))
                    .child(
                        tabs::close_button(style, format!("close-{id}"), id, state.current)
                            .on_click(cx.listener(|gallery, press, window, cx| {
                                cx.stop_propagation();
                                gallery.count(press, window, cx);
                            })),
                    )
            }));
        let button = |id, name, icon, enabled| {
            tabs::title_button(style, id, name, icon, Length::ICON_MD, enabled)
                .when(enabled, |button| {
                    button.on_activate(cx.listener(Self::count))
                })
        };
        let bar = row(style)
            .child(button(
                "title-sidebar",
                "Toggle sidebar",
                Icon::Sidebar,
                true,
            ))
            .child(button("title-back", "Back", Icon::ChevronLeft, true))
            .child(button(
                "title-forward",
                "Forward",
                Icon::ChevronRight,
                false,
            ))
            .child(tabs::title_mark(style, theme.accent))
            .child(tabs::title(style, "Window title"));
        column(style)
            .child(strip)
            .child(bar)
            .child(tabs::drag_preview(
                style,
                "Dragged tab",
                glyph(theme.fg),
                None,
                220.0,
            ))
    }

    fn panels(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let view = cx.weak_entity();
        let control = |index: usize, control| {
            let view = view.clone();
            PanelAction::control(
                runtime::SharedString::from(format!("gallery-panel-{index}")),
                control,
                self.panel_focus[index].clone(),
                move |_, cx| {
                    let _ = view.update(cx, |gallery, cx| {
                        gallery.activations += 1;
                        cx.notify();
                    });
                },
            )
        };
        let chrome = PanelChrome::new(
            "Panel",
            None,
            self.panel_focus[0].clone(),
            control(1, PanelControl::Move(PanelPosition::Right)),
            control(2, PanelControl::Mode(PanelMode::Pinned)).selected(true),
            control(3, PanelControl::Close),
            style.clone(),
        );
        let header = PaneHeader {
            background: style.theme.bg,
            foreground: style.theme.fg,
        };
        let pane = row(style)
            .child(header.handle(style, "gallery-pane", true).child("sh"))
            .children(
                [
                    ("gallery-split", "Split right", Icon::Columns),
                    ("gallery-close", "Close pane", Icon::X),
                ]
                .map(|(id, name, icon)| {
                    header
                        .action(style, id, name, icon, false)
                        .size(Length::CONTROL_SMALL)
                        .tooltip(name)
                        .on_activate(cx.listener(Self::count))
                }),
            )
            .child(
                header
                    .shortcut(style, "gallery-shortcut", "⌃`")
                    .on_activate(cx.listener(Self::count)),
            );
        let card = Stack::new(style)
            .direction(Direction::Column)
            .width(Length::scaled(320.0))
            .height(Length::scaled(120.0))
            .floating_card()
            .child(chrome);
        let pill = floating::minimized(style, "gallery-minimized")
            .width(Length::scaled(176.0))
            .height(Length::scaled(32.0))
            .padding_on(Sides::HORIZONTAL, Space::S5)
            .on_activate(cx.listener(Self::count))
            .child("Minimized terminal");
        column(style).child(pane).child(card).child(pill)
    }

    fn composer(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let tool = |id, name, icon, size| {
            Tool::new(style, id, name, icon, size).on_activate(cx.listener(Self::count))
        };
        let toolbar = Stack::new(style)
            .align(Align::Center)
            .gap(Space::S1)
            .padding_on(Sides::TOP, Space::S4)
            .child(tool(
                "compose-attach",
                "Attach file",
                Icon::Plus,
                ToolSize::Toolbar,
            ))
            .child(
                Tool::new(
                    style,
                    "compose-enhance",
                    "Enhance",
                    Icon::Sparkles,
                    ToolSize::Toolbar,
                )
                .enabled(false)
                .on_activate(cx.listener(Self::count)),
            )
            .child(Stack::block(style).flexible())
            .child(send_button(
                style,
                "compose-send",
                "Send",
                true,
                cx.listener(Self::count),
            ));
        column(style)
            .child(
                input_area(style, "compose-field", &self.compose)
                    .padding(Space::scaled(14.0))
                    .radius(muxy_ui::Radius::LG)
                    .background(Paint::Raised)
                    .child(
                        Stack::new(style)
                            .direction(Direction::Column)
                            .height(Length::scaled(72.0))
                            .child(self.compose.clone()),
                    )
                    .child(Stack::new(style).child(attachment(
                        style,
                        "session_store.rs",
                        tool(
                            "compose-remove",
                            "Remove session_store.rs",
                            Icon::X,
                            ToolSize::Tag,
                        ),
                    )))
                    .child(toolbar),
            )
            .child(notice(
                style,
                "compose-pending",
                NoticeTone::Pending,
                "Rewriting prompt…",
                None,
            ))
            .child(notice(
                style,
                "compose-preview",
                NoticeTone::Preview,
                "Enhanced Prompt",
                Some(tool(
                    "compose-discard",
                    "Discard",
                    Icon::X,
                    ToolSize::Dismiss,
                )),
            ))
            .child(notice(
                style,
                "compose-error",
                NoticeTone::Error,
                "Open a live terminal before sending.",
                Some(tool(
                    "compose-dismiss",
                    "Dismiss error",
                    Icon::X,
                    ToolSize::Dismiss,
                )),
            ))
    }

    fn browser(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let button = |id, name, icon, enabled| {
            ToolbarButton::new(style, id, name, icon)
                .enabled(enabled)
                .into_element()
                .when(enabled, |button| {
                    button.on_accessible_click(cx.listener(Self::count))
                })
        };
        let globe = IconGlyph::new(Icon::Globe, style.metrics.icon_sm(), style.theme.fg_dim);
        let bar = find::toolbar(style, "gallery-browser", "Browser", Some(0.6))
            .child(button("browse-back", "Back", Icon::ChevronLeft, true))
            .child(button(
                "browse-forward",
                "Forward",
                Icon::ChevronRight,
                false,
            ))
            .child(button("browse-stop", "Stop", Icon::X, true))
            .child(find::address(
                style,
                "gallery-address",
                &self.address,
                globe,
                None,
            ))
            .child(
                ToolbarButton::new(style, "browse-pick", "Pick element", Icon::Copy)
                    .engaged(true)
                    .into_element(),
            )
            .child(
                ToolbarButton::new(style, "browse-profile", "Profile", Icon::CircleUser)
                    .text("Default")
                    .open(true)
                    .into_element(),
            );
        let strip = find::strip(
            style,
            "gallery-find",
            "Find",
            &self.find,
            Some(find::result(style, "0 of 0", true)),
            [
                button("find-previous", "Previous match", Icon::ChevronUp, true),
                button("find-next", "Next match", Icon::ChevronDown, true),
                ToolbarButton::lettered(style, "find-case", "Ignore Case", "Aa")
                    .engaged(true)
                    .into_element(),
                button("find-close", "Close search", Icon::X, true),
            ],
        );
        let suggestions = Popover::new(style)
            .surface()
            .child(find::suggestion(
                style,
                "suggest-guide",
                Some("Getting started".into()),
                "https://docs.example.org/guide",
                true,
            ))
            .child(find::suggestion(
                style,
                "suggest-reference",
                None,
                "https://docs.example.org/reference",
                false,
            ));
        column(style)
            .child(
                Stack::new(style)
                    .direction(Direction::Column)
                    .child(bar)
                    .child(strip),
            )
            .child(suggestions)
            .child(
                find::search_link(
                    style,
                    "gallery-search-link",
                    "Search or enter address",
                    Some("⌘L".into()),
                )
                .on_click(cx.listener(Self::count)),
            )
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        if let Some(focus) = self.return_focus.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn open_commands(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let themes = self.themes.clone();
        let current = self.theme;
        let mut commands = Registry::default();
        commands.register(Command::list("themes", "Change theme", move |_| {
            let mut list = Registry::default();
            for (index, (name, theme)) in themes.iter().enumerate() {
                list.register(
                    Command::new(name.clone(), name.clone(), index)
                        .swatches(vec![
                            theme.bg,
                            theme.fg,
                            theme.accent,
                            theme.warning,
                            theme.danger,
                        ])
                        .current(index == current),
                );
            }
            list
        }));
        commands.register(Command::new("reset", "Restore default theme", 0).disabled(current == 0));
        let palette = cx.new(|cx| {
            CommandPalette::new(
                commands,
                self.themes[current].1.clone(),
                Metrics::of_window(window),
                cx,
            )
        });
        cx.subscribe_in(&palette, window, |gallery, _, event, window, cx| {
            if let CommandPaletteEvent::Selected(index) = event {
                gallery.theme = *index;
            }
            gallery.close_picker(window, cx);
        })
        .detach();
        self.return_focus = window.focused(cx);
        self.picker = Some(GalleryPicker::Commands(palette));
        cx.notify();
    }

    fn branches(&self, picker: &Entity<Picker>, cx: &mut Context<Self>) {
        picker.update(cx, |picker, cx| {
            let names = match picker.active_tab() {
                "local" => ["main", "release", "fix/search", "archive"],
                _ => [
                    "origin/main",
                    "origin/release",
                    "origin/docs",
                    "origin/archive",
                ],
            };
            let query = picker.query().trim().to_lowercase();
            let items = names
                .into_iter()
                .filter(|name| name.contains(&query))
                .map(|name| {
                    let mut row = PickerRow::new(name, name);
                    row.current = self.branch == name;
                    row.disabled = name.ends_with("archive");
                    row.trailing = row.disabled.then(|| "Read only".into());
                    PickerItem::Row(row)
                })
                .collect();
            picker.set_items(items, cx);
        });
    }

    fn toggle_branches(
        &mut self,
        _: &muxy_ui::ClickInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.close_picker(window, cx);
            return;
        }
        let mut config = PickerConfig::popover("branches", "Search branches…");
        config.tabs = vec![
            PickerTab::new("local", "Local"),
            PickerTab::new("remote", "Remote"),
        ];
        let picker = cx.new(|cx| {
            Picker::new(
                config,
                self.themes[self.theme].1.clone(),
                Metrics::of_window(window),
                cx,
            )
            .with_dropdown_anchor(self.branch_anchor.bounds.clone(), DropdownWidth::Natural)
        });
        self.branches(&picker, cx);
        cx.subscribe_in(
            &picker,
            window,
            |gallery, picker, event, window, cx| match event {
                PickerEvent::QueryChanged { .. } | PickerEvent::TabChanged(_) => {
                    gallery.branches(picker, cx);
                }
                PickerEvent::Confirmed(choice) => {
                    gallery.branch = choice.id.clone();
                    gallery.close_picker(window, cx);
                }
                PickerEvent::Dismissed => gallery.close_picker(window, cx),
                _ => {}
            },
        )
        .detach();
        self.return_focus = Some(self.branch_anchor.focus.clone());
        self.picker = Some(GalleryPicker::Branches(picker));
        cx.notify();
    }

    fn picker_layer(&self, style: &Style, cx: &Context<Self>) -> Option<Stack> {
        let picker = match self.picker.as_ref()? {
            GalleryPicker::Commands(palette) => palette.clone().into_any_element(),
            GalleryPicker::Branches(picker) => {
                let owner = cx.weak_entity();
                popover::anchored_popover(
                    self.branch_anchor.bounds.clone(),
                    picker.clone().into_any_element(),
                    move |window, cx| {
                        let _ = owner.update(cx, |gallery, cx| gallery.close_picker(window, cx));
                    },
                )
            }
        };
        Some(
            Stack::block(style)
                .absolute()
                .inset(Sides::ALL, Length::ZERO)
                .occlude(true)
                .on_press(
                    runtime::MouseButton::Left,
                    cx.listener(|gallery, _, window, cx| {
                        window.prevent_default();
                        gallery.close_picker(window, cx);
                        cx.stop_propagation();
                    }),
                )
                .child(picker),
        )
    }

    fn messages(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let examples = [
            (
                ToastKind::Success,
                "Settings saved",
                "Your changes have been applied.",
            ),
            (
                ToastKind::Warning,
                "Server update failed",
                "Could not reconnect to the updated server.",
            ),
            (
                ToastKind::Error,
                "Could not push to origin",
                "Permission denied.\nThe requested URL returned error: 403",
            ),
        ];
        let (kind, title, detail) = examples[self.step];
        column(style)
            .child(row(style).child(label(style, "Notices")).children(
                examples.iter().enumerate().map(|(index, (_, label, _))| {
                    setup::step_marker(style, ("notice", index), *label, index, self.step)
                        .on_activate(cx.listener(move |gallery, _, _, cx| {
                            gallery.step = index;
                            cx.notify();
                        }))
                }),
            ))
            .child(row(style).child(Banner::new(style, "notice", kind, title, Some(detail))))
            .child(empty_state::message(
                style,
                Icon::Window,
                "No tabs in Muxy",
                "Open a new terminal tab to start working in this project.",
                vec![
                    empty_state::action(
                        style,
                        "new-tab",
                        "New Tab",
                        ButtonKind::Primary,
                        Some("⌘T".into()),
                        cx.listener(Self::count),
                    )
                    .into_any_element(),
                ],
            ))
            .child(row(style).child(
                Button::new(style, "show-confirm", "Show confirmation").on_activate(cx.listener(
                    |gallery, _, window, cx| {
                        gallery.return_focus = window.focused(cx);
                        let focus = cx.focus_handle();
                        focus.focus(window, cx);
                        gallery.dialog = Some(focus);
                        cx.notify();
                    },
                )),
            ))
    }

    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        if let Some(focus) = self.return_focus.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn dialog_layer(&self, style: &Style, window: &Window, cx: &Context<Self>) -> Option<Stack> {
        let focus = self.dialog.as_ref()?;
        let panel = Popover::new(style);
        let title = "Close active terminal?";
        let dialog =
            panel
                .modal(
                    window.viewport_size(),
                    "confirmation",
                    title,
                    Length::scaled(420.0),
                )
                .contain_focus(focus)
                .on_key_down(
                    cx.listener(|gallery, event: &runtime::KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            gallery.close_dialog(window, cx);
                            cx.stop_propagation();
                        }
                    }),
                )
                .child(panel.modal_title(title))
                .child(
                    Stack::block(style)
                        .text_style(TextStyle::HEADLINE)
                        .text_paint(Paint::FgMuted)
                        .child("A process is still running in this terminal."),
                )
                .child(
                    panel
                        .modal_footer()
                        .child(Button::new(style, "cancel-close", "Cancel").on_activate(
                            cx.listener(|gallery, _, window, cx| {
                                gallery.close_dialog(window, cx);
                            }),
                        ))
                        .child(
                            Button::new(style, "confirm-close", "Close")
                                .kind(ButtonKind::Danger)
                                .on_activate(cx.listener(|gallery, _, window, cx| {
                                    gallery.step = 0;
                                    gallery.close_dialog(window, cx);
                                })),
                        ),
                );
        Some(panel.backdrop(dialog).occlude(true))
    }

    fn forms(&self, style: &Style, cx: &Context<Self>) -> Stack {
        let form = Form::new(style);
        let empty = self.notes.read(cx).text().trim().is_empty();
        column(style)
            .child(
                row(style)
                    .child(controls::search(style, "search", &self.search))
                    .child(muxy_ui::field::picker(
                        PickerTrigger::new(style, "branch", "Base branch", &self.branch)
                            .width(Some(style.metrics.scaled(160.0)))
                            .open(matches!(self.picker, Some(GalleryPicker::Branches(_))))
                            .on_toggle(cx.listener(Self::toggle_branches)),
                        &self.branch_anchor,
                    ))
                    .child(
                        Button::new(style, "commands", "Commands")
                            .test_selector(|| "commands".into())
                            .on_activate(cx.listener(|gallery, _, window, cx| {
                                gallery.open_commands(window, cx);
                            })),
                    ),
            )
            .child(self.choices(style, cx))
            .child(
                form.labeled(
                    "Description",
                    controls::text_area(
                        style,
                        "description",
                        &self.notes,
                        Some(style.metrics.scaled(76.0)),
                    )
                    .invalid(empty)
                    .into_any_element(),
                ),
            )
            .child(if empty {
                form.message(
                    "description-help",
                    "Enter a description.",
                    Paint::Danger,
                    true,
                )
            } else {
                form.message(
                    "description-help",
                    "Clear the description to check validation.",
                    Paint::FgMuted,
                    false,
                )
            })
    }
}

fn column(style: &Style) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .fixed()
        .gap(Space::S6)
}

fn tab_states(theme: &Theme) -> [(&'static str, TabState); 7] {
    [
        (
            "Current",
            TabState {
                current: true,
                ..TabState::default()
            },
        ),
        (
            "Inactive group",
            TabState {
                current: true,
                inactive_group: true,
                ..TabState::default()
            },
        ),
        ("Tab", TabState::default()),
        (
            "Open menu",
            TabState {
                open: true,
                ..TabState::default()
            },
        ),
        (
            "Colored",
            TabState {
                tint: Some(theme.accent),
                ..TabState::default()
            },
        ),
        (
            "Current color",
            TabState {
                current: true,
                tint: Some(theme.accent),
                ..TabState::default()
            },
        ),
        (
            "Dragged",
            TabState {
                drag: TabDrag::Lifted,
                ..TabState::default()
            },
        ),
    ]
}

fn navigation_states() -> [(&'static str, State); 4] {
    [
        ("Project", State::default()),
        ("Current project", State::current(true)),
        ("Open menu", State::open(true)),
        (
            "Missing folder",
            State {
                disabled: true,
                ..State::default()
            },
        ),
    ]
}

fn grouped_actions() -> [(&'static str, ActionState); 4] {
    let state = |active, open| ActionState { active, open };
    [
        ("Rest", state(false, false)),
        ("Open", state(false, true)),
        ("Active", state(true, false)),
        ("Active and open", state(true, true)),
    ]
}

fn grouped_rows(style: &Style) -> impl Iterator<Item = Stack<muxy_ui::Identified>> {
    let state = |current, highlighted| RowState {
        current,
        highlighted,
        focused: highlighted,
        ..RowState::default()
    };
    [
        ("Rest", state(false, false)),
        ("Current", state(true, false)),
        ("Keyboard position", state(false, true)),
        ("Keyboard position on the current row", state(true, true)),
    ]
    .into_iter()
    .map(|(name, state)| {
        grouped_list::row(style, name, state)
            .label(name)
            .padding_on(Sides::HORIZONTAL, Space::S3)
            .padding_on(Sides::VERTICAL, Space::S2)
            .child(IconGlyph::new(
                Icon::TerminalStack,
                style.metrics.icon_sm(),
                style.theme.fg_muted,
            ))
            .child(grouped_list::labels(
                style,
                grouped_list::title(style).child(name),
                grouped_list::detail(style).child("Codex · Idle"),
            ))
    })
}

fn project_mark(style: &Style, size: runtime::Pixels) -> Stack {
    navigation::mark(style, size)
        .background(Paint::AccentSoft)
        .child("P")
}

fn project_rows(style: &Style) -> Stack {
    Stack::new(style)
        .direction(Direction::Column)
        .flexible()
        .gap(Space::S1)
        .children(navigation_states().map(|(name, state)| {
            navigation::tree_row(style, name, state)
                .label(name)
                .child(project_mark(style, style.metrics.control_small()))
                .child(name)
        }))
}

fn worktree_rows(style: &Style) -> Stack {
    let disabled = State {
        disabled: true,
        ..State::default()
    };
    let worktree = |name: &'static str, state: State| {
        navigation::tree_child_row(style, name, state)
            .label(name)
            .child(navigation::tree_child_mark(style, state.current))
            .child(
                Stack::block(style)
                    .flexible()
                    .min_width(Length::ZERO)
                    .truncate()
                    .child(name),
            )
    };
    Stack::new(style)
        .direction(Direction::Column)
        .flexible()
        .gap(Space::S1)
        .children(
            [
                ("Worktree", State::default()),
                ("Current worktree", State::current(true)),
                ("Worktree menu", State::open(true)),
                ("Missing worktree", disabled),
            ]
            .map(|(name, state)| worktree(name, state)),
        )
        .child(worktree("Working worktree", State::default()).child(lamp(
            style,
            LampSize::Medium,
            Paint::Accent,
        )))
        .child(
            navigation::action_child_row(style, "new-worktree", "New Worktree", State::default())
                .child(navigation::tree_child_mark(style, false))
                .child("New Worktree"),
        )
}

fn project_tiles(style: &Style, cx: &Context<Gallery>) -> Stack {
    let metrics = style.metrics;
    row(style)
        .children(navigation_states().map(|(name, state)| {
            navigation::tree_tile(
                style,
                format!("tree-tile-{name}"),
                metrics.scaled(34.0),
                state,
            )
            .label(name)
            .child(project_mark(style, metrics.icon_xxl()))
        }))
        .children(navigation_states().map(|(name, state)| {
            let id = format!("tile-{name}");
            let glyph =
                navigation::tile_glyph(style, id.clone(), Icon::Puzzle, Length::ICON_MD, state);
            navigation::tile(style, id, name, metrics.control_large(), state)
                .when(!state.disabled, |tile| {
                    tile.on_activate(cx.listener(Gallery::count))
                })
                .child(glyph)
        }))
}

fn row(style: &Style) -> Stack {
    Stack::new(style)
        .align(Align::Center)
        .fixed()
        .wrap(true)
        .gap(Space::S4)
}

fn label(style: &Style, text: &'static str) -> Stack {
    Stack::block(style)
        .fixed()
        .width(Length::scaled(96.0))
        .text_paint(Paint::FgMuted)
        .child(text)
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.covers.borrow_mut().clear();
        let style = &Style::new(
            self.themes[self.theme].1.clone(),
            Metrics::of_window(window),
        );
        self.compose.update(cx, |input, cx| {
            input.set_style(ControlSize::Medium.input_style(style), cx);
        });
        for input in [&self.address, &self.find] {
            input.update(cx, |input, cx| {
                input.set_style(find::input_style(&style.theme, &style.metrics), cx);
            });
        }
        let content = Scroll::new(style, "gallery")
            .contain_focus(&self.focus)
            .fill()
            .background(Paint::Bg)
            .text_style(TextStyle::EMPHASIS)
            .text_paint(Paint::Fg)
            .align(Align::Center)
            .padding(Space::S9)
            .child(
                column(style)
                    .width(Length::FULL)
                    .max_width(Length::scaled(580.0))
                    .gap(Space::S8)
                    .child(self.header(style, cx))
                    .child(Stack::block(style).text_paint(Paint::FgMuted).child(
                        "Use Tab and Shift-Tab to move focus. Press Space or Enter to activate.",
                    ))
                    .child(Self::buttons(style, cx))
                    .child(Self::icons(style, cx))
                    .child(self.fields(style))
                    .child(self.switches(style, cx))
                    .child(
                        Stack::block(style)
                            .text_paint(Paint::FgMuted)
                            .child(format!("Button activations  ·  {}", self.activations)),
                    )
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Fields and choices"),
                    )
                    .child(self.forms(style, cx))
                    .child(self.collections(style, cx))
                    .child(self.navigation(style, cx))
                    .child(self.grouped_list(style, cx))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Hints and activity"),
                    )
                    .child(self.indicators(style, cx))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Bars"),
                    )
                    .child(self.bars(style, cx))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Tabs and title bars"),
                    )
                    .child(Self::tabs(style, cx))
                    .child(heading(style, "Panels"))
                    .child(self.panels(style, cx))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Composer"),
                    )
                    .child(self.composer(style, cx))
                    .child(heading(style, "Browser and Find"))
                    .child(self.browser(style, cx))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Dialogs and messages"),
                    )
                    .child(self.messages(style, cx))
                    .child(
                        Stack::block(style)
                            .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
                            .child("Scrolling and drawing"),
                    )
                    .child((self.drawing)(style)),
            );
        Stack::block(style)
            .fill()
            .child(content)
            .children(self.menu_layer(style, window, cx))
            .children(self.picker_layer(style, cx))
            .children(self.dialog_layer(style, window, cx))
            .child(SurfaceRegions::new(&self.covers, &Grips::default()).present(&self.spinners))
    }
}

fn main() -> runtime::Result<()> {
    let assets = Assets::default();
    let themes = themes(&assets)?;
    application().with_assets(assets).run(move |cx| {
        shortcuts::register(shortcuts::defaults(), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let open = cx.open_window(WindowOptions::default(), move |window, cx| {
            cx.new(|cx| Gallery::new(themes, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = open.await {
                let _ = writeln!(std::io::stderr(), "{error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}

fn heading(style: &Style, title: &'static str) -> Stack {
    Stack::block(style)
        .text_style(TextStyle::HEADLINE.weight(FontWeight::SEMIBOLD))
        .child(title)
}

fn scroll_track(
    style: &Style,
    scroll: &ScrollState,
    drag: &Rc<Cell<Option<(ScrollGrab, runtime::Pixels)>>>,
) -> impl IntoElement {
    let start = drag.clone();
    let active = drag.clone();
    let moving = drag.clone();
    let finish = drag.clone();
    let initial = scroll.clone();
    let state = scroll.clone();
    Scrollbar::new(style, "track", scroll)
        .on_grab(move |grab, window, _| {
            start.set(Some((*grab, initial.offset().y)));
            window.refresh();
        })
        .track_drag(
            move |_| active.get().is_some(),
            move |at, window, _| {
                if let Some((grab, offset)) = moving.get() {
                    let y = offset - (at.y - grab.pointer) * grab.ratio;
                    state.set_offset(Point::new(
                        state.offset().x,
                        y.clamp(-state.max_offset().y, px(0.0)),
                    ));
                    window.refresh();
                }
            },
            move |(), _, _| finish.set(None),
        )
        .absolute()
        .right(Length::ZERO)
        .height(Length::FULL)
}

fn drawing_demo() -> impl Fn(&Style) -> Stack {
    let scroll = ScrollState::new();
    let drag = Rc::new(Cell::new(None));
    let filled = Rc::new(Cell::new(false));
    move |style| {
        let toggle = filled.clone();
        let enabled = filled.get();
        let reset = scroll.clone();
        let header = navigation::item(style, "first", "First item", false, move |_, window, _| {
            reset.scroll_to_top_of_item(0);
            window.refresh();
        })
        .child("First item");
        let control =
            Switch::new(style, "fill", "Fill", enabled).on_activate(move |_, window, _| {
                toggle.set(!enabled);
                window.refresh();
            });
        let clear = filled.clone();
        let position = scroll.clone();
        let reset_button = Button::new(style, ("reset", 1usize), "Reset")
            .kind(ButtonKind::Outlined)
            .on_activate(move |_, window, _| {
                clear.set(false);
                position.set_offset_preserving_target(Point::default());
                window.refresh();
            });
        let last = scroll.clone();
        let end = IconButton::toolbar(style, "last", "Last item", Icon::ChevronDown).on_activate(
            move |_, window, _| {
                last.reveal_item(39);
                window.refresh();
            },
        );
        let items = Scroll::with_state(style, "items", &scroll)
            .fill()
            .children((0_usize..40).map(|row| {
                Grid::new(style, 4)
                    .width(Length::FULL)
                    .fixed()
                    .gap(Space::S3)
                    .children((0..4).map(move |col| {
                        let index = row * 4 + col;
                        let drawing = Drawing::new(style, move |bounds, canvas| {
                            if enabled {
                                canvas.rect(bounds, px(4.0), Paint::AccentSoft);
                            }
                            canvas.stroke(
                                [bounds.origin, bounds.bottom_right()],
                                px(2.0),
                                None,
                                Paint::Accent,
                            );
                        })
                        .size(Length::scaled(30.0));
                        Stack::new(style)
                            .padding(Space::S2)
                            .child(drawing)
                            .child(format!("{}", index + 1))
                            .animate(
                                ("tile", index),
                                Duration::from_millis(240),
                                Easing::EaseOutQuint,
                                Stack::opacity,
                            )
                    }))
            }));
        Popover::new(style)
            .surface()
            .width(Length::scaled(420.0))
            .child(
                controls::card(style)
                    .flex_layout(Direction::Row)
                    .align(Align::Center)
                    .child(header)
                    .child(controls::badge(style, enabled).child(if enabled {
                        "Filled"
                    } else {
                        "Outline"
                    }))
                    .child(reset_button)
                    .child(end),
            )
            .child(Form::new(style).row("Fill", None, control.into_any_element(), false))
            .child(
                Stack::new(style)
                    .relative()
                    .height(Length::scaled(260.0))
                    .child(items)
                    .child(scroll_track(style, &scroll, &drag)),
            )
            .child(Drawing::matrix(style, 9, 1, |x, y| x == y || x + y == 8).size(px(44.0)))
    }
}
