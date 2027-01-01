#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod keys;
mod sites;
mod store;
mod update;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use keys::{ACTIONS, Action, Keys};
use serde::Serialize;
use sites::{Site, Sites, is_shorts, site_for};
use tauri::menu::{Menu, MenuBuilder};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, PhysicalPosition, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_4, ICoreWebView2_13, ICoreWebView2Frame, ICoreWebView2Frame2, ICoreWebView2Frame7, ICoreWebView2Profile7,
    ICoreWebView2Settings4,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, ContainsFullScreenElementChangedEventHandler, ExecuteScriptCompletedHandler,
    FrameChildFrameCreatedEventHandler, FrameCreatedEventHandler, ProfileAddBrowserExtensionCompletedHandler,
};
use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GWL_EXSTYLE, GetClientRect, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, LWA_ALPHA, MSLLHOOKSTRUCT,
    SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, SetWindowsHookExW, WH_MOUSE_LL,
    WINDOWPLACEMENT, WM_MOUSEWHEEL, WS_EX_LAYERED,
};
use windows::core::{BOOL, HSTRING, Interface};

const TITLE: &str = "오버레이 플레이어";
/// Bundled start page.
const HOME: &str = "http://tauri.localhost/";
const AUTO_NEXT_FILE: &str = "auto-next.json";
/// Menu entry and window label.
const SETTINGS: &str = "settings";
/// Address of the page's logo; the touch icon is the large one.
const ICON: &str = r#"(document.querySelector('link[rel~="apple-touch-icon"]') ?? document.querySelector('link[rel~="icon"]'))?.href ?? ''"#;

/// Naver's video plugin in the Edge store; Chzzk plays 1080p only through it.
const NAVER_EXTENSION: &str = "jedbgfnhnpbfcbplibkacnmiafbojobk";

const MIN_WIDTH: i32 = 200;
/// Shorts narrower than 360 do not fit YouTube's page.
const MIN_SHORTS_HEIGHT: i32 = 640;
const NUDGE: i32 = 10;
/// Percent per key press, and the least that keeps the window findable.
const FADE: i32 = 10;
const MIN_OPACITY: i32 = 20;

static PINNED: AtomicBool = AtomicBool::new(false);
/// Percent; every start is fully opaque.
static OPACITY: AtomicI32 = AtomicI32::new(100);
/// The window has its shape for Shorts, which is remembered apart from the usual one.
static SHORTS: AtomicBool = AtomicBool::new(false);
/// The usual window was maximized when Shorts took over.
static MAXIMIZED: AtomicBool = AtomicBool::new(false);
/// Moves on to the next one when a Short ends.
static AUTO_NEXT: AtomicBool = AtomicBool::new(true);
static APP: OnceLock<AppHandle> = OnceLock::new();

thread_local! {
    /// Every live iframe; only touched on the main thread, where WebView2 lives.
    static FRAMES: RefCell<Vec<ICoreWebView2Frame>> = const { RefCell::new(Vec::new()) };
}

/// Remembers an iframe and, where the WebView2 runtime supports it, the iframes inside it.
fn track_frame(frame: ICoreWebView2Frame) -> windows::core::Result<()> {
    if let Ok(parent) = frame.cast::<ICoreWebView2Frame7>() {
        let handler = FrameChildFrameCreatedEventHandler::create(Box::new(|_, args| match args {
            Some(args) => track_frame(unsafe { args.Frame()? }),
            None => Ok(()),
        }));
        unsafe { parent.add_FrameCreated(&handler, &mut 0)? };
    }
    FRAMES.with_borrow_mut(|frames| {
        frames.retain(is_live);
        frames.push(frame);
    });
    Ok(())
}

fn is_live(frame: &ICoreWebView2Frame) -> bool {
    let mut gone = BOOL(0);
    unsafe { frame.IsDestroyed(&mut gone) }.is_ok() && !gone.as_bool()
}

fn track_frames(w: &WebviewWindow) -> tauri::Result<()> {
    w.with_webview(|webview| {
        let handler = FrameCreatedEventHandler::create(Box::new(|_, args| match args {
            Some(args) => track_frame(unsafe { args.Frame()? }),
            None => Ok(()),
        }));
        let hooked = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_4>())
                .and_then(|core| core.add_FrameCreated(&handler, &mut 0))
        };
        if let Err(e) = hooked {
            eprintln!("iframe players will not get next/skip: {e}");
        }
    })
}

/// Tauri grows the window over the whole monitor when a page goes fullscreen; without its listener the page fills just this window.
fn keep_fullscreen_inside(w: &WebviewWindow) -> tauri::Result<()> {
    w.with_webview(|webview| {
        let removed = unsafe {
            webview.controller().CoreWebView2().and_then(|core| {
                // Tauri keeps its token to itself, but tokens count up: every listener before this one is Tauri's.
                let probe = ContainsFullScreenElementChangedEventHandler::create(Box::new(|_, _| Ok(())));
                let mut own = 0;
                core.add_ContainsFullScreenElementChanged(&probe, &mut own)?;
                (0..=own).try_for_each(|token| core.remove_ContainsFullScreenElementChanged(token))
            })
        };
        if let Err(e) = removed {
            eprintln!("fullscreen will cover the monitor: {e}");
        }
    })
}

/// Offers to save passwords like Edge does; WebView2 leaves this off by default.
fn save_passwords(w: &WebviewWindow) -> tauri::Result<()> {
    w.with_webview(|webview| {
        let enabled = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.Settings())
                .and_then(|settings| settings.cast::<ICoreWebView2Settings4>())
                .and_then(|settings| settings.SetIsPasswordAutosaveEnabled(true))
        };
        if let Err(e) = enabled {
            eprintln!("passwords will not be saved: {e}");
        }
    })
}

/// Newest copy of the plugin in any Edge profile.
fn naver_extension(edge: &Path) -> Option<PathBuf> {
    fs::read_dir(edge)
        .ok()?
        .flatten()
        .filter_map(|profile| fs::read_dir(profile.path().join("Extensions").join(NAVER_EXTENSION)).ok())
        .flat_map(|versions| versions.flatten())
        .filter(|version| version.path().join("manifest.json").is_file())
        .max_by_key(|version| version.metadata().and_then(|m| m.modified()).ok())
        .map(|version| version.path())
}

/// WebView2 does not see Edge's extensions, so the user's copy is loaded from there on every start.
fn load_naver_extension(w: &WebviewWindow) -> tauri::Result<()> {
    let Some(path) = naver_extension(&w.app_handle().path().local_data_dir()?.join("Microsoft/Edge/User Data")) else {
        return Ok(());
    };
    w.with_webview(move |webview| {
        let done = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(|result, _| {
            if let Err(e) = result {
                eprintln!("Naver's video plugin did not load: {e}");
            }
            Ok(())
        }));
        let asked = unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_13>())
                .and_then(|core| core.Profile())
                .and_then(|profile| profile.cast::<ICoreWebView2Profile7>())
                .and_then(|profile| profile.AddBrowserExtension(&HSTRING::from(path.as_path()), &done))
        };
        if let Err(e) = asked {
            eprintln!("Naver's video plugin did not load: {e}");
        }
    })
}

/// Presses the player's button in the page and in every iframe, by the user's text if this site has one.
fn press(w: &WebviewWindow, button: &str, text: fn(&Site) -> &String) -> tauri::Result<()> {
    let sites = w.state::<Sites>().list();
    let text = site_for(&sites, &w.url()?).map(text).cloned().unwrap_or_default();
    run(w, format!("window.__overlay?.{button}({})", serde_json::to_string(&text)?))
}

/// Presses the skip button of an ad, if one is shown, with the mouse of the page; YouTube ignores clicks made by a script.
fn skip_ad(w: &WebviewWindow) -> tauri::Result<()> {
    w.with_webview(|webview| {
        let Ok(core) = (unsafe { webview.controller().CoreWebView2() }) else { return };
        let page = core.clone();
        let found = ExecuteScriptCompletedHandler::create(Box::new(move |_, at| {
            let Ok((x, y)) = serde_json::from_str::<(f64, f64)>(&at) else { return Ok(()) };
            for kind in ["mousePressed", "mouseReleased"] {
                let event = serde_json::json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 });
                let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                unsafe { page.CallDevToolsProtocolMethod(&HSTRING::from("Input.dispatchMouseEvent"), &HSTRING::from(event.to_string()), &done)? };
            }
            Ok(())
        }));
        if let Err(e) = unsafe { core.ExecuteScript(&HSTRING::from("window.__overlay?.ad()"), &found) } {
            eprintln!("the ad was not skipped: {e}");
        }
    })
}

/// Runs the script in the page and in every iframe.
fn run(w: &WebviewWindow, js: String) -> tauri::Result<()> {
    w.eval(&js)?;
    // Sent natively: with postMessage any page could forge the command.
    w.with_webview(move |_| {
        let js = HSTRING::from(js);
        FRAMES.with_borrow(|frames| {
            for frame in frames.iter().filter(|f| is_live(f)) {
                let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
                let _ = frame.cast::<ICoreWebView2Frame2>().and_then(|f| unsafe { f.ExecuteScript(&js, &done) });
            }
        });
    })
}

fn site_menu(app: &AppHandle, sites: &[Site]) -> tauri::Result<Menu<tauri::Wry>> {
    // A single & would underline the next letter instead of showing.
    let menu = sites.iter().fold(MenuBuilder::new(app).text(HOME, "홈"), |m, s| m.text(&s.url, s.name.replace('&', "&&")));
    menu.text(SETTINGS, "설정").build()
}

fn show_in_menu(app: &AppHandle, sites: Vec<Site>) -> Result<Vec<Site>, String> {
    if let Some(w) = app.get_webview_window("main") {
        site_menu(app, &sites)
            .and_then(|menu| w.set_menu(menu))
            // A pinned window hides its menu; the new one must stay hidden too.
            .and_then(|_| if PINNED.load(Ordering::Relaxed) { w.hide_menu() } else { Ok(()) })
            .map_err(|e| e.to_string())?;
    }
    refresh_home(app);
    Ok(sites)
}

/// The start page lists sites and keys, so it is reloaded when the settings window changes them.
fn refresh_home(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main")
        && w.url().is_ok_and(|url| url.as_str().starts_with(HOME))
    {
        let _ = w.eval("location.reload()");
    }
}

fn show_settings(app: &AppHandle, tab: &str) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(SETTINGS) {
        w.eval(format!("location.hash = {}", serde_json::to_string(tab)?))?;
        w.unminimize()?;
        return w.set_focus();
    }
    let Some(main) = app.get_webview_window("main") else { return Ok(()) };
    let handle = app.clone();
    // Owned by the main window: stays above it and closes with it.
    WebviewWindowBuilder::new(app, SETTINGS, WebviewUrl::App(format!("settings.html#{tab}").into()))
        .title("설정 - 오버레이 플레이어")
        .inner_size(840.0, 680.0)
        .center()
        // Windows that share a WebView2 profile must agree on this.
        .browser_extensions_enabled(true)
        .parent(&main)?
        .build()?
        .on_window_event(move |event| {
            // Closed while waiting for a key: the shortcuts are still paused.
            if let WindowEvent::Destroyed = event {
                register_keys(&handle);
            }
        });
    Ok(())
}

/// Building a window inside an event handler or a sync command deadlocks on Windows, hence the task.
fn open_settings_window(app: AppHandle, tab: String) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = show_settings(&app, &tab) {
            eprintln!("settings did not open: {e}");
        }
    });
}

#[derive(Serialize)]
struct KeyState {
    key: String,
    /// False when another program holds the key.
    active: bool,
}

#[derive(Serialize)]
struct ActionKeys {
    action: Action,
    label: &'static str,
    keys: Vec<KeyState>,
}

// Tauri lets only the bundled pages call these; the sites themselves are refused.
#[tauri::command]
fn sites(sites: State<Sites>) -> Vec<Site> {
    sites.list()
}

#[tauri::command]
fn add_site(app: AppHandle, sites: State<Sites>, site: Site) -> Result<Vec<Site>, String> {
    show_in_menu(&app, sites.add(site)?)
}

#[tauri::command]
fn remove_site(app: AppHandle, sites: State<Sites>, url: String) -> Result<Vec<Site>, String> {
    show_in_menu(&app, sites.remove(&url)?)
}

#[tauri::command]
fn order_sites(app: AppHandle, sites: State<Sites>, urls: Vec<String>) -> Result<Vec<Site>, String> {
    show_in_menu(&app, sites.order(&urls)?)
}

#[tauri::command]
fn open_settings(app: AppHandle, tab: String) {
    open_settings_window(app, tab);
}

#[tauri::command]
fn keys(app: AppHandle, keys: State<Keys>) -> Vec<ActionKeys> {
    let bound = keys.list();
    let state = |key: &str| KeyState { key: key.into(), active: app.global_shortcut().is_registered(key) };
    ACTIONS
        .iter()
        .map(|&(action, label, _)| ActionKeys {
            action,
            label,
            keys: bound.iter().filter(|b| b.action == action).map(|b| state(&b.key)).collect(),
        })
        .collect()
}

/// Lets the settings page see connected keys while it waits for one.
#[tauri::command]
fn pause_keys(app: AppHandle, on: bool) -> Result<(), String> {
    if on {
        return app.global_shortcut().unregister_all().map_err(|e| e.to_string());
    }
    register_keys(&app);
    Ok(())
}

#[tauri::command]
fn add_key(app: AppHandle, state: State<Keys>, action: Action, key: String) -> Result<Vec<ActionKeys>, String> {
    let added = state.check(&key).and_then(|_| {
        if !register(&app, &key, action) {
            return Err("다른 프로그램이 이미 쓰는 키입니다.".into());
        }
        state.add(action, key)
    });
    // Also ends the pause, and drops the key again if it could not be saved.
    register_keys(&app);
    added?;
    refresh_home(&app);
    Ok(keys(app.clone(), state))
}

#[tauri::command]
fn remove_key(app: AppHandle, state: State<Keys>, key: String) -> Result<Vec<ActionKeys>, String> {
    state.remove(&key)?;
    register_keys(&app);
    refresh_home(&app);
    Ok(keys(app.clone(), state))
}

#[tauri::command]
fn reset_keys(app: AppHandle, state: State<Keys>) -> Result<Vec<ActionKeys>, String> {
    state.reset()?;
    register_keys(&app);
    refresh_home(&app);
    Ok(keys(app.clone(), state))
}

#[tauri::command]
fn auto_next() -> bool {
    AUTO_NEXT.load(Ordering::Relaxed)
}

#[tauri::command]
fn set_auto_next(app: AppHandle, on: bool) -> Result<(), String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    store::save(&dir.join(AUTO_NEXT_FILE), &on)?;
    AUTO_NEXT.store(on, Ordering::Relaxed);
    match app.get_webview_window("main") {
        Some(w) => send_auto_next(&w).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

/// The sites cannot ask for the setting, so every page is told.
fn send_auto_next(w: &WebviewWindow) -> tauri::Result<()> {
    w.eval(format!("window.__overlay?.autoNext({})", auto_next()))
}

/// Off the main thread: both wait for the network.
#[tauri::command(async)]
fn check_update() -> Result<Option<update::Update>, String> {
    update::check()
}

#[tauri::command(async)]
fn install_update(app: AppHandle) -> Result<(), String> {
    update::install()?;
    app.request_restart();
    Ok(())
}

/// Pinned = borderless, video only, mouse goes to the game underneath.
fn toggle_pin(w: &WebviewWindow) -> tauri::Result<()> {
    let on = !PINNED.fetch_xor(true, Ordering::Relaxed);
    if on { w.hide_menu()? } else { w.show_menu()? }
    w.set_decorations(!on)?;
    w.set_ignore_cursor_events(on)?;
    // The window may be showing Shorts' shape while YouTube has moved on to a normal video.
    if on && SHORTS.load(Ordering::Relaxed) && is_shorts(&w.url()?) {
        reshape(w, trimmed)?;
    }
    keep_opacity(w)?;
    w.eval(format!("__overlay.pin({on})"))
}

fn faded(percent: i32, step: i32) -> i32 {
    (percent + step).clamp(MIN_OPACITY, 100)
}

fn fade(w: &WebviewWindow, step: i32) -> tauri::Result<()> {
    let percent = faded(OPACITY.load(Ordering::Relaxed), step);
    OPACITY.store(percent, Ordering::Relaxed);
    set_opacity(w, percent)
}

fn set_opacity(w: &WebviewWindow, percent: i32) -> tauri::Result<()> {
    let hwnd = w.hwnd()?;
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | WS_EX_LAYERED.0 as isize);
        SetLayeredWindowAttributes(hwnd, COLORREF(0), (percent * 255 / 100) as u8, LWA_ALPHA).map_err(std::io::Error::from)?
    };
    Ok(())
}

/// Tauri rewrites the window style on pinning and fullscreen, which drops the opacity.
fn keep_opacity(w: &WebviewWindow) -> tauri::Result<()> {
    match OPACITY.load(Ordering::Relaxed) {
        100 => Ok(()),
        percent => set_opacity(w, percent),
    }
}

/// New (x, y, width, height) after one wheel step: 10% per step, aspect and center kept.
fn resized((l, t, r, b): (i32, i32, i32, i32), grow: bool) -> (i32, i32, i32, i32) {
    let (w, h) = (r - l, b - t);
    let nw = (if grow { w * 11 / 10 } else { w * 10 / 11 }).max(MIN_WIDTH.min(w));
    let nh = nw * h / w.max(1);
    (l - (nw - w) / 2, t - (nh - h) / 2, nw, nh)
}

/// New (x, y, width, height) around the 9:16 video in the middle, without the bars beside or above it.
fn trimmed((l, t, r, b): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (w, h) = (r - l, b - t);
    let (nw, nh) = if w * 16 > h * 9 { (h * 9 / 16, h) } else { (w, w * 16 / 9) };
    (l + (w - nw) / 2, t + (h - nh) / 2, nw, nh)
}

fn resize(w: &WebviewWindow, grow: bool) -> tauri::Result<()> {
    reshape(w, |rect| resized(rect, grow))
}

/// Shapes what the window shows; its frame, partly there but invisible even when pinned, is added back around it.
fn reshape(w: &WebviewWindow, shape: impl Fn((i32, i32, i32, i32)) -> (i32, i32, i32, i32)) -> tauri::Result<()> {
    let hwnd = w.hwnd()?;
    let (mut rc, mut inner) = (RECT::default(), RECT::default());
    unsafe {
        if GetWindowRect(hwnd, &mut rc).is_ok() && GetClientRect(hwnd, &mut inner).is_ok() {
            let (frame_w, frame_h) = (rc.right - rc.left - inner.right, rc.bottom - rc.top - inner.bottom);
            let (x, y, w, h) = shape((rc.left, rc.top, rc.right - frame_w, rc.bottom - frame_h));
            let _ = SetWindowPos(hwnd, None, x, y, w + frame_w, h + frame_h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// New (x, y) that puts a rect flush against one edge of the work area, keeping the other axis.
fn snapped((l, t, r, b): (i32, i32, i32, i32), (wl, wt, wr, wb): (i32, i32, i32, i32), edge: Edge) -> (i32, i32) {
    match edge {
        Edge::Left => (wl, t),
        Edge::Right => (wr - (r - l), t),
        Edge::Top => (l, wt),
        Edge::Bottom => (l, wb - (b - t)),
    }
}

fn snap(w: &WebviewWindow, edge: Edge) -> tauri::Result<()> {
    let Some(monitor) = w.current_monitor()? else { return Ok(()) };
    let area = monitor.work_area();
    let (ax, ay) = (area.position.x, area.position.y);
    // The window rect includes an invisible resize border; align the visible frame instead.
    let mut f = RECT::default();
    unsafe {
        DwmGetWindowAttribute(w.hwnd()?, DWMWA_EXTENDED_FRAME_BOUNDS, &mut f as *mut _ as *mut _, size_of::<RECT>() as u32)
            .map_err(std::io::Error::from)?
    };
    let (x, y) = snapped(
        (f.left, f.top, f.right, f.bottom),
        (ax, ay, ax + area.size.width as i32, ay + area.size.height as i32),
        edge,
    );
    let outer = w.outer_position()?;
    w.set_position(PhysicalPosition::new(outer.x + x - f.left, outer.y + y - f.top))
}

fn nudge(w: &WebviewWindow, dx: i32, dy: i32) -> tauri::Result<()> {
    let pos = w.outer_position()?;
    w.set_position(PhysicalPosition::new(pos.x + dx, pos.y + dy))
}

/// The placement holds the normal rect even while the window is minimized or maximized.
fn placement(w: &WebviewWindow) -> tauri::Result<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(w.hwnd()?, &mut p).map_err(std::io::Error::from)? };
    Ok(p)
}

fn place_file(w: &WebviewWindow) -> tauri::Result<PathBuf> {
    let name = if SHORTS.load(Ordering::Relaxed) { "window-shorts.json" } else { "window.json" };
    Ok(w.app_handle().path().app_config_dir()?.join(name))
}

fn save_place(w: &WebviewWindow) {
    let saved = placement(w).and_then(|p| Ok((p.rcNormalPosition, place_file(w)?)));
    let result = saved
        .map_err(|e| e.to_string())
        .and_then(|(r, file)| store::save(&file, &(r.left, r.top, r.right, r.bottom)));
    if let Err(e) = result {
        eprintln!("window place not saved: {e}");
    }
}

/// Windows itself moves the rect back on screen when its monitor is gone.
fn restore_place(w: &WebviewWindow, show: SHOW_WINDOW_CMD) -> tauri::Result<()> {
    let mut p = placement(w)?;
    let place = match (store::load(&place_file(w)?)?, w.current_monitor()?) {
        (Some(saved), _) => saved,
        (None, Some(monitor)) if SHORTS.load(Ordering::Relaxed) => {
            let (r, area) = (p.rcNormalPosition, monitor.work_area());
            let (ax, ay) = (area.position.x, area.position.y);
            portrait((r.left, r.top, r.right, r.bottom), (ax, ay, ax + area.size.width as i32, ay + area.size.height as i32))
        }
        _ => return Ok(()),
    };
    let (left, top, right, bottom) = place;
    p.rcNormalPosition = RECT { left, top, right, bottom };
    p.showCmd = show.0 as u32;
    unsafe { SetWindowPlacement(w.hwnd()?, &p).map_err(std::io::Error::from)? };
    Ok(())
}

/// First (left, top, right, bottom) for Shorts: 9:16, as tall as the window was wide, around the same center within the work area.
fn portrait((l, t, r, b): (i32, i32, i32, i32), (wl, wt, wr, wb): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let h = (r - l).max(MIN_SHORTS_HEIGHT).min(wb - wt);
    let w = h * 9 / 16;
    let x = ((l + r - w) / 2).min(wr - w).max(wl);
    let y = ((t + b - h) / 2).min(wb - h).max(wt);
    (x, y, x + w, y + h)
}

/// Swaps between the usual window and the one for Shorts; each comes back as it was left.
fn set_shorts(w: &WebviewWindow, on: bool) -> tauri::Result<()> {
    if SHORTS.load(Ordering::Relaxed) == on {
        return Ok(());
    }
    if on {
        MAXIMIZED.store(w.is_maximized()?, Ordering::Relaxed);
    }
    save_place(w);
    SHORTS.store(on, Ordering::Relaxed);
    // Minimized while the page was still loading: change the shape without popping up.
    restore_place(w, if w.is_minimized()? { SW_SHOWMINNOACTIVE } else { SW_SHOWNOACTIVATE })?;
    if !on && MAXIMIZED.load(Ordering::Relaxed) { w.maximize() } else { Ok(()) }
}

/// Ctrl+Alt+wheel resizes the window and is hidden from the game; everything else passes through untouched.
unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let held = |vk: u16| unsafe { GetAsyncKeyState(vk as i32) } < 0;
    if code >= 0
        && wparam.0 as u32 == WM_MOUSEWHEEL
        && held(VK_CONTROL.0)
        && held(VK_MENU.0)
        && let Some(w) = APP.get().and_then(|app| app.get_webview_window("main"))
    {
        let grow = (unsafe { *(lparam.0 as *const MSLLHOOKSTRUCT) }.mouseData >> 16) as i16 > 0;
        // Leave the hook at once so the mouse never lags, then resize on the main thread, one step at a time.
        tauri::async_runtime::spawn(async move {
            let target = w.clone();
            let _ = w.run_on_main_thread(move || {
                let _ = resize(&target, grow);
            });
        });
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn act(w: &WebviewWindow, action: Action) -> tauri::Result<()> {
    match action {
        Action::Play => run(w, "window.__overlay?.play()".into()),
        Action::Back => run(w, "window.__overlay?.seek(-10)".into()),
        Action::Forward => run(w, "window.__overlay?.seek(10)".into()),
        Action::Skip => {
            skip_ad(w)?;
            press(w, "skip", |s| &s.skip)
        }
        Action::Next => press(w, "next", |s| &s.next),
        Action::Pin => toggle_pin(w),
        Action::Grow => resize(w, true),
        Action::Shrink => resize(w, false),
        Action::Fade => fade(w, -FADE),
        Action::Unfade => fade(w, FADE),
        Action::SnapLeft => snap(w, Edge::Left),
        Action::SnapRight => snap(w, Edge::Right),
        Action::SnapTop => snap(w, Edge::Top),
        Action::SnapBottom => snap(w, Edge::Bottom),
        Action::NudgeLeft => nudge(w, -NUDGE, 0),
        Action::NudgeRight => nudge(w, NUDGE, 0),
        Action::NudgeUp => nudge(w, 0, -NUDGE),
        Action::NudgeDown => nudge(w, 0, NUDGE),
    }
}

/// Repeats the action until `turn` changes (key released or pressed again) or its shortcut is unregistered.
fn repeat(w: WebviewWindow, action: Action, turn: &Arc<AtomicU32>) {
    let (mine, turn) = (turn.load(Ordering::Relaxed), Arc::downgrade(turn));
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        while turn.upgrade().is_some_and(|t| t.load(Ordering::Relaxed) == mine) && act(&w, action).is_ok() {
            std::thread::sleep(Duration::from_millis(30));
        }
    });
}

fn register(app: &AppHandle, key: &str, action: Action) -> bool {
    // Windows reports a held shortcut only once, so holding is repeated here.
    let repeats = matches!(action, Action::NudgeLeft | Action::NudgeRight | Action::NudgeUp | Action::NudgeDown);
    let turn = Arc::new(AtomicU32::new(0));
    app.global_shortcut()
        .on_shortcut(key, move |app, _, event| {
            turn.fetch_add(1, Ordering::Relaxed);
            if event.state == ShortcutState::Pressed
                && let Some(w) = app.get_webview_window("main")
            {
                if let Err(e) = act(&w, action) {
                    eprintln!("shortcut failed: {e}");
                }
                if repeats {
                    repeat(w, action, &turn);
                }
            }
        })
        .is_ok()
}

/// Makes the registered shortcuts match the saved ones; the title names those another program holds.
fn register_keys(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
    let mut taken = app.state::<Keys>().list();
    taken.retain(|b| !register(app, &b.key, b.action));
    let taken: Vec<_> = taken.iter().map(|b| b.key.replace("Key", "").replace("Arrow", "").replace("Comma", "<").replace("Period", ">")).collect();
    let title = if taken.is_empty() {
        TITLE.to_string()
    } else {
        format!("{TITLE} - 다른 프로그램이 쓰는 단축키: {}", taken.join(", "))
    };
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(&title);
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            sites,
            add_site,
            remove_site,
            order_sites,
            open_settings,
            keys,
            pause_keys,
            add_key,
            remove_key,
            reset_keys,
            auto_next,
            set_auto_next,
            check_update,
            install_update
        ])
        .setup(|app| {
            let sites = Sites::load(app.path().app_config_dir()?.join("sites.json"))?;
            let menu = site_menu(app.handle(), &sites.list())?;
            app.manage(sites);
            app.manage(Keys::load(app.path().app_config_dir()?.join("keys.json"))?);
            if let Some(on) = store::load(&app.path().app_config_dir()?.join(AUTO_NEXT_FILE))? {
                AUTO_NEXT.store(on, Ordering::Relaxed);
            }
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(TITLE)
                .inner_size(960.0, 540.0)
                .always_on_top(true)
                .visible(false)
                .browser_extensions_enabled(true)
                .menu(menu)
                .on_menu_event(|w, event| {
                    if event.id() == SETTINGS {
                        return open_settings_window(w.app_handle().clone(), "sites".into());
                    }
                    if let (Some(w), Ok(url)) = (w.get_webview_window("main"), event.id().as_ref().parse()) {
                        let _ = w.eval("__overlay.loading()");
                        let _ = w.navigate(url);
                    }
                })
                .initialization_script_for_all_frames(include_str!("overlay.js"))
                .on_page_load(|w, payload| {
                    if payload.event() != PageLoadEvent::Finished {
                        // By address, not by menu entry: the start page's links and redirects come through here too.
                        if let Err(e) = set_shorts(&w, is_shorts(payload.url())) {
                            eprintln!("window shape not changed: {e}");
                        }
                        return;
                    }
                    let _ = send_auto_next(&w);
                    if PINNED.load(Ordering::Relaxed) {
                        let _ = w.eval("__overlay.pin(true)");
                    }
                    let (app, page) = (w.app_handle().clone(), payload.url().clone());
                    let _ = w.eval_with_callback(ICON, move |icon| {
                        let icon: String = serde_json::from_str(&icon).unwrap_or_default();
                        if let Err(e) = app.state::<Sites>().learn_icon(&page, &icon) {
                            eprintln!("icon not saved: {e}");
                        }
                    });
                })
                .build()?;
            // Tauri shows the window afterwards, so that its own state stays right.
            if let Err(e) = restore_place(&window, SW_HIDE) {
                eprintln!("window place not restored: {e}");
            }
            window.show()?;
            let w = window.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { .. } = event {
                    save_place(&w);
                }
            });
            track_frames(&window)?;
            save_passwords(&window)?;
            load_naver_extension(&window)?;
            keep_fullscreen_inside(&window)?;
            let main = window.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::Resized(_) = event {
                    let _ = keep_opacity(&main);
                }
            });

            let app = app.handle();
            let _ = APP.set(app.clone());
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0)? };
            register_keys(app);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running overlay-player")
        .run(|app, event| {
            // Windows shutting down skips CloseRequested; after a normal close the window is already gone.
            if let RunEvent::Exit = event
                && let Some(w) = app.get_webview_window("main")
            {
                save_place(&w);
            }
        });
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{Edge, NAVER_EXTENSION, faded, naver_extension, portrait, resized, snapped, trimmed};

    #[test]
    fn naver_plugin_is_found_in_any_profile_but_only_when_complete() {
        let edge = std::env::temp_dir().join(format!("overlay-edge-{}", std::process::id()));
        let version = |profile: &str| edge.join(profile).join("Extensions").join(NAVER_EXTENSION).join("1.0_0");
        assert_eq!(naver_extension(&edge), None);
        fs::create_dir_all(version("Default")).unwrap();
        assert_eq!(naver_extension(&edge), None);
        fs::create_dir_all(version("Profile 1")).unwrap();
        fs::write(version("Profile 1").join("manifest.json"), "{}").unwrap();
        assert_eq!(naver_extension(&edge), Some(version("Profile 1")));
        fs::remove_dir_all(edge).unwrap();
    }

    #[test]
    fn wheel_keeps_center_and_aspect() {
        assert_eq!(resized((100, 100, 900, 550), true), (60, 78, 880, 495));
        assert_eq!(resized((100, 100, 900, 550), false), (136, 121, 727, 408));
    }

    #[test]
    fn shrink_stops_at_minimum_width() {
        assert_eq!(resized((0, 0, 200, 112), false), (0, 0, 200, 112));
    }

    #[test]
    fn shorts_window_is_upright_and_stays_on_its_monitor() {
        let area = (1920, 0, 3840, 1032);
        assert_eq!(portrait((2400, 200, 3360, 740), area), (2610, 0, 3150, 960));
        // Wider than the monitor is tall, in a corner, and too small for the page.
        assert_eq!(portrait((1920, 0, 3520, 900), area), (2430, 0, 3010, 1032));
        assert_eq!(portrait((3440, 807, 3840, 1032), area), (3460, 392, 3820, 1032));
        assert_eq!(portrait((3740, 0, 3940, 112), area), (3480, 0, 3840, 640));
    }

    #[test]
    fn pinned_shorts_window_loses_its_bars() {
        assert_eq!(trimmed((100, 100, 634, 805)), (169, 100, 396, 705));
        assert_eq!(trimmed((0, 0, 360, 800)), (0, 80, 360, 640));
        assert_eq!(trimmed((10, 20, 460, 820)), (10, 20, 450, 800));
    }

    #[test]
    fn fading_stops_while_still_visible() {
        assert_eq!(faded(100, -10), 90);
        assert_eq!(faded(100, 10), 100);
        assert_eq!(faded(20, -10), 20);
    }

    #[test]
    fn arrows_snap_to_that_edge_of_that_monitor() {
        let (rect, area) = ((2000, 100, 2800, 550), (1920, 0, 3840, 1040));
        assert_eq!(snapped(rect, area, Edge::Left), (1920, 100));
        assert_eq!(snapped(rect, area, Edge::Right), (3040, 100));
        assert_eq!(snapped(rect, area, Edge::Top), (2000, 0));
        assert_eq!(snapped(rect, area, Edge::Bottom), (2000, 590));
    }
}
