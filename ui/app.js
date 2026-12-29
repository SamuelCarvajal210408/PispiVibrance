const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const iconos = new Map();
let estado;
let eligiendo = false;
let pantalla;

/** Las más usadas para jugar estirado, según guías de CS2, Fortnite y VALORANT. */
const FAMOSAS = [
  [1080, 1080], [1280, 1080], [1440, 1080], [1600, 1080], [1620, 1080], [1650, 1080], [1750, 1080],
  [1680, 1050], [1280, 1024], [1280, 960], [1024, 768],
];

const elegido = () => estado.games.find((g) => g.exe === estado.selected);
const clave = (m) => `${m.width}-${m.height}-${m.hz}-${m.scaling}`;
const VERSIONES = { original: "Original", centered: "Centered", stretched: "Stretched" };
const AYUDA = {
  original: "Original: se ve según lo que tengas en el panel de tu gráfica.",
  centered: "Centered: tamaño real, con bordes negros.",
  stretched: "Stretched: estirada hasta llenar la pantalla.",
};

function proporcion({ width, height }) {
  const conocidas = { "16:9": 16 / 9, "16:10": 1.6, "4:3": 4 / 3, "5:4": 1.25, "21:9": 64 / 27, "1:1": 1 };
  const cual = Object.keys(conocidas).find((k) => Math.abs(width / height / conocidas[k] - 1) < 0.012);
  return cual ? ` (${cual})` : "";
}
const texto = (m) => `${m.width} × ${m.height}${proporcion(m)}, ${m.hz} Hz, ${VERSIONES[m.scaling]}`;

function crear(etiqueta, clase, contenido) {
  const e = document.createElement(etiqueta);
  e.className = clase;
  e.textContent = contenido ?? "";
  return e;
}

function dibujarInicial(c, nombre) {
  c.fillStyle = "#3a3c40";
  c.beginPath();
  c.roundRect(0, 0, 32, 32, 6);
  c.fill();
  c.fillStyle = "#eeeeef";
  c.font = "600 17px 'Segoe UI', sans-serif";
  c.textAlign = "center";
  c.fillText(nombre[0].toUpperCase(), 16, 22);
}

/** Renglón con ícono, nombre y un dato. Sirve para la lista y para los programas abiertos. */
function ficha(programa, dato, nivel, accion) {
  const boton = crear("button", "ficha");
  const lienzo = Object.assign(document.createElement("canvas"), { width: 32, height: 32 });
  const c = lienzo.getContext("2d");
  const textos = crear("span", "textos");
  textos.append(crear("strong", "", programa.name), crear("small", "", dato));
  boton.append(lienzo, textos);
  if (nivel !== null) boton.append(crear("b", "", nivel));
  boton.title = programa.path || programa.name;
  boton.onclick = accion;
  if (!programa.path) {
    dibujarInicial(c, programa.name);
    return boton;
  }
  if (!iconos.has(programa.path)) iconos.set(programa.path, invoke("icon", { path: programa.path }));
  iconos.get(programa.path).then((i) => {
    if (i) c.putImageData(new ImageData(new Uint8ClampedArray(i.rgba), i.size), 0, 0);
    // Las apps de la Tienda no guardan el ícono en el .exe: va la inicial.
    else dibujarInicial(c, programa.name);
  });
  return boton;
}

function pintarNivel(nivel) {
  $("nivel").textContent = nivel;
  $("barra").value = nivel;
  document.documentElement.style.setProperty("--p", nivel);
}

function pintar(nuevo) {
  if (estado && nuevo.selected !== estado.selected) {
    eligiendo = false;
    avisar("");
  }
  estado = nuevo;
  const juego = elegido();
  document.body.classList.toggle("apagado", !estado.on);
  $("prendido").lastElementChild.textContent = estado.on ? "Prendido" : "Apagado";
  $("prendido").setAttribute("aria-checked", estado.on);
  $("con-windows").checked = estado.startup;
  $("nunca").checked = estado.never_change_mode;
  $("titulo").textContent = juego ? juego.name : "Windows";
  if (estado.error) { $("nota").textContent = estado.error; $("nota").className = "error"; }
  pintarNivel(juego ? juego.level : estado.base);

  $("ajustes").hidden = eligiendo;
  $("abiertos").hidden = !eligiendo;
  $("juego").hidden = !juego;
  $("general").hidden = Boolean(juego);

  const abrir = (exe) => () => { eligiendo = false; invoke("select", { exe }); };
  const filas = [
    ficha({ name: "Windows" }, "Todo lo demás", estado.base, abrir(null)),
    ...estado.games.map((g) => ficha(g, g.mode ? `${g.mode.width} × ${g.mode.height} ${VERSIONES[g.mode.scaling]}` : "Resolución de Windows", g.level, abrir(g.exe))),
  ];
  filas.forEach((f, i) => f.setAttribute("aria-current", !eligiendo && (i ? estado.games[i - 1] === juego : !juego)));
  $("lista").replaceChildren(...filas);

  if (juego) {
    const m = juego.mode;
    // Una resolución guardada que esta pantalla ya no ofrece se muestra igual.
    if (m && ![...$("modo").options].some((o) => o.value === clave(m))) $("modo").append(new Option(texto(m), clave(m)));
    $("modo").value = m ? clave(m) : "";
    $("modo").disabled = estado.never_change_mode;
    $("ayuda-version").textContent = m ? AYUDA[m.scaling] : "";
    $("caja-ajustar").hidden = !m;
    $("ajustar").checked = juego.fit;
    $("borrar-modo").hidden = !m || !esPropia(m);
    if (m) $("borrar-modo").textContent = `Borrar ${m.width} × ${m.height} de la gráfica`;
  }
}

const esPropia = (m) => pantalla.custom.some(([w, h]) => m.width === w && m.height === h);

function avisar(texto) {
  $("aviso").textContent = texto;
  $("aviso").hidden = !texto;
  $("ayuda").hidden = Boolean(texto);
}

/** Lee lo que ofrece la pantalla y arma la lista: primero las famosas, después todas. */
async function cargarModos() {
  pantalla = await invoke("screen");
  const { modes, normal, can_create } = pantalla;
  const grupo = (nombre, lista) => {
    const g = Object.assign(document.createElement("optgroup"), { label: nombre });
    g.append(...lista.map((m) => new Option(texto(m), clave(m))));
    return g;
  };
  const existe = new Set(modes.map(clave));
  const famosas = !normal ? [] : FAMOSAS
    .filter(([w, h]) => w <= normal.width && h <= normal.height && w / h < normal.width / normal.height - 0.01)
    .map(([width, height]) => ({ width, height, hz: normal.hz, scaling: "stretched" }))
    .filter((m) => can_create || existe.has(clave(m)));
  const grupos = new Map();
  for (const m of modes) {
    const nombre = `${m.width} × ${m.height}${proporcion(m)}${esPropia(m) ? ", creada por vos" : ""}`;
    grupos.set(nombre, [...(grupos.get(nombre) ?? []), m]);
  }
  $("modo").replaceChildren(
    new Option("La misma de Windows", ""),
    ...(famosas.length ? [grupo("Las más usadas para true stretched", famosas)] : []),
    ...[...grupos].map(([nombre, lista]) => grupo(nombre, lista)),
  );
  $("propia").hidden = !can_create;
}

/** Registra la resolución en la gráfica y se la pone al juego abierto. */
async function crearModo(width, height) {
  const controles = [$("modo"), $("ancho"), $("alto"), $("boton-crear")];
  controles.forEach((c) => (c.disabled = true));
  $("boton-crear").textContent = "Creando";
  let error = "";
  try {
    await invoke("create_mode", { exe: estado.selected, width, height });
    $("crear").reset();
  } catch (e) {
    error = String(e);
  }
  controles.forEach((c) => (c.disabled = false));
  $("boton-crear").textContent = "Crear";
  await cargarModos();
  pintar(await invoke("ready"));
  avisar(error);
}

function guardarModo() {
  avisar("");
  const [width, height, hz, scaling] = $("modo").value.split("-");
  // Una famosa que la pantalla todavía no ofrece se crea al elegirla.
  if (scaling && !pantalla.modes.some((m) => clave(m) === $("modo").value)) return crearModo(+width, +height);
  const mode = scaling ? { width: +width, height: +height, hz: +hz, scaling } : null;
  invoke("set_mode", { exe: estado.selected, mode });
}

$("agregar").onclick = async () => {
  const lista = (await invoke("open_windows")).filter((v) => !estado.games.some((g) => g.exe === v.exe));
  $("ventanas").replaceChildren(...lista.map((v) => ficha(v, v.exe, null, () => { eligiendo = false; invoke("add_game", v); })));
  if (!lista.length) $("ventanas").append(crear("p", "", "No encontré otros programas abiertos."));
  eligiendo = true;
  pintar(estado);
};
$("cancelar").onclick = () => { eligiendo = false; pintar(estado); };
$("a-mano").onclick = () => invoke("add_file");
$("quitar").onclick = () => invoke("remove_game", { exe: estado.selected });
$("modo").onchange = guardarModo;
$("ajustar").onchange = (e) => invoke("set_fit", { exe: estado.selected, on: e.target.checked });
$("crear").onsubmit = (e) => {
  e.preventDefault();
  avisar("");
  crearModo(+$("ancho").value, +$("alto").value);
};
$("borrar-modo").onclick = async () => {
  const { width, height } = elegido().mode;
  let error = "";
  try { await invoke("delete_mode", { width, height }); } catch (e) { error = String(e); }
  await cargarModos();
  pintar(await invoke("ready"));
  avisar(error);
};
$("barra").oninput = (e) => {
  pintarNivel(+e.target.value);
  invoke("set_level", { level: +e.target.value, save: false });
};
// El número de la lista se actualiza al soltar, cuando llega el estado guardado.
$("barra").onchange = (e) => invoke("set_level", { level: +e.target.value, save: true });
$("prendido").onclick = () => invoke("toggle");
$("con-windows").onchange = (e) => invoke("set_startup", { on: e.target.checked });
$("nunca").onchange = (e) => invoke("set_never_change_mode", { on: e.target.checked });

(async () => {
  await cargarModos();
  await listen("estado", (e) => pintar(e.payload));
  pintar(await invoke("ready"));
})();
