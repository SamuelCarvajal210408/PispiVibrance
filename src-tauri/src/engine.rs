//! Hilo que habla con Windows: filtro de color, teclas y ventana al frente.
//! Duerme hasta que Windows le avisa algo; no hay sondeo.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, MOD_ALT, MOD_CONTROL, VK_F10, VK_NEXT, VK_PRIOR,
};
use windows_sys::Win32::UI::Magnification::{
    MagInitialize, MagSetFullscreenColorEffect, MagUninitialize, MAGCOLOREFFECT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetForegroundWindow, GetMessageW, GetWindowLongW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, KillTimer, PeekMessageW, PostThreadMessageW, SetTimer,
    EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, MSG, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WM_APP,
    WM_HOTKEY, WM_TIMER, WS_EX_TOOLWINDOW,
};

use crate::display::{self, Device, Mode};
use crate::state::{matrix, Front};

const WM_REFRESH: u32 = WM_APP + 1;
const WM_FRONT: u32 = WM_APP + 2;
const WM_STOP: u32 = WM_APP + 3;
const WM_REAPPLY: u32 = WM_APP + 4;
/// Espera antes de cambiar la resolución, para que un Alt+Tab de paso no la mueva.
const SETTLE_MS: u32 = 350;
const WATCH_MS: u32 = 1000;
static THREAD: AtomicU32 = AtomicU32::new(0);

/// Lo que corresponde ver ahora.
pub struct Wanted {
    pub level: u8,
    pub mode: Option<Mode>,
    pub fit: bool,
}

pub enum Event {
    Front(Front),
    Step(i32),
    Toggle,
}

/// Atiende a Windows hasta `stop`. `level` da el nivel actual y `on_event` recibe los cambios.
pub fn run(ready: Sender<Option<&'static str>>, wanted: impl Fn() -> Wanted, on_event: impl Fn(Event)) {
    // SAFETY: todas las llamadas usan punteros a variables locales vivas, en el hilo que las creó.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Crea la cola de mensajes antes de publicar el id del hilo.
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);

        let filter = MagInitialize() != 0;
        let mut keys = true;
        for (id, key) in [(1, VK_F10), (2, VK_PRIOR), (3, VK_NEXT)] {
            keys &= RegisterHotKey(null_mut(), id, MOD_CONTROL | MOD_ALT, u32::from(key)) != 0;
        }
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(front_changed), 0, 0,
            WINEVENT_OUTOFCONTEXT,
        );
        let mut applied = 0;
        let mut screen: Option<(Device, Mode)> = None;
        let mut timer = 0;
        // Windows a veces cambia de ventana sin avisar. Con la resolución de un juego
        // puesta eso dejaría la pantalla mal, así que solo entonces se revisa.
        let mut watch = 0;
        let mut seen: HWND = null_mut();
        // Ventana de juego a la que se le cambió el tamaño.
        let mut fitted: HWND = null_mut();
        let mut works = filter;
        if let Some(front) = front_of(GetForegroundWindow()) {
            on_event(Event::Front(front));
        }
        works &= apply(wanted().level, &mut applied);
        let _ = ready.send(if !works {
            Some("Windows no dejó aplicar el filtro de color en esta computadora.")
        } else if !keys {
            Some("Otro programa ya usa alguna de estas teclas.")
        } else {
            None
        });

        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                WM_HOTKEY if msg.wParam == 1 => on_event(Event::Toggle),
                WM_HOTKEY => on_event(Event::Step(if msg.wParam == 2 { 5 } else { -5 })),
                WM_FRONT => match front_of(GetForegroundWindow()) {
                    Some(front) => {
                        seen = GetForegroundWindow();
                        on_event(Event::Front(front));
                    }
                    None => continue,
                },
                WM_TIMER if msg.wParam == watch => {
                    let window = GetForegroundWindow();
                    if !window.is_null() && window != seen {
                        post(WM_FRONT);
                    }
                    if screen.is_none() {
                        KillTimer(null_mut(), watch);
                        watch = 0;
                    }
                    continue;
                }
                WM_TIMER => {
                    KillTimer(null_mut(), timer);
                    timer = 0;
                    let now = wanted();
                    if change_mode(now.mode, &mut screen) {
                        // Al cambiar de modo, Windows puede perder el filtro: se vuelve a poner.
                        applied = u8::MAX;
                        if now.fit && now.mode.is_some() {
                            // El juego tiene otra espera para acomodarse solo antes de ajustarlo.
                            timer = SetTimer(null_mut(), 0, SETTLE_MS, None);
                        }
                    } else if now.fit && now.mode.is_some() {
                        let window = GetForegroundWindow();
                        if matches!(front_of(window), Some(Front::Other(_))) && display::fit_window(window) {
                            fitted = window;
                        }
                    }
                    if screen.is_some() && watch == 0 {
                        watch = SetTimer(null_mut(), 0, WATCH_MS, None);
                    }
                    apply(wanted().level, &mut applied);
                    // Un solo intento: si falla, espera otro aviso en vez de insistir.
                    continue;
                }
                WM_REFRESH => {}
                WM_REAPPLY => applied = u8::MAX,
                WM_STOP => break,
                _ => {
                    // Los avisos de SetWinEventHook se entregan al despachar.
                    DispatchMessageW(&msg);
                    continue;
                }
            }
            let Wanted { level, mode, fit } = wanted();
            apply(level, &mut applied);
            if msg.message == WM_FRONT && mode.is_none() && screen.is_none() && !fitted.is_null() && fitted == GetForegroundWindow() {
                // Ya no tiene resolución propia: la ventana vuelve a llenar la pantalla normal.
                display::fit_window(fitted);
                fitted = null_mut();
            }
            let check_screen = matches!(msg.message, WM_FRONT | WM_REAPPLY);
            let check_window = msg.message == WM_FRONT && fit && mode.is_some();
            if check_window
                || mode != screen.map(|(_, mode)| mode)
                || check_screen && !in_place(mode, &screen)
            {
                // Reusar el id reinicia la espera.
                timer = SetTimer(null_mut(), timer, SETTLE_MS, None);
            }
        }
        change_mode(None, &mut screen);
        if !fitted.is_null() {
            display::fit_window(fitted);
        }
        apply(0, &mut applied);
        MagUninitialize();
    }
}

fn post(message: u32) {
    // SAFETY: solo envía un número; si el hilo no existe, falla sin efecto.
    unsafe { PostThreadMessageW(THREAD.load(Ordering::SeqCst), message, 0, 0) };
}

pub fn refresh() {
    post(WM_REFRESH);
}

/// Vuelve a poner el filtro, por si un cambio de pantalla lo quitó.
pub fn reapply() {
    post(WM_REAPPLY);
}

pub fn stop() {
    post(WM_STOP);
}

unsafe extern "system" fn front_changed(
    _: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32,
) {
    post(WM_FRONT);
}

/// Compara con la resolución real y no solo con la que se puso: el juego o el
/// driver (al crear una personalizada) también la pueden cambiar.
fn in_place(wanted: Option<Mode>, screen: &Option<(Device, Mode)>) -> bool {
    match (wanted, screen) {
        (None, None) => true,
        (Some(mode), Some((device, set))) => {
            let size = |m: Mode| (m.width, m.height);
            mode == *set && display::current(device).map(size) == Some(size(mode))
        }
        _ => false,
    }
}

/// Pone la resolución pedida, o la normal con `None`. Devuelve si algo cambió.
fn change_mode(wanted: Option<Mode>, screen: &mut Option<(Device, Mode)>) -> bool {
    let _turn = display::TURN.lock().unwrap();
    if in_place(wanted, screen) {
        return false;
    }
    if let Some((device, _)) = screen.take() {
        display::restore(&device);
    }
    if let Some(mode) = wanted {
        // SAFETY: consulta sin argumentos.
        let window = unsafe { GetForegroundWindow() };
        if let Some(device) = display::device_of(window) {
            // Se anota aunque falle: se vuelve a intentar recién con el próximo aviso de Windows.
            display::set_mode(&device, mode);
            *screen = Some((device, mode));
        }
    }
    true
}

fn apply(level: u8, applied: &mut u8) -> bool {
    if level == *applied {
        return true;
    }
    let effect = MAGCOLOREFFECT { transform: matrix(level) };
    // SAFETY: `effect` vive durante la llamada.
    let ok = unsafe { MagSetFullscreenColorEffect(&effect) } != 0;
    if ok {
        *applied = level;
    }
    ok
}

/// `None` mientras Windows cambia de ventana y no hay ninguna al frente.
fn front_of(window: HWND) -> Option<Front> {
    if window.is_null() {
        return None;
    }
    let mut pid = 0;
    // SAFETY: consultas de solo lectura sobre un handle que puede ya no existir.
    unsafe {
        GetWindowThreadProcessId(window, &mut pid);
        if pid == GetCurrentProcessId() {
            return Some(Front::Own);
        }
    }
    Some(Front::Other(exe_path(pid).map(|path| file_name(&path)).unwrap_or_default()))
}

pub fn file_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or_default().to_string()
}

/// Ruta del .exe. Pide el permiso mínimo: no lee ni toca la memoria del programa.
fn exe_path(pid: u32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: `len` indica el tamaño real de `buffer` y el handle se cierra acá.
    let ok = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len);
        CloseHandle(process);
        ok
    };
    (ok != 0).then(|| String::from_utf16_lossy(&buffer[..len as usize]))
}

#[derive(serde::Serialize)]
pub struct OpenWindow {
    pub exe: String,
    pub name: String,
    pub path: String,
}

/// Programas con ventana visible, para elegir un juego.
pub fn open_windows() -> Vec<OpenWindow> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        let list = &mut *(list as *mut Vec<OpenWindow>);
        let mut title = [0u16; 256];
        let len = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
        let tool = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0;
        if IsWindowVisible(window) == 0 || len <= 0 || tool {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == GetCurrentProcessId() {
            return 1;
        }
        let Some(path) = exe_path(pid) else { return 1 };
        let exe = file_name(&path);
        let system = ["explorer.exe", "ApplicationFrameHost.exe", "TextInputHost.exe", "SystemSettings.exe"];
        if system.iter().any(|s| s.eq_ignore_ascii_case(&exe)) || list.iter().any(|w| w.exe == exe) {
            return 1;
        }
        let title = String::from_utf16_lossy(&title[..len as usize]);
        let name: String = title.split(" (").next().unwrap_or(&title).trim().chars().take(40).collect();
        list.push(OpenWindow { name: if name.is_empty() { exe.clone() } else { name }, exe, path });
        1
    }
    let mut list: Vec<OpenWindow> = Vec::new();
    // SAFETY: EnumWindows es síncrona, así que `list` sigue viva en cada llamada.
    unsafe { EnumWindows(Some(each), &raw mut list as LPARAM) };
    list
}

/// Ventana de Windows para elegir un .exe.
pub fn pick_exe() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    let filter: Vec<u16> = "Programas (*.exe)\0*.exe\0\0".encode_utf16().collect();
    let mut file = [0u16; 1024];
    // SAFETY: los punteros son a variables locales que viven hasta que se cierra el diálogo.
    let chosen = unsafe {
        let mut options: OPENFILENAMEW = std::mem::zeroed();
        options.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        options.hwndOwner = GetForegroundWindow();
        options.lpstrFilter = filter.as_ptr();
        options.lpstrFile = file.as_mut_ptr();
        options.nMaxFile = file.len() as u32;
        options.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
        GetOpenFileNameW(&mut options) != 0
    };
    let len = file.iter().position(|&c| c == 0).unwrap_or(0);
    chosen.then(|| String::from_utf16_lossy(&file[..len]))
}
