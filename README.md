# PispiVibrance

Saturación y resolución por juego para Windows, sin depender del control de vibración de NVIDIA.

*Per-game color saturation and screen resolution for Windows. It does not rely on NVIDIA Digital Vibrance, so it is meant to work on laptops where the integrated GPU drives the screen. The app is in Spanish for now.*

![PispiVibrance con la lista de juegos, la barra de color y la resolución](docs/captura.png)

**[Descargar la última versión](https://github.com/SamuelCarvajal210408/PispiVibrance/releases/latest)**: descomprimí y abrí `PispiVibrance.exe`. No se instala. Windows puede avisar que no conoce al editor, porque el programa no está firmado.

## Por qué

En muchas laptops con NVIDIA la pantalla está conectada a la gráfica integrada, así que la Vibración digital no aparece y los programas que la usan, como VibranceGUI, no tienen qué mover. PispiVibrance aplica el color con el filtro de pantalla completa de Windows. Si tu equipo sí tiene Vibración digital, las dos se suman.

## Qué hace

- Una sola barra sube saturación y contraste juntos. Los grises no se tiñen.
- Cada juego guarda su color y su resolución, y se aplican cuando está al frente.
- Cada resolución se puede usar en Original, Centered o Stretched.
- Si un juego se ve cortado, puede ajustar su ventana a la resolución elegida.
- Crea resoluciones que la pantalla no trae, por ejemplo 1080 × 1080.
- La resolución se cambia de forma temporal: si el programa se cierra mal, Windows vuelve a la normal.
- En la bandeja usa unos 8 MB de memoria privada y espera avisos de Windows. Solo mientras un juego tiene puesta su resolución revisa una vez por segundo qué ventana está al frente.

## Límites

| | Pantalla conectada a NVIDIA | Pantalla conectada a otra gráfica |
|---|---|---|
| Color | Probado | Debería funcionar, sin probar |
| Cambiar entre las resoluciones que ya ofrece la pantalla | Probado | Debería funcionar, sin probar |
| Crear resoluciones nuevas | Probado | No disponible |

- Probado en una sola laptop: ASUS TUF A15 con RTX 3050 y Windows 11.
- El filtro se aplica a todos los monitores a la vez.
- En pantalla completa exclusiva el color puede no verse. Usá ventana sin bordes.
- No inyecta nada en los juegos ni lee su memoria. "Ajustar la ventana del juego" le cambia el tamaño desde afuera, y viene apagado. Aun así, no hay garantía sobre cómo reacciona cada anticheat ni sobre las reglas de cada torneo.

Si lo probás en una laptop con gráfica integrada, contá en un issue si te funcionó y qué modelo es.

## Teclas

| Teclas | Acción |
|---|---|
| Ctrl+Alt+RePág / AvPág | Más o menos color |
| Ctrl+Alt+F10 | Prender o apagar |

## Compilar

Hace falta [Rust](https://rustup.rs) con las herramientas de C++ de Visual Studio.

```powershell
powershell -ExecutionPolicy Bypass -File compilar.ps1
```

Deja el programa y el .zip en `compartir/`. Las pruebas corren con `cargo test` dentro de `src-tauri`. Las marcadas como `ignored` mueven la pantalla de verdad.

## Cómo funciona

- `src-tauri/src/engine.rs`: filtro de color (Magnification API), teclas y ventana al frente.
- `src-tauri/src/display.rs`: resoluciones e íconos.
- `src-tauri/src/nvidia.rs`: resoluciones personalizadas con NVAPI. La pantalla sigue recibiendo su señal nativa y la gráfica escala.
- `src-tauri/src/state.rs`: niveles guardados y la curva de color.
- `ui/`: la interfaz.

Proyecto independiente, sin relación con NVIDIA ni con [VibranceGUI](https://github.com/juv/vibranceGUI), que inspiró su funcionamiento.

## Licencia

[MIT](LICENSE)
