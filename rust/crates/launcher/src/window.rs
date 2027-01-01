//! One OS window with its OpenGL surface and egui context.

use crate::platform::windowing;
use crate::services::theme;
use crate::ui::fonts;
use egui_glow::EguiGlow;
use glutin::context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext, PossiblyCurrentGlContext};
use glutin::config::ConfigTemplateBuilder;
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::error::Error;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::Win32::Foundation::HWND;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Icon, Window, WindowAttributes};

pub struct Host {
    // Dropped in this order: egui first, while its GL context still exists.
    egui: EguiGlow,
    surface: Surface<WindowSurface>,
    context: PossiblyCurrentContext,
    pub window: Window,
    /// When egui wants the next frame.
    next_frame: Arc<Mutex<Option<Instant>>>,
    shown: bool,
    visible: bool,
}

impl Host {
    /// The window stays hidden until its first frame is drawn.
    pub fn new(event_loop: &ActiveEventLoop, attributes: WindowAttributes) -> Result<Self, Box<dyn Error>> {
        let attributes = attributes.with_visible(false).with_window_icon(app_icon());
        let template = ConfigTemplateBuilder::new().prefer_hardware_accelerated(None).with_depth_size(0).with_stencil_size(0);
        let (window, config) = glutin_winit::DisplayBuilder::new()
            .with_window_attributes(Some(attributes))
            .build(event_loop, template, |mut configs| configs.next().expect("a display always offers a pixel format"))?;
        let window = window.ok_or("no window was created")?;
        let handle = window.window_handle()?.as_raw();
        let display = config.display();
        let modern = ContextAttributesBuilder::new().build(Some(handle));
        let fallback = ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(None)).build(Some(handle));
        // SAFETY: the window outlives the context and surface, see the field order above.
        let (context, surface) = unsafe {
            let context = display.create_context(&config, &modern).or_else(|_| display.create_context(&config, &fallback))?;
            let (width, height) = non_zero(window.inner_size());
            let surface = display.create_window_surface(&config, &SurfaceAttributesBuilder::<WindowSurface>::new().build(handle, width, height))?;
            (context.make_current(&surface)?, surface)
        };
        let _ = surface.set_swap_interval(&context, SwapInterval::Wait(NonZeroU32::MIN));
        let gl = unsafe { egui_glow::glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name)) };

        let egui = EguiGlow::new(event_loop, Arc::new(gl), None, None, true);
        let next_frame = Arc::new(Mutex::new(Some(Instant::now())));
        set_up(&egui.egui_ctx, next_frame.clone());
        Ok(Self { egui, surface, context, window, next_frame, shown: false, visible: true })
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.egui.egui_ctx
    }

    pub fn hwnd(&self) -> HWND {
        match self.window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => HWND(handle.hwnd.get() as *mut _),
            _ => HWND::default(),
        }
    }

    /// Passes an event on to egui.
    pub fn on_event(&mut self, event: &WindowEvent) {
        if let WindowEvent::Resized(size) = event {
            self.resize(*size);
        }
        if self.egui.on_window_event(&self.window, event).repaint {
            self.repaint();
        }
    }

    fn resize(&self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 && self.context.make_current(&self.surface).is_ok() {
            let (width, height) = non_zero(size);
            self.surface.resize(&self.context, width, height);
        }
    }

    pub fn repaint(&self) {
        *self.next_frame.lock().unwrap() = Some(Instant::now());
    }

    /// Asks for a redraw if one is due. Otherwise returns when it will be.
    pub fn poll(&self, now: Instant) -> Option<Instant> {
        if !self.shown || !self.is_visible() {
            return None;
        }
        let at = (*self.next_frame.lock().unwrap())?;
        if at <= now {
            self.window.request_redraw();
            return None;
        }
        Some(at)
    }

    /// Windows sends no paint messages to a hidden window, so the first frame has to be drawn unasked.
    pub fn needs_first_frame(&self) -> bool {
        self.visible && !self.shown
    }

    /// Runs one frame. True the first time, once there is something to look at.
    pub fn draw(&mut self, ui: impl FnMut(&egui::Context)) -> bool {
        *self.next_frame.lock().unwrap() = None;
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 || !self.visible || self.context.make_current(&self.surface).is_err() {
            return false;
        }
        self.egui.run(&self.window, ui);
        self.egui.painter.clear(size.into(), [0.0, 0.0, 0.0, 1.0]);
        self.egui.paint(&self.window);
        let _ = self.surface.swap_buffers(&self.context);
        if !std::mem::replace(&mut self.shown, true) {
            self.window.set_visible(true);
            return true;
        }
        false
    }

    /// To the front, with the keyboard.
    pub fn focus(&self) {
        self.window.focus_window();
        windowing::take_foreground(self.hwnd());
    }

    pub fn is_visible(&self) -> bool {
        self.visible && self.window.is_minimized() != Some(true)
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        if self.shown {
            self.window.set_visible(visible);
        }
        if visible {
            self.repaint();
        }
    }

    /// Makes the window cover the monitor it is on.
    pub fn cover_monitor(&self) {
        let Some(monitor) = self.window.current_monitor() else { return };
        if self.window.outer_position().ok() != Some(monitor.position()) || self.window.inner_size() != cover_size(monitor.size()) {
            self.window.set_outer_position(monitor.position());
            let _ = self.window.request_inner_size(cover_size(monitor.size()));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.context.make_current(&self.surface);
        self.egui.destroy();
    }
}

fn non_zero(size: PhysicalSize<u32>) -> (NonZeroU32, NonZeroU32) {
    let at_least_one = |n| NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN);
    (at_least_one(size.width), at_least_one(size.height))
}

/// Resource 1 of the exe.
fn app_icon() -> Option<Icon> {
    use winit::platform::windows::IconExtWindows;
    Icon::from_resource(1, None).ok()
}

/// One row more than the monitor has. A window of exactly its size makes graphics drivers bypass the desktop
/// compositor, and on some (seen with NVIDIA) only the first frame then ever reaches the screen.
fn cover_size(monitor: PhysicalSize<u32>) -> PhysicalSize<u32> {
    PhysicalSize::new(monitor.width, monitor.height + 1)
}

/// A borderless window filling one monitor.
pub fn covering(attributes: WindowAttributes, monitor: (PhysicalPosition<i32>, PhysicalSize<u32>)) -> WindowAttributes {
    attributes.with_decorations(false).with_resizable(false).with_position(monitor.0).with_inner_size(cover_size(monitor.1))
}

fn set_up(ctx: &egui::Context, next_frame: Arc<Mutex<Option<Instant>>>) {
    ctx.set_request_repaint_callback(move |info| {
        let at = Instant::now().checked_add(info.delay);
        let mut next = next_frame.lock().unwrap();
        *next = match (*next, at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    });
    ctx.set_fonts(fonts::definitions());
    ctx.options_mut(|options| {
        options.zoom_with_keyboard = false;
        options.max_passes = std::num::NonZeroUsize::MIN;
        options.theme_preference = egui::ThemePreference::Dark;
    });
    ctx.all_styles_mut(|style| {
        style.visuals.window_fill = theme::RAISED;
        style.visuals.window_stroke = egui::Stroke::new(1.0_f32, theme::BORDER);
        style.visuals.override_text_color = Some(theme::TEXT);
        style.visuals.selection.bg_fill = egui::Color32::from_rgb(0x2C, 0x5C, 0x7A);
        style.visuals.widgets.noninteractive.fg_stroke.color = theme::TEXT;
        style.interaction.selectable_labels = false;
        style.spacing.scroll = egui::style::ScrollStyle::thin();
    });
}
