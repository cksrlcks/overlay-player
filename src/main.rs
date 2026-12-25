#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::MenuBuilder;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetWindowRect, MSLLHOOKSTRUCT, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, SetWindowsHookExW,
    WH_MOUSE_LL, WM_MOUSEWHEEL,
};

const TITLE: &str = "오버레이 플레이어";
const SITES: [(&str, &str); 3] = [
    ("https://www.netflix.com/browse", "넷플릭스"),
    ("https://www.youtube.com/", "유튜브"),
    ("https://www.coupangplay.com/", "쿠팡플레이"),
];

const MIN_WIDTH: i32 = 200;
const NUDGE: i32 = 10;

static PINNED: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AppHandle> = OnceLock::new();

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
        .setup(|app| {
            let menu = SITES.iter().fold(MenuBuilder::new(app), |m, (url, name)| m.text(*url, *name)).build()?;
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(TITLE)
                .inner_size(960.0, 540.0)
                .always_on_top(true)
                .menu(menu)
                .on_menu_event(|w, event| {
                    if let (Some(w), Ok(url)) = (w.get_webview_window("main"), event.id().as_ref().parse()) {
                        let _ = w.navigate(url);
                    }
                })
                .initialization_script(include_str!("overlay.js"))
                .on_page_load(|w, payload| {
                    if payload.event() == PageLoadEvent::Finished && PINNED.load(Ordering::Relaxed) {
                        let _ = w.eval("__overlay.pin(true)");
                    }
                })
                .build()?;

            let app = app.handle();
            let _ = APP.set(app.clone());
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0)? };
            let taken: Vec<_> = [
                ("Ctrl+Alt+L", register(app, "Ctrl+Alt+L", toggle_pin)),
                ("Ctrl+Alt+N", register(app, "Ctrl+Alt+N", |w| w.eval("__overlay.next()"))),
                ("Ctrl+Alt+S", register(app, "Ctrl+Alt+S", |w| w.eval("__overlay.skip()"))),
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
