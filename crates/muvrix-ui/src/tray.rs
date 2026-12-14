//! Cross-platform desktop system tray integration:
//! - Linux: `org.kde.StatusNotifierItem` + `com.canonical.dbusmenu` over session D-Bus.
//! - Windows: `Shell_NotifyIconW` notification area icon + Win32 `TrackPopupMenu` context menu.
//! - macOS: `NSStatusBar` + `NSMenu` menu bar item on the AppKit main queue.
//!
//! Degrades silently to a no-op if no desktop tray service is present.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::thread::{self, JoinHandle};

#[cfg(target_os = "linux")]
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(target_os = "linux")]
use zbus::object_server::SignalEmitter;
#[cfg(target_os = "linux")]
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    PlayPause,
    NextTrack,
    PreviousTrack,
    ToggleWindow,
    Quit,
}

#[derive(Default)]
struct TrayShared {
    actions: Mutex<Vec<TrayAction>>,
    title: Mutex<String>,
    playing: AtomicBool,
    watcher_active: AtomicBool,
    revision: AtomicU32,
    dirty: AtomicBool,
}

impl TrayShared {
    fn push_action(&self, action: TrayAction) {
        if let Ok(mut queue) = self.actions.lock() {
            queue.push(action);
        }
    }
}

#[cfg(target_os = "linux")]
type SniToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);
#[cfg(target_os = "linux")]
type DbusMenuItem = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

#[cfg(target_os = "linux")]
struct StatusNotifierItem {
    shared: Arc<TrayShared>,
}

#[cfg(target_os = "linux")]
#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    #[zbus(property)]
    fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &'static str {
        "muvrix"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.shared
            .title
            .lock()
            .map(|t| {
                if t.is_empty() {
                    "Muvrix".to_string()
                } else {
                    t.clone()
                }
            })
            .unwrap_or_else(|_| "Muvrix".to_string())
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &'static str {
        "muvrix"
    }

    #[zbus(property)]
    fn tool_tip(&self) -> SniToolTip {
        let state = if self.shared.playing.load(Ordering::Relaxed) {
            "Playing"
        } else {
            "Muvrix Media Player"
        };
        let title = self.title();
        ("muvrix".to_string(), Vec::new(), title, state.to_string())
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked("/MenuBar")
    }

    fn activate(&self, _x: i32, _y: i32) {
        self.shared.push_action(TrayAction::ToggleWindow);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.shared.push_action(TrayAction::PlayPause);
    }

    #[zbus(signal)]
    async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

#[cfg(target_os = "linux")]
struct DbusMenuService {
    shared: Arc<TrayShared>,
}

#[cfg(target_os = "linux")]
fn menu_str(s: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(s)).unwrap_or_else(|_| OwnedValue::from(0_i32))
}

#[cfg(target_os = "linux")]
fn menu_bool(b: bool) -> OwnedValue {
    OwnedValue::try_from(Value::from(b)).unwrap_or_else(|_| OwnedValue::from(0_i32))
}

#[cfg(target_os = "linux")]
fn item_properties(id: i32, playing: bool) -> Option<HashMap<String, OwnedValue>> {
    let mut props = HashMap::new();
    match id {
        0 => {
            props.insert("children-display".to_string(), menu_str("submenu"));
        }
        1 => {
            props.insert(
                "label".to_string(),
                menu_str(if playing { "Pause" } else { "Play" }),
            );
            props.insert("enabled".to_string(), menu_bool(true));
            props.insert("visible".to_string(), menu_bool(true));
        }
        2 => {
            props.insert("label".to_string(), menu_str("Next Track"));
            props.insert("enabled".to_string(), menu_bool(true));
            props.insert("visible".to_string(), menu_bool(true));
        }
        3 => {
            props.insert("label".to_string(), menu_str("Previous Track"));
            props.insert("enabled".to_string(), menu_bool(true));
            props.insert("visible".to_string(), menu_bool(true));
        }
        4 => {
            props.insert("label".to_string(), menu_str("Show / Hide Window"));
            props.insert("enabled".to_string(), menu_bool(true));
            props.insert("visible".to_string(), menu_bool(true));
        }
        5 => {
            props.insert("type".to_string(), menu_str("separator"));
            props.insert("visible".to_string(), menu_bool(true));
        }
        6 => {
            props.insert("label".to_string(), menu_str("Quit Muvrix"));
            props.insert("enabled".to_string(), menu_bool(true));
            props.insert("visible".to_string(), menu_bool(true));
        }
        _ => return None,
    }
    Some(props)
}

#[cfg(target_os = "linux")]
fn filter_properties(
    mut props: HashMap<String, OwnedValue>,
    property_names: &[String],
) -> HashMap<String, OwnedValue> {
    if property_names.is_empty() {
        return props;
    }
    props.retain(|k, _| property_names.iter().any(|req| req == k));
    props
}

#[cfg(target_os = "linux")]
fn menu_item_value(id: i32, playing: bool, property_names: &[String]) -> OwnedValue {
    let props = filter_properties(
        item_properties(id, playing).unwrap_or_default(),
        property_names,
    );
    let children: Vec<OwnedValue> = Vec::new();
    let tuple = (id, props, children);
    OwnedValue::try_from(Value::from(tuple)).unwrap_or_else(|_| OwnedValue::from(0_i32))
}

#[cfg(target_os = "linux")]
impl DbusMenuService {
    fn dispatch_event(&self, id: i32, event_id: &str) -> bool {
        if event_id != "clicked" {
            return false;
        }
        let action = match id {
            1 => Some(TrayAction::PlayPause),
            2 => Some(TrayAction::NextTrack),
            3 => Some(TrayAction::PreviousTrack),
            4 => Some(TrayAction::ToggleWindow),
            6 => Some(TrayAction::Quit),
            _ => None,
        };
        if let Some(act) = action {
            self.shared.push_action(act);
            true
        } else {
            false
        }
    }
}

#[cfg(target_os = "linux")]
#[zbus::interface(name = "com.canonical.dbusmenu")]
impl DbusMenuService {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> &'static str {
        "normal"
    }

    #[zbus(property)]
    fn text_direction(&self) -> &'static str {
        "ltr"
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> (u32, DbusMenuItem) {
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let rev = self.shared.revision.load(Ordering::Relaxed).max(1);
        let root_props = filter_properties(
            item_properties(parent_id, playing).unwrap_or_default(),
            &property_names,
        );
        let children = if parent_id == 0 && recursion_depth != 0 {
            (1..=6)
                .map(|id| menu_item_value(id, playing, &property_names))
                .collect()
        } else {
            Vec::new()
        };
        (rev, (parent_id, root_props, children))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let playing = self.shared.playing.load(Ordering::Relaxed);
        let target_ids = if ids.is_empty() {
            vec![0, 1, 2, 3, 4, 5, 6]
        } else {
            ids
        };
        target_ids
            .into_iter()
            .filter_map(|id| {
                item_properties(id, playing)
                    .map(|props| (id, filter_properties(props, &property_names)))
            })
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> OwnedValue {
        let playing = self.shared.playing.load(Ordering::Relaxed);
        item_properties(id, playing)
            .and_then(|mut map| map.remove(name))
            .unwrap_or_else(|| OwnedValue::from(0_i32))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        let _ = self.dispatch_event(id, event_id);
    }

    fn event_group(&self, events: Vec<(i32, String, Value<'_>, u32)>) -> Vec<i32> {
        let mut errors = Vec::new();
        for (id, event_id, _data, _ts) in events {
            if !self.dispatch_event(id, &event_id) && event_id == "clicked" {
                errors.push(id);
            }
        }
        errors
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

#[cfg(target_os = "windows")]
mod windows_tray {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::AtomicIsize;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, LoadIconW, PostMessageW,
        PostQuitMessage, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu,
        TranslateMessage, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, IDI_APPLICATION,
        MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RIGHTBUTTON, WM_APP,
        WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_LBUTTONUP, WM_MBUTTONUP, WM_RBUTTONUP,
        WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
    const CMD_PLAY_PAUSE: usize = 1001;
    const CMD_NEXT: usize = 1002;
    const CMD_PREV: usize = 1003;
    const CMD_TOGGLE_WINDOW: usize = 1004;
    const CMD_QUIT: usize = 1005;

    pub struct PlatformTray {
        hwnd: Arc<AtomicIsize>,
        worker: Option<JoinHandle<()>>,
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn set_tip(nid: &mut NOTIFYICONDATAW, title: &str) {
        nid.szTip.fill(0);
        let wide: Vec<u16> = title.encode_utf16().take(127).collect();
        nid.szTip[..wide.len()].copy_from_slice(&wide);
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return LRESULT(0);
        }

        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayShared;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let shared = &*ptr;

        match msg {
            WM_TRAY_CALLBACK => {
                let mouse_msg = (lparam.0 as u32) & 0xFFFF;
                match mouse_msg {
                    WM_LBUTTONUP => {
                        shared.push_action(TrayAction::ToggleWindow);
                    }
                    WM_MBUTTONUP => {
                        shared.push_action(TrayAction::PlayPause);
                    }
                    WM_RBUTTONUP => {
                        if let Ok(hmenu) = CreatePopupMenu() {
                            let play_label = if shared.playing.load(Ordering::Relaxed) {
                                to_wide("Pause")
                            } else {
                                to_wide("Play")
                            };
                            let next_label = to_wide("Next Track");
                            let prev_label = to_wide("Previous Track");
                            let toggle_label = to_wide("Show / Hide Window");
                            let quit_label = to_wide("Quit Muvrix");

                            let _ = AppendMenuW(
                                hmenu,
                                MF_STRING,
                                CMD_PLAY_PAUSE,
                                PCWSTR(play_label.as_ptr()),
                            );
                            let _ = AppendMenuW(
                                hmenu,
                                MF_STRING,
                                CMD_NEXT,
                                PCWSTR(next_label.as_ptr()),
                            );
                            let _ = AppendMenuW(
                                hmenu,
                                MF_STRING,
                                CMD_PREV,
                                PCWSTR(prev_label.as_ptr()),
                            );
                            let _ = AppendMenuW(
                                hmenu,
                                MF_STRING,
                                CMD_TOGGLE_WINDOW,
                                PCWSTR(toggle_label.as_ptr()),
                            );
                            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
                            let _ = AppendMenuW(
                                hmenu,
                                MF_STRING,
                                CMD_QUIT,
                                PCWSTR(quit_label.as_ptr()),
                            );

                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let _ = SetForegroundWindow(hwnd);
                            let _ = TrackPopupMenu(
                                hmenu,
                                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
                                pt.x,
                                pt.y,
                                0,
                                hwnd,
                                None,
                            );
                            let _ = DestroyMenu(hmenu);
                        }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let cmd = wparam.0 & 0xFFFF;
                match cmd {
                    CMD_PLAY_PAUSE => shared.push_action(TrayAction::PlayPause),
                    CMD_NEXT => shared.push_action(TrayAction::NextTrack),
                    CMD_PREV => shared.push_action(TrayAction::PreviousTrack),
                    CMD_TOGGLE_WINDOW => shared.push_action(TrayAction::ToggleWindow),
                    CMD_QUIT => shared.push_action(TrayAction::Quit),
                    _ => {}
                }
                LRESULT(0)
            }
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

    impl PlatformTray {
        pub fn start(shared: Arc<TrayShared>, stop: Arc<AtomicBool>) -> Option<Self> {
            let hwnd_cell = Arc::new(AtomicIsize::new(0));
            let worker_hwnd = Arc::clone(&hwnd_cell);
            let worker = thread::Builder::new()
                .name("muvrix-tray".to_string())
                .spawn(move || unsafe {
                    let hinst = GetModuleHandleW(None).unwrap_or_default();
                    let hinst_param: HINSTANCE = hinst.into();
                    let class_name = to_wide("MuvrixTrayWindowClass");
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinst_param,
                        lpszClassName: PCWSTR(class_name.as_ptr()),
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&wc);

                    let shared_raw = Arc::into_raw(Arc::clone(&shared)) as *const c_void;
                    let win_title = to_wide("MuvrixTray");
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
                        Some(shared_raw),
                    )
                    .unwrap_or_default();

                    if hwnd.0.is_null() {
                        drop(Arc::from_raw(shared_raw as *const TrayShared));
                        return;
                    }
                    worker_hwnd.store(hwnd.0 as isize, Ordering::Release);

                    let icon = LoadIconW(hinst_param, PCWSTR(std::ptr::without_provenance(1)))
                        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                        .unwrap_or_default();

                    let mut nid = NOTIFYICONDATAW {
                        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: hwnd,
                        uID: 1,
                        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                        uCallbackMessage: WM_TRAY_CALLBACK,
                        hIcon: icon,
                        ..Default::default()
                    };
                    set_tip(&mut nid, "Muvrix Media Player");

                    if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                        shared.watcher_active.store(true, Ordering::Relaxed);
                    }

                    let mut msg = MSG::default();
                    while !stop.load(Ordering::Relaxed)
                        && GetMessageW(&mut msg, None, 0, 0).as_bool()
                    {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                        if shared.dirty.swap(false, Ordering::AcqRel) {
                            let tip = shared
                                .title
                                .lock()
                                .map(|t| {
                                    if t.is_empty() {
                                        "Muvrix Media Player".to_string()
                                    } else {
                                        t.clone()
                                    }
                                })
                                .unwrap_or_else(|_| "Muvrix Media Player".to_string());
                            set_tip(&mut nid, &tip);
                            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                        }
                    }

                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                    drop(Arc::from_raw(shared_raw as *const TrayShared));
                })
                .ok()?;

            Some(Self {
                hwnd: hwnd_cell,
                worker: Some(worker),
            })
        }

        pub fn wake_update(&self) {
            let raw = self.hwnd.load(Ordering::Acquire);
            if raw != 0 {
                unsafe {
                    let _ =
                        PostMessageW(HWND(raw as *mut c_void), WM_APP + 2, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    impl Drop for PlatformTray {
        fn drop(&mut self) {
            let raw = self.hwnd.load(Ordering::Acquire);
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(raw as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_tray {
    use super::*;
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
    };
    use objc2_foundation::{NSObject, NSString};

    struct TrayTargetIvars {
        shared: Arc<TrayShared>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = TrayTargetIvars]
        struct MuvrixTrayTarget;

        impl MuvrixTrayTarget {
            #[unsafe(method(onPlayPause:))]
            fn on_play_pause(&self, _sender: Option<&AnyObject>) {
                self.ivars().shared.push_action(TrayAction::PlayPause);
            }

            #[unsafe(method(onNext:))]
            fn on_next(&self, _sender: Option<&AnyObject>) {
                self.ivars().shared.push_action(TrayAction::NextTrack);
            }

            #[unsafe(method(onPrev:))]
            fn on_prev(&self, _sender: Option<&AnyObject>) {
                self.ivars().shared.push_action(TrayAction::PreviousTrack);
            }

            #[unsafe(method(onToggleWindow:))]
            fn on_toggle_window(&self, _sender: Option<&AnyObject>) {
                self.ivars().shared.push_action(TrayAction::ToggleWindow);
            }

            #[unsafe(method(onQuit:))]
            fn on_quit(&self, _sender: Option<&AnyObject>) {
                self.ivars().shared.push_action(TrayAction::Quit);
            }
        }
    );

    impl MuvrixTrayTarget {
        fn new(mtm: MainThreadMarker, shared: Arc<TrayShared>) -> Retained<Self> {
            let this = mtm.alloc::<Self>().set_ivars(TrayTargetIvars { shared });
            unsafe { msg_send![super(this), init] }
        }
    }

    struct MacTrayState {
        status_item: Retained<NSStatusItem>,
        play_item: Retained<NSMenuItem>,
        _target: Retained<MuvrixTrayTarget>,
    }

    static TRAY_STATE: Mutex<Option<usize>> = Mutex::new(None);

    pub struct PlatformTray {
        shared: Arc<TrayShared>,
    }

    impl PlatformTray {
        pub fn start(shared: Arc<TrayShared>, _stop: Arc<AtomicBool>) -> Option<Self> {
            let init_shared = Arc::clone(&shared);
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else {
                    return;
                };
                let bar = NSStatusBar::systemStatusBar();
                let item = bar.statusItemWithLength(NSVariableStatusItemLength);
                if let Some(button) = item.button(mtm) {
                    let label = NSString::from_str("Muvrix");
                    button.setTitle(&label);
                }

                let target = MuvrixTrayTarget::new(mtm, Arc::clone(&init_shared));
                let menu = NSMenu::new(mtm);

                let make_item =
                    |title: &str, action: objc2::runtime::Sel| -> Retained<NSMenuItem> {
                        let s = NSString::from_str(title);
                        let empty = NSString::from_str("");
                        let mi = unsafe {
                            NSMenuItem::initWithTitle_action_keyEquivalent(
                                mtm.alloc(),
                                &s,
                                Some(action),
                                &empty,
                            )
                        };
                        unsafe {
                            let _: () = msg_send![&*mi, setTarget: &*target];
                        }
                        mi
                    };

                let play_item = make_item("Play / Pause", sel!(onPlayPause:));
                let next_item = make_item("Next Track", sel!(onNext:));
                let prev_item = make_item("Previous Track", sel!(onPrev:));
                let toggle_item = make_item("Show / Hide Window", sel!(onToggleWindow:));
                let sep = NSMenuItem::separatorItem(mtm);
                let quit_item = make_item("Quit Muvrix", sel!(onQuit:));

                menu.addItem(&play_item);
                menu.addItem(&next_item);
                menu.addItem(&prev_item);
                menu.addItem(&toggle_item);
                menu.addItem(&sep);
                menu.addItem(&quit_item);
                item.setMenu(Some(&menu));

                let state = Box::new(MacTrayState {
                    status_item: item,
                    play_item,
                    _target: target,
                });
                let raw = Box::into_raw(state) as usize;
                if let Ok(mut guard) = TRAY_STATE.lock() {
                    if let Some(old) = guard.replace(raw) {
                        let old_box = unsafe { Box::from_raw(old as *mut MacTrayState) };
                        bar.removeStatusItem(&old_box.status_item);
                    }
                }
                init_shared.watcher_active.store(true, Ordering::Relaxed);
            });

            Some(Self { shared })
        }

        pub fn wake_update(&self) {
            let playing = self.shared.playing.load(Ordering::Relaxed);
            let title = self
                .shared
                .title
                .lock()
                .map(|t| t.clone())
                .unwrap_or_default();
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else {
                    return;
                };
                if let Ok(guard) = TRAY_STATE.lock() {
                    if let Some(raw) = *guard {
                        let state = unsafe { &*(raw as *const MacTrayState) };
                        let play_title = NSString::from_str(if playing { "Pause" } else { "Play" });
                        state.play_item.setTitle(&play_title);
                        if let Some(button) = state.status_item.button(mtm) {
                            let tip = NSString::from_str(if title.is_empty() {
                                "Muvrix Media Player"
                            } else {
                                &title
                            });
                            button.setToolTip(Some(&tip));
                        }
                    }
                }
            });
        }
    }

    impl Drop for PlatformTray {
        fn drop(&mut self) {
            DispatchQueue::main().exec_async(|| {
                let Some(_mtm) = MainThreadMarker::new() else {
                    return;
                };
                if let Ok(mut guard) = TRAY_STATE.lock() {
                    if let Some(raw) = guard.take() {
                        let state = unsafe { Box::from_raw(raw as *mut MacTrayState) };
                        NSStatusBar::systemStatusBar().removeStatusItem(&state.status_item);
                    }
                }
            });
        }
    }
}

pub struct SystemTray {
    shared: Arc<TrayShared>,
    stop: Arc<AtomicBool>,
    #[cfg(target_os = "linux")]
    worker: Option<JoinHandle<()>>,
    #[cfg(target_os = "windows")]
    platform: Option<windows_tray::PlatformTray>,
    #[cfg(target_os = "macos")]
    platform: Option<macos_tray::PlatformTray>,
}

impl SystemTray {
    pub fn start() -> Option<Self> {
        #[cfg(target_os = "linux")]
        {
            std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
            let shared = Arc::new(TrayShared::default());
            shared.revision.store(1, Ordering::Relaxed);
            let stop = Arc::new(AtomicBool::new(false));
            let worker_shared = Arc::clone(&shared);
            let worker_stop = Arc::clone(&stop);

            let worker = thread::Builder::new()
                .name("muvrix-tray".to_string())
                .spawn(move || {
                    let sni = StatusNotifierItem {
                        shared: Arc::clone(&worker_shared),
                    };
                    let menu = DbusMenuService {
                        shared: Arc::clone(&worker_shared),
                    };
                    let conn = match zbus::blocking::Connection::session() {
                        Ok(c) => c,
                        Err(e) => {
                            log::debug!("Tray D-Bus session unavailable: {e}");
                            return;
                        }
                    };
                    if conn.object_server().at("/StatusNotifierItem", sni).is_err() {
                        return;
                    }
                    let _ = conn.object_server().at("/MenuBar", menu);
                    let well_known = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
                    if conn.request_name(well_known.as_str()).is_err() {
                        return;
                    }
                    if conn
                        .call_method(
                            Some("org.kde.StatusNotifierWatcher"),
                            "/StatusNotifierWatcher",
                            Some("org.kde.StatusNotifierWatcher"),
                            "RegisterStatusNotifierItem",
                            &(well_known.as_str(),),
                        )
                        .is_ok()
                    {
                        worker_shared.watcher_active.store(true, Ordering::Relaxed);
                        log::info!("Registered StatusNotifierItem tray service ({well_known})");
                    }

                    while !worker_stop.load(Ordering::Relaxed) {
                        if worker_shared.dirty.swap(false, Ordering::AcqRel) {
                            let rev = worker_shared.revision.load(Ordering::Relaxed);
                            if let Ok(iface) = conn
                                .object_server()
                                .interface::<_, DbusMenuService>("/MenuBar")
                            {
                                let _ = zbus::block_on(DbusMenuService::layout_updated(
                                    iface.signal_emitter(),
                                    rev,
                                    0,
                                ));
                            }
                            if let Ok(iface) = conn
                                .object_server()
                                .interface::<_, StatusNotifierItem>("/StatusNotifierItem")
                            {
                                let _ = zbus::block_on(StatusNotifierItem::new_title(
                                    iface.signal_emitter(),
                                ));
                                let _ = zbus::block_on(StatusNotifierItem::new_tool_tip(
                                    iface.signal_emitter(),
                                ));
                            }
                        }
                        thread::sleep(Duration::from_millis(200));
                    }
                })
                .ok()?;

            Some(Self {
                shared,
                stop,
                worker: Some(worker),
            })
        }

        #[cfg(target_os = "windows")]
        {
            let shared = Arc::new(TrayShared::default());
            let stop = Arc::new(AtomicBool::new(false));
            let platform =
                windows_tray::PlatformTray::start(Arc::clone(&shared), Arc::clone(&stop))?;
            Some(Self {
                shared,
                stop,
                platform: Some(platform),
            })
        }

        #[cfg(target_os = "macos")]
        {
            let shared = Arc::new(TrayShared::default());
            let stop = Arc::new(AtomicBool::new(false));
            let platform = macos_tray::PlatformTray::start(Arc::clone(&shared), Arc::clone(&stop))?;
            Some(Self {
                shared,
                stop,
                platform: Some(platform),
            })
        }

        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            None
        }
    }

    pub fn update_status(&self, title: &str, playing: bool) {
        let prev_playing = self.shared.playing.swap(playing, Ordering::Relaxed);
        let mut title_changed = false;
        if let Ok(mut guard) = self.shared.title.lock() {
            if *guard != title {
                *guard = title.to_string();
                title_changed = true;
            }
        }
        if prev_playing != playing || title_changed {
            self.shared.revision.fetch_add(1, Ordering::Relaxed);
            self.shared.dirty.store(true, Ordering::Release);
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if let Some(p) = self.platform.as_ref() {
                p.wake_update();
            }
        }
    }

    pub fn take_actions(&self) -> Vec<TrayAction> {
        self.shared
            .actions
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }

    pub fn is_registered(&self) -> bool {
        self.shared.watcher_active.load(Ordering::Relaxed)
    }

    pub fn backend_label() -> &'static str {
        #[cfg(target_os = "linux")]
        {
            "StatusNotifierItem + DBusMenu"
        }
        #[cfg(target_os = "windows")]
        {
            "Notification Area (Shell_NotifyIcon)"
        }
        #[cfg(target_os = "macos")]
        {
            "Menu Bar (NSStatusBar)"
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            "Unavailable"
        }
    }
}

impl Drop for SystemTray {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.platform.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_shared_tracks_status_and_actions() {
        let shared = Arc::new(TrayShared::default());
        shared.push_action(TrayAction::PlayPause);
        shared.push_action(TrayAction::NextTrack);
        shared.push_action(TrayAction::PreviousTrack);
        shared.push_action(TrayAction::ToggleWindow);
        shared.push_action(TrayAction::Quit);

        let drained = shared
            .actions
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap();
        assert_eq!(
            drained,
            vec![
                TrayAction::PlayPause,
                TrayAction::NextTrack,
                TrayAction::PreviousTrack,
                TrayAction::ToggleWindow,
                TrayAction::Quit,
            ]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_dbusmenu_exposes_items_and_dispatches_events() {
        let shared = Arc::new(TrayShared::default());
        shared.revision.store(1, Ordering::Relaxed);
        shared.playing.store(true, Ordering::Relaxed);
        let menu = DbusMenuService {
            shared: Arc::clone(&shared),
        };

        let (rev, root) = menu.get_layout(0, -1, Vec::new());
        assert_eq!(rev, 1);
        assert_eq!(root.0, 0);
        assert_eq!(root.2.len(), 6);

        let props = menu.get_group_properties(vec![1, 2, 6], vec!["label".to_string()]);
        assert_eq!(props.len(), 3);

        let failed = menu.event_group(vec![
            (2, "clicked".to_string(), Value::from(0_i32), 0),
            (3, "clicked".to_string(), Value::from(0_i32), 0),
            (6, "clicked".to_string(), Value::from(0_i32), 0),
        ]);
        assert!(failed.is_empty());

        let actions = shared.actions.lock().unwrap().clone();
        assert_eq!(
            actions,
            vec![
                TrayAction::NextTrack,
                TrayAction::PreviousTrack,
                TrayAction::Quit,
            ]
        );
    }
}
