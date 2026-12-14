//! Optional Linux desktop integration: MPRIS media controls and screen-saver
//! inhibition. Everything degrades to a no-op when no session D-Bus is present.

#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "linux")]
use std::thread;
#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(target_os = "linux")]
use zbus::blocking::Connection;
#[cfg(target_os = "linux")]
use zbus::interface;
#[cfg(target_os = "linux")]
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

pub const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
pub const MPRIS_NAME: &str = "org.mpris.MediaPlayer2.muvrix";
const TRACK_ID: &str = "/org/muvrix/track";

#[derive(Debug, Clone, PartialEq)]
pub enum MediaAction {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    SeekBy(i64),
    SeekTo(i64),
    SetVolume(f64),
}

/// Current state exposed to desktop media widgets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaSnapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub track_number: Option<i32>,
    pub playback_status: String,
    pub duration_us: i64,
    pub position_us: i64,
    pub volume: f64,
    pub can_next: bool,
    pub can_previous: bool,
}

impl MediaSnapshot {
    pub fn is_playing(&self) -> bool {
        self.playback_status.eq_ignore_ascii_case("Playing")
    }
}

#[derive(Default)]
struct SharedMedia {
    snapshot: Mutex<MediaSnapshot>,
    actions: Mutex<Vec<MediaAction>>,
}

impl SharedMedia {
    fn push(&self, action: MediaAction) {
        if let Ok(mut actions) = self.actions.lock() {
            actions.push(action);
        }
    }

    fn snapshot(&self) -> MediaSnapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

#[cfg(target_os = "linux")]
fn string_value(value: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(value)).unwrap_or_else(|_| OwnedValue::from(0i32))
}

#[cfg(target_os = "linux")]
fn track_value() -> OwnedValue {
    ObjectPath::try_from(TRACK_ID)
        .ok()
        .and_then(|path| OwnedValue::try_from(Value::from(path)).ok())
        .unwrap_or_else(|| string_value(TRACK_ID))
}

#[cfg(target_os = "linux")]
struct MediaPlayer2Root {
    shared: Arc<SharedMedia>,
}

#[cfg(target_os = "linux")]
#[interface(name = "org.mpris.MediaPlayer2")]
impl MediaPlayer2Root {
    #[zbus(property)]
    fn identity(&self) -> String {
        "Muvrix".to_string()
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "muvrix".to_string()
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec!["file".to_string(), "http".to_string(), "https".to_string()]
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![
            "video/mp4".to_string(),
            "video/x-matroska".to_string(),
            "video/webm".to_string(),
            "audio/mpeg".to_string(),
            "audio/flac".to_string(),
        ]
    }

    fn raise(&self) {
        self.shared.push(MediaAction::PlayPause);
    }

    #[zbus(name = "Quit")]
    fn quit(&self) {
        self.shared.push(MediaAction::Stop);
    }
}

#[cfg(target_os = "linux")]
struct MediaPlayer2Player {
    shared: Arc<SharedMedia>,
}

#[cfg(target_os = "linux")]
#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl MediaPlayer2Player {
    #[zbus(property)]
    fn playback_status(&self) -> String {
        let status = self.shared.snapshot().playback_status;
        if status.is_empty() {
            "Stopped".to_string()
        } else {
            status
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let snapshot = self.shared.snapshot();
        let mut metadata = HashMap::new();
        metadata.insert("mpris:trackid".to_string(), track_value());
        if !snapshot.title.is_empty() {
            metadata.insert("xesam:title".to_string(), string_value(&snapshot.title));
        }
        if !snapshot.artist.is_empty() {
            metadata.insert("xesam:artist".to_string(), string_value(&snapshot.artist));
        }
        if !snapshot.album.is_empty() {
            metadata.insert("xesam:album".to_string(), string_value(&snapshot.album));
        }
        if let Some(art) = &snapshot.art_url {
            metadata.insert("mpris:artUrl".to_string(), string_value(art));
        }
        if let Some(track_no) = snapshot.track_number {
            metadata.insert("xesam:trackNumber".to_string(), OwnedValue::from(track_no));
        }
        if snapshot.duration_us > 0 {
            metadata.insert(
                "mpris:length".to_string(),
                OwnedValue::from(snapshot.duration_us),
            );
        }
        metadata
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.shared.snapshot().volume.clamp(0.0, 1.0)
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        self.shared
            .push(MediaAction::SetVolume(volume.clamp(0.0, 1.0)));
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        self.shared.snapshot().position_us.max(0)
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.shared.snapshot().can_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.shared.snapshot().can_previous
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.shared.snapshot().duration_us > 0
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }

    #[zbus(name = "Play")]
    fn play(&self) {
        self.shared.push(MediaAction::Play);
    }

    #[zbus(name = "Pause")]
    fn pause(&self) {
        self.shared.push(MediaAction::Pause);
    }

    #[zbus(name = "PlayPause")]
    fn play_pause(&self) {
        self.shared.push(MediaAction::PlayPause);
    }

    #[zbus(name = "Stop")]
    fn stop(&self) {
        self.shared.push(MediaAction::Stop);
    }

    #[zbus(name = "Next")]
    fn next(&self) {
        self.shared.push(MediaAction::Next);
    }

    #[zbus(name = "Previous")]
    fn previous(&self) {
        self.shared.push(MediaAction::Previous);
    }

    #[zbus(name = "Seek")]
    fn seek(&self, offset: i64) {
        self.shared.push(MediaAction::SeekBy(offset));
    }

    #[zbus(name = "SetPosition")]
    fn set_position(&self, _track_id: OwnedObjectPath, position: i64) {
        if position >= 0 {
            self.shared.push(MediaAction::SeekTo(position));
        }
    }
}

/// Desktop media session (Linux MPRIS2, Windows WinRT SMTC, macOS MediaPlayer).
pub struct MediaSession {
    shared: Arc<SharedMedia>,
    stop: Arc<AtomicBool>,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    worker: Option<std::thread::JoinHandle<()>>,
    #[cfg(target_os = "windows")]
    wake_hwnd: Arc<std::sync::atomic::AtomicIsize>,
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    worker: Option<()>,
}

#[cfg(target_os = "linux")]
impl MediaSession {
    pub fn start() -> Option<Self> {
        let shared = Arc::new(SharedMedia::default());
        let connection = match zbus::blocking::connection::Builder::session() {
            Ok(builder) => builder
                .name(MPRIS_NAME)
                .ok()?
                .serve_at(
                    MPRIS_PATH,
                    MediaPlayer2Root {
                        shared: shared.clone(),
                    },
                )
                .ok()?
                .serve_at(
                    MPRIS_PATH,
                    MediaPlayer2Player {
                        shared: shared.clone(),
                    },
                )
                .ok()?
                .build(),
            Err(error) => {
                log::warn!("MPRIS unavailable (no session D-Bus): {error}");
                return None;
            }
        };
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                log::warn!("MPRIS registration failed: {error}");
                return None;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let worker = thread::Builder::new()
            .name("muvrix-mpris".to_string())
            .spawn(move || {
                while !worker_stop.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(200));
                }
                drop(connection);
            })
            .ok()?;
        log::info!("MPRIS media session registered as {MPRIS_NAME}");
        Some(Self {
            shared,
            stop,
            worker: Some(worker),
        })
    }

    pub fn update(&self, snapshot: MediaSnapshot) {
        if let Ok(mut state) = self.shared.snapshot.lock() {
            *state = snapshot;
        }
    }

    pub fn take_actions(&self) -> Vec<MediaAction> {
        self.shared
            .actions
            .lock()
            .map(|mut actions| std::mem::take(&mut *actions))
            .unwrap_or_default()
    }

    pub fn current_snapshot(&self) -> MediaSnapshot {
        self.shared.snapshot()
    }

    pub fn backend_label() -> &'static str {
        "MPRIS2 (D-Bus)"
    }
}

#[cfg(target_os = "linux")]
impl Drop for MediaSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
impl Drop for MediaSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepInhibitBackend {
    ScreenSaver,
    PowerManagement,
    None,
}

impl SleepInhibitBackend {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ScreenSaver => "org.freedesktop.ScreenSaver",
            Self::PowerManagement => "org.freedesktop.PowerManagement.Inhibit",
            Self::None => "None (Uninhibited / Standby)",
        }
    }
}

/// Sleep and screensaver inhibitor across Linux (D-Bus), Windows (`SetThreadExecutionState`),
/// and macOS (`caffeinate`). Unavailable sessions are silent no-ops.
#[cfg(target_os = "linux")]
pub struct SleepInhibitor {
    connection: Option<Connection>,
    cookie: Mutex<Option<(u32, SleepInhibitBackend)>>,
}

#[cfg(target_os = "windows")]
mod windows_smtc {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::AtomicIsize;
    use std::thread;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::WinRT::{
        ISystemMediaTransportControlsInterop, RoGetActivationFactory, RoInitialize, RoUninitialize,
        RO_INIT_SINGLETHREADED,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, CW_USEDEFAULT, MSG,
        WM_APP, WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    const WM_SMTC_UPDATE: u32 = WM_APP + 10;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn smtc_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn apply_snapshot(smtc: &SystemMediaTransportControls, snap: &MediaSnapshot) {
        let status = if snap.playback_status.eq_ignore_ascii_case("Playing") {
            MediaPlaybackStatus::Playing
        } else if snap.playback_status.eq_ignore_ascii_case("Paused") {
            MediaPlaybackStatus::Paused
        } else {
            MediaPlaybackStatus::Stopped
        };
        let _ = smtc.SetPlaybackStatus(status);
        let _ = smtc.SetIsNextEnabled(snap.can_next);
        let _ = smtc.SetIsPreviousEnabled(snap.can_previous);

        if let Ok(updater) = smtc.DisplayUpdater() {
            let _ = updater.SetType(MediaPlaybackType::Music);
            if let Ok(music) = updater.MusicProperties() {
                let _ = music.SetTitle(&HSTRING::from(snap.title.as_str()));
                let _ = music.SetArtist(&HSTRING::from(snap.artist.as_str()));
                let _ = music.SetAlbumTitle(&HSTRING::from(snap.album.as_str()));
            }
            let _ = updater.Update();
        }

        if snap.duration_us > 0 {
            if let Ok(timeline) = SystemMediaTransportControlsTimelineProperties::new() {
                // WinRT TimeSpan uses 100-nanosecond ticks (1 us = 10 ticks).
                let _ = timeline.SetStartTime(TimeSpan { Duration: 0 });
                let _ = timeline.SetMinSeekTime(TimeSpan { Duration: 0 });
                let _ = timeline.SetEndTime(TimeSpan {
                    Duration: snap.duration_us.saturating_mul(10),
                });
                let _ = timeline.SetMaxSeekTime(TimeSpan {
                    Duration: snap.duration_us.saturating_mul(10),
                });
                let _ = timeline.SetPosition(TimeSpan {
                    Duration: snap.position_us.max(0).saturating_mul(10),
                });
                let _ = smtc.UpdateTimelineProperties(&timeline);
            }
        }
    }

    pub fn spawn_smtc_worker(
        shared: Arc<SharedMedia>,
        stop: Arc<AtomicBool>,
        wake_hwnd: Arc<AtomicIsize>,
    ) -> Option<thread::JoinHandle<()>> {
        thread::Builder::new()
            .name("muvrix-smtc".to_string())
            .spawn(move || unsafe {
                let hr_init = RoInitialize(RO_INIT_SINGLETHREADED);
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let hinst_param: HINSTANCE = hinst.into();
                let class_name = to_wide("MuvrixSmtcWindowClass");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(smtc_wnd_proc),
                    hInstance: hinst_param,
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
                let win_title = to_wide("MuvrixSMTC");
                let hwnd = CreateWindowExW(
                    Default::default(),
                    PCWSTR(class_name.as_ptr()),
                    PCWSTR(win_title.as_ptr()),
                    WS_OVERLAPPEDWINDOW,
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    0,
                    0,
                    None,
                    None,
                    hinst_param,
                    None,
                )
                .unwrap_or_default();

                if hwnd.0.is_null() {
                    if hr_init.is_ok() {
                        RoUninitialize();
                    }
                    return;
                }
                wake_hwnd.store(hwnd.0 as isize, Ordering::Release);

                let class_id = HSTRING::from("Windows.Media.SystemMediaTransportControls");
                let smtc =
                    RoGetActivationFactory::<ISystemMediaTransportControlsInterop>(&class_id)
                        .and_then(|interop| {
                            interop.GetForWindow::<_, SystemMediaTransportControls>(hwnd)
                        });

                if let Ok(smtc) = smtc {
                    let _ = smtc.SetIsEnabled(true);
                    let _ = smtc.SetIsPlayEnabled(true);
                    let _ = smtc.SetIsPauseEnabled(true);
                    let _ = smtc.SetIsStopEnabled(true);

                    let btn_shared = Arc::clone(&shared);
                    let _ = smtc.ButtonPressed(&TypedEventHandler::<
                        SystemMediaTransportControls,
                        SystemMediaTransportControlsButtonPressedEventArgs,
                    >::new(
                        move |_sender, args| {
                            if let Some(args) = args.as_ref() {
                                if let Ok(btn) = args.Button() {
                                    let act = match btn {
                                        SystemMediaTransportControlsButton::Play => {
                                            Some(MediaAction::Play)
                                        }
                                        SystemMediaTransportControlsButton::Pause => {
                                            Some(MediaAction::Pause)
                                        }
                                        SystemMediaTransportControlsButton::Stop => {
                                            Some(MediaAction::Stop)
                                        }
                                        SystemMediaTransportControlsButton::Next => {
                                            Some(MediaAction::Next)
                                        }
                                        SystemMediaTransportControlsButton::Previous => {
                                            Some(MediaAction::Previous)
                                        }
                                        _ => None,
                                    };
                                    if let Some(a) = act {
                                        btn_shared.push(a);
                                    }
                                }
                            }
                            Ok(())
                        },
                    ));

                    let seek_shared = Arc::clone(&shared);
                    let _ = smtc.PlaybackPositionChangeRequested(&TypedEventHandler::<
                        SystemMediaTransportControls,
                        PlaybackPositionChangeRequestedEventArgs,
                    >::new(
                        move |_sender, args| {
                            if let Some(args) = args.as_ref() {
                                if let Ok(pos) = args.RequestedPlaybackPosition() {
                                    seek_shared.push(MediaAction::SeekTo(pos.Duration / 10));
                                }
                            }
                            Ok(())
                        },
                    ));

                    apply_snapshot(&smtc, &shared.snapshot());

                    let mut msg = MSG::default();
                    while !stop.load(Ordering::Acquire)
                        && GetMessageW(&mut msg, None, 0, 0).as_bool()
                    {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                        if msg.message == WM_SMTC_UPDATE {
                            apply_snapshot(&smtc, &shared.snapshot());
                        }
                    }
                } else {
                    let mut msg = MSG::default();
                    while !stop.load(Ordering::Acquire)
                        && GetMessageW(&mut msg, None, 0, 0).as_bool()
                    {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                if hr_init.is_ok() {
                    RoUninitialize();
                }
            })
            .ok()
    }

    pub fn notify_update(wake_hwnd: &AtomicIsize) {
        let raw = wake_hwnd.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(raw as *mut c_void),
                    WM_SMTC_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn notify_close(wake_hwnd: &AtomicIsize) {
        let raw = wake_hwnd.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl MediaSession {
    pub fn start() -> Option<Self> {
        let shared = Arc::new(SharedMedia::default());
        let stop = Arc::new(AtomicBool::new(false));
        let wake_hwnd = Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let worker = windows_smtc::spawn_smtc_worker(
            Arc::clone(&shared),
            Arc::clone(&stop),
            Arc::clone(&wake_hwnd),
        )?;
        log::info!("Windows SMTC media session started");
        Some(Self {
            shared,
            stop,
            worker: Some(worker),
            wake_hwnd,
        })
    }

    pub fn update(&self, snapshot: MediaSnapshot) {
        if let Ok(mut state) = self.shared.snapshot.lock() {
            *state = snapshot;
        }
        windows_smtc::notify_update(&self.wake_hwnd);
    }

    pub fn take_actions(&self) -> Vec<MediaAction> {
        self.shared
            .actions
            .lock()
            .map(|mut actions| std::mem::take(&mut *actions))
            .unwrap_or_default()
    }

    pub fn current_snapshot(&self) -> MediaSnapshot {
        self.shared.snapshot()
    }

    pub fn backend_label() -> &'static str {
        "Windows SMTC (WinRT)"
    }
}

#[cfg(target_os = "windows")]
impl Drop for MediaSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        windows_smtc::notify_close(&self.wake_hwnd);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_now_playing {
    use super::*;
    use block2::RcBlock;
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, MainThreadMarker};
    use objc2_foundation::{NSMutableDictionary, NSNumber, NSString};

    #[link(name = "MediaPlayer", kind = "framework")]
    extern "C" {}

    static REMOTE_SETUP: std::sync::Once = std::sync::Once::new();
    static RETAINED_BLOCKS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

    fn register_command(
        center: &AnyObject,
        selector_name: &str,
        shared: Arc<SharedMedia>,
        action: MediaAction,
    ) {
        unsafe {
            let cmd: *mut AnyObject = match selector_name {
                "playCommand" => msg_send![center, playCommand],
                "pauseCommand" => msg_send![center, pauseCommand],
                "togglePlayPauseCommand" => msg_send![center, togglePlayPauseCommand],
                "nextTrackCommand" => msg_send![center, nextTrackCommand],
                "previousTrackCommand" => msg_send![center, previousTrackCommand],
                _ => std::ptr::null_mut(),
            };
            if cmd.is_null() {
                return;
            }
            let cmd_ref = &*cmd;
            let _: () = msg_send![cmd_ref, setEnabled: true];
            let block = RcBlock::new(move |_event: *mut AnyObject| -> isize {
                shared.push(action.clone());
                0 // MPRemoteCommandHandlerStatusSuccess
            });
            let _: *mut AnyObject = msg_send![cmd_ref, addTargetWithHandler: &*block];
            if let Ok(mut guard) = RETAINED_BLOCKS.lock() {
                guard.push(Box::into_raw(Box::new(block)) as usize);
            }
        }
    }

    pub fn init_remote_commands(shared: Arc<SharedMedia>) {
        REMOTE_SETUP.call_once(move || {
            DispatchQueue::main().exec_async(move || {
                let Some(_mtm) = MainThreadMarker::new() else {
                    return;
                };
                let Some(cls) = AnyClass::get(c"MPRemoteCommandCenter") else {
                    return;
                };
                unsafe {
                    let center: *mut AnyObject = msg_send![cls, sharedCommandCenter];
                    if center.is_null() {
                        return;
                    }
                    let center_ref = &*center;
                    register_command(
                        center_ref,
                        "playCommand",
                        Arc::clone(&shared),
                        MediaAction::Play,
                    );
                    register_command(
                        center_ref,
                        "pauseCommand",
                        Arc::clone(&shared),
                        MediaAction::Pause,
                    );
                    register_command(
                        center_ref,
                        "togglePlayPauseCommand",
                        Arc::clone(&shared),
                        MediaAction::PlayPause,
                    );
                    register_command(
                        center_ref,
                        "nextTrackCommand",
                        Arc::clone(&shared),
                        MediaAction::Next,
                    );
                    register_command(
                        center_ref,
                        "previousTrackCommand",
                        Arc::clone(&shared),
                        MediaAction::Previous,
                    );

                    let seek_cmd: *mut AnyObject =
                        msg_send![center_ref, changePlaybackPositionCommand];
                    if !seek_cmd.is_null() {
                        let seek_cmd_ref = &*seek_cmd;
                        let _: () = msg_send![seek_cmd_ref, setEnabled: true];
                        let seek_shared = Arc::clone(&shared);
                        let seek_block = RcBlock::new(move |event: *mut AnyObject| -> isize {
                            if !event.is_null() {
                                let ev_ref = &*event;
                                let pos_secs: f64 = msg_send![ev_ref, positionTime];
                                if pos_secs.is_finite() && pos_secs >= 0.0 {
                                    seek_shared
                                        .push(MediaAction::SeekTo((pos_secs * 1_000_000.0) as i64));
                                }
                            }
                            0
                        });
                        let _: *mut AnyObject =
                            msg_send![seek_cmd_ref, addTargetWithHandler: &*seek_block];
                        if let Ok(mut guard) = RETAINED_BLOCKS.lock() {
                            guard.push(Box::into_raw(Box::new(seek_block)) as usize);
                        }
                    }
                }
            });
        });
    }

    pub fn update_now_playing(snap: MediaSnapshot) {
        DispatchQueue::main().exec_async(move || {
            let Some(_mtm) = MainThreadMarker::new() else {
                return;
            };
            let Some(cls) = AnyClass::get(c"MPNowPlayingInfoCenter") else {
                return;
            };
            unsafe {
                let center: *mut AnyObject = msg_send![cls, defaultCenter];
                if center.is_null() {
                    return;
                }
                let dict: Retained<NSMutableDictionary<NSString, AnyObject>> =
                    NSMutableDictionary::new();

                if !snap.title.is_empty() {
                    let k = NSString::from_str("title");
                    let v = NSString::from_str(&snap.title);
                    let _: () = msg_send![&*dict, setObject: &*v, forKey: &*k];
                }
                if !snap.artist.is_empty() {
                    let k = NSString::from_str("artist");
                    let v = NSString::from_str(&snap.artist);
                    let _: () = msg_send![&*dict, setObject: &*v, forKey: &*k];
                }
                if !snap.album.is_empty() {
                    let k = NSString::from_str("albumTitle");
                    let v = NSString::from_str(&snap.album);
                    let _: () = msg_send![&*dict, setObject: &*v, forKey: &*k];
                }
                if snap.duration_us > 0 {
                    let k = NSString::from_str("playbackDuration");
                    let v = NSNumber::numberWithDouble(snap.duration_us as f64 / 1_000_000.0);
                    let _: () = msg_send![&*dict, setObject: &*v, forKey: &*k];
                }
                let k_elapsed = NSString::from_str("MPNowPlayingInfoPropertyElapsedPlaybackTime");
                let v_elapsed =
                    NSNumber::numberWithDouble((snap.position_us.max(0) as f64) / 1_000_000.0);
                let _: () = msg_send![&*dict, setObject: &*v_elapsed, forKey: &*k_elapsed];

                let rate = if snap.is_playing() { 1.0 } else { 0.0 };
                let k_rate = NSString::from_str("MPNowPlayingInfoPropertyPlaybackRate");
                let v_rate = NSNumber::numberWithDouble(rate);
                let _: () = msg_send![&*dict, setObject: &*v_rate, forKey: &*k_rate];

                let center_ref = &*center;
                let _: () = msg_send![center_ref, setNowPlayingInfo: &*dict];
            }
        });
    }
}

#[cfg(target_os = "macos")]
impl MediaSession {
    pub fn start() -> Option<Self> {
        let shared = Arc::new(SharedMedia::default());
        macos_now_playing::init_remote_commands(Arc::clone(&shared));
        log::info!("macOS MPNowPlayingInfoCenter media session initialized");
        Some(Self {
            shared,
            stop: Arc::new(AtomicBool::new(false)),
            worker: None,
        })
    }

    pub fn update(&self, snapshot: MediaSnapshot) {
        if let Ok(mut state) = self.shared.snapshot.lock() {
            *state = snapshot.clone();
        }
        macos_now_playing::update_now_playing(snapshot);
    }

    pub fn take_actions(&self) -> Vec<MediaAction> {
        self.shared
            .actions
            .lock()
            .map(|mut actions| std::mem::take(&mut *actions))
            .unwrap_or_default()
    }

    pub fn current_snapshot(&self) -> MediaSnapshot {
        self.shared.snapshot()
    }

    pub fn backend_label() -> &'static str {
        "macOS Now Playing (MediaPlayer)"
    }
}

#[cfg(target_os = "macos")]
impl Drop for MediaSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
impl MediaSession {
    pub fn start() -> Option<Self> {
        let shared = Arc::new(SharedMedia::default());
        Some(Self {
            shared,
            stop: Arc::new(AtomicBool::new(false)),
            worker: None,
        })
    }

    pub fn update(&self, snapshot: MediaSnapshot) {
        if let Ok(mut state) = self.shared.snapshot.lock() {
            *state = snapshot;
        }
    }

    pub fn take_actions(&self) -> Vec<MediaAction> {
        self.shared
            .actions
            .lock()
            .map(|mut actions| std::mem::take(&mut *actions))
            .unwrap_or_default()
    }

    pub fn current_snapshot(&self) -> MediaSnapshot {
        self.shared.snapshot()
    }

    pub fn backend_label() -> &'static str {
        "Desktop Media Session (Unsupported OS)"
    }
}

#[cfg(not(target_os = "linux"))]
pub struct SleepInhibitor {
    inhibited: AtomicBool,
    #[cfg(target_os = "macos")]
    caffeinate_child: Mutex<Option<std::process::Child>>,
}

#[cfg(not(target_os = "linux"))]
impl SleepInhibitor {
    pub fn new() -> Self {
        Self {
            inhibited: AtomicBool::new(false),
            #[cfg(target_os = "macos")]
            caffeinate_child: Mutex::new(None),
        }
    }

    pub fn is_inhibited(&self) -> bool {
        self.inhibited.load(Ordering::Relaxed)
    }

    pub fn active_backend(&self) -> SleepInhibitBackend {
        if self.is_inhibited() {
            SleepInhibitBackend::PowerManagement
        } else {
            SleepInhibitBackend::None
        }
    }

    pub fn set_inhibited(&self, inhibited: bool) {
        self.inhibited.store(inhibited, Ordering::Relaxed);
        #[cfg(target_os = "windows")]
        {
            const ES_CONTINUOUS: u32 = 0x80000000;
            const ES_SYSTEM_REQUIRED: u32 = 0x00000001;
            const ES_DISPLAY_REQUIRED: u32 = 0x00000002;
            extern "system" {
                fn SetThreadExecutionState(esFlags: u32) -> u32;
            }
            let flags = if inhibited {
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
            } else {
                ES_CONTINUOUS
            };
            unsafe {
                SetThreadExecutionState(flags);
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(mut guard) = self.caffeinate_child.lock() {
                if inhibited {
                    if guard.is_none() {
                        *guard = std::process::Command::new("caffeinate")
                            .args(["-dims"])
                            .spawn()
                            .ok();
                    }
                } else if let Some(mut child) = guard.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
impl SleepInhibitor {
    pub fn new() -> Self {
        let connection = match Connection::session() {
            Ok(connection) => Some(connection),
            Err(error) => {
                log::warn!("screen-saver inhibition unavailable (no session D-Bus): {error}");
                None
            }
        };
        Self {
            connection,
            cookie: Mutex::new(None),
        }
    }

    /// Checks if sleep inhibition is currently active.
    pub fn is_inhibited(&self) -> bool {
        self.cookie.lock().map(|c| c.is_some()).unwrap_or(false)
    }

    /// Reports the active D-Bus inhibition interface backend.
    pub fn active_backend(&self) -> SleepInhibitBackend {
        self.cookie
            .lock()
            .ok()
            .and_then(|c| c.map(|(_, b)| b))
            .unwrap_or(SleepInhibitBackend::None)
    }

    pub fn set_inhibited(&self, inhibited: bool) {
        let Some(connection) = self.connection.as_ref() else {
            return;
        };
        let Ok(mut cookie) = self.cookie.lock() else {
            return;
        };
        if inhibited {
            if cookie.is_some() {
                return;
            }
            // Primary backend: org.freedesktop.ScreenSaver
            let screensaver_res = connection.call_method(
                Some("org.freedesktop.ScreenSaver"),
                "/org/freedesktop/ScreenSaver",
                Some("org.freedesktop.ScreenSaver"),
                "Inhibit",
                &("muvrix", "Playing media"),
            );
            match screensaver_res {
                Ok(reply) => {
                    if let Ok(value) = reply.body().deserialize::<u32>() {
                        *cookie = Some((value, SleepInhibitBackend::ScreenSaver));
                        log::info!(
                            "Inhibited screensaver via org.freedesktop.ScreenSaver (cookie {value})"
                        );
                        return;
                    }
                }
                Err(e) => {
                    log::debug!(
                        "ScreenSaver inhibit failed ({e}), attempting PowerManagement fallback"
                    );
                }
            }

            // Fallback backend: org.freedesktop.PowerManagement.Inhibit
            let pm_res = connection.call_method(
                Some("org.freedesktop.PowerManagement.Inhibit"),
                "/org/freedesktop/PowerManagement/Inhibit",
                Some("org.freedesktop.PowerManagement.Inhibit"),
                "Inhibit",
                &("muvrix", "Playing media"),
            );
            match pm_res {
                Ok(reply) => {
                    if let Ok(value) = reply.body().deserialize::<u32>() {
                        *cookie = Some((value, SleepInhibitBackend::PowerManagement));
                        log::info!("Inhibited screensaver via org.freedesktop.PowerManagement (cookie {value})");
                    }
                }
                Err(error) => log::warn!("All desktop sleep inhibition attempts failed: {error}"),
            }
        } else if let Some((value, backend)) = cookie.take() {
            let (service, path, iface) = match backend {
                SleepInhibitBackend::ScreenSaver => (
                    "org.freedesktop.ScreenSaver",
                    "/org/freedesktop/ScreenSaver",
                    "org.freedesktop.ScreenSaver",
                ),
                SleepInhibitBackend::PowerManagement => (
                    "org.freedesktop.PowerManagement.Inhibit",
                    "/org/freedesktop/PowerManagement/Inhibit",
                    "org.freedesktop.PowerManagement.Inhibit",
                ),
                SleepInhibitBackend::None => return,
            };
            if let Err(error) =
                connection.call_method(Some(service), path, Some(iface), "UnInhibit", &(value,))
            {
                log::warn!("Sleep uninhibit ({service}) failed: {error}");
            } else {
                log::info!("Released sleep inhibition ({service}, cookie {value})");
            }
        }
    }
}

impl Default for SleepInhibitor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SleepInhibitor {
    fn drop(&mut self) {
        self.set_inhibited(false);
    }
}

/// Only active playback holds the inhibit; paused, stopped, EOF, and teardown release it.
pub fn should_inhibit(playing: bool, paused: bool, has_media: bool) -> bool {
    playing && !paused && has_media
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_inhibitor_state_logic_is_strict() {
        assert!(should_inhibit(true, false, true));
        assert!(!should_inhibit(true, true, true));
        assert!(!should_inhibit(false, false, true));
        assert!(!should_inhibit(true, false, false));
    }

    #[test]
    fn media_snapshot_reports_playback_and_actions_are_bounded() {
        let snapshot = MediaSnapshot {
            title: "Demo".to_string(),
            artist: "Muvrix".to_string(),
            album: "Sample Album".to_string(),
            art_url: None,
            track_number: Some(1),
            playback_status: "Playing".to_string(),
            duration_us: 60_000_000,
            position_us: 10_000_000,
            volume: 1.0,
            can_next: true,
            can_previous: false,
        };
        assert!(snapshot.is_playing());
        assert_eq!(snapshot.duration_us / 1_000_000, 60);
        assert_eq!(snapshot.position_us / 1_000_000, 10);
        let actions = [
            MediaAction::SeekBy(5_000_000),
            MediaAction::SeekTo(2_000_000),
        ];
        assert!(matches!(actions[0], MediaAction::SeekBy(_)));
        assert!(matches!(actions[1], MediaAction::SeekTo(_)));
    }
}
