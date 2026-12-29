//! Resoluciones personalizadas con la interfaz oficial de NVIDIA (NVAPI, Custom Display).
//!
//! La imagen se dibuja al tamaño pedido, pero la pantalla sigue recibiendo su señal
//! nativa: la gráfica es la que escala. Así no se le pide al panel nada fuera de lo suyo.

use std::ffi::{c_char, c_void};
use std::mem::{size_of, transmute, zeroed};
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use crate::display::{Device, TURN};

#[repr(C)]
#[derive(Clone, Copy)]
struct TimingExtra {
    flag: u32,
    rr: u16,
    rrx1k: u32,
    aspect: u32,
    rep: u16,
    status: u32,
    name: [u8; 40],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Timing {
    h_visible: u16,
    h_border: u16,
    h_front_porch: u16,
    h_sync_width: u16,
    h_total: u16,
    h_sync_pol: u8,
    v_visible: u16,
    v_border: u16,
    v_front_porch: u16,
    v_sync_width: u16,
    v_total: u16,
    v_sync_pol: u8,
    interlaced: u16,
    pclk: u32,
    etc: TimingExtra,
}

#[repr(C)]
struct TimingInput {
    version: u32,
    width: u32,
    height: u32,
    rr: f32,
    flag: [u32; 3],
    kind: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CustomDisplay {
    version: u32,
    width: u32,
    height: u32,
    depth: u32,
    color_format: i32,
    /// x, y, ancho y alto, de 0 a 1.
    partition: [f32; 4],
    x_ratio: f32,
    y_ratio: f32,
    timing: Timing,
    hw_mode_set_only: u32,
}

const fn version<T>() -> u32 {
    size_of::<T>() as u32 | 1 << 16
}

struct Api {
    id_by_name: unsafe extern "C" fn(*const c_char, *mut u32) -> i32,
    timing: unsafe extern "C" fn(u32, *const TimingInput, *mut Timing) -> i32,
    each: unsafe extern "C" fn(u32, u32, *mut CustomDisplay) -> i32,
    attempt: unsafe extern "C" fn(*const u32, u32, *const CustomDisplay) -> i32,
    save: unsafe extern "C" fn(*const u32, u32, u32, u32) -> i32,
    revert: unsafe extern "C" fn(*const u32, u32) -> i32,
    delete: unsafe extern "C" fn(*const u32, u32, *const CustomDisplay) -> i32,
}

/// `None` si no hay driver de NVIDIA. Se carga recién la primera vez que hace falta.
fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let name: Vec<u16> = "nvapi64.dll\0".encode_utf16().collect();
        // SAFETY: la DLL sale solo de System32; ids y firmas son los de nvapi_interface.h y nvapi.h.
        unsafe {
            let dll = LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dll.is_null() {
                return None;
            }
            let query: unsafe extern "C" fn(u32) -> *const c_void =
                transmute(GetProcAddress(dll, c"nvapi_QueryInterface".as_ptr().cast())?);
            let find = |id: u32| Some(query(id)).filter(|f| !f.is_null());
            let start: unsafe extern "C" fn() -> i32 = transmute(find(0x0150_e828)?);
            if start() != 0 {
                return None;
            }
            Some(Api {
                id_by_name: transmute(find(0xae45_7190)?),
                timing: transmute(find(0x1751_67e9)?),
                each: transmute(find(0xa207_2d59)?),
                attempt: transmute(find(0x1f7d_b630)?),
                save: transmute(find(0x4988_2876)?),
                revert: transmute(find(0xcbbd_40f0)?),
                delete: transmute(find(0x552e_5b9b)?),
            })
        }
    })
    .as_ref()
}

fn display_id(api: &Api, device: &Device) -> Option<u32> {
    let name: Vec<u8> = device.iter().take_while(|c| **c != 0).map(|c| *c as u8).chain([0]).collect();
    let mut id = 0;
    // SAFETY: `name` termina en cero y ambos punteros viven durante la llamada.
    (unsafe { (api.id_by_name)(name.as_ptr().cast(), &mut id) } == 0).then_some(id)
}

/// ¿Esta pantalla la maneja una NVIDIA?
pub fn available(device: &Device) -> bool {
    api().is_some_and(|api| display_id(api, device).is_some())
}

fn saved(api: &Api, id: u32) -> Vec<CustomDisplay> {
    let mut list = Vec::new();
    // El tope es por si el driver nunca avisa el final.
    for index in 0..128 {
        // SAFETY: estructura C para la que todo en cero es válido.
        let mut item: CustomDisplay = unsafe { zeroed() };
        item.version = version::<CustomDisplay>();
        // SAFETY: `item` tiene el tamaño declarado en `version`.
        if unsafe { (api.each)(id, index, &mut item) } != 0 {
            break;
        }
        list.push(item);
    }
    list
}

/// Resoluciones personalizadas registradas en el driver: ancho y alto.
pub fn list(device: &Device) -> Vec<(u32, u32)> {
    let Some(api) = api() else { return Vec::new() };
    let Some(id) = display_id(api, device) else { return Vec::new() };
    saved(api, id).iter().map(|c| (c.width, c.height)).collect()
}

/// Prueba la resolución y, si el driver la acepta, la registra. La pantalla parpadea.
pub fn create(device: &Device, width: u32, height: u32) -> Result<(), String> {
    let api = api().ok_or("Hace falta una gráfica NVIDIA.")?;
    let id = display_id(api, device).ok_or("Esta pantalla no está conectada a la NVIDIA.")?;
    let _turn = TURN.lock().unwrap();
    // SAFETY: estructuras C válidas en cero, con versión y tamaño según nvapi.h.
    unsafe {
        let mut timing: Timing = zeroed();
        // Tipo 0: la señal que la pantalla usa ahora.
        let input = TimingInput {
            version: version::<TimingInput>(), width: 0, height: 0, rr: 0.0, flag: [0; 3], kind: 0,
        };
        let status = (api.timing)(id, &input, &mut timing);
        if status != 0 {
            return Err(format!("El driver no dio los datos de la pantalla ({status})."));
        }
        let custom = CustomDisplay {
            version: version::<CustomDisplay>(),
            width,
            height,
            depth: 32,
            color_format: 0,
            partition: [0.0, 0.0, 1.0, 1.0],
            x_ratio: 1.0,
            y_ratio: 1.0,
            timing,
            hw_mode_set_only: 0,
        };
        let tried = (api.attempt)(&id, 1, &custom);
        if tried != 0 {
            return Err(format!("La gráfica no acepta {width} × {height} en esta pantalla ({tried})."));
        }
        let kept = (api.save)(&id, 1, 1, 1);
        (api.revert)(&id, 1);
        if kept != 0 {
            return Err(format!("El driver no la pudo guardar ({kept})."));
        }
    }
    Ok(())
}

pub fn delete(device: &Device, width: u32, height: u32) -> Result<(), String> {
    let api = api().ok_or("Hace falta una gráfica NVIDIA.")?;
    let id = display_id(api, device).ok_or("Esta pantalla no está conectada a la NVIDIA.")?;
    let _turn = TURN.lock().unwrap();
    for item in saved(api, id).iter().filter(|c| (c.width, c.height) == (width, height)) {
        // SAFETY: `item` lo devolvió el propio driver.
        let status = unsafe { (api.delete)(&id, 1, item) };
        if status != 0 {
            return Err(format!("El driver no la pudo borrar ({status})."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{self, Mode, Scaling};

    #[test]
    fn structs_measure_what_nvapi_expects() {
        assert_eq!(size_of::<TimingInput>(), 32);
        assert_eq!(size_of::<TimingExtra>(), 64);
        assert_eq!(size_of::<Timing>(), 96);
        assert_eq!(size_of::<CustomDisplay>(), 144);
    }

    /// Mueve la pantalla y registra una resolución de verdad; al final la borra.
    #[test]
    #[ignore]
    fn creates_uses_and_deletes_a_resolution() {
        let wait = || std::thread::sleep(std::time::Duration::from_millis(1500));
        let device = display::device_of(null_mut()).unwrap();
        let before = display::current(&device).unwrap();
        println!("antes {before:?}, personalizadas {:?}", list(&device));
        assert!(!list(&device).contains(&(1080, 1080)), "ya existe: no la toco");
        println!("crear {:?}", create(&device, 1080, 1080));
        wait();
        println!("despues de crear {:?}, personalizadas {:?}", display::current(&device), list(&device));
        let offered: Vec<Mode> =
            display::modes().into_iter().filter(|m| (m.width, m.height) == (1080, 1080)).collect();
        println!("Windows ofrece {offered:?}");
        let mut used = Vec::new();
        for scaling in [Scaling::Centered, Scaling::Stretched] {
            let wanted = Mode { width: 1080, height: 1080, hz: before.hz, scaling };
            let ok = display::set_mode(&device, wanted);
            wait();
            used.push((wanted, display::current(&device).unwrap()));
            println!("usar {scaling:?}: {ok}, real {:?}", display::current(&device));
        }
        display::restore(&device);
        wait();
        println!("borrar {:?}, quedan {:?}", delete(&device, 1080, 1080), list(&device));
        assert_eq!(display::current(&device).unwrap(), before);
        assert!(used.iter().all(|(wanted, real)| wanted == real));
        assert!(!list(&device).contains(&(1080, 1080)));
    }
}
