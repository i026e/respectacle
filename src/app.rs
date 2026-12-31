use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use crate::annotation::{self, Document, Item, Modifiers, Rgb, Styles, Tool};
use crate::config::Config;
use crate::geometry::{Point, Rect};
use crate::keymap::Keymap;
use crate::magnifier::magnify;
use crate::platform::{self, OverlayWindow, Pixels};
use crate::selection::{Hit, Selection, Side};
use crate::ui::Action;
use crate::{actions, export, hotkeys, ui};
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use slint::{Color, ComponentHandle, Image, ModelRc, PlatformError, SharedString};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::ModifiersState;

/// Logical pixels per arrow key press; with Shift it is one physical pixel.
const ARROW_STEP: f32 = 15.0;
/// How often a window with the wrong size is corrected before it is shown anyway.
const MAX_RESIZE_ATTEMPTS: u8 = 3;

#[derive(Clone, Copy, Debug)]
pub enum Mode {
    Area,
    Monitor,
    Window,
}

/// The overlay of one monitor. Created once and kept hidden between captures.
struct Panel {
    monitor: Rect,
    ui: ui::Overlay,
    native: OverlayWindow,
}

/// One capture, from the key press until the overlays close.
struct Session {
    id: u64,
    monitors: Vec<Rect>,
    shots: Vec<Pixels>,
    /// The shots with all finished drawings: what is shown and what is exported.
    annotated: Vec<Pixels>,
    /// Where `annotated` differs from what the overlays show.
    changed: Rect,
    document: Document,
    /// Draws instead of changing the selection.
    tool: Option<Tool>,
    drawing: Option<Item>,
    modifiers: Modifiers,
    selection: Selection,
    cursor: Point,
    /// Where the keyboard last changed the selection; `None` follows the mouse.
    keyboard_side: Option<Side>,
    shift: bool,
    /// Held arrow keys: left, right, up, down.
    arrows: [bool; 4],
    /// Monitors whose overlay has not been drawn yet, with resize attempts.
    undrawn: Vec<(Rect, u8)>,
    /// An action or a dialog is running; the overlays ignore input.
    busy: bool,
    /// Why an action failed; shown once the overlays are back.
    problem: Option<String>,
}

impl Session {
    fn finish_drawing(&mut self) {
        let Some(item) = self.drawing.take().filter(Item::is_visible) else { return };
        let bounds = item.bounds();
        for (monitor, image) in self.monitors.iter().zip(&mut self.annotated) {
            if !monitor.intersection(&bounds).is_empty() {
                annotation::draw(&item, image, *monitor);
            }
        }
        self.document.add(item);
        self.changed = self.changed.union(&bounds);
    }

    /// Draws everything again on the monitors that show the area.
    fn redraw(&mut self, area: Rect) {
        for (i, monitor) in self.monitors.iter().enumerate() {
            if !monitor.intersection(&area).is_empty() {
                self.annotated[i] = annotation::redraw(self.document.items(), &self.shots[i], *monitor);
            }
        }
        self.changed = self.changed.union(&area);
    }

    /// Keys released while an action or a dialog was running went unnoticed.
    fn resume(&mut self) {
        self.busy = false;
        self.shift = false;
        self.arrows = [false; 4];
    }
}

struct App {
    config: Config,
    keymap: Keymap,
    styles: RefCell<Styles>,
    _tray: ui::Tray,
    notice: ui::Notice,
    panels: RefCell<Vec<Panel>>,
    session: RefCell<Option<Session>>,
    last_id: Cell<u64>,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn with_app(f: impl FnOnce(&Rc<App>)) {
    // Cloned first: `f` may trigger callbacks that get here again
    if let Some(app) = APP.with_borrow(|a| a.clone()) {
        f(&app);
    }
}

pub fn run() -> Result<(), PlatformError> {
    let tray = ui::Tray::new()?;
    tray.on_capture_area(|| start_from_tray(Mode::Area));
    tray.on_capture_monitor(|| start_from_tray(Mode::Monitor));
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
    tray.show()?;

    let notice = ui::Notice::new()?;
    notice.on_dismiss(|| {
        with_app(|a| {
            let _ = a.notice.hide();
        })
    });

    let (config, config_problem) = Config::load();
    let app = Rc::new(App {
        keymap: Keymap::new(&config.hotkeys),
        config,
        styles: RefCell::new(Styles::load()),
        _tray: tray,
        notice,
        panels: RefCell::default(),
        session: RefCell::default(),
        last_id: Cell::default(),
    });
    APP.set(Some(app.clone()));
    app.create_panels(platform::monitors());

    let (_hotkeys, hotkey_problem) = hotkeys::register(&app.config.hotkeys, |mode| with_app(|a| a.start(mode)));
    let problems: Vec<String> = config_problem.into_iter().chain(hotkey_problem).collect();
    if !problems.is_empty() {
        app.notify(&problems.join("\n\n"));
    }
    actions::remove_old_temporary_files();

    let result = slint::run_event_loop_until_quit();
    app.panels.borrow_mut().clear();
    APP.set(None);
    result
}

/// Waits for the tray menu to disappear, so that it is not captured.
fn start_from_tray(mode: Mode) {
    slint::Timer::single_shot(Duration::from_millis(300), move || with_app(|a| a.start(mode)));
}

impl App {
    fn notify(&self, message: &str) {
        self.notice.set_message(message.into());
        let _ = self.notice.show();
    }

    fn start(self: &Rc<Self>, mode: Mode) {
        if self.session.borrow().is_some() {
            return;
        }
        // Everything is read before an overlay can take the focus or cover the screen
        let active_window = platform::active_window();
        let cursor = platform::cursor();
        let monitors = platform::monitors();
        let shots = match platform::capture(&monitors) {
            Ok(shots) => shots,
            Err(e) => return self.notify(&e),
        };

        let bounds = monitors.iter().fold(Rect::default(), |b, m| b.union(m));
        let preselected = match mode {
            Mode::Area => None,
            Mode::Monitor => monitors.iter().copied().find(|m| m.contains(cursor)),
            Mode::Window => active_window,
        };
        let mut selection = Selection::new(bounds, preselected.unwrap_or_default());
        if matches!(mode, Mode::Monitor) {
            selection.follow_monitors(monitors.clone());
        }
        let id = self.last_id.get() + 1;
        self.last_id.set(id);
        *self.session.borrow_mut() = Some(Session {
            id,
            undrawn: monitors.iter().map(|m| (*m, 0)).collect(),
            monitors: monitors.clone(),
            annotated: shots.clone(),
            shots,
            changed: Rect::default(),
            document: Document::default(),
            tool: None,
            drawing: None,
            modifiers: Modifiers::default(),
            selection,
            cursor,
            keyboard_side: None,
            shift: false,
            arrows: [false; 4],
            busy: false,
            problem: None,
        });
        schedule_drawn_check(id);

        let same_layout = {
            let panels = self.panels.borrow();
            panels.len() == monitors.len() && panels.iter().all(|p| monitors.contains(&p.monitor))
        };
        if same_layout {
            self.show_panels();
        } else {
            for panel in self.panels.take() {
                let _ = panel.ui.hide();
            }
            self.create_panels(monitors);
        }
    }

    /// An overlay that never appears must not block further captures.
    fn check_drawn(&self, id: u64) {
        let stuck = self.session.borrow().as_ref().is_some_and(|s| s.id == id && !s.undrawn.is_empty());
        if stuck {
            self.close();
            self.notify("The selection overlay could not be shown.");
        }
    }

    fn create_panels(self: &Rc<Self>, monitors: Vec<Rect>) {
        for monitor in monitors {
            if let Err(e) = self.create_panel(monitor) {
                self.notify(&format!("The selection overlay could not be created: {e}"));
            }
        }
    }

    fn create_panel(self: &Rc<Self>, monitor: Rect) -> Result<(), PlatformError> {
        let overlay = ui::Overlay::new()?;
        overlay.set_monitor_width(monitor.w);
        overlay.set_monitor_height(monitor.h);
        let keys = &self.config.hotkeys;
        let shortcuts =
            [&keys.save, &keys.save_as, &keys.copy, &keys.open_with, &keys.cancel, &keys.undo, &keys.redo];
        overlay.set_shortcuts(ModelRc::from(shortcuts.map(SharedString::from)));

        let weak = overlay.as_weak();
        overlay.on_pointer(move |kind, right_button, x, y| {
            let Some(overlay) = weak.upgrade() else { return };
            let scale = overlay.window().scale_factor();
            let p = Point {
                x: monitor.x + (x * scale).floor() as i32,
                y: monitor.y + (y * scale).floor() as i32,
            };
            with_app(|a| {
                a.update(|s| {
                    s.cursor = p;
                    s.keyboard_side = None;
                    if let Some(tool) = s.tool {
                        match kind {
                            0 => {
                                if let Some(item) = &mut s.drawing {
                                    item.continue_to(p, s.modifiers);
                                }
                            }
                            _ if right_button => {}
                            1 => {
                                s.finish_drawing();
                                s.drawing = Some(Item::new(tool, a.styles.borrow().get(tool), p, scale));
                            }
                            _ => s.finish_drawing(),
                        }
                        return;
                    }
                    match kind {
                        0 => s.selection.drag_to(p),
                        1 => {
                            if right_button {
                                s.selection.clear();
                            }
                            s.arrows = [false; 4];
                            s.selection.press(p, scale);
                        }
                        _ => s.selection.release(),
                    }
                })
            });
        });
        let weak = overlay.as_weak();
        overlay.on_arrow(move |direction, pressed, alt, shift| {
            let Some(overlay) = weak.upgrade() else { return };
            let step = if shift { 1 } else { (ARROW_STEP * overlay.window().scale_factor()).round() as i32 };
            with_app(|a| {
                a.update(|s| {
                    s.arrows[direction as usize] = pressed;
                    if !pressed {
                        return;
                    }
                    let [left, right, up, down] = s.arrows.map(i32::from);
                    // The newest key wins over the opposite one
                    let (dx, dy) = match direction {
                        0 => (-1, down - up),
                        1 => (1, down - up),
                        2 => (right - left, -1),
                        _ => (right - left, 1),
                    };
                    s.selection.nudge(dx * step, dy * step, alt);
                    s.keyboard_side = Some(if alt { (1, 1) } else { (dx, dy) });
                })
            });
        });
        overlay.on_shift_changed(|held| with_app(|a| a.update(|s| s.shift = held)));
        overlay.on_action(post_action);
        overlay.on_tool_clicked(|index| {
            with_app(|a| {
                a.update(|s| {
                    let clicked = Tool::ALL.get(index as usize).copied();
                    // A second click goes back to changing the selection
                    s.tool = if s.tool == clicked { None } else { clicked };
                    s.selection.stop_following();
                })
            })
        });
        overlay.on_width_changed(|step| {
            with_app(|a| a.change_style(|style| style.width = style.width.saturating_add_signed(step)))
        });
        overlay.on_color_picked(|fill, color| {
            with_app(|a| a.set_color(fill, [color.red(), color.green(), color.blue()]))
        });
        overlay.on_fill_cleared(|| with_app(|a| a.change_style(|style| style.fill = None)));
        overlay.on_more_colors(move |fill| {
            // Posted because the dialog blocks the window that is still handling the click
            let _ = slint::invoke_from_event_loop(move || with_app(|a| a.choose_color(monitor, fill)));
        });

        // Created off-screen so that start-up shows nothing
        overlay.window().set_position(slint::PhysicalPosition::new(-32000, -32000));
        overlay.window().set_size(slint::PhysicalSize::new(64, 64));
        overlay.show()?;

        let app = self.clone();
        slint::spawn_local(async move {
            let window = match overlay.window().winit_window().await {
                Ok(w) => w,
                Err(e) => return app.notify(&format!("The selection overlay could not be created: {e}")),
            };
            let native = match OverlayWindow::new(&window) {
                Ok(n) => n,
                Err(e) => return app.notify(&e),
            };
            native.cloak(true);
            window.set_visible(false);
            let mut modifiers = ModifiersState::empty();
            overlay.window().on_winit_window_event(move |_, event| {
                match event {
                    WindowEvent::RedrawRequested => {
                        // Posted, so it runs once this redraw has completed
                        let _ = slint::invoke_from_event_loop(move || with_app(|a| a.drawn(monitor)));
                    }
                    WindowEvent::ModifiersChanged(m) => {
                        modifiers = m.state();
                        let held = Modifiers { snap: modifiers.shift_key(), center: modifiers.control_key() };
                        let _ = slint::invoke_from_event_loop(move || with_app(|a| a.set_modifiers(held)));
                    }
                    WindowEvent::KeyboardInput { event, is_synthetic: false, .. }
                        if event.state == ElementState::Pressed =>
                    {
                        let mut action = None;
                        with_app(|a| action = a.keymap.action(modifiers, &event.logical_key, event.physical_key));
                        if let Some(action) = action {
                            // Repeats count too: a key can be stuck since an earlier capture if
                            // a virtual machine got its release, and is then marked as repeated
                            post_action(action);
                            return EventResult::PreventDefault;
                        }
                    }
                    _ => {}
                }
                EventResult::Propagate
            });
            app.panels.borrow_mut().push(Panel { monitor, ui: overlay, native });

            // A capture may be waiting because the monitor layout changed
            let ready = app.session.borrow().as_ref().is_some_and(|s| s.monitors.len() == app.panels.borrow().len());
            if ready {
                app.show_panels();
            }
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;
        Ok(())
    }

    /// Shows the overlays cloaked. `drawn` reveals them together.
    fn show_panels(&self) {
        if let Some(s) = self.session.borrow().as_ref() {
            for panel in self.panels.borrow().iter() {
                if let Some(i) = s.monitors.iter().position(|m| *m == panel.monitor) {
                    panel.ui.set_shot(Image::from_rgba8(s.annotated[i].clone()));
                }
            }
        }
        self.refresh();
        for panel in self.panels.borrow().iter() {
            panel.ui.window().with_winit_window(|w| {
                place(w, panel.monitor);
                w.set_visible(true);
                w.request_redraw();
            });
        }
    }

    fn drawn(&self, monitor: Rect) {
        let panels = self.panels.borrow();
        let Some(panel) = panels.iter().find(|p| p.monitor == monitor) else { return };
        {
            let mut session = self.session.borrow_mut();
            let Some(s) = session.as_mut() else { return };
            let Some(i) = s.undrawn.iter().position(|(m, _)| *m == monitor) else { return };

            // A monitor with another scale makes Windows resize the window when it arrives there
            let wrong_size = panel.ui.window().with_winit_window(|w| w.inner_size() != size_of(monitor)) == Some(true);
            if wrong_size && s.undrawn[i].1 < MAX_RESIZE_ATTEMPTS {
                s.undrawn[i].1 += 1;
                drop(session);
                panel.ui.window().with_winit_window(|w| {
                    place(w, monitor);
                    w.request_redraw();
                });
                return;
            }
            s.undrawn.remove(i);
            if !s.undrawn.is_empty() {
                return;
            }
        }

        self.refresh();
        platform::wait_for_compositor();
        drop(panels);
        self.reveal();
    }

    fn reveal(&self) {
        let panels = self.panels.borrow();
        for panel in panels.iter() {
            panel.native.cloak(false);
        }
        let cursor = self.session.borrow().as_ref().map(|s| s.cursor).unwrap_or_default();
        let focused = panels.iter().find(|p| p.monitor.contains(cursor)).or(panels.first());
        if let Some(panel) = focused {
            panel.ui.window().with_winit_window(|w| w.focus_window());
        }
        drop(panels);
        let problem = self.session.borrow_mut().as_mut().and_then(|s| s.problem.take());
        if let Some(problem) = problem {
            self.notify(&problem);
        }
    }

    /// Undoes or redoes a drawing, or runs an action on the selection. If nothing
    /// is selected, the action gets all monitors.
    fn act(&self, action: Action) {
        if matches!(action, Action::Undo | Action::Redo) {
            return self.update(|s| {
                s.finish_drawing();
                let changed = if action == Action::Undo { s.document.undo() } else { s.document.redo() };
                if let Some(area) = changed {
                    s.redraw(area);
                }
            });
        }
        let config = self.config.clone();
        let (id, monitors, shots, area) = {
            let mut session = self.session.borrow_mut();
            let Some(s) = session.as_mut() else { return };
            if s.busy {
                return;
            }
            if action == Action::Cancel {
                drop(session);
                return self.close();
            }
            if !s.undrawn.is_empty() {
                return;
            }
            s.finish_drawing();
            s.busy = true;
            (s.id, s.monitors.clone(), s.annotated.clone(), s.selection.area())
        };
        // Cloaked rather than hidden: dialogs can only come to the front while this
        // process is active, and the overlay returns if the action does not complete
        for panel in self.panels.borrow().iter() {
            panel.native.cloak(true);
        }
        if action == Action::OpenWith {
            // The program picker closes when it loses the focus, so the previous
            // window has to get the focus before the picker opens, not after
            platform::allow_foreground();
            for panel in self.panels.borrow().iter() {
                panel.ui.window().with_winit_window(|w| w.set_visible(false));
            }
        }
        thread::spawn(move || {
            let run = || actions::perform(action, &export::crop(&monitors, &shots, area), &config);
            let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("Something went wrong.".into()));
            let _ = slint::invoke_from_event_loop(move || with_app(|a| a.finish(id, action, result)));
        });
    }

    fn finish(&self, id: u64, action: Action, result: Result<bool, String>) {
        {
            let mut session = self.session.borrow_mut();
            let Some(s) = session.as_mut().filter(|s| s.id == id) else { return };
            if result == Ok(true) {
                drop(session);
                return self.close();
            }
            s.resume();
            s.problem = result.err();
            if action == Action::OpenWith {
                s.undrawn = s.monitors.iter().map(|m| (*m, 0)).collect();
            }
        }
        if action == Action::OpenWith {
            schedule_drawn_check(id);
            self.show_panels();
        } else {
            self.refresh();
            self.reveal();
        }
    }

    fn close(&self) {
        *self.session.borrow_mut() = None;
        let panels = self.panels.borrow();
        for panel in panels.iter() {
            panel.native.cloak(true);
        }
        for panel in panels.iter() {
            panel.ui.window().with_winit_window(|w| w.set_visible(false));
            panel.ui.set_shot(Image::default());
            panel.ui.set_magnified(Image::default());
            panel.ui.set_layer(Image::default());
        }
        drop(panels);
        let saved = self.styles.borrow_mut().save();
        if let Err(e) = saved {
            self.notify(&e);
        }
    }

    fn set_modifiers(&self, modifiers: Modifiers) {
        if let Some(s) = self.session.borrow_mut().as_mut() {
            s.modifiers = modifiers;
            if let Some(item) = &mut s.drawing {
                item.change_modifiers(s.cursor, modifiers);
            }
        }
        self.refresh();
    }

    /// Changes the options of the active tool.
    fn change_style(&self, change: impl FnOnce(&mut annotation::Style)) {
        self.update(|s| {
            if let Some(tool) = s.tool {
                self.styles.borrow_mut().change(tool, change);
            }
        });
    }

    fn set_color(&self, fill: bool, color: Rgb) {
        self.change_style(|style| {
            if fill {
                style.fill = Some(color);
            } else {
                style.color = color;
            }
        });
    }

    /// Asks for a colour with the system's dialog, above the overlay of the monitor.
    fn choose_color(&self, monitor: Rect, fill: bool) {
        let panels = self.panels.borrow();
        let Some(owner) = panels.iter().find(|p| p.monitor == monitor).map(|p| p.native.id()) else { return };
        let mut session = self.session.borrow_mut();
        let Some(s) = session.as_mut().filter(|s| !s.busy) else { return };
        let Some(tool) = s.tool else { return };
        s.busy = true;
        let id = s.id;
        let style = self.styles.borrow().get(tool);
        let initial = style.fill.filter(|_| fill).unwrap_or(style.color);
        thread::spawn(move || {
            let color = platform::choose_color(owner, initial);
            let _ = slint::invoke_from_event_loop(move || with_app(|a| a.color_chosen(id, fill, color)));
        });
    }

    fn color_chosen(&self, id: u64, fill: bool, color: Option<Rgb>) {
        match self.session.borrow_mut().as_mut() {
            Some(s) if s.id == id => s.resume(),
            _ => return,
        }
        if let Some(color) = color {
            self.set_color(fill, color);
        }
    }

    fn update(&self, change: impl FnOnce(&mut Session)) {
        match self.session.borrow_mut().as_mut() {
            Some(s) if !s.busy => change(s),
            _ => return,
        }
        self.refresh();
    }

    /// Copies the session state into every overlay.
    fn refresh(&self) {
        let mut session = self.session.borrow_mut();
        let Some(s) = session.as_mut() else { return };
        let changed = std::mem::take(&mut s.changed);
        let style = s.tool.map(|t| self.styles.borrow().get(t));
        let panels = self.panels.borrow();
        let rect = s.selection.rect();
        let main_monitor = s.monitors.iter().max_by_key(|m| m.intersection(&rect).area()).copied();

        let focus = match s.selection.dragged_side().or(s.keyboard_side) {
            Some(side) if !rect.is_empty() => s.selection.pixel_at(side),
            _ => s.cursor,
        };

        for panel in panels.iter() {
            let m = panel.monitor;
            let o = &panel.ui;
            let scale = o.window().scale_factor();
            o.set_sel_x(rect.x - m.x);
            o.set_sel_y(rect.y - m.y);
            o.set_sel_width(rect.w);
            o.set_sel_height(rect.h);
            o.set_dragging(s.selection.is_dragging());
            o.set_show_size(main_monitor == Some(m));
            o.set_show_toolbar(if rect.is_empty() { m.contains(s.cursor) } else { main_monitor == Some(m) });
            let lines = s.selection.handle_lines(scale);
            o.set_handles(ui::HandleLines {
                left: lines.columns[0] - m.x,
                center_x: lines.columns[1] - m.x,
                right: lines.columns[2] - m.x,
                top: lines.rows[0] - m.y,
                center_y: lines.rows[1] - m.y,
                bottom: lines.rows[2] - m.y,
            });
            let index = s.monitors.iter().position(|x| *x == m);
            if let Some(i) = index
                && !m.intersection(&changed).is_empty()
            {
                o.set_shot(Image::from_rgba8(s.annotated[i].clone()));
            }
            let item = s.drawing.as_ref().filter(|d| d.is_visible());
            let layer = item.zip(index).and_then(|(item, i)| annotation::layer(item, &s.annotated[i], m));
            let (image, part) = layer.map_or_else(Default::default, |(p, r)| (Image::from_rgba8(p), r));
            o.set_layer(image);
            o.set_layer_x(part.x - m.x);
            o.set_layer_y(part.y - m.y);
            o.set_layer_width(part.w);
            o.set_layer_height(part.h);
            o.set_drawing(s.drawing.is_some());
            o.set_can_undo(s.document.can_undo());
            o.set_can_redo(s.document.can_redo());
            o.set_tool(s.tool.map_or(-1, |t| t as i32));
            if let Some((tool, style)) = s.tool.zip(style) {
                o.set_line_width(style.width as i32);
                o.set_line_color(color(style.color));
                o.set_can_fill(tool.has_fill());
                o.set_has_fill(style.fill.is_some());
                o.set_fill_color(color(style.fill.unwrap_or_default()));
            }

            if s.tool.is_some() {
                o.set_cursor_shape(0);
            } else if !s.selection.is_dragging() {
                o.set_cursor_shape(cursor_shape(s.selection.hit(s.cursor, scale)));
            }

            let magnify_here = s.shift && s.tool.is_none() && m.contains(focus);
            if magnify_here && let Some(i) = index {
                o.set_magnified(Image::from_rgba8(magnify(&s.annotated[i], m, focus)));
                o.set_magnifier_x(focus.x - m.x);
                o.set_magnifier_y(focus.y - m.y);
            }
            o.set_show_magnifier(magnify_here);
        }
    }
}

fn schedule_drawn_check(id: u64) {
    slint::Timer::single_shot(Duration::from_secs(3), move || with_app(|a| a.check_drawn(id)));
}

/// Posted because an action hides the window that is still handling the input.
fn post_action(action: Action) {
    let _ = slint::invoke_from_event_loop(move || with_app(|a| a.act(action)));
}

fn color([r, g, b]: Rgb) -> Color {
    Color::from_rgb_u8(r, g, b)
}

fn size_of(monitor: Rect) -> PhysicalSize<u32> {
    PhysicalSize::new(monitor.w as u32, monitor.h as u32)
}

fn place(window: &winit::window::Window, monitor: Rect) {
    window.set_outer_position(PhysicalPosition::new(monitor.x, monitor.y));
    let _ = window.request_inner_size(size_of(monitor));
}

/// Numbers used by `cursor-shape` in overlay.slint.
fn cursor_shape(hit: Hit) -> i32 {
    match hit {
        Hit::Outside => 0,
        Hit::Inside => 1,
        Hit::Handle((-1, -1) | (1, 1)) => 2,
        Hit::Handle((1, -1) | (-1, 1)) => 3,
        Hit::Handle((0, _)) => 4,
        Hit::Handle(_) => 5,
    }
}
