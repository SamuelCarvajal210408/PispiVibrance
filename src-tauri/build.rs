fn main() {
    // Sin esto, cambiar el ícono no recompila y el .exe se queda con el anterior.
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    tauri_build::build()
}
