#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod display;
mod engine;
mod nvidia;
mod startup;
mod state;

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::Mutex;

use display::{Mode, Scaling};
use engine::{Event, OpenWindow, Wanted};
use state::{Game, State as Levels};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Theme, WebviewUrl, WebviewWindowBuilder};

struct Shared {
    levels: Mutex<Levels>,
    file: PathBuf,
    error: Mutex<Option<&'static str>>,
}

#[derive(Clone, serde::Serialize)]
struct View {
    on: bool,
    base: u8,
    games: Vec<Game>,
    selected: Option<String>,
    never_change_mode: bool,
    startup: bool,
    error: Option<&'static str>,
}

fn view(app: &AppHandle) -> View {
    let shared = app.state::<Shared>();
    let error = *shared.error.lock().unwrap();
    let s = shared.levels.lock().unwrap();
    View {
        on: s.on,
        base: s.base,
        games: s.games.clone(),
        selected: s.selected.clone(),
        never_change_mode: s.never_change_mode,
        startup: startup::enabled(),
        error,
    }
}

/// Cambia los niveles, los guarda y avisa a la ventana si está abierta.
fn update(app: &AppHandle, change: impl FnOnce(&mut Levels)) {
    let shared = app.state::<Shared>();
    {
        let mut levels = shared.levels.lock().unwrap();
        change(&mut levels);
        if let Err(error) = levels.save(&shared.file) {
            eprintln!("No pude guardar: {error}");
        }
    }
    engine::refresh();
    if app.get_webview_window("main").is_some() {
        let _ = app.emit("estado", view(app));
    }
}

#[tauri::command]
fn ready(app: AppHandle) -> View {
    view(&app)
}

#[tauri::command]
fn set_level(app: AppHandle, level: u8, save: bool) {
    if save {
        update(&app, |s| s.set_level(level));
    } else {
        app.state::<Shared>().levels.lock().unwrap().set_level(level);
        engine::refresh();
    }
}

#[tauri::command]
fn toggle(app: AppHandle) {
    update(&app, |s| s.on = !s.on);
}

#[tauri::command]
fn select(app: AppHandle, exe: Option<String>) {
    update(&app, |s| s.selected = exe);
}

#[tauri::command]
fn add_game(app: AppHandle, exe: String, name: String, path: String) {
    update(&app, |s| s.add_game(exe, name, path));
}

/// Elegir el .exe a mano. Es async para no trabar la ventana mientras está abierto.
#[tauri::command(async)]
fn add_file(app: AppHandle) {
    if let Some(path) = engine::pick_exe() {
        let exe = engine::file_name(&path);
        let name = exe.rsplit_once('.').map_or(exe.as_str(), |(name, _)| name).to_string();
        update(&app, |s| s.add_game(exe, name, path));
    }
}

#[tauri::command]
fn set_mode(app: AppHandle, exe: String, mode: Option<Mode>) {
    update(&app, |s| s.set_mode(&exe, mode));
}

#[tauri::command]
fn set_fit(app: AppHandle, exe: String, on: bool) {
    update(&app, |s| s.set_fit(&exe, on));
}

#[tauri::command]
fn set_never_change_mode(app: AppHandle, on: bool) {
    update(&app, |s| s.never_change_mode = on);
}

#[derive(serde::Serialize)]
struct Screen {
    modes: Vec<Mode>,
    normal: Option<Mode>,
    /// Ancho y alto de las que se registraron en el driver.
    custom: Vec<(u32, u32)>,
    /// Solo con NVIDIA se pueden crear.
    can_create: bool,
}

fn main_screen() -> Result<display::Device, String> {
    display::device_of(std::ptr::null_mut()).ok_or_else(|| "No encontré la pantalla.".to_string())
}

#[tauri::command(async)]
fn screen() -> Result<Screen, String> {
    let device = main_screen()?;
    Ok(Screen {
        modes: display::modes(),
        normal: display::normal(&device),
        custom: nvidia::list(&device),
        can_create: nvidia::available(&device),
    })
}

/// Registra la resolución y se la pone al juego, estirada.
#[tauri::command(async)]
fn create_mode(app: AppHandle, exe: String, width: u32, height: u32) -> Result<(), String> {
    let device = main_screen()?;
    let normal = display::normal(&device).ok_or("No pude leer la resolución de Windows.")?;
    if !(640..=normal.width).contains(&width) || !(480..=normal.height).contains(&height) {
        return Err(format!("Usá entre 640 × 480 y {} × {}.", normal.width, normal.height));
    }
    let wanted = Mode { width, height, hz: normal.hz, scaling: Scaling::Stretched };
    if !display::modes().contains(&wanted) {
        let created = nvidia::create(&device, width, height);
        engine::reapply();
        created?;
        if !display::modes().contains(&wanted) {
            let _ = nvidia::delete(&device, width, height);
            return Err(format!("La gráfica guardó {width} × {height}, pero Windows no la ofrece estirada."));
        }
    }
    update(&app, |s| s.set_mode(&exe, Some(wanted)));
    Ok(())
}

#[tauri::command(async)]
fn delete_mode(app: AppHandle, width: u32, height: u32) -> Result<(), String> {
    nvidia::delete(&main_screen()?, width, height)?;
    update(&app, |s| s.forget_mode(width, height));
    Ok(())
}

#[tauri::command]
fn icon(path: String) -> Option<display::Icon> {
    display::icon(&path)
}

#[tauri::command]
fn remove_game(app: AppHandle, exe: String) {
    update(&app, |s| s.remove_game(&exe));
}

#[tauri::command]
fn open_windows() -> Vec<OpenWindow> {
    engine::open_windows()
}

#[tauri::command]
fn set_startup(app: AppHandle, on: bool) {
    if let Err(error) = startup::set(on) {
        eprintln!("No pude cambiar el inicio con Windows: {error}");
    }
    let _ = app.emit("estado", view(&app));
}

/// Crea la ventana o trae al frente la que ya está. Va en otro hilo porque
/// WebView2 se bloquea si se crea dentro de un manejador de eventos.
fn open_window(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.set_focus();
            return;
        }
        let built = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
            .title("PispiVibrance")
            .inner_size(820.0, 560.0)
            .theme(Some(Theme::Dark))
            .background_color(Color(0x1d, 0x1e, 0x20, 0xff))
            .resizable(false)
            .maximizable(false)
            .center()
            .build();
        if let Err(error) = built {
            eprintln!("No pude abrir la ventana: {error}");
        }
    });
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Abrir", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, "toggle", "Prender o apagar", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "quit", "Salir", true, None::<&str>)?;
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().expect("falta el ícono").clone())
        .tooltip("PispiVibrance")
        .menu(&Menu::with_items(app, &[&open, &toggle, &exit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open_window(app),
            "toggle" => update(app, |s| s.on = !s.on),
            // El motor quita el filtro y recién ahí termina la app.
            "quit" => engine::stop(),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                open_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open_window(app)))
        .invoke_handler(tauri::generate_handler![
            ready, set_level, toggle, select, add_game, add_file, remove_game, open_windows, set_startup,
            set_mode, set_fit, set_never_change_mode, screen, create_mode, delete_mode, icon
        ])
        .setup(|app| {
            let file = app.path().app_config_dir()?.join("niveles.json");
            app.manage(Shared {
                levels: Mutex::new(Levels::load(&file)),
                file,
                error: Mutex::new(None),
            });
            build_tray(app.handle())?;

            let (ready, wait) = channel();
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                engine::run(
                    ready,
                    || {
                        let shared = handle.state::<Shared>();
                        let levels = shared.levels.lock().unwrap();
                        Wanted {
                            level: levels.effective(),
                            mode: levels.effective_mode(),
                            fit: levels.effective_fit(),
                        }
                    },
                    |event| match event {
                        Event::Front(front) => handle.state::<Shared>().levels.lock().unwrap().front = front,
                        Event::Step(delta) => update(&handle, |s| s.step(delta)),
                        Event::Toggle => update(&handle, |s| s.on = !s.on),
                    },
                );
                handle.exit(0);
            });
            *app.state::<Shared>().error.lock().unwrap() = wait.recv().unwrap_or(None);

            if !std::env::args().any(|arg| arg == startup::TRAY_ARG) {
                open_window(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("no pude iniciar la app")
        .run(|_, event| {
            // Cerrar la ventana la destruye, pero la app sigue en la bandeja.
            if let RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        });
}
