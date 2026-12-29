# Compila PispiVibrance y arma el .zip para compartir.
# Quita del .exe las rutas de esta computadora, que el compilador guarda por defecto.
$ErrorActionPreference = 'Stop'
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$sep = [string][char]0x1f
# Esta variable reemplaza a .cargo/config.toml, por eso repite crt-static.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$cargo=cargo",
    "--remap-path-prefix=$PSScriptRoot=pispivibrance"
) -join $sep

Push-Location "$PSScriptRoot\src-tauri"
try {
    cargo build --release --target-dir target\compartir
    if ($LASTEXITCODE -ne 0) { throw 'No compilo.' }
} finally {
    Pop-Location
    Remove-Item Env:\CARGO_ENCODED_RUSTFLAGS
}

$salida = "$PSScriptRoot\compartir"
$carpeta = "$salida\PispiVibrance"
New-Item -ItemType Directory -Force $carpeta | Out-Null
Copy-Item "$PSScriptRoot\src-tauri\target\compartir\release\pispivibrance.exe" "$carpeta\PispiVibrance.exe" -Force
Copy-Item "$PSScriptRoot\docs\LEEME.txt" $carpeta -Force
Compress-Archive $carpeta "$salida\PispiVibrance.zip" -Force
Get-FileHash "$salida\PispiVibrance.zip" | Format-List Hash, Path
