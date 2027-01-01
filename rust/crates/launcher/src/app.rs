//! Ties everything together: windows, tray, gamepad, the running game. Lives on the UI thread; other
//! threads reach it by posting closures through [`UiHandle`].

use crate::game::{find_steam_game, GameProcess};
use crate::input::{start_gamepad, Action, ControllerKind, MouseEmulator, PadEvent};
use crate::model::Model;
use crate::platform::tray::{Tray, TrayEvent};
use crate::platform::{shell, system, windowing};
use crate::services::discord::Discord;
use crate::services::sound::Clip;
use crate::services::updates;
use crate::ui::launching::{Backdrop, Launching};
use crate::ui::modals::Modal;
use crate::ui::overlay::{self, Overlay};
use crate::ui::saver::Saver;
use crate::ui::splash::{self, Splash};
use crate::ui::{Cmd, State};
use crate::window::{covering, Host};
use cartridge_core::ipc::{PipeRequest, PipeResponse, PipeServer};
use cartridge_core::models::steam_app_id;
use cartridge_core::paths;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Window, WindowId, WindowLevel};

pub fn launcher_pipe() -> &'static str {
    if paths::is_trial_run() { "CartridgeOS.Launcher.Trial" } else { "CartridgeOS.Launcher.SingleInstance" }
}

const SECOND: Duration = Duration::from_secs(1);
/// "Launching..." and its splash go away after this long even if no game window was seen.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(6);
/// So a fast game doesn't make the splash flash by.
const LAUNCH_SPLASH_MINIMUM: Duration = Duration::from_millis(1100);
const TRIM_DELAY: Duration = Duration::from_secs(3);
/// Mouse jitter that doesn't end the screen saver, in pixels.
const MOUSE_JITTER: f64 = 8.0;

type Job = Box<dyn FnOnce(&mut App) + Send>;

/// Runs closures on the UI thread, from any thread.
#[derive(Clone)]
pub struct UiHandle(EventLoopProxy<Job>);

impl UiHandle {
    pub fn post(&self, job: impl FnOnce(&mut App) + Send + 'static) {
        // Only fails once the app is shutting down.
        let _ = self.0.send_event(Box::new(job));
    }
}

/// Windows can only be made while the event loop hands out access to itself, so they are asked for.
enum Request {
    Splash,
    Launcher,
    Launching(String, Backdrop),
    Overlay(RECT),
    Saver,
}

struct Running {
    id: i64,
    process: GameProcess,
    started: Instant,
    /// Tells this run from later ones.
    token: u64,
}

/// The stick has to come back to the middle before it skips another song.
const STICK_REST: Duration = Duration::from_millis(150);

struct SaverWindows {
    main: (Host, Saver),
    /// Plain black windows on the other monitors.
    blanks: Vec<Host>,
    mouse: Option<PhysicalPosition<f64>>,
}

pub struct App {
    pub model: Model,
    ui: UiHandle,
    tray: Option<Tray>,
    discord: Option<Discord>,
    mouse: MouseEmulator,
    _pipe: PipeServer,

    launcher: Option<(Host, State)>,
    splash: Option<(Host, Splash)>,
    launching: Option<(Host, Launching)>,
    overlay: Option<(Host, Overlay, RECT)>,
    saver: Option<SaverWindows>,
    requests: Vec<Request>,

    game: Option<Running>,
    /// To start once the running one has closed.
    next_game: Option<i64>,
    /// When the right stick was last pushed sideways on Home.
    stick_pushed: Option<Instant>,
    launches: u64,
    timers: Vec<(Instant, Job)>,
    next_second: Instant,
    last_pad_use: Instant,
    alt_down: bool,
    exiting: bool,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<Job>::with_user_event().build()?;
    let ui = UiHandle(event_loop.create_proxy());
    let mut app = App::new(ui)?;
    event_loop.run_app(&mut app)?;
    Ok(())
}

impl App {
    fn new(ui: UiHandle) -> Result<Self, Box<dyn std::error::Error>> {
        let model = Model::new(ui.clone())?;
        start_gamepad({
            let ui = ui.clone();
            move |event| ui.post(move |app| app.on_pad(event))
        });
        // Trying things out must not show up on the user's Discord profile.
        let discord = (!paths::is_trial_run()).then(Discord::start);
        let tray = Tray::start({
            let ui = ui.clone();
            move |event| {
                ui.post(move |app| match event {
                    TrayEvent::Open => app.show_launcher(),
                    TrayEvent::Exit => app.exiting = true,
                    TrayEvent::OverlayHotkey => app.toggle_overlay(),
                })
            }
        });
        let pipe = PipeServer::start(launcher_pipe(), {
            let ui = ui.clone();
            move |request: PipeRequest| {
                if request.command != "ShowLauncher" {
                    return PipeResponse::error(format!("unknown command '{}'", request.command));
                }
                ui.post(App::show_launcher);
                PipeResponse::ok("")
            }
        });
        updates::watch(ui.clone());
        Ok(Self {
            model,
            ui,
            tray: Some(tray),
            discord,
            mouse: MouseEmulator::default(),
            _pipe: pipe,
            launcher: None,
            splash: None,
            launching: None,
            overlay: None,
            saver: None,
            requests: vec![Request::Splash],
            game: None,
            next_game: None,
            stick_pushed: None,
            launches: 0,
            timers: Vec::new(),
            next_second: Instant::now(),
            last_pad_use: Instant::now(),
            alt_down: false,
            exiting: false,
        })
    }

    fn after(&mut self, delay: Duration, job: impl FnOnce(&mut App) + Send + 'static) {
        self.timers.push((Instant::now() + delay, Box::new(job)));
    }

    // --- For jobs posted by the UI ---

    pub fn launcher_ui(&mut self) -> Option<(egui::Context, &mut State)> {
        self.launcher.as_mut().map(|(host, state)| (host.ctx().clone(), state))
    }

    pub fn launching_ui(&mut self) -> Option<(egui::Context, &mut Launching)> {
        self.launching.as_mut().map(|(host, view)| (host.ctx().clone(), view))
    }

    pub fn saver_ui(&mut self) -> Option<(egui::Context, &mut Saver)> {
        self.saver.as_mut().map(|s| (s.main.0.ctx().clone(), &mut s.main.1))
    }

    pub fn open_modal(&mut self, modal: Modal) {
        if let Some((_, state)) = &mut self.launcher {
            state.open_modal(modal);
        }
    }

    // --- The launcher window ---

    pub fn show_launcher(&mut self) {
        let Some((host, _)) = &mut self.launcher else {
            if self.splash.is_none() && !self.requests.iter().any(|r| matches!(r, Request::Launcher | Request::Splash)) {
                self.requests.push(Request::Launcher);
            }
            return;
        };
        host.window.set_minimized(false);
        host.set_visible(true);
        if self.model.settings.fullscreen_enabled {
            host.cover_monitor();
        }
        host.focus();
    }

    fn hide_launcher(&mut self) {
        if let Some((host, _)) = &mut self.launcher {
            host.set_visible(false);
        }
        // By then the driver has let go of what the last frames used.
        self.after(TRIM_DELAY, |_| system::trim_working_set());
    }

    fn close_launcher(&mut self) {
        self.launcher = None;
        self.model.dialog_parent = None;
        system::trim_working_set();
    }

    fn launcher_is_showing(&self) -> bool {
        self.launcher.as_ref().is_some_and(|(host, _)| host.is_visible())
    }

    /// Whether the launcher is what the user is looking at, so that the controller belongs to it. A running
    /// game keeps it while that is in front.
    fn launcher_has_control(&self) -> bool {
        self.launcher_is_showing() && (self.game.is_none() || windowing::foreground_is_ours())
    }

    fn run_commands(&mut self, commands: Vec<Cmd>) {
        for command in commands {
            match command {
                Cmd::LaunchSelected => self.launch_selected(),
                Cmd::ResumeGame => {
                    self.overlay = None;
                    self.resume_game();
                }
                Cmd::QuitGame => self.quit_game(),
                Cmd::SwitchGame(id) => {
                    self.next_game = Some(id);
                    self.quit_game();
                }
                Cmd::ReturnToLauncher => {
                    // In this order: with the overlay gone, Windows would hand the keyboard back to the game.
                    self.show_launcher();
                    self.overlay = None;
                }
                Cmd::CloseWindow => self.close_launcher(),
                Cmd::Minimize => {
                    if let Some((host, _)) = &self.launcher {
                        host.window.set_minimized(true);
                    }
                    self.after(TRIM_DELAY, |_| system::trim_working_set());
                }
                Cmd::ExitApp => self.exiting = true,
                Cmd::RestartToUpdate => match updates::restart_to_install() {
                    Ok(()) => self.exiting = true,
                    Err(error) => self.model.show_error(format!("Couldn't restart: {error}")),
                },
                Cmd::PreviewScreenSaver => self.start_saver(),
            }
        }
    }

    // --- Games ---

    fn launch_selected(&mut self) {
        let selected = self.model.library.selected;
        // Only one game at a time: launching it again means going back to it.
        if let Some(game) = &self.game {
            let other = selected.filter(|&id| id != game.id && game.process.window().is_some());
            if let Some(id) = other {
                return self.open_modal(Modal::SwitchGame { id });
            }
            if self.resume_game() {
                return;
            }
        }
        if let Some(id) = selected {
            self.launch(id);
        }
    }

    fn launch(&mut self, id: i64) {
        let Some(tile) = self.model.library.get_mut(id) else { return };
        if tile.game.executable_path.is_empty() || tile.launching.is_some() {
            return;
        }
        tile.launching = Some(Instant::now());
        let (path, args, title) =
            (tile.game.executable_path.clone(), tile.game.launch_args.clone(), tile.game.title.clone());
        let backdrop = match (tile.landscape(), &tile.game.artwork_path) {
            (Some(wide), _) => Backdrop::Wide(wide.to_owned()),
            (None, Some(tall)) => Backdrop::Tall(tall.clone()),
            (None, None) => Backdrop::None,
        };
        self.model.confirm_sound();
        self.model.record_played(id);

        let process = match shell::open(&path, args.as_deref(), false) {
            Ok(process) => process,
            Err(_) => {
                self.stop_launching(id);
                self.model.show_error(format!(
                    "Couldn’t start {title}. Its file is missing, or you don’t have permission to run it."
                ));
                return;
            }
        };
        // The launcher window is hidden once the splash covers it, so the desktop never shows through.
        self.requests.push(Request::Launching(title.clone(), backdrop));
        if let Some(discord) = &self.discord {
            discord.set_game(Some(&title));
        }

        self.launches += 1;
        let token = self.launches;
        let steam_id = steam_app_id(&path).and_then(|id| id.parse::<u32>().ok());
        // For a steam:// address the process is only the messenger.
        let process = process.filter(|_| steam_id.is_none()).map(|p| GameProcess::new(p, &path));
        self.dismiss_splash_when_ready(token, process.clone());
        match process {
            Some(process) => self.track(id, title, process, token),
            None => {
                self.after(LAUNCH_TIMEOUT, move |app| app.stop_launching(id));
                if let Some(steam_id) = steam_id {
                    self.track_steam(id, title, steam_id, token);
                }
            }
        }
    }

    fn stop_launching(&mut self, id: i64) {
        if let Some(tile) = self.model.library.get_mut(id) {
            tile.launching = None;
        }
    }

    fn dismiss_splash_when_ready(&self, token: u64, process: Option<GameProcess>) {
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            match process {
                Some(process) => process.wait_for_window(LAUNCH_TIMEOUT),
                None => std::thread::sleep(LAUNCH_TIMEOUT),
            }
            std::thread::sleep(LAUNCH_SPLASH_MINIMUM.saturating_sub(started.elapsed()));
            ui.post(move |app| {
                if let Some((host, view)) = app.launching.as_mut().filter(|_| app.launches == token) {
                    view.leave();
                    host.repaint();
                }
            });
        });
    }

    fn track(&mut self, id: i64, title: String, process: GameProcess, token: u64) {
        self.stop_launching(id);
        self.model.running_title = Some(title);
        self.model.running_id = Some(id);
        self.game = Some(Running { id, process: process.clone(), started: Instant::now(), token });
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            process.wait();
            ui.post(move |app| {
                // Unless it was already given up on, see `resume_game`.
                if let Some(game) = app.game.as_ref().filter(|g| g.token == token) {
                    let minutes = game.started.elapsed().as_secs().div_ceil(60).max(1) as i64;
                    let id = game.id;
                    app.model.record_playtime(id, minutes);
                    app.game_over();
                }
            });
        });
    }

    fn track_steam(&self, id: i64, title: String, steam_id: u32, token: u64) {
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            if let Some(process) = find_steam_game(steam_id, || false) {
                ui.post(move |app| {
                    if app.launches == token && app.game.is_none() {
                        app.track(id, title, process, token);
                    }
                });
            }
        });
    }

    fn game_over(&mut self) {
        self.game = None;
        self.model.running_title = None;
        self.model.running_id = None;
        self.overlay = None;
        if let Some(discord) = &self.discord {
            discord.set_game(None);
        }
        self.show_launcher();
        if let Some(id) = self.next_game.take() {
            self.model.library.select(id);
            self.launch(id);
        }
    }

    /// Brings the running game back to the front. If it has no window any more it is over.
    fn resume_game(&mut self) -> bool {
        let Some(game) = &self.game else { return false };
        let Some(window) = game.process.window() else {
            self.game_over();
            return false;
        };
        windowing::bring_to_front(window);
        self.hide_launcher();
        true
    }

    fn quit_game(&mut self) {
        if let Some(game) = &self.game {
            game.process.kill();
        }
        self.overlay = None;
    }

    fn toggle_overlay(&mut self) {
        if self.overlay.take().is_none() && self.game.is_some() {
            // The game is in front right now, so this is its monitor.
            self.requests.push(Request::Overlay(windowing::foreground_monitor()));
        }
    }

    // --- Gamepad ---

    fn on_pad(&mut self, event: PadEvent) {
        match event {
            PadEvent::Connected(kind) => return self.model.controller = kind.unwrap_or(ControllerKind::Keyboard),
            PadEvent::Battery(percent) => return self.model.controller_battery = percent,
            _ => self.last_pad_use = Instant::now(),
        }
        match event {
            PadEvent::Action(Action::ToggleCursorLock) => {
                self.model.cursor_locked = !self.model.cursor_locked;
                self.model.confirm_sound();
            }
            PadEvent::Action(action) => self.on_action(action),
            PadEvent::RightStick(x, y) => {
                if !windowing::foreground_is_ours() {
                } else if self.saver.is_some() {
                    if x.abs().max(y.abs()) > 0.3 {
                        self.dismiss_saver();
                    }
                } else if self.overlay.is_some() {
                } else if self.on_home_row() {
                    self.skip_with_stick(x);
                } else if !self.launcher.as_mut().is_some_and(|(_, state)| state.handle_stick(x, y))
                    && !self.model.cursor_locked
                {
                    self.mouse.move_by(x, y);
                }
            }
            PadEvent::LeftTrigger(down) => {
                if down && self.on_home_row() {
                    self.launcher_action(Action::First);
                }
            }
            PadEvent::RightTrigger(down) => {
                let taken = self.launcher.as_ref().is_some_and(|(_, state)| state.uses_stick());
                if !down {
                    self.mouse.set_left_button(false);
                } else if self.saver.is_some() {
                    self.dismiss_saver();
                } else if self.on_home_row() {
                    self.launcher_action(Action::Last);
                } else if self.overlay.is_none() && !taken && windowing::foreground_is_ours() {
                    self.mouse.set_left_button(true);
                }
            }
            PadEvent::Connected(_) | PadEvent::Battery(_) => {}
        }
    }

    fn on_action(&mut self, action: Action) {
        if self.saver.is_some() {
            self.dismiss_saver();
        } else if self.overlay.is_some() {
            self.overlay_action(action);
        } else if action == Action::Power {
            self.home_button();
        } else if self.launcher_has_control() {
            self.launcher_action(action);
        }
    }

    /// The Guide or PS button leads from a game to its overlay, from the launcher back into the game, and from
    /// the desktop to the launcher. With nothing else to do it opens the Power menu.
    fn home_button(&mut self) {
        let in_front = self.launcher_is_showing() && windowing::foreground_is_ours();
        match (in_front, self.game.is_some()) {
            (true, true) => drop(self.resume_game()),
            (true, false) => self.launcher_action(Action::Power),
            (false, true) => self.toggle_overlay(),
            // Not over somebody else's fullscreen game.
            (false, false) if self.model.settings.home_button_opens && !windowing::is_busy_fullscreen() => self.show_launcher(),
            (false, false) => {}
        }
    }

    /// The row of games has the controller, with nothing open over it.
    fn on_home_row(&self) -> bool {
        self.saver.is_none()
            && self.overlay.is_none()
            && self.launcher_has_control()
            && windowing::foreground_is_ours()
            && self.launcher.as_ref().is_some_and(|(_, state)| state.on_home_row())
    }

    /// One push sideways is one song.
    fn skip_with_stick(&mut self, x: f32) {
        if x.abs() < 0.25 {
            return;
        }
        let rested = self.stick_pushed.replace(Instant::now()).is_none_or(|at| at.elapsed() > STICK_REST);
        if rested {
            self.launcher_action(if x > 0.0 { Action::NextTrack } else { Action::PreviousTrack });
        }
    }

    fn overlay_action(&mut self, action: Action) {
        if let Some((host, view, _)) = &mut self.overlay {
            host.repaint();
            if !view.handle(action) {
                self.overlay = None;
            }
        }
    }

    fn launcher_action(&mut self, action: Action) {
        let Some((host, state)) = &mut self.launcher else { return };
        host.repaint();
        let ctx = host.ctx().clone();
        let commands = state.handle(&ctx, &mut self.model, action);
        self.run_commands(commands);
    }

    // --- Keyboard ---

    /// True if the key meant something to us; otherwise egui gets it.
    fn on_launcher_key(&mut self, event: &KeyEvent) -> bool {
        let Some((host, state)) = &mut self.launcher else { return false };
        let typing = host.ctx().wants_keyboard_input();
        let pressed = event.state == ElementState::Pressed;
        let Some(action) = key_action(&event.logical_key, typing, self.alt_down) else { return false };
        if !pressed || (event.repeat && !matches!(action, Action::Up | Action::Down | Action::Left | Action::Right)) {
            return true;
        }
        let nothing_open = !state.can_go_back(&self.model) && !state.has_modal();
        let action = if action == Action::Back && nothing_open { Action::Power } else { action };
        self.launcher_action(action);
        true
    }

    // --- Screen saver ---

    fn start_saver(&mut self) {
        if self.saver.is_none() && self.game.is_none() && self.launching.is_none() {
            self.requests.push(Request::Saver);
        }
    }

    fn start_saver_when_idle(&mut self) {
        let settings = &self.model.settings;
        let limit = Duration::from_secs(settings.screen_saver_inactivity_minutes as u64 * 60);
        let busy = !settings.screen_saver_enabled
            || self.model.dialog_open
            || self.launcher.as_ref().is_some_and(|(_, state)| state.has_modal())
            || !self.launcher_is_showing();
        if !busy && system::idle_time() >= limit && self.last_pad_use.elapsed() >= limit {
            self.start_saver();
        }
    }

    fn dismiss_saver(&mut self) {
        if let Some(saver) = &mut self.saver {
            saver.main.1.leave();
            saver.main.0.repaint();
            saver.blanks.clear();
        }
    }

    // --- Windows ---

    fn create(&mut self, event_loop: &ActiveEventLoop, request: Request) -> Result<(), Box<dyn std::error::Error>> {
        let base = Window::default_attributes().with_title("Cartridge OS");
        let own_monitor = || {
            let launcher = self.launcher.as_ref().and_then(|(host, _)| host.window.current_monitor());
            launcher
                .or_else(|| event_loop.primary_monitor())
                .or_else(|| event_loop.available_monitors().next())
                .map(|m| (m.position(), m.size()))
                .ok_or("no monitor")
        };
        match request {
            Request::Splash => {
                let (corner, size) = own_monitor()?;
                let scale = event_loop.primary_monitor().map_or(1.0, |m| m.scale_factor());
                let wanted: PhysicalSize<u32> = LogicalSize::new(splash::SIZE.0, splash::SIZE.1).to_physical(scale);
                let at = centred((corner, size), wanted);
                let attributes = base.with_decorations(false).with_resizable(false).with_position(at).with_inner_size(wanted).with_skip_taskbar(true);
                self.splash = Some((Host::new(event_loop, attributes)?, Splash::default()));
                self.model.sound.play(Clip::Whoosh);
            }
            Request::Launcher => {
                let monitor = own_monitor()?;
                let attributes = if self.model.settings.fullscreen_enabled {
                    covering(base, monitor)
                } else {
                    let scale = event_loop.primary_monitor().map_or(1.0, |m| m.scale_factor());
                    let size = LogicalSize::new(1280.0, 720.0).to_physical(scale);
                    base.with_inner_size(size).with_position(centred(monitor, size))
                };
                let host = Host::new(event_loop, attributes)?;
                self.model.dialog_parent = Some(host.hwnd().0 as isize);
                self.launcher = Some((host, State::new()));
            }
            Request::Launching(title, backdrop) => {
                let attributes =
                    covering(base, own_monitor()?).with_skip_taskbar(true).with_window_level(WindowLevel::AlwaysOnTop);
                let view = Launching::new(title, backdrop, &self.model.decoding, self.ui.clone());
                self.launching = Some((Host::new(event_loop, attributes)?, view));
            }
            Request::Overlay(monitor) => {
                let attributes = base
                    .with_decorations(false)
                    .with_resizable(false)
                    .with_skip_taskbar(true)
                    .with_window_level(WindowLevel::AlwaysOnTop)
                    // On the right monitor from the start, so it has that monitor's scale.
                    .with_position(PhysicalPosition::new(monitor.left, monitor.top))
                    .with_inner_size(LogicalSize::new(overlay::WIDTH, 280.0));
                let host = Host::new(event_loop, attributes)?;
                windowing::round_corners(host.hwnd());
                self.overlay = Some((host, Overlay::new(), monitor));
            }
            Request::Saver => {
                let monitor = own_monitor()?;
                let cover = |monitor| {
                    covering(Window::default_attributes().with_title("Cartridge OS"), monitor)
                        .with_skip_taskbar(true)
                        .with_window_level(WindowLevel::AlwaysOnTop)
                };
                let saver = Saver::new(&self.model.library);
                let main = (Host::new(event_loop, cover(monitor))?, saver);
                let mut blanks = Vec::new();
                for other in event_loop.available_monitors().filter(|m| m.position() != monitor.0) {
                    blanks.push(Host::new(event_loop, cover((other.position(), other.size())))?);
                }
                self.saver = Some(SaverWindows { main, blanks, mouse: None });
            }
        }
        Ok(())
    }

    fn redraw(&mut self, window: WindowId) {
        let is = |host: &Host| host.window.id() == window;
        if self.launcher.as_ref().is_some_and(|(host, _)| is(host)) {
            let Some((mut host, mut state)) = self.launcher.take() else { return };
            let mut commands = Vec::new();
            let first = host.draw(|ctx| commands.extend(state.show(ctx, &mut self.model)));
            if first {
                host.focus();
                self.splash = None;
            }
            self.launcher = Some((host, state));
            self.run_commands(commands);
        } else if let Some((host, view)) = self.splash.as_mut().filter(|(host, _)| is(host)) {
            let mut event = splash::Event::None;
            host.draw(|ctx| event = view.show(ctx));
            if event == splash::Event::Landed {
                self.model.sound.play(Clip::Insert);
            }
            if event == splash::Event::Done && self.launcher.is_none() && self.requests.is_empty() {
                self.requests.push(Request::Launcher);
            }
        } else if let Some((host, view)) = self.launching.as_mut().filter(|(host, _)| is(host)) {
            let mut done = false;
            let first = host.draw(|ctx| done = view.show(ctx));
            if first {
                self.hide_launcher();
            }
            if done {
                self.launching = None;
            }
        } else if let Some((host, view, monitor)) = self.overlay.as_mut().filter(|(host, ..)| is(host)) {
            let mut command = None;
            let first = host.draw(|ctx| command = view.show(ctx, &self.model));
            fit_overlay(host, view.height, monitor);
            if first {
                host.focus();
            }
            self.run_commands(command.into_iter().collect());
        } else if let Some(saver) = &mut self.saver {
            if is(&saver.main.0) {
                let (host, view) = &mut saver.main;
                let mut done = false;
                let first = host.draw(|ctx| done = view.show(ctx, &mut self.model));
                if first {
                    host.focus();
                }
                if done {
                    self.saver = None;
                    if let Some((host, _)) = &self.launcher {
                        host.focus();
                    }
                }
            } else if let Some(blank) = saver.blanks.iter_mut().find(|host| is(host)) {
                blank.draw(|ctx| ctx.set_cursor_icon(egui::CursorIcon::None));
            }
        }
    }

    fn hosts(&self) -> impl Iterator<Item = &Host> {
        let saver = self.saver.iter().flat_map(|s| std::iter::once(&s.main.0).chain(&s.blanks));
        self.launcher
            .iter()
            .map(|(host, _)| host)
            .chain(self.splash.iter().map(|(host, _)| host))
            .chain(self.launching.iter().map(|(host, _)| host))
            .chain(self.overlay.iter().map(|(host, ..)| host))
            .chain(saver)
    }

    fn host_mut(&mut self, window: WindowId) -> Option<&mut Host> {
        let saver = self.saver.iter_mut().flat_map(|s| std::iter::once(&mut s.main.0).chain(&mut s.blanks));
        self.launcher
            .iter_mut()
            .map(|(host, _)| host)
            .chain(self.splash.iter_mut().map(|(host, _)| host))
            .chain(self.launching.iter_mut().map(|(host, _)| host))
            .chain(self.overlay.iter_mut().map(|(host, ..)| host))
            .chain(saver)
            .find(|host| host.window.id() == window)
    }

    fn every_second(&mut self, now: Instant) {
        self.start_saver_when_idle();
        self.model.expire_toasts(now);
        if self.launcher.is_some() {
            self.model.tick(now);
        }
        if let Some((host, _)) = &self.launcher {
            host.repaint(); // the clock
        }
    }

    fn on_saver_event(&mut self, event: &WindowEvent) {
        let Some(saver) = &mut self.saver else { return };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let first = *saver.mouse.get_or_insert(*position);
                if (first.x - position.x).abs().max((first.y - position.y).abs()) > MOUSE_JITTER {
                    self.dismiss_saver();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.dismiss_saver(),
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CloseRequested => {
                self.dismiss_saver();
            }
            _ => {}
        }
    }
}

/// Where a window of that size goes to sit in the middle of a monitor.
fn centred(monitor: (PhysicalPosition<i32>, PhysicalSize<u32>), size: PhysicalSize<u32>) -> PhysicalPosition<i32> {
    let middle = |start: i32, all: u32, part: u32| start + (all as i32 - part as i32) / 2;
    PhysicalPosition::new(middle(monitor.0.x, monitor.1.width, size.width), middle(monitor.0.y, monitor.1.height, size.height))
}

/// The overlay is as tall as its contents and sits in its monitor's bottom-right corner.
fn fit_overlay(host: &Host, height: f32, monitor: &RECT) {
    const MARGIN: i32 = 24;
    let size: PhysicalSize<u32> =
        LogicalSize::new(overlay::WIDTH, height.ceil()).to_physical(host.window.scale_factor());
    if height > 0.0 && host.window.inner_size() != size {
        let _ = host.window.request_inner_size(size);
    }
    let corner = PhysicalPosition::new(
        monitor.right - MARGIN - size.width as i32,
        monitor.bottom - MARGIN - size.height as i32,
    );
    if host.window.outer_position().ok() != Some(corner) {
        host.window.set_outer_position(corner);
    }
}

/// While typing, only the keys that can't be text or cursor movement keep their meaning.
fn key_action(key: &Key, typing: bool, alt: bool) -> Option<Action> {
    let action = match key {
        Key::Named(NamedKey::ArrowUp) => Action::Up,
        Key::Named(NamedKey::ArrowDown) => Action::Down,
        Key::Named(NamedKey::Escape) => Action::Back,
        _ if typing => return None,
        Key::Named(NamedKey::ArrowLeft) => Action::Left,
        Key::Named(NamedKey::ArrowRight) => Action::Right,
        Key::Named(NamedKey::Enter | NamedKey::Space) => Action::Confirm,
        Key::Named(NamedKey::Insert) => Action::Secondary,
        Key::Named(NamedKey::ContextMenu) => Action::Menu,
        Key::Named(NamedKey::Home) => Action::First,
        Key::Named(NamedKey::End) => Action::Last,
        Key::Named(NamedKey::Tab) if !alt => Action::ToggleSettings,
        Key::Named(NamedKey::F4) if !alt => Action::Power,
        Key::Character(c) if c.eq_ignore_ascii_case("a") => Action::Left,
        Key::Character(c) if c.eq_ignore_ascii_case("d") => Action::Right,
        Key::Character(c) if c.eq_ignore_ascii_case("q") => Action::PreviousTab,
        Key::Character(c) if c.eq_ignore_ascii_case("e") => Action::NextTab,
        Key::Character(c) if c.eq_ignore_ascii_case("m") => Action::Music,
        Key::Character(c) if c.eq_ignore_ascii_case("v") => Action::Voice,
        Key::Character(c) if c.eq_ignore_ascii_case("n") => Action::NextTrack,
        Key::Character(c) if c.eq_ignore_ascii_case("p") => Action::PreviousTrack,
        _ => return None,
    };
    Some(action)
}

impl ApplicationHandler<Job> for App {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn user_event(&mut self, _: &ActiveEventLoop, job: Job) {
        job(self);
        if let Some((host, _)) = &self.launcher {
            host.repaint();
        }
        if let Some((host, ..)) = &self.overlay {
            host.repaint();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        if event == WindowEvent::RedrawRequested {
            return self.redraw(window);
        }
        // Keys that are still held when a window gets the focus were meant for the window before it.
        if matches!(&event, WindowEvent::KeyboardInput { is_synthetic: true, event, .. } if event.state == ElementState::Pressed) {
            return;
        }
        if let WindowEvent::ModifiersChanged(modifiers) = &event {
            self.alt_down = modifiers.state().alt_key();
        }
        let is_launcher = self.launcher.as_ref().is_some_and(|(host, _)| host.window.id() == window);
        let is_overlay = self.overlay.as_ref().is_some_and(|(host, ..)| host.window.id() == window);
        let is_saver = self.saver.as_ref().is_some_and(|s| {
            s.main.0.window.id() == window || s.blanks.iter().any(|b| b.window.id() == window)
        });
        if is_saver {
            self.on_saver_event(&event);
        }
        match &event {
            WindowEvent::CloseRequested if is_launcher => return self.close_launcher(),
            WindowEvent::CloseRequested if is_overlay => return self.overlay = None,
            WindowEvent::KeyboardInput { event, .. } if is_launcher => {
                if self.on_launcher_key(event) {
                    return;
                }
            }
            WindowEvent::KeyboardInput { event, .. } if is_overlay => {
                if event.state == ElementState::Pressed {
                    if let Some(action) = key_action(&event.logical_key, false, self.alt_down) {
                        self.overlay_action(action);
                    }
                }
                return;
            }
            // Win+Shift+Arrow moved it to another monitor, which may be a different size.
            WindowEvent::Moved(_) if is_launcher && self.model.settings.fullscreen_enabled => {
                if let Some((host, _)) = self.launcher.as_ref().filter(|(host, _)| host.is_visible()) {
                    host.cover_monitor();
                }
            }
            _ => {}
        }
        if let Some(host) = self.host_mut(window) {
            host.on_event(&event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        while let Some(due) = self.timers.iter().position(|(at, _)| *at <= now) {
            let (_, job) = self.timers.swap_remove(due);
            job(self);
        }
        if now >= self.next_second {
            self.next_second = now + SECOND;
            self.every_second(now);
        }
        for request in std::mem::take(&mut self.requests) {
            let is_launcher = matches!(request, Request::Launcher);
            let covers_launch = matches!(request, Request::Launching(..));
            if let Err(error) = self.create(event_loop, request) {
                paths::append_log("crash.log", &format!("Couldn't open a window: {error}"));
                if is_launcher {
                    self.exiting = true; // without its main window the app is useless
                } else if covers_launch {
                    self.hide_launcher();
                }
            }
        }
        if self.exiting {
            // Everything that belongs to a window or thread goes before the event loop does.
            self.overlay = None;
            self.launching = None;
            self.saver = None;
            self.splash = None;
            self.launcher = None;
            self.discord = None;
            self.tray = None;
            return event_loop.exit();
        }
        let waiting: Vec<WindowId> = self.hosts().filter(|h| h.needs_first_frame()).map(|h| h.window.id()).collect();
        for window in waiting {
            self.redraw(window);
        }
        if self.exiting || !self.requests.is_empty() {
            return event_loop.set_control_flow(ControlFlow::Poll);
        }
        let next = self.hosts().filter_map(|host| host.poll(now)).chain(self.timers.iter().map(|(at, _)| *at));
        let next = next.fold(self.next_second, Instant::min);
        event_loop.set_control_flow(ControlFlow::WaitUntil(next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_keeps_letters_and_cursor_keys() {
        let key = |k| Key::Named(k);
        let a = Key::Character("A".into());
        assert_eq!(key_action(&a, false, false), Some(Action::Left));
        assert_eq!(key_action(&a, true, false), None);
        assert_eq!(key_action(&key(NamedKey::Space), true, false), None);
        assert_eq!(key_action(&key(NamedKey::Escape), true, false), Some(Action::Back));
        assert_eq!(key_action(&key(NamedKey::F4), false, true), None, "Alt+F4 closes the window");
    }
}
