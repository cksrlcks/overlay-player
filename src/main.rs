#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sites;

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use sites::{Site, Sites, site_for};
use tauri::menu::{Menu, MenuBuilder};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_4, ICoreWebView2Frame, ICoreWebView2Frame2, ICoreWebView2Frame7, ICoreWebView2Settings4,
};
use webview2_com::{ExecuteScriptCompletedHandler, FrameChildFrameCreatedEventHandler, FrameCreatedEventHandler};
use windows::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetWindowRect, MSLLHOOKSTRUCT, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, SetWindowsHookExW,
    WH_MOUSE_LL, WM_MOUSEWHEEL,
};
use windows::core::{BOOL, HSTRING, Interface};

const TITLE: &str = "오버레이 플레이어";
const SITES: [(&str, &str); 3] = [
    ("https://www.netflix.com/browse", "넷플릭스"),
    ("https://www.youtube.com/", "유튜브"),
    ("https://www.coupangplay.com/", "쿠팡플레이"),
];
/// Bundled pages.
const HOME: &str = "http://tauri.localhost/";
const SETTINGS: &str = "http://tauri.localhost/settings.html";
/// Address of the page's logo; the touch icon is the large one.
const ICON: &str = r#"(document.querySelector('link[rel~="apple-touch-icon"]') ?? document.querySelector('link[rel~="icon"]'))?.href ?? ''"#;

const MIN_WIDTH: i32 = 200;
const NUDGE: i32 = 10;

static PINNED: AtomicBool = AtomicBool::new(false);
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

/// Presses the player's button in the page and in every iframe, by the user's text if this site has one.
fn press(w: &WebviewWindow, button: &str, text: fn(&Site) -> &String) -> tauri::Result<()> {
    let sites = w.state::<Sites>().list();
    let text = site_for(&sites, &w.url()?).map(text).cloned().unwrap_or_default();
    let js = format!("window.__overlay?.{button}({})", serde_json::to_string(&text)?);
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

fn site_menu(app: &AppHandle, added: &[Site]) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = SITES.iter().fold(MenuBuilder::new(app).text(HOME, "홈"), |m, (url, name)| m.text(*url, *name));
    // A single & would underline the next letter instead of showing.
    let menu = added.iter().fold(menu, |m, s| m.text(&s.url, s.name.replace('&', "&&")));
    menu.text(SETTINGS, "설정").build()
}

fn show_in_menu(w: &WebviewWindow, sites: Vec<Site>) -> Result<Vec<Site>, String> {
    site_menu(w.app_handle(), &sites).and_then(|menu| w.set_menu(menu)).map_err(|e| e.to_string())?;
    Ok(sites)
}

// Tauri lets only the bundled pages call these; the sites themselves are refused.
#[tauri::command]
fn sites(sites: State<Sites>) -> Vec<Site> {
    sites.list()
}

#[tauri::command]
fn add_site(window: WebviewWindow, sites: State<Sites>, site: Site) -> Result<Vec<Site>, String> {
    show_in_menu(&window, sites.add(site)?)
}

#[tauri::command]
fn remove_site(window: WebviewWindow, sites: State<Sites>, url: String) -> Result<Vec<Site>, String> {
    show_in_menu(&window, sites.remove(&url)?)
}

/// Pinned = borderless, video only, mouse goes to the game underneath.
fn toggle_pin(w: &WebviewWindow) -> tauri::Result<()> {
    let on = !PINNED.fetch_xor(true, Ordering::Relaxed);
    if on { w.hide_menu()? } else { w.show_menu()? }
    w.set_decorations(!on)?;
    w.set_ignore_cursor_events(on)?;
    w.eval(format!("__overlay.pin({on})"))
}

/// New (x, y, width, height) after one wheel step: 10% per step, aspect and center kept.
fn resized((l, t, r, b): (i32, i32, i32, i32), grow: bool) -> (i32, i32, i32, i32) {
    let (w, h) = (r - l, b - t);
    let nw = (if grow { w * 11 / 10 } else { w * 10 / 11 }).max(MIN_WIDTH.min(w));
    let nh = nw * h / w.max(1);
    (l - (nw - w) / 2, t - (nh - h) / 2, nw, nh)
}

fn resize(w: &WebviewWindow, grow: bool) -> tauri::Result<()> {
    let hwnd = w.hwnd()?;
    let mut rc = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut rc).is_ok() {
            let (x, y, w, h) = resized((rc.left, rc.top, rc.right, rc.bottom), grow);
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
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

fn register(app: &AppHandle, keys: &str, action: fn(&WebviewWindow) -> tauri::Result<()>) -> bool {
    app.global_shortcut()
        .on_shortcut(keys, move |app, _, event| {
            if event.state == ShortcutState::Pressed
                && let Some(w) = app.get_webview_window("main")
                && let Err(e) = action(&w)
            {
                eprintln!("shortcut failed: {e}");
            }
        })
        .is_ok()
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![sites, add_site, remove_site])
        .setup(|app| {
            let sites = Sites::load(app.path().app_config_dir()?.join("sites.json"))?;
            let menu = site_menu(app.handle(), &sites.list())?;
            app.manage(sites);
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(TITLE)
                .inner_size(960.0, 540.0)
                .always_on_top(true)
                .menu(menu)
                .on_menu_event(|w, event| {
                    if let (Some(w), Ok(url)) = (w.get_webview_window("main"), event.id().as_ref().parse()) {
                        let _ = w.eval("__overlay.loading()");
                        let _ = w.navigate(url);
                    }
                })
                .initialization_script_for_all_frames(include_str!("overlay.js"))
                .on_page_load(|w, payload| {
                    if payload.event() != PageLoadEvent::Finished {
                        return;
                    }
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
            track_frames(&window)?;
            save_passwords(&window)?;

            let app = app.handle();
            let _ = APP.set(app.clone());
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0)? };
            let taken: Vec<_> = [
                ("Ctrl+Alt+L", register(app, "Ctrl+Alt+L", toggle_pin)),
                ("Ctrl+Alt+N", register(app, "Ctrl+Alt+N", |w| press(w, "next", |s| &s.next))),
                ("Ctrl+Alt+S", register(app, "Ctrl+Alt+S", |w| press(w, "skip", |s| &s.skip))),
                ("Ctrl+Alt+Left", register(app, "Ctrl+Alt+Left", |w| snap(w, Edge::Left))),
                ("Ctrl+Alt+Right", register(app, "Ctrl+Alt+Right", |w| snap(w, Edge::Right))),
                ("Ctrl+Alt+Up", register(app, "Ctrl+Alt+Up", |w| snap(w, Edge::Top))),
                ("Ctrl+Alt+Down", register(app, "Ctrl+Alt+Down", |w| snap(w, Edge::Bottom))),
                ("Ctrl+Alt+Shift+Left", register(app, "Ctrl+Alt+Shift+Left", |w| nudge(w, -NUDGE, 0))),
                ("Ctrl+Alt+Shift+Right", register(app, "Ctrl+Alt+Shift+Right", |w| nudge(w, NUDGE, 0))),
                ("Ctrl+Alt+Shift+Up", register(app, "Ctrl+Alt+Shift+Up", |w| nudge(w, 0, -NUDGE))),
                ("Ctrl+Alt+Shift+Down", register(app, "Ctrl+Alt+Shift+Down", |w| nudge(w, 0, NUDGE))),
            ]
            .into_iter()
            .filter_map(|(keys, ok)| (!ok).then_some(keys))
            .collect();
            if !taken.is_empty() {
                window.set_title(&format!("{TITLE} - 다른 프로그램이 쓰는 단축키: {}", taken.join(", ")))?;
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running overlay-player");
}

#[cfg(test)]
mod tests {
    use super::{Edge, resized, snapped};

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
    fn arrows_snap_to_that_edge_of_that_monitor() {
        let (rect, area) = ((2000, 100, 2800, 550), (1920, 0, 3840, 1040));
        assert_eq!(snapped(rect, area, Edge::Left), (1920, 100));
        assert_eq!(snapped(rect, area, Edge::Right), (3040, 100));
        assert_eq!(snapped(rect, area, Edge::Top), (2000, 0));
        assert_eq!(snapped(rect, area, Edge::Bottom), (2000, 590));
    }
}
