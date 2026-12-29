//! Resoluciones e íconos de los programas.

use serde::{Deserialize, Serialize};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, DeleteObject, EnumDisplaySettingsW, GetDC, GetDIBits, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, CDS_FULLSCREEN, DEVMODEW,
    DIB_RGB_COLORS, DISP_CHANGE_SUCCESSFUL, DMDFO_CENTER, DMDFO_DEFAULT, DMDFO_STRETCH, DM_DISPLAYFIXEDOUTPUT,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_REGISTRY_SETTINGS, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::UI::Shell::ExtractIconExW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, GetWindowLongW, GetWindowRect, IsIconic, SetWindowPos, GWL_STYLE,
    ICONINFO, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, WS_CAPTION,
};

/// Qué hace la pantalla con una resolución menor a la suya.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scaling {
    /// Lo que diga el panel de la gráfica.
    #[default]
    Original,
    /// Tamaño real, con bordes negros.
    Centered,
    /// Llena la pantalla, aunque deforme.
    Stretched,
}

impl Scaling {
    fn output(self) -> u32 {
        match self {
            Scaling::Original => DMDFO_DEFAULT,
            Scaling::Centered => DMDFO_CENTER,
            Scaling::Stretched => DMDFO_STRETCH,
        }
    }

    fn from_output(output: u32) -> Self {
        match output {
            DMDFO_CENTER => Scaling::Centered,
            DMDFO_STRETCH => Scaling::Stretched,
            _ => Scaling::Original,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(from = "SavedMode")]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub scaling: Scaling,
}

/// Lo guardado. La primera versión solo tenía `stretch`.
#[derive(Deserialize)]
struct SavedMode {
    width: u32,
    height: u32,
    hz: u32,
    scaling: Option<Scaling>,
    #[serde(default)]
    stretch: bool,
}

impl From<SavedMode> for Mode {
    fn from(s: SavedMode) -> Self {
        let old = if s.stretch { Scaling::Stretched } else { Scaling::Original };
        Mode { width: s.width, height: s.height, hz: s.hz, scaling: s.scaling.unwrap_or(old) }
    }
}

/// Turno para mover la pantalla: el driver rechaza crear una resolución si el modo
/// cambia a la mitad.
pub static TURN: Mutex<()> = Mutex::new(());

/// Nombre de pantalla de Windows, terminado en cero.
pub type Device = [u16; 32];

fn devmode() -> DEVMODEW {
    // SAFETY: DEVMODEW es una estructura C para la que todo en cero es válido.
    let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    mode
}

/// Lo que ofrece la pantalla principal, de mayor a menor: cada resolución
/// aparece una vez por cada versión que la gráfica admite.
pub fn modes() -> Vec<Mode> {
    let mut list = Vec::new();
    let mut mode = devmode();
    let mut i = 0;
    // SAFETY: `mode` es una estructura local con su tamaño ya indicado.
    while unsafe { EnumDisplaySettingsW(null(), i, &mut mode) } != 0 {
        list.push(mode_from(&mode));
        i += 1;
    }
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.dedup();
    list
}

fn mode_from(mode: &DEVMODEW) -> Mode {
    Mode {
        width: mode.dmPelsWidth,
        height: mode.dmPelsHeight,
        hz: mode.dmDisplayFrequency,
        // SAFETY: en una pantalla, esta variante de la unión es la que vale.
        scaling: Scaling::from_output(unsafe { mode.Anonymous1.Anonymous2.dmDisplayFixedOutput }),
    }
}

/// Modo que la pantalla usa ahora.
pub fn current(device: &Device) -> Option<Mode> {
    read(device, ENUM_CURRENT_SETTINGS)
}

/// El modo guardado en Windows, aunque ahora haya otro puesto para un juego.
pub fn normal(device: &Device) -> Option<Mode> {
    read(device, ENUM_REGISTRY_SETTINGS)
}

fn read(device: &Device, which: u32) -> Option<Mode> {
    let mut mode = devmode();
    // SAFETY: `device` termina en cero y `mode` es local, con su tamaño indicado.
    let ok = unsafe { EnumDisplaySettingsW(device.as_ptr(), which, &mut mode) };
    (ok != 0).then(|| mode_from(&mode))
}

/// Pantalla donde está la ventana.
pub fn device_of(window: HWND) -> Option<Device> {
    // SAFETY: `info` es local, con el tamaño que pide la función.
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY);
        (GetMonitorInfoW(monitor, (&raw mut info).cast()) != 0).then_some(info.szDevice)
    }
}

/// Cambia la resolución de forma temporal: no toca el registro, así que Windows
/// vuelve a la normal aunque la app se cierre mal.
pub fn set_mode(device: &Device, wanted: Mode) -> bool {
    let mut mode = devmode();
    // SAFETY: `device` termina en cero y `mode` vive durante las llamadas.
    unsafe {
        if EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) == 0 {
            return false;
        }
        mode.dmPelsWidth = wanted.width;
        mode.dmPelsHeight = wanted.height;
        mode.dmDisplayFrequency = wanted.hz;
        mode.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_DISPLAYFIXEDOUTPUT;
        let outputs = [wanted.scaling.output(), DMDFO_DEFAULT];
        outputs.into_iter().any(|output| {
            mode.Anonymous1.Anonymous2.dmDisplayFixedOutput = output;
            ChangeDisplaySettingsExW(device.as_ptr(), &mode, null_mut(), CDS_FULLSCREEN, null())
                == DISP_CHANGE_SUCCESSFUL
        })
    }
}

/// Vuelve a la resolución guardada en Windows.
pub fn restore(device: &Device) {
    // SAFETY: `device` termina en cero; los nulos piden la configuración del registro.
    unsafe { ChangeDisplaySettingsExW(device.as_ptr(), null(), null_mut(), 0, null()) };
}

/// Hace que una ventana sin bordes ocupe justo su pantalla, como si la moviera
/// cualquier organizador de ventanas. Devuelve si hizo falta.
pub fn fit_window(window: HWND) -> bool {
    // SAFETY: consultas y un pedido de tamaño sobre un handle que puede ya no existir.
    unsafe {
        let mut rect: RECT = zeroed();
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let bordered = GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
        if bordered
            || IsIconic(window) != 0
            || GetWindowRect(window, &mut rect) == 0
            || GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTOPRIMARY), &mut info) == 0
        {
            return false;
        }
        let m = info.rcMonitor;
        if (rect.left, rect.top, rect.right, rect.bottom) == (m.left, m.top, m.right, m.bottom) {
            return false;
        }
        SetWindowPos(
            window, null_mut(), m.left, m.top, m.right - m.left, m.bottom - m.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        ) != 0
    }
}

#[derive(Serialize)]
pub struct Icon {
    size: i32,
    rgba: Vec<u8>,
}

/// Ícono del .exe en píxeles RGBA, listo para un canvas.
pub fn icon(path: &str) -> Option<Icon> {
    const SIZE: i32 = 32;
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: `rgba` mide exactamente SIZE x SIZE x 4 y todo handle creado se libera.
    let copied = unsafe {
        let mut handle = null_mut();
        if ExtractIconExW(wide.as_ptr(), 0, &mut handle, null_mut(), 1) == 0 || handle.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let mut copied = 0;
        if GetIconInfo(handle, &mut info) != 0 {
            let mut bitmap: BITMAPINFO = std::mem::zeroed();
            bitmap.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bitmap.bmiHeader.biWidth = SIZE;
            bitmap.bmiHeader.biHeight = -SIZE;
            bitmap.bmiHeader.biPlanes = 1;
            bitmap.bmiHeader.biBitCount = 32;
            let dc = GetDC(null_mut());
            copied = GetDIBits(
                dc, info.hbmColor, 0, SIZE as u32, rgba.as_mut_ptr().cast(), &mut bitmap, DIB_RGB_COLORS,
            );
            ReleaseDC(null_mut(), dc);
            DeleteObject(info.hbmColor);
            DeleteObject(info.hbmMask);
        }
        DestroyIcon(handle);
        copied
    };
    if copied == 0 {
        return None;
    }
    let opaque = rgba.chunks_exact(4).all(|p| p[3] == 0);
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        if opaque {
            pixel[3] = 255;
        }
    }
    Some(Icon { size: SIZE, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_first_version_saved() {
        let read = |json: &str| serde_json::from_str::<Mode>(json).unwrap().scaling;
        assert_eq!(read(r#"{"width":1,"height":1,"hz":1,"stretch":true}"#), Scaling::Stretched);
        assert_eq!(read(r#"{"width":1,"height":1,"hz":1,"stretch":false}"#), Scaling::Original);
        assert_eq!(read(r#"{"width":1,"height":1,"hz":1,"scaling":"centered"}"#), Scaling::Centered);
    }

    /// Mueve la pantalla de verdad: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn screen_really_takes_each_version() {
        let device = device_of(null_mut()).unwrap();
        let now = || current(&device).unwrap();
        let before = now();
        let mut got = Vec::new();
        for (width, height) in [(1440, 1080), (1600, 900)] {
            for scaling in [Scaling::Original, Scaling::Centered, Scaling::Stretched] {
                let wanted = Mode { width, height, hz: before.hz, scaling };
                let ok = set_mode(&device, wanted);
                std::thread::sleep(std::time::Duration::from_millis(1200));
                got.push((wanted, ok, now()));
            }
        }
        restore(&device);
        std::thread::sleep(std::time::Duration::from_millis(1200));
        for (wanted, ok, real) in &got {
            println!("pedido {wanted:?}\n  aceptado {ok}, real {real:?}");
        }
        println!("al final {:?}", now());
        assert_eq!(now(), before);
        assert!(got.iter().all(|(wanted, ok, real)| *ok && wanted == real));
    }
}
