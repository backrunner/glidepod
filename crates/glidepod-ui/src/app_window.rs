use crate::touch_gestures::{Surface, TouchGestures};
use crate::window_input::{Action, Update, WindowInput, keycode};
use glidepod_macos::{
    gestures::Gestures,
    surface_layer::{IOSurfaceRing, SharedIOSurface, SurfaceLayer},
};
use glidepod_runtime::{
    display::AppWindow,
    input::{GamepadState, InputEvent},
};
use gpui::{prelude::*, *};
use gpui_component::{
    Icon, Sizable,
    button::{Button, ButtonVariants},
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

#[derive(Default)]
struct PendingFrame {
    value: Mutex<Option<Result<SharedIOSurface, String>>>,
    consumed: Condvar,
}

impl PendingFrame {
    fn take(&self) -> Option<Result<SharedIOSurface, String>> {
        let frame = self.value.lock().unwrap().take();
        self.consumed.notify_one();
        frame
    }
}

pub struct AndroidWindow {
    pub(crate) title: String,
    pub(crate) icon_path: Option<std::path::PathBuf>,
    pub(crate) epoch: u64,
    dock: glidepod_macos::dock::Session,
    input: WindowInput,
    files: crate::host_files::HostFiles,
    frames: Arc<PendingFrame>,
    latest_surface: Option<SharedIOSurface>,
    surface_layer: Option<SurfaceLayer>,
    error: Option<String>,
    frame_error: Option<String>,
    closed: bool,
    focus: FocusHandle,
    width: u32,
    height: u32,
    pub(crate) display_id: u32,
    bounds: Bounds<Pixels>,
    gestures: Option<Gestures>,
    touch_gestures: TouchGestures,
    touch_down: bool,
    touch_second: bool,
    mouse_buttons: u32,
    held_keys: HashMap<String, u32>,
    modifiers: Modifiers,
    composition: String,
    game_controls: bool,
    mouse_mode: bool,
    controller: Option<glidepod_macos::gamepad::GamepadSnapshot>,
    _activation: Subscription,
}
pub fn open(
    session: AppWindow,
    dock: glidepod_macos::dock::Session,
    title: String,
    icon_path: Option<std::path::PathBuf>,
    game: bool,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<AndroidWindow>> {
    let bounds = Bounds::centered(None, size(px(480.), px(760.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(280.), px(360.))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.clone().into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        |window, cx| {
            cx.new(|cx| AndroidWindow::new(session, dock, title, icon_path, game, window, cx))
        },
    )
}
impl AndroidWindow {
    fn new(
        session: AppWindow,
        dock: glidepod_macos::dock::Session,
        title: String,
        icon_path: Option<std::path::PathBuf>,
        game: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let width = session.info.width;
        let height = session.info.height;
        let display_id = session.info.display_id;
        let epoch = session.info.epoch;
        let frame_period = session.info.frame_period();
        let session = Arc::new(session);
        let mut input = WindowInput::new(session.clone());
        let files = crate::host_files::HostFiles::new(session.clone(), input.stopped.clone());
        let frames = Arc::new(PendingFrame::default());
        let output = frames.clone();
        let stopped = input.stopped.clone();
        let (frame_ready, frame_updates) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let mut sequence = 0;
            let mut ring = IOSurfaceRing::new();
            let mut notifications = session.subscribe_frames();
            while !stopped.load(Ordering::Acquire) {
                // A paused/occluded consumer retains just one pending frame and stops
                // expensive reads/conversions until drawing resumes. Wake on consumption
                // rather than losing an entire polling period to a full slot.
                let pending = output.value.lock().unwrap();
                let (pending, _) = output
                    .consumed
                    .wait_timeout_while(pending, Duration::from_millis(250), |slot| {
                        slot.is_some() && !stopped.load(Ordering::Acquire)
                    })
                    .unwrap();
                let occupied = pending.is_some();
                drop(pending);
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                if occupied {
                    continue;
                }
                let result = match notifications.as_mut() {
                    Ok(notifications) => match notifications.wait(Duration::from_millis(100)) {
                        Ok(false) => continue,
                        Ok(true) => session.read_bgra_with(sequence, |w, h, copy_fn| {
                            ring.write_next(w, h, copy_fn)
                                .map_err(|e| anyhow::anyhow!(e))
                        }),
                        Err(error) => Err(error),
                    },
                    Err(error) => Err(anyhow::anyhow!("{error:#}")),
                };
                match result {
                    Ok(Some((meta, surface))) => {
                        sequence = meta.sequence;
                        *output.value.lock().unwrap() = Some(Ok(surface));
                        let _ = frame_ready.try_send(());
                    }
                    Ok(None) => {}
                    Err(e) => {
                        *output.value.lock().unwrap() = Some(Err(format!("{e:#}")));
                        let _ = frame_ready.try_send(());
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
            }
        });
        // Present new IOSurfaces directly through Core Animation on the main thread,
        // bypassing full-window GPUI layout/Metal redraws unless chrome or geometry changed.
        cx.spawn_in(window, async move |this, cx| {
            while frame_updates.recv().await.is_ok() {
                if this
                    .update_in(cx, |this, window, cx| {
                        if this.consume_pending_frame(window) {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus);
        if window.is_window_active() {
            input.activate();
        }
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            this.clear_local_input();
            if window.is_window_active() {
                this.input.activate();
            } else {
                this.input.deactivate();
            }
            this.files.focus(this.input.lease());
            cx.notify();
        });
        cx.spawn_in(window, async move |this, cx| {
            let mut work_time = Duration::ZERO;
            loop {
                cx.background_executor()
                    .timer(frame_period.saturating_sub(work_time))
                    .await;
                let started = Instant::now();
                if this
                    .update_in(cx, |this, window, cx| {
                        for event in this.dock.drain() {
                            match event {
                                glidepod_macos::dock::Event::Focus => {
                                    cx.activate(true);
                                    window.activate_window();
                                }
                                glidepod_macos::dock::Event::Close => {
                                    window.remove_window();
                                    return;
                                }
                                glidepod_macos::dock::Event::Unavailable(error) => {
                                    this.error = Some(error);
                                    cx.notify();
                                }
                            }
                        }
                        this.poll_gestures();
                        if this.files.due() {
                            cx.notify();
                        }
                        while let Ok(update) = this.input.updates.try_recv() {
                            match update {
                                Update::Ready => this.error = None,
                                Update::Closed => this.closed = true,
                                Update::Error(e) => this.error = Some(e),
                            }
                            cx.notify();
                        }
                        if let Some(lease) = this.files.take_paste()
                            && lease == this.input.lease()
                        {
                            this.send(Action::Edit("paste"));
                        }
                        if this.input.active() {
                            let controller = glidepod_macos::gamepad::poll();
                            if controller != this.controller {
                                if this.controller.map(|p| p.identity)
                                    != controller.map(|p| p.identity)
                                {
                                    this.send(Action::Device(GamepadState::default().into()));
                                }
                                if let Some(p) = controller {
                                    this.send(Action::Device(
                                        GamepadState {
                                            buttons: p.buttons,
                                            axes: p.axes,
                                        }
                                        .into(),
                                    ));
                                }
                                this.controller = controller;
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    break;
                }
                work_time = started.elapsed();
            }
        })
        .detach();
        Self {
            title,
            epoch,
            dock,
            icon_path,
            input,
            files,
            frames,
            latest_surface: None,
            surface_layer: None,
            error: None,
            frame_error: None,
            closed: false,
            focus,
            width,
            height,
            display_id,
            bounds: Bounds::default(),
            gestures: None,
            touch_gestures: TouchGestures::default(),
            touch_down: false,
            touch_second: false,
            mouse_buttons: 0,
            held_keys: HashMap::new(),
            modifiers: Modifiers::default(),
            composition: String::new(),
            game_controls: game,
            mouse_mode: false,
            controller: None,
            _activation: activation,
        }
    }
    fn clear_local_input(&mut self) {
        self.touch_gestures.clear();
        if let Some(gestures) = &mut self.gestures {
            gestures.configure([0.; 4], false, false);
        }
        self.touch_down = false;
        self.touch_second = false;
        self.mouse_buttons = 0;
        self.held_keys.clear();
        self.modifiers = Modifiers::default();
        self.composition.clear();
        self.controller = None;
    }
    fn reset(&mut self) {
        self.clear_local_input();
        self.input.deactivate();
        self.input.activate();
    }
    fn send(&mut self, action: Action) {
        if let Err(e) = self.input.send(action) {
            self.error = Some(e);
        }
    }
    fn point(&self, p: Point<Pixels>, clamp: bool) -> Option<(f32, f32)> {
        self.surface().point(p, clamp)
    }
    fn surface(&self) -> Surface {
        Surface {
            bounds: self.bounds,
            width: self.width,
            height: self.height,
        }
    }
    fn poll_gestures(&mut self) {
        let events = self
            .gestures
            .as_mut()
            .map(Gestures::drain)
            .unwrap_or_default();
        if !self.input.active() || self.touch_down || self.mouse_buttons != 0 {
            return;
        }
        for event in events {
            for action in self.touch_gestures.handle(event, self.surface()) {
                self.send(action);
            }
        }
    }
    fn ensure_native_attachments(&mut self, window: &Window) {
        if (self.gestures.is_none() || self.surface_layer.is_none())
            && let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(handle) = handle.as_raw()
        {
            if self.gestures.is_none() {
                self.gestures = Some(unsafe { Gestures::new(handle.ns_view) });
            }
            if self.surface_layer.is_none() {
                let mut layer = unsafe { SurfaceLayer::new(handle.ns_view) };
                if let (Some(layer), Some(surface)) = (&mut layer, &self.latest_surface) {
                    layer.present(surface);
                }
                self.surface_layer = layer;
            }
        }
    }
    fn consume_pending_frame(&mut self, window: &Window) -> bool {
        self.ensure_native_attachments(window);
        let Some(pending) = self.frames.take() else {
            return false;
        };
        match pending {
            Ok(surface) => {
                let mut need_gpui_render = self.frame_error.take().is_some()
                    || self.bounds.size.width <= px(0.5)
                    || self.bounds.size.height <= px(0.5);
                if (surface.width, surface.height) != (self.width, self.height) {
                    self.width = surface.width;
                    self.height = surface.height;
                    need_gpui_render = true;
                }
                if let Some(layer) = &mut self.surface_layer {
                    layer.present(&surface);
                }
                self.latest_surface = Some(surface);
                need_gpui_render
            }
            Err(err) => {
                let changed = self.frame_error.as_deref() != Some(err.as_str());
                self.frame_error = Some(err);
                changed
            }
        }
    }
    fn configure_gestures(&mut self, bounds: Bounds<Pixels>, window: &Window) {
        if self.bounds != bounds {
            for action in self.touch_gestures.cancel() {
                self.send(action);
            }
            if self.touch_down {
                self.send(Action::Device(InputEvent::CancelTouch));
                self.touch_down = false;
                self.touch_second = false;
            }
        }
        self.bounds = bounds;
        self.ensure_native_attachments(window);
        let rect = [
            f32::from(bounds.origin.x) as f64,
            f32::from(bounds.origin.y) as f64,
            f32::from(bounds.size.width) as f64,
            f32::from(bounds.size.height) as f64,
        ];
        if let Some(layer) = &mut self.surface_layer {
            layer.configure(rect, !self.closed);
        }
        let enabled = self.input.active()
            && window.is_window_active()
            && !self.touch_down
            && self.mouse_buttons == 0;
        if let Some(gestures) = &mut self.gestures {
            gestures.configure(rect, enabled, !self.mouse_mode);
        }
    }
    fn touch(&mut self, p: (f32, f32), second: bool, initial: bool) {
        let mut points = vec![(0, p.0, p.1)];
        if second {
            points.push((
                1,
                (self.width - 1) as f32 - p.0,
                (self.height - 1) as f32 - p.1,
            ));
        }
        let event = InputEvent::Touch { points };
        if initial || second != self.touch_second {
            self.send(Action::Device(event));
        } else {
            self.send(Action::Motion(event));
        }
        self.touch_second = second;
    }
    fn meta(modifiers: Modifiers) -> u32 {
        u32::from(modifiers.shift)
            | (u32::from(modifiers.alt) << 1)
            | (u32::from(modifiers.control) << 12)
    }
    fn modifiers(&mut self, next: Modifiers) {
        for (name, code, before, after) in [
            ("shift", 59, self.modifiers.shift, next.shift),
            ("alt", 57, self.modifiers.alt, next.alt),
            ("control", 113, self.modifiers.control, next.control),
        ] {
            if before != after {
                if after {
                    self.held_keys.insert(name.into(), code);
                } else {
                    self.held_keys.remove(name);
                }
                self.send(Action::Device(InputEvent::Key {
                    code,
                    down: after,
                    meta: Self::meta(next),
                }));
            }
        }
        self.modifiers = next;
    }
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.active() {
            return;
        }
        let key = &event.keystroke;
        let name = key.key.to_lowercase();
        if key.modifiers.platform {
            if key.modifiers.shift && matches!(name.as_str(), "k" | "m") {
                self.reset();
                if name == "k" {
                    self.game_controls = !self.game_controls;
                } else {
                    self.mouse_mode = !self.mouse_mode;
                }
                window.prevent_default();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if name == "v" {
                self.paste(cx);
                cx.stop_propagation();
                window.prevent_default();
                return;
            }
            let action = match name.as_str() {
                "c" => Some(Action::Edit("copy")),
                "x" => Some(Action::Edit("cut")),
                "a" => Some(Action::Edit("select_all")),
                _ => None,
            };
            if let Some(action) = action {
                self.send(action);
                cx.stop_propagation();
                window.prevent_default();
            }
            return;
        }
        if !self.composition.is_empty() && !self.game_controls {
            return;
        }
        let navigation = matches!(
            name.as_str(),
            "backspace"
                | "delete"
                | "enter"
                | "escape"
                | "tab"
                | "left"
                | "right"
                | "up"
                | "down"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
        );
        if (self.game_controls || navigation || key.modifiers.control)
            && let Some(code) = keycode(&name)
        {
            self.modifiers(key.modifiers);
            self.held_keys.insert(name, code);
            self.send(Action::Device(InputEvent::Key {
                code,
                down: true,
                meta: Self::meta(key.modifiers),
            }));
            cx.stop_propagation();
            window.prevent_default();
        }
    }
    fn paste(&mut self, cx: &mut Context<Self>) {
        if self.input.active() {
            if let Err(e) = self.files.paste(self.input.lease()) {
                self.error = Some(e.to_string());
            }
            cx.notify();
        }
    }
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window) {
        window.focus(&self.focus);
        if !window.is_window_active() {
            return;
        }
        if !self.input.active() {
            self.clear_local_input();
            self.input.activate();
        }
        if let Some(p) = self.point(event.position, false) {
            for action in self.touch_gestures.cancel() {
                self.send(action);
            }
            if let Some(gestures) = &mut self.gestures {
                gestures.configure([0.; 4], false, false);
            }
            if event.button == MouseButton::Left && !self.mouse_mode {
                self.touch_down = true;
                self.touch(p, event.modifiers.alt, true);
            } else {
                self.mouse_buttons |= match event.button {
                    MouseButton::Left => 1,
                    MouseButton::Right => 2,
                    MouseButton::Middle => 4,
                    _ => 0,
                };
                self.send(Action::Device(InputEvent::Mouse {
                    state: (p.0, p.1, self.mouse_buttons, 0., 0.),
                }));
            }
        }
    }
    fn mouse_up(&mut self, event: &MouseUpEvent) {
        if event.button == MouseButton::Left && self.touch_down {
            // Mouse-up can contain a newer position than the last coalesced move.
            // Keep the final position ordered before releasing the guest contacts.
            if let Some(p) = self.point(event.position, true) {
                self.touch(p, self.touch_second, true);
            }
            self.touch_down = false;
            self.touch_second = false;
            self.send(Action::Device(InputEvent::Touch { points: vec![] }));
        } else if self.mouse_buttons != 0 {
            self.mouse_buttons &= !match event.button {
                MouseButton::Left => 1,
                MouseButton::Right => 2,
                MouseButton::Middle => 4,
                _ => 0,
            };
            if let Some(p) = self.point(event.position, true) {
                self.send(Action::Device(InputEvent::Mouse {
                    state: (p.0, p.1, self.mouse_buttons, 0., 0.),
                }));
            }
        }
    }
    fn mouse_move(&mut self, event: &MouseMoveEvent) {
        if !self.input.active() {
            return;
        }
        if let Some(p) = self.point(event.position, self.touch_down || self.mouse_buttons != 0) {
            if self.touch_down {
                self.touch(p, event.modifiers.alt, false);
            } else if self.mouse_mode || self.mouse_buttons != 0 {
                self.send(Action::Motion(InputEvent::Mouse {
                    state: (p.0, p.1, self.mouse_buttons, 0., 0.),
                }));
            }
        }
    }
}
impl Render for AndroidWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.files.focus(self.input.lease());
        if let Err(e) = self.files.poll(window) {
            self.files.error = Some(e.to_string());
        }
        if self.closed {
            if let Some(layer) = &mut self.surface_layer {
                layer.configure([0.; 4], false);
            }
            window.remove_window();
        }
        let dark = gpui_component::Theme::global(cx).mode.is_dark();
        let colors = crate::palette(dark);
        let _ = self.consume_pending_frame(window);
        let available = window.viewport_size();
        let footer = if self.error.is_some()
            || self.frame_error.is_some()
            || self.files.error.is_some()
            || self.files.background_error.is_some()
        {
            60.
        } else {
            36.
        };
        let scale = (available.width / px(self.width as f32))
            .min((available.height - px(footer)) / px(self.height as f32))
            .max(0.01);
        let dimensions = size(
            px(self.width as f32 * scale),
            px(self.height as f32 * scale),
        );
        let entity = cx.entity().downgrade();
        let pointer_entity = entity.clone();
        let input_entity = cx.entity();
        let input_focus = self.focus.clone();
        let raw = self.game_controls;
        let mut root = div()
            .id("android-app-files")
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Err(e) = this.files.drop_files(paths.paths().to_vec()) {
                    this.error = Some(e.to_string());
                }
                cx.notify();
            }))
            .size_full()
            .bg(rgb(0x171719))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &gpui_component::input::Cut, _, _| {
                this.send(Action::Edit("cut"));
            }))
            .on_action(cx.listener(|this, _: &gpui_component::input::Copy, _, _| {
                this.send(Action::Edit("copy"));
            }))
            .on_action(
                cx.listener(|this, _: &gpui_component::input::Paste, _, cx| {
                    this.paste(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &gpui_component::input::SelectAll, _, _| {
                    this.send(Action::Edit("select_all"));
                }),
            )
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, window, cx| {
                if let Some(code) = this.held_keys.remove(&event.keystroke.key.to_lowercase()) {
                    this.send(Action::Device(InputEvent::Key {
                        code,
                        down: false,
                        meta: Self::meta(event.keystroke.modifiers),
                    }));
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, _| {
                if this.input.active() && (this.game_controls || !this.held_keys.is_empty()) {
                    this.modifiers(event.modifiers);
                }
            }));
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            root = root
                .on_mouse_up(
                    button,
                    cx.listener(|this, event: &MouseUpEvent, _, cx| {
                        this.mouse_up(event);
                        cx.notify();
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|this, event: &MouseUpEvent, _, cx| {
                        this.mouse_up(event);
                        cx.notify();
                    }),
                );
        }
        let mut surface = div()
            .w(dimensions.width)
            .h(dimensions.height)
            .flex_shrink_0()
            .relative()
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                if let Some(p) = this.point(event.position, false) {
                    let delta = event.delta.pixel_delta(px(30.));
                    this.send(Action::Device(InputEvent::Mouse {
                        state: (
                            p.0,
                            p.1,
                            this.mouse_buttons,
                            (f32::from(delta.x) / 30.).clamp(-100., 100.),
                            (f32::from(delta.y) / 30.).clamp(-100., 100.),
                        ),
                    }));
                    cx.stop_propagation();
                }
            }));
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            surface = surface.on_mouse_down(
                button,
                cx.listener(|this, e: &MouseDownEvent, w, cx| {
                    this.mouse_down(e, w);
                    cx.notify();
                }),
            );
        }
        root.child(
            surface.child(
                canvas(
                    move |bounds, window, cx| {
                        let _ =
                            entity.update(cx, |this, _| this.configure_gestures(bounds, window));
                    },
                    move |bounds, _, window, cx| {
                        // A held drag keeps moving when it leaves the surface or window.
                        // The ordinary div move handler only runs inside its hitbox.
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = pointer_entity.update(cx, |this, _| this.mouse_move(event));
                            }
                        });
                        if !raw {
                            window.handle_input(
                                &input_focus,
                                ElementInputHandler::new(bounds, input_entity),
                                cx,
                            );
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            ),
        )
        .child(
            div()
                .h(px(36.))
                .flex_shrink_0()
                .w_full()
                .px(px(10.))
                .text_size(px(11.))
                .bg(rgb(colors.side))
                .text_color(rgb(colors.muted))
                .flex()
                .gap(px(2.))
                .items_center()
                .child(
                    Button::new("android-back")
                        .small()
                        .ghost()
                        .icon(Icon::default().path("icons/back.svg"))
                        .tooltip("Android Back")
                        .on_click(cx.listener(|this, _, window, cx| {
                            window.activate_window();
                            window.focus(&this.focus);
                            this.reset();
                            for down in [true, false] {
                                this.send(Action::Device(InputEvent::Key {
                                    code: 4,
                                    down,
                                    meta: 0,
                                }));
                            }
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("keyboard-mode")
                        .small()
                        .ghost()
                        .px(px(5.))
                        .tooltip("Switch between text input and game keys")
                        .label(if self.game_controls {
                            "Game keys"
                        } else {
                            "Text input"
                        })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reset();
                            this.game_controls = !this.game_controls;
                            window.focus(&this.focus);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("pointer-mode")
                        .small()
                        .ghost()
                        .px(px(5.))
                        .tooltip("Switch between mouse and touch input")
                        .label(if self.mouse_mode { "Mouse" } else { "Touch" })
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reset();
                            this.mouse_mode = !this.mouse_mode;
                            window.focus(&this.focus);
                            cx.notify();
                        })),
                )
                .when(self.controller.is_some(), |row| {
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis()
                            .child("Controller connected"),
                    )
                })
                .when_some(self.files.busy, |row, label| {
                    row.child(div().flex_1().min_w_0().text_ellipsis().child(label))
                })
                .child(
                    Button::new("mac-downloads")
                        .small()
                        .ghost()
                        .px(px(5.))
                        .tooltip("Show downloads in Finder")
                        .label(if self.files.latest.is_some() {
                            "Saved to Mac"
                        } else {
                            "Downloads"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(path) = this
                                .files
                                .latest
                                .clone()
                                .or_else(|| glidepod_macos::files::downloads_directory().ok())
                            {
                                cx.reveal_path(&path);
                            }
                        })),
                ),
        )
        .children(
            self.error
                .clone()
                .or_else(|| self.files.error.clone())
                .or_else(|| self.files.background_error.clone())
                .or_else(|| self.frame_error.clone())
                .map(|e| {
                    div()
                        .h(px(24.))
                        .flex_shrink_0()
                        .w_full()
                        .px(px(10.))
                        .text_size(px(11.))
                        .text_color(rgb(0xf0bb93))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().min_w_0().text_ellipsis().child(e))
                        .when(self.files.can_retry(), |row| {
                            row.child(
                                div()
                                    .id("retry-file-selection")
                                    .cursor_pointer()
                                    .child("Choose Again")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.files.retry();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("cancel-file-selection")
                                    .cursor_pointer()
                                    .child("Cancel")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Err(e) = this.files.cancel_retry() {
                                            this.files.error = Some(e.to_string());
                                        }
                                        cx.notify();
                                    })),
                            )
                        })
                }),
        )
    }
}

// Composition stays on macOS until commit. Android owns the actual document and selection.
impl EntityInputHandler for AndroidWindow {
    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        actual: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.composition.encode_utf16().collect::<Vec<_>>();
        if range.end > text.len() {
            return None;
        }
        *actual = Some(range.clone());
        String::from_utf16(&text[range]).ok()
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.composition.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }
    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        (!self.composition.is_empty()).then(|| 0..self.composition.encode_utf16().count())
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composition.clear();
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composition.clear();
        if !text.is_empty() && !self.game_controls {
            self.send(Action::Text(text.into()));
        }
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: Option<std::ops::Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composition = text.into();
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(
            point(bounds.left(), bounds.bottom() - px(28.)),
            size(px(240.), px(28.)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(0)
    }
}
