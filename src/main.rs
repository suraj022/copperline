#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod autodesk;
mod models3d;
mod region;
mod blocks;
mod board;
mod drag;
mod cam;
mod camjob;
mod check;
mod dxf;
mod edit;
mod extra;
mod fb;
mod font;
mod geom;
mod libedit;
mod library;
mod model;
mod nets;
mod optimize;
mod pour;
mod prefs;
mod print;
mod rats;
mod route;
mod scene;
mod script;
mod snap;
mod step;
#[cfg(test)]
mod tests;
mod three;
mod tools;
mod update;
mod xml;

use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

struct Shared(Mutex<app::App>);

#[derive(Clone, Default)]
struct Launch {
    screenshot: Option<PathBuf>,
    open: Option<String>,
    view: Option<String>,
    script: Option<PathBuf>,
}

struct Shot {
    path: Option<PathBuf>,
    taken: AtomicBool,
}

#[tauri::command(async)]
fn call(state: State<Shared>, cmd: String, args: Value) -> Result<Value, String> {
    let mut app = state.0.lock().unwrap_or_else(|e| e.into_inner());
    // The board check takes a while and runs after every change: it works on a
    // copy, so that the drawing stays usable meanwhile.
    if cmd == "drc" {
        let board = app.board_copy()?;
        drop(app);
        return Ok(json!(check::approvals(&board, check::drc(&board))));
    }
    app.call(&cmd, &args)
}

#[tauri::command]
fn startup(launch: State<Launch>) -> Value {
    // The script hook exists only in development builds, for testing clicks.
    let script = if cfg!(debug_assertions) {
        launch.script.as_ref().and_then(|p| std::fs::read_to_string(p).ok())
    } else {
        None
    };
    json!({"screenshot": launch.screenshot.is_some(), "open": launch.open, "view": launch.view, "script": script, "version": update::VERSION})
}

#[tauri::command]
fn log(message: String) {
    eprintln!("window: {message}");
}

#[tauri::command(async)]
fn pick_path(app: AppHandle, kind: String, name: String) -> Option<String> {
    let d = app.dialog().file();
    let picked = match kind.as_str() {
        "open" => d.add_filter("Schematics, boards and libraries", &["sch", "brd", "lbr"]).blocking_pick_file(),
        "library" => d.add_filter("Part library", &["lbr"]).blocking_pick_file(),
        "library-save" => d.add_filter("Part library", &["lbr"]).set_file_name(&name).blocking_save_file(),
        "script" => d.add_filter("Command script", &["scr"]).blocking_pick_file(),
        "rules" => d.add_filter("Design rules", &["dru"]).blocking_pick_file(),
        "file-save" => d.set_file_name(&name).blocking_save_file(),
        "save" => d.add_filter("Schematic / board", &["sch", "brd"]).set_file_name(&name).blocking_save_file(),
        "image" => d.add_filter("PNG image", &["png"]).set_file_name(&name).blocking_save_file(),
        "folder" => d.blocking_pick_folder(),
        "zip" => d.add_filter("Zip file", &["zip"]).set_file_name(&name).blocking_save_file(),
        "cam" => d.add_filter("CAM job", &["cam", "CAM"]).blocking_pick_file(),
        "dxf" => d.add_filter("DXF drawing", &["dxf"]).set_file_name(&name).blocking_save_file(),
        "step" => d.add_filter("STEP 3D model", &["step", "stp"]).set_file_name(&name).blocking_save_file(),
        "stepopen" => d.add_filter("STEP 3D model", &["step", "stp", "STEP", "STP"]).blocking_pick_file(),
        "dxfopen" => d.add_filter("DXF drawing", &["dxf", "DXF"]).blocking_pick_file(),
        _ => None,
    };
    picked.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into())
}

/// Opens a web address in the person's own browser.
fn open_in_browser(address: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let opener = "xdg-open";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(target_os = "windows")]
    let opener = "explorer";
    std::process::Command::new(opener).arg(address).spawn().map(|_| ()).map_err(|e| format!("Could not open your browser: {e}"))
}

#[tauri::command(async)]
fn latest_release() -> Result<Value, String> {
    update::check()
}

#[tauri::command(async)]
fn open_releases() -> Result<(), String> {
    open_in_browser(update::PAGE)
}

const SIGNIN: &str = "autodesk";

/// The session cookies the sign-in window holds, if it is open.
fn session(app: &AppHandle) -> Option<autodesk::Client> {
    let window = app.get_webview_window(SIGNIN)?;
    let url = autodesk::server().parse().ok()?;
    let cookies = window.cookies_for_url(url).ok()?;
    let cookies = cookies.iter().map(|c| (c.name().to_string(), c.value().to_string())).collect();
    Some(autodesk::Client::new(autodesk::server(), autodesk::site(), cookies))
}

/// Which sign-in is being waited for; a newer one takes over from an older.
static SIGNIN_ROUND: AtomicU64 = AtomicU64::new(0);

/// Opens Autodesk's own sign-in page. The window keeps nothing on disk, has no
/// way to reach this program's commands, and is hidden once signed in.
#[tauri::command(async)]
fn autodesk_signin(app: AppHandle) -> Result<(), String> {
    let round = SIGNIN_ROUND.fetch_add(1, Ordering::SeqCst) + 1;
    let url = autodesk::login_url().parse().map_err(|_| "The sign-in address is not valid")?;
    let failed = |e: tauri::Error| format!("Could not open the sign-in window: {e}");
    // A window left from an earlier sign-in is used again.
    if let Some(open) = app.get_webview_window(SIGNIN) {
        open.navigate(url).map_err(failed)?;
        open.show().map_err(failed)?;
        let _ = open.set_focus();
    } else {
        WebviewWindowBuilder::new(&app, SIGNIN, WebviewUrl::External(url))
            .title("Sign in to Autodesk")
            .inner_size(520.0, 720.0)
            .incognito(true)
            .build()
            .map_err(failed)?;
    }
    std::thread::spawn(move || watch_signin(app, round));
    Ok(())
}

/// Waits for the sign-in to take. library.io's return page moves on at once,
/// so no one address says it is done: the session itself is asked, once the
/// window is back on library.io.
fn watch_signin(app: AppHandle, round: u64) {
    let site = format!("{}/", autodesk::site());
    let mut refused = 0;
    loop {
        std::thread::sleep(Duration::from_millis(700));
        if SIGNIN_ROUND.load(Ordering::SeqCst) != round {
            return;
        }
        // Closed by the person.
        let Some(window) = app.get_webview_window(SIGNIN) else { return };
        // Nothing to ask while they are still on Autodesk's pages.
        if !window.url().is_ok_and(|u| u.as_str().starts_with(&site)) {
            continue;
        }
        let main = app.get_webview_window("main");
        if session(&app).is_some_and(|mut s| s.signed_in()) {
            let _ = window.hide();
            if let Some(main) = main {
                let _ = main.eval("autodeskSignedIn()");
            }
            return;
        }
        refused += 1;
        if refused == 10 {
            if let Some(main) = main {
                let _ = main.eval("toast('library.io has not accepted the sign-in yet. Close that window and try again.', true)");
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[tauri::command(async)]
fn autodesk_signed_in(app: AppHandle) -> bool {
    session(&app).is_some_and(|mut s| s.signed_in())
}

/// Closing the window forgets the session, which was never written to disk.
#[tauri::command(async)]
fn autodesk_signout(app: AppHandle) {
    if let Some(w) = app.get_webview_window(SIGNIN) {
        let _ = w.destroy();
    }
}

/// Tells the window how much of a model has arrived, a few times a second.
fn report_bytes(app: AppHandle) -> Box<dyn FnMut(u64, u64) + Send> {
    let mut told: Option<std::time::Instant> = None;
    Box::new(move |got, total| {
        if got != total && told.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        told = Some(std::time::Instant::now());
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.eval(format!("modelBytes({got}, {total})"));
        }
    })
}

/// Fetches every model the board names and this computer does not have yet.
#[tauri::command(async)]
fn autodesk_fetch(app: AppHandle, state: State<Shared>) -> Result<Value, String> {
    let (wanted, cache) = {
        let design = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let cache = design.data.join("models3d");
        (autodesk::wanted(design.project.doc(edit::View::Brd)?.body()), cache)
    };
    let mut client = session(&app).ok_or("Sign in to Autodesk first")?;
    client.progress = Some(report_bytes(app.clone()));
    let todo: Vec<_> = wanted.iter().filter(|p| !p.0.file(&cache).exists()).collect();
    let (mut got, mut none, mut failed) = (0, vec![], vec![]);
    for (i, (package, _)) in todo.iter().enumerate() {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.eval(format!("modelProgress({}, {}, {})", i + 1, todo.len(), json!(package.name)));
        }
        match client.fetch(package, &cache) {
            Ok(true) => got += 1,
            Ok(false) => none.push(package.name.clone()),
            Err(autodesk::Failure::SignedOut) if !client.signed_in() => return Err("Autodesk has signed you out; sign in again".into()),
            Err(why) => {
                let why = match why {
                    autodesk::Failure::SignedOut => "library.io does not let your account download it".to_string(),
                    other => other.to_string(),
                };
                failed.push(format!("{}: {why}", package.name));
                // The same trouble with every model is not worth repeating.
                if got == 0 && failed.len() >= 3 {
                    break;
                }
            }
        }
    }
    Ok(json!({"got": got, "none": none, "failed": failed}))
}

/// Searches library.io's public 3D models; no sign-in is needed to look.
#[tauri::command(async)]
fn library_search(words: String, start: u64) -> Result<autodesk::Found, String> {
    let mut client = autodesk::Client::new(autodesk::server(), autodesk::site(), vec![]);
    client.search(&words, start).map_err(|e| e.to_string())
}

/// Downloads one model found by searching and puts it on a part's footprint.
/// False when a sign-in is needed first.
#[tauri::command(async)]
fn library_use(app: AppHandle, state: State<Shared>, part: String, id: String, name: String) -> Result<bool, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("That is not a model".into());
    }
    // The design is not held while the model is fetched.
    let (footprint, own) = {
        let design = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let brd = design.project.doc(edit::View::Brd)?.body();
        let element = brd.named("elements", &part).ok_or("There is no such part on the board")?;
        (models3d::footprint(element), design.models().own)
    };
    let Some(mut client) = session(&app) else { return Ok(false) };
    client.progress = Some(report_bytes(app.clone()));
    let body = match client.model(&id) {
        Ok(body) => body,
        // library.io refuses a model the same way it refuses a stranger.
        Err(autodesk::Failure::SignedOut) if client.signed_in() => return Err("library.io does not let your account download this model. Try another one.".into()),
        Err(autodesk::Failure::SignedOut) => return Ok(false),
        Err(why) => return Err(why.to_string()),
    };
    models3d::keep(&own, &footprint, &body, name.chars().take(80).collect(), true)?;
    Ok(true)
}

const SNAP: &str = "snapeda";

/// The part the next model downloaded from SnapEDA goes on: its name and its
/// footprint.
#[derive(Default)]
struct SnapTarget(Mutex<Option<(String, String)>>);

/// Shows a message in the design window, brings it forward so that it is seen,
/// and draws the 3D view anew.
fn tell(app: &AppHandle, message: &str, bad: bool) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.eval(format!("snapedaDone({}, {bad})", json!(message)));
        let _ = main.set_focus();
    }
}

/// A site may send a file without calling it a download. The web view then
/// drops it, or shows it as text, and no download ever starts. So anything the
/// page itself goes to that is a model, an archive or nothing it can show is
/// taken as a download.
#[cfg(target_os = "linux")]
fn save_what_cannot_be_shown(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| {
        use gtk::glib::prelude::Cast;
        use webkit2gtk::{PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, URIResponseExt, WebViewExt};
        webview.inner().connect_decide_policy(|_, decision, kind| {
            if kind != PolicyDecisionType::Response {
                return false;
            }
            let Some(answer) = decision.downcast_ref::<ResponsePolicyDecision>() else { return false };
            let Some(response) = answer.response() else { return false };
            let file = response.uri().is_some_and(|u| snap::is_file_address(&u));
            // In frames inside the page, adverts among them, only those files count.
            let shown = answer.is_mime_type_supported() || !answer.is_main_frame_main_resource();
            if !(200..300).contains(&response.status_code()) || shown && !file {
                return false;
            }
            decision.download();
            true
        });
    });
}

/// Moves a download that is not a model to the person's Downloads folder, under
/// a name nothing there has yet.
fn to_downloads(app: &AppHandle, from: &std::path::Path) -> Option<PathBuf> {
    let folder = app.path().download_dir().ok()?;
    let name = from.file_name()?.to_string_lossy().into_owned();
    let mut to = folder.join(&name);
    for n in 1.. {
        if !to.exists() {
            break;
        }
        to = folder.join(format!("{n}-{name}"));
    }
    if std::fs::rename(from, &to).is_err() {
        std::fs::copy(from, &to).ok()?;
        let _ = std::fs::remove_file(from);
    }
    Some(to)
}

/// A download has finished in the SnapEDA window.
fn snap_arrived(app: AppHandle, file: PathBuf) {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let found = match std::fs::metadata(&file) {
        Ok(m) if m.len() <= snap::LIMIT => std::fs::read(&file).map_err(|e| e.to_string()).and_then(|body| snap::step_in(&name, body)),
        Ok(_) => Ok(None),
        Err(e) => Err(format!("Could not read the download: {e}")),
    };
    let target = app.state::<SnapTarget>().0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match (found, target) {
        (Ok(Some((model, body))), Some((part, footprint))) => {
            let own = app.state::<Shared>().0.lock().unwrap_or_else(|e| e.into_inner()).models().own;
            match models3d::keep_from_snapeda(&own, &footprint, &body, model.chars().take(80).collect()) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&file);
                    if let Some(w) = app.get_webview_window(SNAP) {
                        let _ = w.hide();
                    }
                    tell(&app, &format!("{model} is now on {part}’s footprint. If it sits wrong, use Move, Turn or “Centre on footprint”."), false);
                }
                Err(e) => tell(&app, &e, true),
            }
        }
        (found, _) => {
            let kept = to_downloads(&app, &file).map(|p| format!(" It is saved as {}.", p.display())).unwrap_or_default();
            let why = found.err().unwrap_or_else(|| "That download has no STEP file in it; choose the 3D model (STEP) on SnapEDA.".into());
            tell(&app, &format!("{why}{kept}"), true);
        }
    }
}

/// Opens SnapEDA's search for a part, in a window of its own or in the
/// person's browser. In the window, a downloaded model goes onto the part.
#[tauri::command(async)]
fn snapeda_open(app: AppHandle, state: State<Shared>, part: String, words: String, browser: bool) -> Result<(), String> {
    let mut address = snap::search_url(&words);
    // Test runs use a page of their own in place of the site.
    if let Some(stand_in) = std::env::var("COPPERLINE_SNAPEDA_URL").ok().filter(|_| cfg!(debug_assertions)) {
        address = stand_in;
    }
    if browser {
        return open_in_browser(&address);
    }
    let (footprint, data) = {
        let design = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let brd = design.project.doc(edit::View::Brd)?.body();
        let element = brd.named("elements", &part).ok_or("There is no such part on the board")?;
        (models3d::footprint(element), design.data.join("snapeda"))
    };
    *app.state::<SnapTarget>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some((part.clone(), footprint));
    let url: tauri::Url = address.parse().map_err(|_| "Those words cannot be searched for")?;
    let failed = |e: tauri::Error| format!("Could not open the SnapEDA window: {e}");
    let title = format!("SnapEDA: a model for {part}");
    if let Some(open) = app.get_webview_window(SNAP) {
        open.navigate(url).map_err(failed)?;
        let _ = open.set_title(&title);
        open.show().map_err(failed)?;
        let _ = open.set_focus();
        return Ok(());
    }
    let incoming = data.join("incoming");
    let handle = app.clone();
    let window = WebviewWindowBuilder::new(&app, SNAP, WebviewUrl::External(url))
        .title(title)
        .inner_size(1100.0, 820.0)
        // Its own store, so that signing in there lasts.
        .data_directory(data.join("session"))
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Allow)
        .on_download(move |_, event| {
            match event {
                tauri::webview::DownloadEvent::Requested { destination, .. } => {
                    let name = destination.file_name().map(|n| n.to_owned()).unwrap_or_else(|| "download".into());
                    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros());
                    let folder = incoming.join(stamp.to_string());
                    if std::fs::create_dir_all(&folder).is_err() {
                        return false;
                    }
                    *destination = folder.join(name);
                }
                tauri::webview::DownloadEvent::Finished { path, success, .. } => {
                    let app = handle.clone();
                    match path.filter(|_| success) {
                        Some(path) => {
                            std::thread::spawn(move || snap_arrived(app, path));
                        }
                        None => tell(&app, "The download from SnapEDA did not finish. Try it again.", true),
                    }
                }
                _ => {}
            }
            true
        })
        .build()
        .map_err(failed)?;
    #[cfg(target_os = "linux")]
    save_what_cannot_be_shown(&window);
    #[cfg(not(target_os = "linux"))]
    let _ = window;
    Ok(())
}

/// Saves a picture the window drew (base64 PNG).
#[tauri::command(async)]
fn write_image(path: String, data: String) -> Result<(), String> {
    let table = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for v in data.bytes().filter_map(table) {
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    let path = PathBuf::from(path).with_extension("png");
    std::fs::write(path, out).map_err(|e| e.to_string())
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// Saves the window's picture and leaves.
fn take_screenshot(app: &AppHandle) {
    let shot = app.state::<Shot>();
    let Some(path) = shot.path.clone() else { return };
    if shot.taken.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(window) = app.get_webview_window("main") else { return };
    let handle = app.clone();
    #[cfg(target_os = "linux")]
    let result = window.with_webview(move |view| {
        use webkit2gtk::WebViewExt;
        let done = handle.clone();
        view.inner().snapshot(
            webkit2gtk::SnapshotRegion::Visible,
            webkit2gtk::SnapshotOptions::NONE,
            None::<&webkit2gtk::gio::Cancellable>,
            move |surface| {
                let saved = surface.map_err(|e| e.to_string()).and_then(|s| {
                    if let Some(dir) = path.parent() {
                        let _ = std::fs::create_dir_all(dir);
                    }
                    let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
                    s.write_to_png(&mut file).map_err(|e| e.to_string())
                });
                match saved {
                    Ok(()) => done.exit(0),
                    Err(e) => {
                        eprintln!("screenshot failed: {e}");
                        done.exit(1);
                    }
                }
            },
        );
    });
    #[cfg(not(target_os = "linux"))]
    let result: tauri::Result<()> = {
        let _ = (window, path);
        eprintln!("--screenshot is only available on Linux");
        handle.exit(1);
        Ok(())
    };
    if let Err(e) = result {
        eprintln!("screenshot failed: {e}");
        app.exit(1);
    }
}

#[tauri::command]
fn screenshot_ready(app: AppHandle) {
    take_screenshot(&app);
}

fn parse_args() -> Launch {
    let mut out = Launch::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => out.screenshot = args.next().map(PathBuf::from),
            "--open" => out.open = args.next(),
            "--view" => out.view = args.next(),
            "--script" => out.script = args.next().map(PathBuf::from),
            other if !other.starts_with('-') => out.open = Some(other.to_string()),
            _ => {}
        }
    }
    out
}

/// On Linux the web view's own pinch gesture magnifies the whole window. Take
/// that gesture over and tell the page, which zooms only the drawing.
#[cfg(target_os = "linux")]
fn own_pinch_zoom(window: &tauri::WebviewWindow) {
    let page = window.clone();
    let _ = window.with_webview(move |webview| {
        use gtk::glib::translate::{from_glib_none, ToGlibPtr};
        use gtk::prelude::*;
        let view = webview.inner();
        // Where WebKitGTK keeps its gesture.
        let found = unsafe { view.data::<std::ffi::c_void>("wk-view-zoom-gesture") };
        let Some(raw) = found else {
            eprintln!("pinch: this web view has no zoom gesture to take over");
            return;
        };
        let gesture: gtk::GestureZoom = unsafe { from_glib_none(raw.as_ptr() as *mut gtk::ffi::GtkGestureZoom) };
        let object: *mut gtk::ffi::GtkGestureZoom = gesture.to_glib_none().0;
        unsafe { gtk::glib::gobject_ffi::g_signal_handlers_destroy(object.cast()) };
        let begin = page.clone();
        gesture.connect_begin(move |_, _| {
            let _ = begin.eval("pinchBegin()");
        });
        let change = page.clone();
        gesture.connect_scale_changed(move |g, scale| {
            if let Some((x, y)) = g.bounding_box_center() {
                let _ = change.eval(format!("pinch({scale}, {x}, {y})"));
            }
        });
        // The gesture must stay alive as long as the view does.
        std::mem::forget(gesture);
    });
}

fn main() {
    let launch = parse_args();
    let quiet = launch.screenshot.is_some();
    let shot = Shot { path: launch.screenshot.clone(), taken: AtomicBool::new(false) };
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(launch)
        .manage(shot)
        .manage(SnapTarget::default())
        .invoke_handler(tauri::generate_handler![call, startup, log, pick_path, write_image, quit, screenshot_ready, autodesk_signin, autodesk_signed_in, autodesk_signout, autodesk_fetch, library_search, library_use, snapeda_open, latest_release, open_releases])
        .on_window_event(|window, event| {
            // The sign-in window closes like any window, and never keeps the
            // program running once the design window has gone.
            if window.label() != "main" {
                // Closing SnapEDA only puts it away: a download may still be
                // on its way, and the next search uses the same window.
                if let (SNAP, tauri::WindowEvent::CloseRequested { api, .. }) = (window.label(), event) {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let dirty = window
                    .try_state::<Shared>()
                    .is_some_and(|s| {
                        let app = s.0.lock().unwrap_or_else(|e| e.into_inner());
                        app.project.dirty || app.project.lib_dirty
                    });
                if dirty {
                    api.prevent_close();
                    if let Some(view) = window.get_webview_window(window.label()) {
                        let _ = view.eval("confirmClose()");
                    }
                }
            }
        })
        .setup(move |app| {
            let home = app.path().home_dir().unwrap_or_else(|_| PathBuf::from("."));
            // A picture-taking run keeps its settings and parts out of the person's own.
            let data = if quiet {
                std::env::temp_dir().join("copperline-screenshot")
            } else {
                app.path().app_data_dir().unwrap_or_else(|_| home.join(".copperline"))
            };
            let mut state = app::App::new(data, home);
            if !quiet {
                if let Ok(config) = app.path().app_config_dir() {
                    state.config = config;
                }
            }
            state.models().move_earlier();
            state.reindex();
            app.manage(Shared(Mutex::new(state)));
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Copperline")
                // The page draws its own title bar.
                .decorations(false)
                .inner_size(1360.0, 860.0)
                .min_inner_size(900.0, 600.0)
                .focused(!quiet)
                .build()?;
            #[cfg(target_os = "linux")]
            own_pinch_zoom(&window);
            if quiet {
                // In case the window never reports that it has drawn.
                let handle = app.handle().clone();
                // A test script needs longer than a plain picture.
                let patience = if app.state::<Launch>().script.is_some() { 120 } else { 15 };
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(patience));
                    take_screenshot(&handle);
                    std::thread::sleep(Duration::from_secs(10));
                    eprintln!("screenshot timed out");
                    std::process::exit(1);
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("could not start the app");
}
