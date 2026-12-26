use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use libghostty_vt::render::{CellIterator, Dirty, RenderState, RowIteration, RowIterator};
use libghostty_vt::screen::{CellContentTag, CellWide, Screen, TrackedGridRef};
use libghostty_vt::style::{PaletteIndex, RgbColor, StyleColor, Underline as EngineUnderline};
use libghostty_vt::terminal::{
    ClipboardLocation, ClipboardWriteError, ColorScheme, CompressionMode, Mode, Point,
    PointCoordinate, PointSpace, ScrollViewport, SemanticPromptKind, Terminal as Engine,
    UnknownSequence,
};
use libghostty_vt::{key, mouse};

use crate::error::{TerminalError, TerminalStep};
use crate::events::{Events, TerminalEvent};
use crate::runs::RunBuilder;
use crate::screen::{
    Color, Cursor, InputModes, Modes, Modifiers, MouseAction, MouseButton, MouseEvent, Row, Run,
    ScrollDirection, Size, Style, hash_runs,
};

type EngineResult<T> = Result<T, libghostty_vt::Error>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalArchive {
    pub graphics: crate::Graphics,
    pub size: Size,
    pub rows: Vec<Row>,
    pub cursor: Cursor,
    pub history: Vec<Vec<Run>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalHistory {
    pub rows: Vec<Row>,
    pub prompts: Vec<u16>,
    pub links: Vec<crate::LinkRow>,
    pub graphics: Option<crate::Graphics>,
}

#[derive(Debug)]
pub struct TerminalSnapshot {
    bytes: Vec<u8>,
    size: Size,
    cell: crate::CellSize,
}

impl TerminalSnapshot {
    pub fn archive(&self) -> Result<TerminalArchive, TerminalError> {
        let failed = |error| TerminalError::wrap(TerminalStep::Snapshot, error);
        let mut decoder = libghostty_vt::snapshot::Decoder::new_buf(&self.bytes).map_err(failed)?;
        decoder
            .set_kitty_image_storage_limit(crate::graphics::STORAGE_LIMIT as u64)
            .map_err(failed)?;
        let mut decoder = decoder.ready().map_err(failed)?;
        decoder
            .terminal_mut()
            .set_scrollback_max_bytes(None)
            .map_err(failed)?;
        while decoder.next().map_err(failed)?.is_some() {}
        let engine = decoder.into_terminal();
        let mut terminal = Terminal::wrap(
            engine,
            self.size,
            Rc::default(),
            Events::default(),
            Rc::default(),
            Rc::default(),
        )?;
        terminal.cell = self.cell;
        terminal.graphics_cache.stills_only();
        let graphics = terminal.graphics()?;
        let rows = terminal.screen()?;
        let cursor = terminal.cursor()?;
        terminal.engine.vt_write(b"\x1b[?47l");
        Ok(TerminalArchive {
            graphics,
            size: self.size,
            rows,
            cursor,
            history: terminal.capture_history()?,
        })
    }
}

const MAX_RESUME_REPORT: usize = 4096;
const MAX_PENDING_RESUME_REPORTS: usize = 16;

fn capture_resume_reports(
    engine: &mut Engine<'static, 'static>,
) -> Result<Rc<RefCell<Vec<Vec<u8>>>>, libghostty_vt::Error> {
    let resume_reports = Rc::new(RefCell::new(Vec::new()));
    let reports = Rc::clone(&resume_reports);
    engine
        .set_unknown_max_bytes(MAX_RESUME_REPORT)?
        .on_unknown_sequence(move |_, sequence| {
            if let UnknownSequence::Osc {
                content,
                truncated: false,
                ..
            } = sequence
                && let Some(body) = content.strip_prefix(b"7577;")
            {
                let mut reports = reports.borrow_mut();
                if reports.len() < MAX_PENDING_RESUME_REPORTS {
                    reports.push(body.to_vec());
                }
            }
        })?;
    Ok(resume_reports)
}

#[derive(Debug)]
pub struct Terminal {
    engine: Engine<'static, 'static>,
    render: RenderState<'static>,
    rows: RowIterator<'static>,
    cells: CellIterator<'static>,
    pty_output: Rc<RefCell<Vec<u8>>>,
    events: Events,
    progress: Rc<RefCell<crate::progress::Progress>>,
    resume_reports: Rc<RefCell<Vec<Vec<u8>>>>,
    row_hashes: Vec<Option<u64>>,
    links: Vec<crate::links::CachedRow>,
    text: String,
    redraw_all: bool,
    size: Size,
    history_generation: u64,
    history_anchor: Option<(TrackedGridRef, PointCoordinate)>,
    history_screen: Screen,
    history_count: usize,
    mouse_encoder: mouse::Encoder<'static>,
    mouse_event: mouse::Event<'static>,
    held_buttons: Vec<MouseButton>,
    last_motion: Vec<u8>,
    keyboard: crate::input::Keyboard,
    graphics_cache: crate::graphics::Cache,
    inline_images: crate::graphics::Interceptor,
    cell: crate::CellSize,
}

impl Terminal {
    pub fn new(size: Size, history_budget_bytes: usize) -> Result<Self, TerminalError> {
        let create = |error| TerminalError::wrap(TerminalStep::Create, error);
        crate::graphics::install_png_decoder().map_err(create)?;
        let mut engine = Engine::new(size.cols, size.rows).map_err(create)?;
        engine
            .set_scrollback_max_bytes(Some(history_budget_bytes))
            .map_err(create)?
            .set_default_cursor_blink(Some(true))
            .map_err(create)?
            .set_default_mode(Mode::GRAPHEME_CLUSTER, true)
            .map_err(create)?;
        crate::graphics::configure(&mut engine).map_err(create)?;
        engine.resize(size.cols, size.rows, 8, 16).map_err(create)?;
        let pty_output = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&pty_output);
        engine
            .on_pty_write(move |_, bytes| sink.borrow_mut().extend_from_slice(bytes))
            .map_err(create)?;
        let events = Events::default();
        let title = Rc::clone(&events.title);
        let directory = Rc::clone(&events.directory);
        let clipboard_write = Rc::clone(&events.clipboard_write);
        let bell = Rc::clone(&events.bell);
        let resume_reports = capture_resume_reports(&mut engine).map_err(create)?;
        engine
            .on_title_changed(move |_| title.set(true))
            .map_err(create)?;
        engine
            .on_pwd_changed(move |_| directory.set(true))
            .map_err(create)?;
        engine
            .on_clipboard_write(move |_, write| {
                let result = (|| {
                    if write.location() != ClipboardLocation::Standard {
                        return Err(ClipboardWriteError::Unsupported);
                    }
                    let Some(content) = write
                        .contents()
                        .find(|content| content.mime == b"text/plain")
                    else {
                        return Err(ClipboardWriteError::Unsupported);
                    };
                    if content.data.is_empty()
                        || content.data.len() > muxy_protocol::MAX_CLIPBOARD_TEXT
                    {
                        return Err(ClipboardWriteError::InvalidData);
                    }
                    let text = std::str::from_utf8(content.data)
                        .map_err(|_| ClipboardWriteError::InvalidData)?;
                    clipboard_write.borrow_mut().replace(text.to_owned());
                    Ok(())
                })();
                write.reply(result, false);
            })
            .map_err(create)?;
        engine.on_bell(move |_| bell.set(true)).map_err(create)?;
        let progress = Rc::new(RefCell::new(crate::progress::Progress::default()));
        let reports = Rc::clone(&progress);
        engine
            .on_progress_report(move |_, report| {
                if let Ok(state) = report.state() {
                    reports.borrow_mut().report(state, report.progress());
                }
            })
            .map_err(create)?;
        let programs = Rc::clone(&progress);
        engine
            .on_program_status(move |_, report| {
                use crate::program_status::Change;
                if let Some(change) = Change::of(report) {
                    programs.borrow_mut().set_program(match change {
                        Change::Replace(program) => Some(program),
                        Change::Clear => None,
                    });
                }
            })
            .map_err(create)?;
        let prompts = Rc::clone(&progress);
        engine
            .on_semantic_prompt(move |_, event| {
                if let Ok(SemanticPromptKind::PromptStart) = event.kind() {
                    prompts.borrow_mut().end_program();
                }
            })
            .map_err(create)?;
        engine
            .on_color_scheme(|terminal| {
                terminal
                    .default_bg_color()
                    .ok()
                    .map(|background| background.map_or(ColorScheme::Dark, color_scheme))
            })
            .map_err(create)?;
        Self::wrap(engine, size, pty_output, events, progress, resume_reports)
    }

    fn wrap(
        engine: Engine<'static, 'static>,
        size: Size,
        pty_output: Rc<RefCell<Vec<u8>>>,
        events: Events,
        progress: Rc<RefCell<crate::progress::Progress>>,
        resume_reports: Rc<RefCell<Vec<Vec<u8>>>>,
    ) -> Result<Self, TerminalError> {
        let create = |error| TerminalError::wrap(TerminalStep::Create, error);
        Ok(Self {
            engine,
            render: RenderState::new().map_err(create)?,
            rows: RowIterator::new().map_err(create)?,
            cells: CellIterator::new().map_err(create)?,
            pty_output,
            events,
            progress,
            resume_reports,
            row_hashes: Vec::new(),
            links: Vec::new(),
            text: String::new(),
            redraw_all: true,
            size,
            history_generation: 0,
            history_anchor: None,
            history_screen: Screen::Primary,
            history_count: 0,
            mouse_encoder: {
                let mut encoder = mouse::Encoder::new().map_err(create)?;
                encoder.set_size(mouse_size(size, crate::CellSize::default()));
                encoder
            },
            mouse_event: mouse::Event::new().map_err(create)?,
            held_buttons: Vec::new(),
            last_motion: Vec::new(),
            keyboard: crate::input::Keyboard::new().map_err(create)?,
            graphics_cache: crate::graphics::Cache::new().map_err(create)?,
            inline_images: crate::graphics::Interceptor::default(),
            cell: crate::CellSize::default(),
        })
    }

    pub fn set_defaults(
        &mut self,
        defaults: &muxy_protocol::TerminalColors,
    ) -> Result<(), TerminalError> {
        let colors = |error| TerminalError::wrap(TerminalStep::Colors, error);
        let previous_colors = (
            self.engine.default_fg_color().map_err(colors)?,
            self.engine.default_bg_color().map_err(colors)?,
            self.engine.default_cursor_color().map_err(colors)?,
        );
        let previous_palette = self.engine.default_color_palette().map_err(colors)?;
        self.engine
            .set_default_color_palette(None)
            .map_err(colors)?;
        self.set_colors(
            defaults.foreground,
            defaults.background,
            defaults.cursor,
            defaults.ansi,
        )?;
        let mut palette = self.engine.default_color_palette().map_err(colors)?;
        for (&index, &[r, g, b]) in &defaults.palette {
            palette.set(PaletteIndex(index), RgbColor { r, g, b });
        }
        let style = defaults.cursor_style.map(|style| match style {
            crate::CursorShape::Block | crate::CursorShape::Unrecognized(_) => {
                libghostty_vt::terminal::CursorStyle::Block
            }
            crate::CursorShape::Bar => libghostty_vt::terminal::CursorStyle::Bar,
            crate::CursorShape::Underline => libghostty_vt::terminal::CursorStyle::Underline,
            crate::CursorShape::Hollow => libghostty_vt::terminal::CursorStyle::BlockHollow,
        });
        self.engine
            .set_default_color_palette(Some(palette))
            .map_err(colors)?
            .set_default_cursor_style(style)
            .map_err(colors)?
            .set_default_cursor_blink(Some(defaults.cursor_blink.unwrap_or(true)))
            .map_err(colors)?;
        let current_colors = (
            self.engine.default_fg_color().map_err(colors)?,
            self.engine.default_bg_color().map_err(colors)?,
            self.engine.default_cursor_color().map_err(colors)?,
        );
        if (previous_colors != current_colors || previous_palette.0 != palette.0)
            && self
                .engine
                .mode(Mode::COLOR_SCHEME_REPORT)
                .map_err(colors)?
        {
            self.push_color_scheme_report()?;
        }
        Ok(())
    }

    pub fn set_colors(
        &mut self,
        foreground: [u8; 3],
        background: [u8; 3],
        cursor: [u8; 3],
        ansi: [[u8; 3]; 16],
    ) -> Result<(), TerminalError> {
        let colors = |error| TerminalError::wrap(TerminalStep::Colors, error);
        let rgb = |[r, g, b]: [u8; 3]| RgbColor { r, g, b };
        self.engine
            .set_default_fg_color(Some(rgb(foreground)))
            .map_err(colors)?
            .set_default_bg_color(Some(rgb(background)))
            .map_err(colors)?
            .set_default_cursor_color(Some(rgb(cursor)))
            .map_err(colors)?;
        let mut palette = self.engine.default_color_palette().map_err(colors)?;
        for (index, color) in (0_u8..16).zip(ansi) {
            palette.set(PaletteIndex(index), rgb(color));
        }
        self.engine
            .set_default_color_palette(Some(palette))
            .map_err(colors)?;
        Ok(())
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        use crate::graphics::Piece;
        let Self {
            engine,
            inline_images,
            cell,
            ..
        } = self;
        inline_images.feed(bytes, |piece| match piece {
            Piece::Text(text) => {
                engine.vt_write(text);
                crate::graphics::attach_films(engine);
            }
            Piece::Sixel { params, data } => {
                crate::graphics::show_sixel(engine, *cell, params, data);
            }
            Piece::Iterm(file) => crate::graphics::show_iterm(engine, *cell, file),
        });
    }

    fn push_color_scheme_report(&mut self) -> Result<(), TerminalError> {
        let colors = |error| TerminalError::wrap(TerminalStep::Colors, error);
        let scheme = match self.engine.default_bg_color().map_err(colors)? {
            Some(background) => color_scheme(background),
            None => ColorScheme::Dark,
        };
        let mut report = [0; 16];
        let len = scheme.encode_report(&mut report).map_err(colors)?;
        self.pty_output
            .borrow_mut()
            .extend_from_slice(&report[..len]);
        Ok(())
    }

    pub fn clear_screen(&mut self) -> Result<bool, TerminalError> {
        if self
            .engine
            .active_screen()
            .map_err(|error| TerminalError::wrap(TerminalStep::History, error))?
            == Screen::Alternate
        {
            return Ok(false);
        }
        if self.engine.clear_screen() {
            self.pty_output.borrow_mut().push(0x0c);
        }
        self.history_generation = self.history_generation.wrapping_add(1);
        self.history_anchor = None;
        self.history_count = 0;
        self.redraw_all = true;
        Ok(true)
    }

    pub fn program_status(&self) -> Option<crate::ProgramStatus> {
        self.progress.borrow().program().cloned()
    }

    pub fn program_reports(&self) -> u64 {
        self.progress.borrow().program_reports()
    }

    pub fn take_resume_reports(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut *self.resume_reports.borrow_mut())
    }

    pub fn end_program_status(&mut self) {
        self.progress.borrow_mut().end_program();
    }

    pub fn take_events(&mut self) -> Vec<TerminalEvent> {
        let mut events = Vec::new();
        if let Some(progress) = self.progress.borrow_mut().take(std::time::Instant::now()) {
            events.push(progress);
        }
        if self.events.title.replace(false)
            && let Ok(title) = self.engine.title()
        {
            events.push(TerminalEvent::Title(
                String::from_utf8_lossy(title).into_owned(),
            ));
        }
        if self.events.directory.replace(false)
            && let Ok(directory) = self.engine.pwd()
        {
            events.push(TerminalEvent::Directory(directory.to_vec()));
        }
        if let Some(text) = self.events.clipboard_write.borrow_mut().take() {
            events.push(TerminalEvent::ClipboardWrite(text));
        }
        if self.events.bell.replace(false) {
            events.push(TerminalEvent::Bell);
        }
        events
    }

    pub fn resize(&mut self, size: Size) -> Result<(), TerminalError> {
        self.engine
            .resize(
                size.cols,
                size.rows,
                u32::from(self.cell.width),
                u32::from(self.cell.height),
            )
            .map_err(|error| TerminalError::wrap(TerminalStep::Resize, error))?;
        self.redraw_all = true;
        self.size = size;
        self.mouse_encoder.set_size(mouse_size(size, self.cell));
        self.mouse_encoder.reset();
        self.last_motion.clear();
        self.history_generation = self.history_generation.wrapping_add(1);
        self.history_anchor = None;
        Ok(())
    }

    pub fn graphics(&mut self) -> Result<crate::Graphics, TerminalError> {
        self.graphics_at(crate::graphics::Resolution::Fitted)
    }

    pub fn full_graphics(&mut self) -> Result<crate::Graphics, TerminalError> {
        self.graphics_at(crate::graphics::Resolution::Full)
    }

    pub fn release_full_graphics(&mut self) {
        self.graphics_cache.release_full();
    }

    fn graphics_at(
        &mut self,
        resolution: crate::graphics::Resolution,
    ) -> Result<crate::Graphics, TerminalError> {
        self.graphics_cache
            .snapshot(&self.engine, &mut self.render, self.cell, resolution)
            .map_err(|error| TerminalError::wrap(TerminalStep::Render, error))
    }

    pub fn image_frames(
        &self,
        image: u32,
        keys: &[u64],
    ) -> Result<Vec<muxy_protocol::ImageFrame>, TerminalError> {
        self.graphics_cache
            .frames(&self.engine, image, keys)
            .map_err(|error| TerminalError::wrap(TerminalStep::Render, error))
    }

    pub fn set_cell_size(&mut self, cell: crate::CellSize) -> Result<(), TerminalError> {
        self.cell = cell;
        self.mouse_encoder.set_size(mouse_size(self.size, cell));
        self.mouse_encoder.reset();
        self.last_motion.clear();
        self.engine
            .resize(
                self.size.cols,
                self.size.rows,
                u32::from(cell.width),
                u32::from(cell.height),
            )
            .map_err(|error| TerminalError::wrap(TerminalStep::Resize, error))
    }

    pub fn synchronized_output(&self) -> Result<bool, TerminalError> {
        self.engine
            .mode(Mode::SYNC_OUTPUT)
            .map_err(|error| TerminalError::wrap(TerminalStep::Mode, error))
    }

    pub fn end_synchronized_output(&mut self) -> Result<(), TerminalError> {
        self.engine
            .set_mode(Mode::SYNC_OUTPUT, false)
            .map(|_| ())
            .map_err(|error| TerminalError::wrap(TerminalStep::Mode, error))
    }

    pub fn cursor_blinking(&self) -> Result<bool, TerminalError> {
        self.engine
            .mode(Mode::CURSOR_BLINKING)
            .map_err(|error| TerminalError::wrap(TerminalStep::Cursor, error))
    }

    pub fn cursor(&mut self) -> Result<Cursor, TerminalError> {
        let query = |error| TerminalError::wrap(TerminalStep::Cursor, error);
        let row = self.engine.cursor_y().map_err(query)?;
        let col = self.engine.cursor_x().map_err(query)?;
        let snapshot = self.render.update(&self.engine).map_err(query)?;
        let visible = snapshot.cursor_visible().map_err(query)?;
        let shape = match snapshot.cursor_visual_style().map_err(query)? {
            libghostty_vt::render::CursorVisualStyle::Bar => crate::CursorShape::Bar,
            libghostty_vt::render::CursorVisualStyle::Underline => crate::CursorShape::Underline,
            libghostty_vt::render::CursorVisualStyle::BlockHollow => crate::CursorShape::Hollow,
            _ => crate::CursorShape::Block,
        };
        Ok(Cursor {
            shape,
            row,
            col,
            visible,
        })
    }

    pub fn modes(&self) -> Result<Modes, TerminalError> {
        let query = |error| TerminalError::wrap(TerminalStep::Mode, error);
        Ok(Modes {
            application_cursor_keys: self.engine.mode(Mode::DECCKM).map_err(query)?,
            bracketed_paste: self.engine.mode(Mode::BRACKETED_PASTE).map_err(query)?,
        })
    }

    pub fn input_modes(&self) -> Result<InputModes, TerminalError> {
        let query = |error| TerminalError::wrap(TerminalStep::Mode, error);
        Ok(InputModes {
            mouse_tracking: self.engine.is_mouse_tracking().map_err(query)?,
            alternate_scroll: self.engine.mode(Mode::ALT_SCROLL).map_err(query)?
                && self.engine.active_screen().map_err(query)? == Screen::Alternate,
            focus_events: self.engine.mode(Mode::FOCUS_EVENT).map_err(query)?,
            mouse_pixels: self.engine.mode(Mode::SGR_PIXELS_MOUSE).map_err(query)?,
        })
    }

    pub fn encode_key(&mut self, event: muxy_protocol::KeyEvent) -> Result<Vec<u8>, TerminalError> {
        self.keyboard
            .encode(&self.engine, event)
            .map_err(|error| TerminalError::wrap(TerminalStep::Input, error))
    }

    pub fn encode_paste(&self, bytes: Vec<u8>) -> Result<Vec<u8>, TerminalError> {
        crate::input::paste(bytes, self.modes()?.bracketed_paste)
            .map_err(|error| TerminalError::wrap(TerminalStep::Input, error))
    }

    pub fn encode_focus(&self, focused: bool) -> Result<Vec<u8>, TerminalError> {
        if self.input_modes()?.focus_events {
            Ok(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec())
        } else {
            Ok(Vec::new())
        }
    }

    pub fn encode_mouse(&mut self, event: &MouseEvent) -> Result<Vec<u8>, TerminalError> {
        let modes = self.input_modes()?;
        if !modes.mouse_tracking {
            self.held_buttons.clear();
            self.last_motion.clear();
            self.mouse_encoder.reset();
            if modes.alternate_scroll
                && event.action == MouseAction::Scroll
                && let Some(direction) = event.scroll
            {
                let prefix = if self.modes()?.application_cursor_keys {
                    b'O'
                } else {
                    b'['
                };
                let suffix = match direction {
                    ScrollDirection::Up => b'A',
                    ScrollDirection::Down => b'B',
                    ScrollDirection::Unrecognized(_) => return Ok(Vec::new()),
                };
                return Ok([0x1b, prefix, suffix].repeat(3));
            }
            return Ok(Vec::new());
        }
        if let Some(button) = event.button {
            match event.action {
                MouseAction::Press if !self.held_buttons.contains(&button) => {
                    self.held_buttons.push(button);
                }
                MouseAction::Release => self.held_buttons.retain(|held| *held != button),
                _ => {}
            }
        }
        let (action, button) = match event.action {
            MouseAction::Press => (mouse::Action::Press, event.button.map(mouse_button)),
            MouseAction::Release => (mouse::Action::Release, event.button.map(mouse_button)),
            MouseAction::Motion => (mouse::Action::Motion, event.button.map(mouse_button)),
            MouseAction::Scroll => {
                let Some(direction) = event.scroll else {
                    return Ok(Vec::new());
                };
                (
                    mouse::Action::Press,
                    Some(match direction {
                        ScrollDirection::Up => mouse::Button::Four,
                        ScrollDirection::Down => mouse::Button::Five,
                        ScrollDirection::Unrecognized(_) => return Ok(Vec::new()),
                    }),
                )
            }
        };
        self.mouse_encoder
            .set_options_from_terminal(&self.engine)
            .set_any_button_pressed(!self.held_buttons.is_empty());
        self.mouse_event
            .set_action(action)
            .set_button(button)
            .set_mods(mouse_modifiers(event.modifiers))
            .set_position(mouse_position(
                event,
                self.size,
                self.cell,
                modes.mouse_pixels,
            ));
        let mut bytes = Vec::new();
        self.mouse_encoder
            .encode_to_vec(&self.mouse_event, &mut bytes)
            .map_err(|error| TerminalError::wrap(TerminalStep::Input, error))?;
        if event.action != MouseAction::Motion {
            self.last_motion.clear();
        } else if bytes == self.last_motion {
            return Ok(Vec::new());
        } else {
            self.last_motion.clone_from(&bytes);
        }
        Ok(bytes)
    }

    pub fn screen(&mut self) -> Result<Vec<Row>, TerminalError> {
        self.screen_with_prompts().map(|(rows, _)| rows)
    }

    pub fn detection_text(&mut self) -> Result<String, TerminalError> {
        let query = |error| TerminalError::wrap(TerminalStep::Render, error);
        let snapshot = self.render.update(&self.engine).map_err(query)?;
        let start = snapshot.rows().map_err(query)?.saturating_sub(80);
        let mut iteration = self.rows.update(&snapshot).map_err(query)?;
        let mut text = String::new();
        let mut index = 0;
        while let Some(row) = iteration.next() {
            if index >= start {
                let runs = row_runs(&mut self.cells, row, &mut self.text).map_err(query)?;
                for run in runs {
                    text.push_str(&run.text);
                }
                text.push('\n');
                while text.len() > 128 * 1024 {
                    let end = text.find('\n').map_or(text.len(), |index| index + 1);
                    text.drain(..end);
                }
            }
            index += 1;
        }
        Ok(text)
    }

    pub fn screen_prompts(&mut self) -> Result<Vec<u16>, TerminalError> {
        let query = |error| TerminalError::wrap(TerminalStep::Render, error);
        let snapshot = self.render.update(&self.engine).map_err(query)?;
        let mut iteration = self.rows.update(&snapshot).map_err(query)?;
        let mut prompts = Vec::new();
        let mut index = 0;
        while let Some(row) = iteration.next() {
            if is_prompt(row).map_err(query)? {
                prompts.push(index);
            }
            index += 1;
        }
        Ok(prompts)
    }

    fn screen_with_prompts(&mut self) -> Result<(Vec<Row>, Vec<u16>), TerminalError> {
        let render = |error| TerminalError::wrap(TerminalStep::Render, error);
        let snapshot = self.render.update(&self.engine).map_err(render)?;
        let mut iteration = self.rows.update(&snapshot).map_err(render)?;
        let mut rows = Vec::with_capacity(usize::from(snapshot.rows().map_err(render)?));
        let mut prompts = Vec::new();
        let mut index = 0;
        while let Some(row) = iteration.next() {
            if is_prompt(row).map_err(render)? {
                prompts.push(index);
            }
            let runs = row_runs(&mut self.cells, row, &mut self.text).map_err(render)?;
            rows.push(Row { index, runs });
            index += 1;
        }
        Ok((rows, prompts))
    }

    pub fn take_changed_rows(&mut self) -> Result<Vec<Row>, TerminalError> {
        let render = |error| TerminalError::wrap(TerminalStep::Render, error);
        let snapshot = self.render.update(&self.engine).map_err(render)?;
        let all_dirty = self.redraw_all || snapshot.dirty().map_err(render)? == Dirty::Full;
        self.row_hashes
            .resize(usize::from(snapshot.rows().map_err(render)?), None);
        let mut iteration = self.rows.update(&snapshot).map_err(render)?;
        self.links.resize_with(
            usize::from(self.size.rows),
            crate::links::CachedRow::default,
        );
        let mut link_count = 0;
        let mut changed = Vec::new();
        let mut index = 0;
        while let Some(row) = iteration.next() {
            let dirty = all_dirty || row.dirty().map_err(render)?;
            let links = &mut self.links[usize::from(index)];
            let links_changed = links
                .refresh(
                    &self.engine,
                    index,
                    self.size.cols,
                    dirty,
                    crate::MAX_LINK_SPANS - link_count,
                )
                .map_err(render)?;
            link_count += links.spans.len();
            if dirty || links_changed {
                let runs = row_runs(&mut self.cells, row, &mut self.text).map_err(render)?;
                let hash = hash_runs(&runs);
                let last = self.row_hashes.get_mut(usize::from(index));
                if self.redraw_all || links_changed || last.as_deref() != Some(&Some(hash)) {
                    if let Some(last) = last {
                        *last = Some(hash);
                    }
                    changed.push(Row { index, runs });
                }
                row.set_dirty(false).map_err(render)?;
            }
            index += 1;
        }
        snapshot.set_dirty(Dirty::Clean).map_err(render)?;
        self.redraw_all = false;
        Ok(changed)
    }

    pub fn screen_links(&self) -> Vec<crate::LinkRow> {
        self.links
            .iter()
            .zip(0_u16..)
            .filter(|(row, _)| !row.spans.is_empty())
            .map(|(row, index)| crate::LinkRow {
                row: index,
                spans: row.spans.clone(),
            })
            .collect()
    }

    pub fn read_screen_links(&self, budget: usize) -> Result<Vec<crate::LinkRow>, TerminalError> {
        crate::links::viewport(&self.engine, self.size.cols, self.size.rows, budget)
            .map_err(|error| TerminalError::wrap(TerminalStep::Render, error))
    }

    pub fn take_pty_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut *self.pty_output.borrow_mut())
    }

    pub fn compress_idle(&mut self) -> Result<(), TerminalError> {
        self.engine
            .compress(CompressionMode::Full)
            .map(drop)
            .map_err(|error| TerminalError::wrap(TerminalStep::Compress, error))
    }

    pub fn history_rows(&self) -> Result<usize, TerminalError> {
        self.engine
            .scrollback_rows()
            .map_err(|error| TerminalError::wrap(TerminalStep::History, error))
    }

    pub fn snapshot(&mut self) -> Result<Option<TerminalSnapshot>, TerminalError> {
        let failed = |error| TerminalError::wrap(TerminalStep::Snapshot, error);
        if !self.engine.is_vt_ground().map_err(failed)? {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        self.engine.encode_snapshot(&mut bytes).map_err(failed)?;
        Ok(Some(TerminalSnapshot {
            bytes,
            size: self.size,
            cell: self.cell,
        }))
    }

    pub fn archive(&mut self) -> Result<TerminalArchive, TerminalError> {
        self.snapshot()?
            .ok_or_else(|| {
                TerminalError::wrap(TerminalStep::Snapshot, "output stops inside a sequence")
            })?
            .archive()
    }

    pub fn history_generation(&mut self) -> Result<u64, TerminalError> {
        let query = |error| TerminalError::wrap(TerminalStep::History, error);
        let screen = self.engine.active_screen().map_err(query)?;
        let count = self.history_rows()?;
        let lost = match &self.history_anchor {
            Some((anchor, point)) => {
                anchor.point(PointSpace::Screen).map_err(query)? != Some(*point)
            }
            None => false,
        };
        if screen != self.history_screen || lost || count < self.history_count {
            self.history_generation = self.history_generation.wrapping_add(1);
            self.history_anchor = None;
            self.history_screen = screen;
        }
        self.history_count = count;
        if self.history_anchor.is_none() {
            let point = PointCoordinate {
                x: 0,
                y: u32::from(count + usize::from(self.size.rows) > 1),
            };
            self.history_anchor = Some((
                self.engine
                    .track_grid_ref(Point::Screen(point))
                    .map_err(query)?,
                point,
            ));
        }
        Ok(self.history_generation)
    }

    pub fn history(&mut self, range: Range<usize>) -> Result<Vec<Row>, TerminalError> {
        self.history_with_prompts(range).map(|(rows, _)| rows)
    }

    pub fn history_with_prompts(
        &mut self,
        range: Range<usize>,
    ) -> Result<(Vec<Row>, Vec<u16>), TerminalError> {
        self.history_with_metadata(range, None, None)
    }

    pub fn history_with_links(
        &mut self,
        range: Range<usize>,
    ) -> Result<TerminalHistory, TerminalError> {
        let mut links = Vec::new();
        let mut placed = Vec::new();
        let (rows, prompts) =
            self.history_with_metadata(range, Some(&mut links), Some(&mut placed))?;
        let graphics = if placed.is_empty() {
            None
        } else {
            Some(
                crate::graphics::Cache::history(&self.engine, placed, self.cell)
                    .map_err(|error| TerminalError::wrap(TerminalStep::History, error))?,
            )
            .filter(|graphics| !graphics.placements.is_empty())
        };
        Ok(TerminalHistory {
            rows,
            prompts,
            links,
            graphics,
        })
    }

    fn history_with_metadata(
        &mut self,
        range: Range<usize>,
        links: Option<&mut Vec<crate::LinkRow>>,
        placed: Option<&mut Vec<crate::graphics::Found>>,
    ) -> Result<(Vec<Row>, Vec<u16>), TerminalError> {
        let end = range.end.min(self.history_rows()?);
        if range.start >= end {
            return Ok((Vec::new(), Vec::new()));
        }
        let query = |error| TerminalError::wrap(TerminalStep::History, error);
        let snapshot = self.render.update(&self.engine).map_err(query)?;
        let dirty = snapshot.dirty().map_err(query)?;
        let mut iteration = self.rows.update(&snapshot).map_err(query)?;
        let mut row_dirty = Vec::with_capacity(usize::from(self.size.rows));
        while let Some(row) = iteration.next() {
            row_dirty.push(row.dirty().map_err(query)?);
        }
        let captured = (|| {
            let mut history = Vec::with_capacity(end - range.start);
            let mut prompts = Vec::new();
            let mut history_links = Vec::new();
            let mut link_count = 0;
            let mut viewed = Vec::new();
            'viewports: for start in (range.start..end)
                .step_by(usize::from(self.size.rows))
                .rev()
            {
                self.engine.scroll_viewport(ScrollViewport::Row(start));
                let (screen, screen_prompts) = self.screen_with_prompts()?;
                if placed.is_some() {
                    let found = self
                        .graphics_cache
                        .placed(&self.engine, &mut self.render)
                        .map_err(query)?;
                    viewed.push((start, found));
                }
                for row in screen.into_iter().take(end - start).rev() {
                    if links.is_some() {
                        let mut cached = crate::links::CachedRow::default();
                        cached
                            .refresh(
                                &self.engine,
                                row.index,
                                self.size.cols,
                                true,
                                crate::MAX_LINK_SPANS,
                            )
                            .map_err(query)?;
                        if link_count + cached.spans.len() > crate::MAX_LINK_SPANS {
                            break 'viewports;
                        }
                        if !cached.spans.is_empty() {
                            link_count += cached.spans.len();
                            history_links.push((history.len(), cached.spans));
                        }
                    }
                    if screen_prompts.binary_search(&row.index).is_ok() {
                        prompts.push(history.len());
                    }
                    history.push(row);
                }
            }
            history.reverse();
            if let Some(placed) = placed {
                let first = end - history.len();
                placed.extend(crate::graphics::page_placements(
                    viewed,
                    first,
                    history.len(),
                    self.cell,
                ));
            }
            for (index, row) in history.iter_mut().enumerate() {
                row.index = u16::try_from(index).unwrap_or(u16::MAX);
            }
            if let Some(links) = links {
                links.extend(
                    history_links
                        .into_iter()
                        .rev()
                        .filter_map(|(index, spans)| {
                            Some(crate::LinkRow {
                                row: u16::try_from(history.len() - index - 1).ok()?,
                                spans,
                            })
                        }),
                );
            }
            let prompts = prompts
                .into_iter()
                .rev()
                .filter_map(|index| u16::try_from(history.len() - index - 1).ok())
                .collect();
            Ok((history, prompts))
        })();
        self.engine.scroll_viewport(ScrollViewport::Bottom);
        let snapshot = self.render.update(&self.engine).map_err(query)?;
        snapshot.set_dirty(dirty).map_err(query)?;
        let mut iteration = self.rows.update(&snapshot).map_err(query)?;
        for dirty in row_dirty {
            if let Some(row) = iteration.next() {
                row.set_dirty(dirty).map_err(query)?;
            }
        }
        captured
    }

    fn capture_history(&mut self) -> Result<Vec<Vec<Run>>, TerminalError> {
        self.history(0..self.history_rows()?)
            .map(|rows| rows.into_iter().map(|row| row.runs).collect())
    }
}

fn mouse_size(size: Size, cell: crate::CellSize) -> mouse::EncoderSize {
    mouse::EncoderSize {
        screen_width: u32::from(size.cols) * u32::from(cell.width.max(1)),
        screen_height: u32::from(size.rows) * u32::from(cell.height.max(1)),
        cell_width: u32::from(cell.width.max(1)),
        cell_height: u32::from(cell.height.max(1)),
        padding_top: 0,
        padding_bottom: 0,
        padding_left: 0,
        padding_right: 0,
    }
}

#[allow(clippy::cast_precision_loss)]
fn mouse_position(
    event: &MouseEvent,
    size: Size,
    cell: crate::CellSize,
    pixels: bool,
) -> mouse::Position {
    let pixel = event.pixel.filter(|_| pixels);
    let axis = |pixel: Option<u32>, index: u16, count: u16, cell: u16| {
        let cell = u32::from(cell.max(1));
        let end = u32::from(count.max(1)) * cell - 1;
        pixel.map_or_else(
            || (u32::from(index.min(count.saturating_sub(1))) * cell) as f32 + cell as f32 / 2.0,
            |pixel| pixel.min(end) as f32,
        )
    };
    mouse::Position {
        x: axis(pixel.map(|[x, _]| x), event.column, size.cols, cell.width),
        y: axis(pixel.map(|[_, y]| y), event.row, size.rows, cell.height),
    }
}

fn mouse_button(button: MouseButton) -> mouse::Button {
    match button {
        MouseButton::Left => mouse::Button::Left,
        MouseButton::Middle => mouse::Button::Middle,
        MouseButton::Right => mouse::Button::Right,
        MouseButton::Back => mouse::Button::Eight,
        MouseButton::Forward => mouse::Button::Nine,
        MouseButton::Unrecognized(_) => mouse::Button::Unknown,
    }
}

fn mouse_modifiers(modifiers: Modifiers) -> key::Mods {
    let mut mods = key::Mods::empty();
    mods.set(key::Mods::SHIFT, modifiers.shift);
    mods.set(key::Mods::ALT, modifiers.alt);
    mods.set(key::Mods::CTRL, modifiers.ctrl);
    mods
}

fn row_runs(
    cells: &mut CellIterator<'static>,
    row: &RowIteration<'static, '_>,
    text: &mut String,
) -> EngineResult<Vec<Run>> {
    let mut builder = RunBuilder::default();
    let mut previous = None;
    let mut styled = None;
    let mut iteration = cells.update(row)?;
    for (column, raw) in (0_u16..).zip(row.cells_raw()?) {
        if previous == Some(raw) {
            builder.repeat();
            continue;
        }
        previous = None;
        let width = match raw.wide()? {
            CellWide::Narrow => 1,
            CellWide::Wide => 2,
            CellWide::SpacerTail | CellWide::SpacerHead => continue,
        };
        let tag = raw.content_tag()?;
        let id = raw.style_id()?;
        let mut style = match styled {
            Some((last, style)) if last == id => style,
            _ => {
                iteration.select(column)?;
                let style = cell_style(&iteration.style()?);
                styled = Some((id, style));
                style
            }
        };
        text.clear();
        match tag {
            CellContentTag::Codepoint => {
                text.push(char::from_u32(raw.codepoint()?).unwrap_or(char::REPLACEMENT_CHARACTER));
            }
            CellContentTag::CodepointGrapheme => {
                iteration.select(column)?;
                iteration.graphemes_utf8(text)?;
            }
            CellContentTag::BgColorPalette => {
                style.bg = Color::Indexed(raw.bg_color_palette()?.0);
            }
            CellContentTag::BgColorRgb => {
                let rgb = raw.bg_color_rgb()?;
                style.bg = Color::Rgb(rgb.r, rgb.g, rgb.b);
            }
        }
        if text.is_empty() || text.starts_with(['\0', crate::graphics::PLACEHOLDER]) {
            text.clear();
            text.push(' ');
        }
        builder.push(text, width, style);
        if tag != CellContentTag::CodepointGrapheme {
            previous = Some(raw);
        }
    }
    Ok(builder.finish())
}

fn cell_style(style: &libghostty_vt::style::Style) -> Style {
    Style {
        fg: color(style.fg_color),
        bg: color(style.bg_color),
        bold: style.bold,
        italic: style.italic,
        underline: match style.underline {
            EngineUnderline::None => crate::Underline::None,
            EngineUnderline::Double => crate::Underline::Double,
            EngineUnderline::Curly => crate::Underline::Curly,
            EngineUnderline::Dotted => crate::Underline::Dotted,
            EngineUnderline::Dashed => crate::Underline::Dashed,
            _ => crate::Underline::Single,
        },
        underline_color: color(style.underline_color),
        invisible: style.invisible,
        overline: style.overline,
        inverse: style.inverse,
        strikethrough: style.strikethrough,
        faint: style.faint,
    }
}

fn color_scheme(background: RgbColor) -> ColorScheme {
    if background.perceived_luminance() > 0.5 {
        ColorScheme::Light
    } else {
        ColorScheme::Dark
    }
}

fn color(color: StyleColor) -> Color {
    match color {
        StyleColor::None => Color::Default,
        StyleColor::Palette(index) => Color::Indexed(index.0),
        StyleColor::Rgb(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

fn is_prompt(row: &RowIteration<'_, '_>) -> EngineResult<bool> {
    let raw = row.raw_row()?;
    Ok(
        raw.semantic_prompt()? == libghostty_vt::screen::RowSemanticPrompt::Prompt
            && !raw.is_wrap_continuation()?,
    )
}
