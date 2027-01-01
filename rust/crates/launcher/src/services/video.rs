//! Plays a trailer. Windows does the streaming, decoding and sound; each finished picture is handed over as
//! an image, so it can be drawn like everything else.

use egui::{Color32, ColorImage};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::core::{Interface, Result, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer};
use windows::Media::Streaming::Adaptive::{AdaptiveMediaSource, AdaptiveMediaSourceCreationStatus};
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// Sharp enough for a trailer, and light enough to copy thirty times a second.
pub const SIZE: [usize; 2] = [1280, 720];
/// Bits per second. Lets Steam's 720p version through and not the 1080p one.
const MAX_BITRATE: u32 = 3_500_000;
const FIRST_BITRATE: u32 = 1_500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Loading,
    Playing,
    Paused,
    Ended,
    Failed,
}

#[derive(Default)]
struct Shared {
    frame: Option<ColorImage>,
    state: State,
}

pub struct Video {
    shared: Arc<Mutex<Shared>>,
    player: Arc<Mutex<Option<MediaPlayer>>>,
}

impl Video {
    /// Starts at once. `changed` is called from other threads whenever there is something new to draw.
    pub fn open(address: &str, changed: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let player = Arc::new(Mutex::new(None));
        let (address, changed) = (address.to_owned(), Arc::new(changed));
        let thread = std::thread::Builder::new().name("trailer".into());
        let _ = thread.spawn({
            let (shared, player) = (Arc::downgrade(&shared), Arc::downgrade(&player));
            move || {
                unsafe {
                    let _ = RoInitialize(RO_INIT_MULTITHREADED);
                }
                let set = {
                    let (shared, changed) = (shared.clone(), changed.clone());
                    move |state| {
                        if let Some(shared) = shared.upgrade() {
                            let mut shared = shared.lock().unwrap_or_else(PoisonError::into_inner);
                            if shared.state != State::Ended && shared.state != State::Failed {
                                shared.state = state;
                            }
                        }
                        changed();
                    }
                };
                match start(&address, shared, changed, set.clone()) {
                    // Closed again before it got going.
                    Ok(started) => match player.upgrade() {
                        Some(player) => *player.lock().unwrap_or_else(PoisonError::into_inner) = Some(started),
                        None => drop(started.Close()),
                    },
                    Err(_) => set(State::Failed),
                }
            }
        });
        Self { shared, player }
    }

    pub fn state(&self) -> State {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner).state
    }

    /// The latest picture, once.
    pub fn take_frame(&self) -> Option<ColorImage> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner).frame.take()
    }

    fn with<T>(&self, act: impl FnOnce(&MediaPlayer) -> Result<T>) -> Option<T> {
        act(self.player.lock().unwrap_or_else(PoisonError::into_inner).as_ref()?).ok()
    }

    pub fn toggle(&self) {
        let playing = self.state() == State::Playing;
        self.with(|p| if playing { p.Pause() } else { p.Play() });
    }

    /// Where it is and how long it takes.
    pub fn time(&self) -> Option<(Duration, Duration)> {
        let length = |span: TimeSpan| Duration::from_nanos(span.Duration.max(0) as u64 * 100);
        self.with(|p| {
            let session = p.PlaybackSession()?;
            Ok((length(session.Position()?), length(session.NaturalDuration()?)))
        })
        .filter(|(_, all)| !all.is_zero())
    }

    pub fn seek(&self, to: Duration) {
        self.with(|p| p.PlaybackSession()?.SetPosition(TimeSpan { Duration: (to.as_nanos() / 100) as i64 }));
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        if let Some(player) = self.player.lock().unwrap_or_else(PoisonError::into_inner).take() {
            // Closing waits for the picture being worked on, so not on the UI thread.
            std::thread::spawn(move || player.Close());
        }
    }
}

type Weak = std::sync::Weak<Mutex<Shared>>;

fn start(address: &str, shared: Weak, changed: Arc<dyn Fn() + Send + Sync>, set: impl Fn(State) + Clone + Send + 'static) -> Result<MediaPlayer> {
    let stream = AdaptiveMediaSource::CreateFromUriAsync(&Uri::CreateUri(&HSTRING::from(address))?)?.join()?;
    if stream.Status()? != AdaptiveMediaSourceCreationStatus::Success {
        return Err(E_FAIL.into());
    }
    let stream = stream.MediaSource()?;
    let rates: Vec<u32> = stream.AvailableBitrates()?.into_iter().collect();
    if let Some(&best) = rates.iter().filter(|&&r| r <= MAX_BITRATE).max() {
        // Medium at first, so it starts soon. Windows goes up from there as fast as the connection allows.
        stream.SetInitialBitrate(rates.iter().copied().filter(|&r| r <= FIRST_BITRATE).max().unwrap_or(best))?;
        stream.SetDesiredMaxBitrate(Some(&windows::Foundation::PropertyValue::CreateUInt32(best)?.cast::<windows::Foundation::IReference<u32>>()?))?;
    }
    let player = MediaPlayer::new()?;
    // Or else it shows up as the PC's current music.
    player.CommandManager()?.SetIsEnabled(false)?;
    player.SetIsVideoFrameServerEnabled(true)?;
    let copier = Mutex::new(Copier::new()?);
    player.VideoFrameAvailable(&TypedEventHandler::new(move |player: windows::core::Ref<MediaPlayer>, _| {
        let Some(shared) = shared.upgrade() else { return Ok(()) };
        let player = player.ok()?;
        let frame = copier.lock().unwrap_or_else(PoisonError::into_inner).copy(player)?;
        shared.lock().unwrap_or_else(PoisonError::into_inner).frame = Some(frame);
        changed();
        Ok(())
    }))?;
    player.MediaEnded(&TypedEventHandler::new({
        let set = set.clone();
        move |_, _| {
            set(State::Ended);
            Ok(())
        }
    }))?;
    player.MediaFailed(&TypedEventHandler::new({
        let set = set.clone();
        move |_, _| {
            set(State::Failed);
            Ok(())
        }
    }))?;
    player.PlaybackSession()?.PlaybackStateChanged(&TypedEventHandler::new(move |session: windows::core::Ref<windows::Media::Playback::MediaPlaybackSession>, _| {
        match session.ok()?.PlaybackState()? {
            MediaPlaybackState::Playing => set(State::Playing),
            MediaPlaybackState::Paused => set(State::Paused),
            _ => set(State::Loading),
        }
        Ok(())
    }))?;
    player.SetSource(&MediaSource::CreateFromAdaptiveMediaSource(&stream)?)?;
    #[cfg(debug_assertions)] // for trying things out in silence
    player.SetIsMuted(std::env::var_os("CARTRIDGEOS_TEST_MUTE").is_some())?;
    player.Play()?;
    Ok(player)
}

/// Gets pictures from the graphics card.
struct Copier {
    context: ID3D11DeviceContext,
    target: ID3D11Texture2D,
    surface: IDirect3DSurface,
    readable: ID3D11Texture2D,
}

// SAFETY: the device is free-threaded, and its context is only used by one thread at a time, behind a lock.
unsafe impl Send for Copier {}

impl Copier {
    fn new() -> Result<Self> {
        let mut device: Option<ID3D11Device> = None;
        let mut context = None;
        unsafe {
            let mut create = |kind| {
                D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))
            };
            create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))?;
            let (device, context) = (device.ok_or(E_FAIL)?, context.ok_or(E_FAIL)?);
            let mut description = D3D11_TEXTURE2D_DESC {
                Width: SIZE[0] as u32,
                Height: SIZE[1] as u32,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let (mut target, mut readable) = (None, None);
            device.CreateTexture2D(&description, None, Some(&mut target))?;
            (description.Usage, description.BindFlags, description.CPUAccessFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32);
            device.CreateTexture2D(&description, None, Some(&mut readable))?;
            let target: ID3D11Texture2D = target.ok_or(E_FAIL)?;
            let surface = CreateDirect3D11SurfaceFromDXGISurface(&target.cast::<IDXGISurface>()?)?.cast()?;
            Ok(Self { context, target, surface, readable: readable.ok_or(E_FAIL)? })
        }
    }

    fn copy(&mut self, player: &MediaPlayer) -> Result<ColorImage> {
        let [width, height] = SIZE;
        player.CopyFrameToVideoSurface(&self.surface)?;
        unsafe {
            self.context.CopyResource(&self.readable, &self.target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&self.readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut pixels = Vec::with_capacity(width * height);
            for y in 0..height {
                let row = std::slice::from_raw_parts((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), width * 4);
                pixels.extend(row.chunks_exact(4).map(|p| Color32::from_rgb(p[2], p[1], p[0])));
            }
            self.context.Unmap(&self.readable, 0);
            Ok(ColorImage::new(SIZE, pixels))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_that_leads_nowhere_fails() {
        let video = Video::open("https://127.0.0.1:9/none.m3u8", || {});
        let started = std::time::Instant::now();
        while video.state() != State::Failed && started.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(video.state(), State::Failed);
        assert!(video.take_frame().is_none() && video.time().is_none());
    }
}
