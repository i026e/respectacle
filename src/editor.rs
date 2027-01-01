//! The editor window: one picture with its drawings.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::thread;

use crate::annotation::{Canvas, Font, Item, Modifiers, Rgb, Styles, TextKey, Tool};
use crate::config::Config;
use crate::geometry::{Point, Rect};
use crate::handoff::Handoff;
use crate::keymap::Keymap;
use crate::platform::{self, WindowId};
use crate::ui::Action;
use crate::{actions, export, keymap, ui, view, zoom};
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use slint::{CloseRequestResponse, ComponentHandle, Image, PhysicalPosition, PhysicalSize, PlatformError};
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::keyboard::{Key, ModifiersState};

/// The window covers at most this much of the monitor.
const MAX_SHARE: f32 = 0.9;
const MIN_SIZE: (f32, f32) = (760.0, 400.0);
/// How often a window with the wrong size is corrected before it is used anyway.
const MAX_RESIZE_ATTEMPTS: u8 = 3;
/// How far a touchpad has to scroll for one zoom step.
const PIXELS_PER_LINE: f32 = 40.0;

struct State {
    canvas: Canvas,
    zoom: f32,
    /// The picture was not shown with this zoom yet.
    zoomed: bool,
    cursor: Point,
    /// An action or a dialog is running; the window ignores input.
    busy: bool,
    /// Asks whether to save before closing.
    asking: bool,
}

struct Editor {
    ui: ui::Editor,
    config: Config,
    /// Shown in the title and used for every file, so that they match.
    name: String,
    keymap: Keymap,
    styles: RefCell<Styles>,
    /// Where the picture is on the virtual desktop. The drawings use the same coordinates.
    area: Rect,
    /// The size of a logical pixel where the screenshot was taken.
    scale: f32,
    state: RefCell<State>,
}

thread_local! {
    static EDITOR: RefCell<Option<Rc<Editor>>> = const { RefCell::new(None) };
}

fn with_editor(f: impl FnOnce(&Rc<Editor>)) {
    // Cloned first: `f` may trigger callbacks that get here again
    if let Some(editor) = EDITOR.with_borrow(|e| e.clone()) {
        f(&editor);
    }
}

/// Runs `f` once the current event is handled. Dialogs block the window, and actions
/// may close it.
fn post(f: impl FnOnce(&Rc<Editor>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with_editor(f));
}

pub fn run() -> Result<(), PlatformError> {
    let Handoff { header, picture } = match Handoff::receive() {
        Some(received) => received.map_err(|e| PlatformError::Other(e.to_string()))?,
        None => return show_hint(),
    };
    let (config, problem) = Config::load();
    let ui = ui::Editor::new()?;
    ui.set_shortcuts(view::shortcuts(&config.hotkeys));
    let name = export::file_name(&config.file_name, chrono::Local::now());
    ui.set_name((&name).into());
    if let Some(problem) = problem {
        ui.set_status(problem.into());
        ui.set_failed(true);
    }
    let editor = Rc::new(Editor {
        keymap: Keymap::new(&config.hotkeys),
        config,
        name,
        styles: RefCell::new(Styles::load()),
        area: header.area,
        scale: header.scale,
        state: RefCell::new(State {
            canvas: Canvas::new(vec![header.area], vec![picture], header.document),
            zoom: 1.0,
            zoomed: true,
            cursor: Point::default(),
            busy: false,
            asking: false,
        }),
        ui,
    });
    EDITOR.set(Some(editor.clone()));
    connect(&editor.ui);
    editor.refresh();
    editor.open(header.monitor);
    let result = editor.ui.run();
    EDITOR.set(None);
    result
}

fn show_hint() -> Result<(), PlatformError> {
    let window = ui::Notice::new()?;
    window.set_message("Take a screenshot with Respectacle and choose \"Edit\" to open it here.".into());
    let weak = window.as_weak();
    window.on_dismiss(move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    });
    window.run()
}

fn connect(ui: &ui::Editor) {
    ui.on_pointer(|kind, x, y| with_editor(|e| e.pointer(kind, x, y)));
    ui.on_zoom_step(|zoom_in| with_editor(|e| e.zoom_step(zoom_in, None)));
    ui.on_zoom_original(|| with_editor(|e| e.zoom_to(1.0, None)));
    ui.on_zoom_fit(|| with_editor(|e| e.zoom_to(e.fit(), None)));
    ui.on_action(|action| post(move |e| e.act(action)));
    ui.on_tool_clicked(|index| {
        with_editor(|e| {
            e.update(|s| {
                s.canvas.toggle_tool(index);
                view::load_fonts(&s.canvas, &e.ui.global::<ui::Fonts>());
            })
        })
    });
    ui.on_width_changed(|step| {
        with_editor(|e| e.change_styles(|styles, tool| styles.step_width(tool, step)))
    });
    ui.on_font_changed(|family, bold, italic| {
        with_editor(|e| {
            e.change_styles(|styles, _| styles.set_font(Font { family: family.into(), bold, italic }))
        })
    });
    ui.on_color_picked(|fill, color| {
        with_editor(|e| e.set_color(fill, [color.red(), color.green(), color.blue()]))
    });
    ui.on_fill_cleared(|| {
        with_editor(|e| e.change_styles(|styles, tool| styles.change(tool, |style| style.fill = None)))
    });
    ui.on_more_colors(|fill| post(move |e| e.choose_color(fill)));
    ui.on_answered(|answer| post(move |e| e.answered(answer)));
    ui.window().on_close_requested(|| {
        let mut response = CloseRequestResponse::HideWindow;
        with_editor(|e| {
            if !e.may_close() {
                response = CloseRequestResponse::KeepWindowShown;
            }
        });
        response
    });
}

impl Editor {
    /// Places the window on the monitor of the screenshot and reports when it is visible.
    fn open(&self, monitor: Rect) {
        let length = |picture: i32, frame: f32, min: f32, monitor: i32| {
            let wanted = picture as f32 + frame * self.scale;
            wanted.max(min * self.scale).min(monitor as f32 * MAX_SHARE).round() as i32
        };
        let w = length(self.area.w, self.ui.get_frame_width(), MIN_SIZE.0, monitor.w);
        let h = length(self.area.h, self.ui.get_frame_height(), MIN_SIZE.1, monitor.h);
        let place = Rect::new(monitor.x + (monitor.w - w) / 2, monitor.y + (monitor.h - h) / 2, w, h);
        set_place(self.ui.window(), place);

        let attempts = Cell::new(0);
        let opened = Cell::new(false);
        let modifiers = Cell::new(ModifiersState::empty());
        let held_action = Cell::new(None);
        let pointer = Cell::new((0.0, 0.0));
        let turned = Cell::new(0.0);
        self.ui.window().on_winit_window_event(move |window, event| {
            match event {
                WindowEvent::RedrawRequested if !opened.get() => {
                    // A monitor with another scale makes Windows resize the window when it arrives there
                    let size = window.size();
                    let wrong_size = (size.width as i32, size.height as i32) != (place.w, place.h);
                    if wrong_size && attempts.get() < MAX_RESIZE_ATTEMPTS {
                        attempts.set(attempts.get() + 1);
                        post(move |e| {
                            set_place(e.ui.window(), place);
                            e.ui.window().request_redraw();
                        });
                    } else {
                        opened.set(true);
                        // Posted, so it runs once this redraw has completed
                        post(|e| {
                            e.ui.window().with_winit_window(|w| w.focus_window());
                            Handoff::confirm();
                        });
                    }
                }
                WindowEvent::ModifiersChanged(m) => {
                    modifiers.set(m.state());
                    let held = Modifiers { snap: m.state().shift_key(), center: m.state().control_key() };
                    post(move |e| {
                        e.update(|s| s.canvas.set_modifiers(held, s.cursor));
                    });
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let p = position.to_logical::<f32>(window.scale_factor().into());
                    pointer.set((p.x, p.y));
                }
                // Handled here because a scroll view keeps the wheel for a moment after scrolling
                WindowEvent::MouseWheel { delta, .. } if modifiers.get().control_key() => {
                    turned.set(turned.get() + lines(*delta));
                    // Touchpads report many small turns
                    if turned.get().abs() >= 1.0 {
                        let zoom_in = turned.replace(0.0) > 0.0;
                        let (x, y) = pointer.get();
                        post(move |e| {
                            let place = (x - e.ui.get_view_x(), y - e.ui.get_view_y());
                            e.zoom_step(zoom_in, Some(place));
                        });
                    }
                    return EventResult::PreventDefault;
                }
                WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Released => {
                    held_action.set(None);
                }
                WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                    if event.state == ElementState::Pressed =>
                {
                    let mut text_key = None;
                    with_editor(|e| {
                        if let Ok(s) = e.state.try_borrow() {
                            text_key = keymap::typing_key(&e.keymap, &s.canvas, modifiers.get(), event);
                        }
                    });
                    if let Some(key) = text_key {
                        post(move |e| e.press_text_key(&key));
                        return EventResult::PreventDefault;
                    }
                    let mut action = None;
                    with_editor(|e| {
                        action = e.keymap.action(modifiers.get(), &event.logical_key, event.physical_key);
                    });
                    if let Some(action) = action {
                        // A held key may repeat undo and redo, but must not save many files. The first
                        // press can be marked as repeated too, see the overlay
                        let again = held_action.replace(Some(action)) == Some(action) && event.repeat;
                        if !again || matches!(action, Action::Undo | Action::Redo) {
                            post(move |e| e.act(action));
                        }
                        return EventResult::PreventDefault;
                    }
                    if modifiers.get().control_key()
                        && let Key::Character(c) = &event.logical_key
                        && let Some(zoom_in) = zoom_key(c)
                    {
                        post(move |e| e.zoom_step(zoom_in, None));
                        return EventResult::PreventDefault;
                    }
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    fn window_id(&self) -> Option<WindowId> {
        self.ui.window().with_winit_window(WindowId::new).flatten()
    }

    fn pointer(&self, kind: i32, x: f32, y: f32) {
        let factor = self.ui.window().scale_factor();
        self.update(|s| {
            let pixel = |v: f32| (v * factor / s.zoom).floor() as i32;
            s.cursor = Point { x: self.area.x + pixel(x), y: self.area.y + pixel(y) };
            let Some(tool) = s.canvas.tool else { return };
            match kind {
                0 => s.canvas.continue_to(s.cursor),
                1 => {
                    let styles = self.styles.borrow();
                    s.canvas.press(tool, styles.get(tool), styles.font(), s.cursor, self.scale);
                }
                _ => {
                    if let Some((style, font)) = s.canvas.release() {
                        let mut styles = self.styles.borrow_mut();
                        styles.change(tool, |s| *s = style);
                        styles.set_font(font);
                    }
                }
            }
        });
        if kind == 2 {
            self.save_styles();
        }
    }

    fn press_text_key(&self, key: &TextKey) {
        let mut result = Ok(());
        self.update(|s| result = actions::press_text_key(&mut s.canvas, key));
        if let Err(e) = result {
            self.show_status(&e, true);
        }
    }

    fn act(self: &Rc<Self>, action: Action) {
        if self.state.borrow().asking {
            // Esc closes the question
            if action == Action::Cancel {
                self.answered(2);
            }
            return;
        }
        match action {
            Action::Undo => self.update(|s| s.canvas.undo()),
            Action::Redo => self.update(|s| s.canvas.redo()),
            Action::Edit | Action::Cancel => {}
            _ => self.perform(action, false),
        }
    }

    fn perform(&self, action: Action, close: bool) {
        let (pictures, items) = {
            let mut s = self.state.borrow_mut();
            if s.busy {
                return;
            }
            s.canvas.finish();
            s.busy = true;
            (s.canvas.annotated().to_vec(), s.canvas.document().items().cloned().collect())
        };
        self.show_status("", false);
        self.refresh();
        if action == Action::OpenWith {
            platform::allow_foreground();
        }
        let (area, name, config, owner) = (self.area, self.name.clone(), self.config.clone(), self.window_id());
        thread::spawn(move || {
            let run = || actions::perform(action, &export::crop(&[area], &pictures, area), &name, &config, owner);
            let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("Something went wrong.".into()));
            post(move |e| e.performed(action, items, result, close));
        });
    }

    fn performed(&self, action: Action, items: Vec<Item>, result: Result<Option<String>, String>, close: bool) {
        {
            let mut s = self.state.borrow_mut();
            s.busy = false;
            // Another program may never save what it was given
            if matches!(result, Ok(Some(_))) && action != Action::OpenWith {
                s.canvas.keep(items);
            }
        }
        match result {
            Ok(Some(_)) if close => return self.close(),
            Ok(message) => self.show_status(&message.unwrap_or_default(), false),
            Err(e) => self.show_status(&e, true),
        }
        self.refresh();
    }

    fn show_status(&self, text: &str, failed: bool) {
        self.ui.set_status(text.into());
        self.ui.set_failed(failed);
    }

    /// Asks first if the picture was not saved or copied as it is now.
    fn may_close(&self) -> bool {
        {
            let mut s = self.state.borrow_mut();
            if s.busy {
                return false;
            }
            s.canvas.finish();
            s.asking = s.canvas.is_unsaved();
            if !s.asking {
                drop(s);
                self.save_styles();
                return true;
            }
        }
        self.refresh();
        false
    }

    /// 0 save, 1 discard, 2 cancel
    fn answered(&self, answer: i32) {
        self.state.borrow_mut().asking = false;
        self.refresh();
        match answer {
            0 => self.perform(Action::Save, true),
            1 => self.close(),
            _ => {}
        }
    }

    fn close(&self) {
        self.save_styles();
        let _ = self.ui.hide();
    }

    fn save_styles(&self) {
        let saved = self.styles.borrow_mut().save();
        if let Err(e) = saved {
            self.show_status(&e, true);
        }
    }

    /// Changes the options of the active tool.
    fn change_styles(&self, change: impl FnOnce(&mut Styles, Tool)) {
        self.update(|s| {
            if let Some(tool) = s.canvas.tool {
                let mut styles = self.styles.borrow_mut();
                change(&mut styles, tool);
                s.canvas.set_text_style(styles.get(tool), styles.font());
            }
        });
    }

    fn set_color(&self, fill: bool, color: Rgb) {
        self.change_styles(|styles, tool| styles.set_color(tool, fill, color));
    }

    fn choose_color(&self, fill: bool) {
        let Some(owner) = self.window_id() else { return };
        let mut s = self.state.borrow_mut();
        let Some(tool) = s.canvas.tool.filter(|_| !s.busy) else { return };
        s.busy = true;
        let initial = self.styles.borrow().color(tool, fill);
        thread::spawn(move || {
            let color = platform::choose_color(owner, initial);
            post(move |e| {
                e.state.borrow_mut().busy = false;
                if let Some(color) = color {
                    e.set_color(fill, color);
                }
            });
        });
    }

    /// The zoom that shows the whole picture, at most 100%.
    fn fit(&self) -> f32 {
        let factor = self.ui.window().scale_factor();
        let (w, h) = (self.ui.get_view_width() * factor, self.ui.get_view_height() * factor);
        // Too small a window must not give zero
        (w / self.area.w as f32).min(h / self.area.h as f32).clamp(0.01, 1.0)
    }

    fn zoom_step(&self, zoom_in: bool, pointer: Option<(f32, f32)>) {
        let zoom = self.state.borrow().zoom;
        self.zoom_to(zoom::step(zoom, zoom_in, self.fit(), self.area.w.max(self.area.h)), pointer);
    }

    /// Keeps the spot under the pointer where it is, or the middle of the view.
    fn zoom_to(&self, zoom: f32, pointer: Option<(f32, f32)>) {
        let old = self.shown_size();
        self.update(|s| {
            // The start of a drawing would move away from the pointer
            if !s.canvas.is_drawing() && s.zoom != zoom {
                s.zoom = zoom;
                s.zoomed = true;
            }
        });
        let new = self.shown_size();
        if old == new {
            return;
        }
        let factor = self.ui.window().scale_factor();
        let view = (self.ui.get_view_width(), self.ui.get_view_height());
        let (x, y) = pointer.unwrap_or((view.0 / 2.0, view.1 / 2.0));
        let scrolled = |pointer: f32, scrolled: f32, view: f32, old: i32, new: i32| {
            let physical = zoom::scroll(pointer * factor, scrolled * factor, view * factor, old as f32, new as f32);
            physical.round() / factor
        };
        self.ui.set_scroll_x(scrolled(x, self.ui.get_scroll_x(), view.0, old.w, new.w));
        self.ui.set_scroll_y(scrolled(y, self.ui.get_scroll_y(), view.1, old.h, new.h));
    }

    fn picture_area(&self) -> Rect {
        Rect::new(0, 0, self.area.w, self.area.h)
    }

    fn shown_size(&self) -> Rect {
        zoom::zoomed_size(self.picture_area(), self.state.borrow().zoom)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        {
            let mut s = self.state.borrow_mut();
            if s.busy || s.asking {
                return;
            }
            change(&mut s);
        }
        self.refresh();
    }

    /// Copies the state into the window.
    fn refresh(&self) {
        let shown = self.shown_size();
        let mut state = self.state.borrow_mut();
        let s = &mut *state;
        let ui = &self.ui;
        let changed = !s.canvas.take_changed().is_empty();
        if changed || std::mem::take(&mut s.zoomed) {
            let picture = &s.canvas.annotated()[0];
            let picture = if s.zoom < 1.0 {
                zoom::reduce(picture, self.picture_area(), shown, s.zoom)
            } else {
                picture.clone()
            };
            ui.set_picture_width(picture.width() as i32);
            ui.set_picture_height(picture.height() as i32);
            ui.set_picture(Image::from_rgba8(picture));
            ui.set_zoom(s.zoom);
        }
        ui.set_layer(self.layer(s).unwrap_or_default());
        ui.set_tools(view::tools(&s.canvas, &self.styles.borrow()));
        ui.set_cursor_shape(view::cursor_shape(&s.canvas, s.cursor));
        ui.set_unsaved(s.canvas.is_unsaved());
        ui.set_asking(s.asking);
    }

    fn layer(&self, s: &State) -> Option<ui::Layer> {
        let part = s.canvas.layer_area(0)?;
        let part = Rect::new(part.x - self.area.x, part.y - self.area.y, part.w, part.h);
        let (place, source) = if s.zoom < 1.0 {
            zoom::reduced_area(part, s.zoom, self.picture_area())
        } else {
            let part = zoom::enlarged_area(part, self.picture_area());
            (part, part)
        };
        let on_desktop = Rect::new(source.x + self.area.x, source.y + self.area.y, source.w, source.h);
        let mut picture = s.canvas.layer(0, on_desktop)?;
        if s.zoom < 1.0 {
            picture = zoom::reduce(&picture, source, place, s.zoom);
        }
        Some(view::layer(picture, place))
    }
}

fn set_place(window: &slint::Window, place: Rect) {
    window.set_position(PhysicalPosition::new(place.x, place.y));
    window.set_size(PhysicalSize::new(place.w as u32, place.h as u32));
}

fn lines(delta: MouseScrollDelta) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => y,
        MouseScrollDelta::PixelDelta(p) => p.y as f32 / PIXELS_PER_LINE,
    }
}

/// `=` shares its key with `+` on many keyboards.
fn zoom_key(character: &str) -> Option<bool> {
    match character {
        "+" | "=" => Some(true),
        "-" => Some(false),
        _ => None,
    }
}
