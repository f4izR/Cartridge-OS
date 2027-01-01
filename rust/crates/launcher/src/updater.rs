//! The "Updating" screen. Runs from a copy of the launcher: waits for the launcher to close, has the service
//! install the update, then starts the new version.

use crate::platform::process::{Process, Snapshot};
use crate::services::{theme, updates};
use crate::ui::{fonts, splash::{self, Splash}};
use crate::window::{covering, Host};
use cartridge_core::AppSettings;
use egui::{vec2, Align2};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const STEP: Duration = Duration::from_millis(250);
/// The new version's own splash is up by then.
const OVERLAP: Duration = Duration::from_millis(1500);

struct Screen {
    fullscreen: bool,
    window: Option<(Host, Splash)>,
}

pub fn run(mut args: impl Iterator<Item = String>) -> ExitCode {
    let (Some(launcher), Some(pid)) = (args.next().map(PathBuf::from), args.next().and_then(|p| p.parse().ok())) else {
        return ExitCode::FAILURE;
    };
    let Ok(event_loop) = EventLoop::<()>::with_user_event().build() else {
        return finish(launcher, pid);
    };
    let proxy = event_loop.create_proxy();
    let work = std::thread::spawn(move || {
        let code = finish(launcher, pid);
        std::thread::sleep(OVERLAP);
        let _ = proxy.send_event(());
        code
    });
    let _ = event_loop.run_app(&mut Screen { fullscreen: AppSettings::load().fullscreen_enabled, window: None });
    work.join().unwrap_or(ExitCode::FAILURE)
}

fn wait_until(limit: Duration, done: impl Fn() -> bool) {
    let deadline = Instant::now() + limit;
    while !done() && Instant::now() < deadline {
        std::thread::sleep(STEP);
    }
}

fn finish(launcher: PathBuf, old: u32) -> ExitCode {
    if let Some(old) = Process::open(old) {
        wait_until(Duration::from_secs(15), || old.has_exited());
    }
    if let Some(installer) = updates::install() {
        let running = || Snapshot::take().stem(installer).is_some_and(|name| name.starts_with("CartridgeOS-Setup"));
        wait_until(Duration::from_secs(5 * 60), || !running());
    }
    // Whatever happened, the user gets their launcher back.
    if Command::new(&launcher).arg(updates::AFTER_UPDATE).spawn().is_ok() {
        return ExitCode::SUCCESS;
    }
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Cartridge OS")
        .set_description("The update couldn't be finished. Please install Cartridge OS again from\ngithub.com/f4izR/Cartridge-OS/releases. Your library is safe.")
        .show();
    ExitCode::FAILURE
}

impl ApplicationHandler<()> for Screen {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let Some(monitor) = event_loop.primary_monitor().or_else(|| event_loop.available_monitors().next()) else { return };
        let base = Window::default_attributes().with_title("Updating Cartridge OS");
        let attributes = if self.fullscreen {
            covering(base, (monitor.position(), monitor.size()))
        } else {
            let size: PhysicalSize<u32> = LogicalSize::new(splash::SIZE.0, splash::SIZE.1).to_physical(monitor.scale_factor());
            let (at, all) = (monitor.position(), monitor.size());
            let middle = |from: i32, whole: u32, part: u32| from + (whole as i32 - part as i32) / 2;
            let at = PhysicalPosition::new(middle(at.x, all.width, size.width), middle(at.y, all.height, size.height));
            base.with_decorations(false).with_resizable(false).with_position(at).with_inner_size(size)
        };
        self.window = Host::new(event_loop, attributes).ok().map(|host| (host, Splash::default()));
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _: ()) {
        self.window = None; // before the event loop goes
        event_loop.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((host, _)) = &mut self.window else { return };
        match event {
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::CloseRequested => {} // there is no going back halfway
            event => host.on_event(&event),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.as_ref().is_some_and(|(host, _)| host.needs_first_frame()) {
            self.draw();
        }
        let next = self.window.as_ref().and_then(|(host, _)| host.poll(Instant::now()));
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl Screen {
    fn draw(&mut self) {
        let Some((host, splash)) = &mut self.window else { return };
        let first = host.draw(|ctx| {
            splash.show(ctx);
            let painter = ctx.layer_painter(egui::LayerId::background());
            let dots = ".".repeat(1 + ctx.input(|i| i.time / 0.5) as usize % 3);
            let at = ctx.content_rect().center() + vec2(-58.0, 138.0); // clear of the console
            painter.text(at, Align2::LEFT_CENTER, format!("Updating{dots}"), fonts::semibold(18.0), theme::TEXT);
            painter.text(at + vec2(58.0, 25.0), Align2::CENTER_CENTER, "Your library and settings stay as they are.", fonts::regular(14.0), theme::TEXT_SECONDARY);
        });
        if first {
            host.window.set_cursor_visible(false);
            host.window.focus_window();
        }
    }
}
