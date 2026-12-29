"""Convierte icono.svg en los PNG e ICO de la app, usando Edge para dibujarlo."""
import struct, subprocess, sys, tempfile
from pathlib import Path
ARTE = Path(__file__).resolve().parent
SALIDA = ARTE.parent / "src-tauri" / "icons"
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
fotos = {}
with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
    for n in (16, 24, 32, 48, 64, 256):
        html, png = Path(t, "i.html"), Path(t, f"{n}.png")
        html.write_text(f'<body style="margin:0;overflow:hidden"><img src="{(ARTE / "icono.svg").as_uri()}" width={n} height={n} style="display:block">', "utf-8")
        subprocess.run([EDGE, "--headless", "--disable-gpu", f"--user-data-dir={t}/edge", "--force-device-scale-factor=1",
                        "--default-background-color=00000000", "--window-size=%d,%d" % (n, n), f"--screenshot={png}", html.as_uri()],
                       check=True, capture_output=True)
        fotos[n] = png.read_bytes()
        assert struct.unpack(">II", fotos[n][16:24]) == (n, n), n
        assert fotos[n][25] == 6, "sin transparencia"
(SALIDA / "icon.png").write_bytes(fotos[256])
pos = 6 + 16 * len(fotos); cab = struct.pack("<HHH", 0, 1, len(fotos)); datos = b""
for n, b in fotos.items():
    cab += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(b), pos + len(datos)); datos += b
(SALIDA / "icon.ico").write_bytes(cab + datos)
print("listo", len(cab + datos))
