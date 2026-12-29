"use strict";
// Recibe un archivo desde el Mac de quien ha dado el enlace. La llave va detrás de la almohadilla: el navegador no la manda a
// nadie, y aquí solo sale de ella dónde encontrarse y con qué se cierra lo que se dicen. Lo demás va directo de un aparato a otro.

const TEXTOS = {
  es: {
    titulo: "Un archivo para ti",
    buscando: "Buscando el Mac de quien te lo manda…",
    te_mandan: "Te mandan",
    guardar: "Guardar",
    directo: "Viene cifrado y directo desde su Mac. Para eso, los dos veis la dirección de Internet del otro.",
    preparando: "Preparando dónde guardarlo…",
    de: (van, total) => `${van} de ${total}`,
    quedan: (t) => `quedan ${t}`,
    s: (n) => `${n} s`, min: (n) => `${n} min`, h: (n) => `${n} h`,
    abierta: "Deja esta página abierta hasta que acabe. Si se corta, sigue por donde iba.",
    cortado: "Se ha cortado. Sigo llamando, y seguirá por donde iba.",
    comprobando: "Comprobando que ha llegado bien…",
    guardado: "Guardado",
    en_su_sitio: "Está donde has elegido.",
    en_descargas: "Mira en tus descargas. Si no ha salido, pulsa otra vez.",
    otra_vez: "Guardar otra vez",
    reintentar: "Probar otra vez",
    no_llego: "No llego a su Mac",
    no_contesta: "No contesta. Sigo llamando mientras tengas esto abierto.",
    no_une: "Contesta, pero vuestras redes no dejan que se conecten.",
    prueba_1: "Pídele que tenga el Mac despierto y Undaload abierto.",
    prueba_2: "Prueba desde otra red: con los datos del móvil o con otra wifi.",
    prueba_3: "Si estáis en la misma casa, que lo mande desde Compartir, en «En casa».",
    prueba_4: ["Si tienes un Mac, instala ", "Undaload", " y que te lo mande de la otra manera."],
    caducado: "Este enlace ya no vale", caducado_que: "Duran un día y sirven para una sola vez. Pídele otro.",
    quitado: "Ya no lo comparte", quitado_que: "Quien te lo mandaba ha quitado el enlace. No tienes nada a medias guardado.",
    cambiado: "El archivo ha cambiado", cambiado_que: "Ya no es el que te mandaba. Pídele que te lo mande de nuevo.",
    de_otro: "Lo está bajando otra persona", de_otro_que: "Cada enlace es para una sola. Pídele otro para ti.",
    incompleto: "A este enlace le falta un trozo", incompleto_que: "Ábrelo desde el mensaje original o cópialo entero.",
    sin_directa: "Este navegador no puede recibirlo", sin_directa_que: "No deja conexiones directas. Abre el enlace en Safari, Chrome, Edge o Firefox.",
    no_cabe: "No cabe en este navegador", no_cabe_que: (t) => `Son ${t} y no hay sitio libre suficiente. En un ordenador, Chrome o Edge lo guardan directamente en el disco.`,
    no_guarda: "No se ha podido guardar", no_guarda_que: "Mira si queda sitio en el disco y prueba otra vez.",
    mal: "No ha llegado bien", mal_que: "Lo que ha llegado no coincide con lo que se mandó. Prueba otra vez.",
    pie: "Enviado con Undaload",
  },
  en: {
    titulo: "A file for you",
    buscando: "Looking for the sender's Mac…",
    te_mandan: "Sent to you",
    guardar: "Save",
    directo: "It comes encrypted, straight from their Mac. For that to work, you each see the other's internet address.",
    preparando: "Getting ready to save it…",
    de: (van, total) => `${van} of ${total}`,
    quedan: (t) => `${t} left`,
    s: (n) => `${n} s`, min: (n) => `${n} min`, h: (n) => `${n} h`,
    abierta: "Keep this page open until it's done. If it drops, it picks up where it left off.",
    cortado: "The connection dropped. Still calling, and it will pick up where it left off.",
    comprobando: "Checking it arrived in one piece…",
    guardado: "Saved",
    en_su_sitio: "It's where you chose to put it.",
    en_descargas: "Check your downloads. If it's not there, press again.",
    otra_vez: "Save again",
    reintentar: "Try again",
    no_llego: "Can't reach their Mac",
    no_contesta: "No answer. Still calling while you keep this open.",
    no_une: "It answers, but your networks won't let the two connect.",
    prueba_1: "Ask them to keep the Mac awake with Undaload open.",
    prueba_2: "Try another network: mobile data or a different Wi-Fi.",
    prueba_3: "If you're in the same home, they can send it from Share, under “On your network”.",
    prueba_4: ["If you have a Mac, install ", "Undaload", " and they can send it the other way."],
    caducado: "This link no longer works", caducado_que: "Links last a day and work once. Ask for a new one.",
    quitado: "It's no longer shared", quitado_que: "The sender removed the link. Nothing half-saved was left behind.",
    cambiado: "The file has changed", cambiado_que: "It's no longer the one they were sending. Ask them to send it again.",
    de_otro: "Someone else is getting it", de_otro_que: "Each link is for one person. Ask for one of your own.",
    incompleto: "Part of this link is missing", incompleto_que: "Open it from the original message, or copy the whole thing.",
    sin_directa: "This browser can't receive it", sin_directa_que: "It doesn't allow direct connections. Open the link in Safari, Chrome, Edge or Firefox.",
    no_cabe: "It won't fit in this browser", no_cabe_que: (t) => `It's ${t} and there isn't enough free space. On a computer, Chrome or Edge can save it straight to disk.`,
    no_guarda: "Couldn't save it", no_guarda_que: "Check there's space left on the disk and try again.",
    mal: "It didn't arrive intact", mal_que: "What arrived doesn't match what was sent. Try again.",
    pie: "Sent with Undaload",
  },
  zh: {
    titulo: "有人给你发了一个文件",
    buscando: "正在寻找发送者的 Mac…",
    te_mandan: "发给你的是",
    guardar: "存储",
    directo: "文件经过加密，直接来自对方的 Mac。为此，你们双方都能看到对方的网络地址。",
    preparando: "正在准备存储位置…",
    de: (van, total) => `${van} / ${total}`,
    quedan: (t) => `还剩 ${t}`,
    s: (n) => `${n} 秒`, min: (n) => `${n} 分钟`, h: (n) => `${n} 小时`,
    abierta: "完成之前请不要关闭此页面。如果中断，会从断开处继续。",
    cortado: "连接中断了。正在重新呼叫，会从断开处继续。",
    comprobando: "正在检查文件是否完整…",
    guardado: "已存储",
    en_su_sitio: "文件在你选择的位置。",
    en_descargas: "请查看下载内容。如果没有出现，请再按一次。",
    otra_vez: "再次存储",
    reintentar: "重试",
    no_llego: "连接不到对方的 Mac",
    no_contesta: "没有应答。只要此页面开着，就会继续呼叫。",
    no_une: "对方有应答，但你们的网络不允许两台设备直接连接。",
    prueba_1: "请对方让 Mac 保持唤醒并打开 Undaload。",
    prueba_2: "换个网络试试：手机流量或其他 Wi-Fi。",
    prueba_3: "如果你们在同一个家里，对方可以在“共享”的“家中”里发送。",
    prueba_4: ["如果你有 Mac，可以安装 ", "Undaload", "，让对方用另一种方式发送。"],
    caducado: "此链接已失效", caducado_que: "链接有效期为一天，只能使用一次。请对方再发一个。",
    quitado: "对方已停止共享", quitado_que: "发送者移除了链接。这里没有留下未完成的文件。",
    cambiado: "文件已更改", cambiado_que: "它已不是对方要发的那个文件。请对方重新发送。",
    de_otro: "另一个人正在接收", de_otro_que: "每个链接只供一人使用。请对方给你单独发一个。",
    incompleto: "此链接不完整", incompleto_que: "请从原始消息中打开，或复制完整链接。",
    sin_directa: "此浏览器无法接收", sin_directa_que: "它不允许直接连接。请用 Safari、Chrome、Edge 或 Firefox 打开链接。",
    no_cabe: "此浏览器放不下", no_cabe_que: (t) => `文件大小为 ${t}，可用空间不足。在电脑上，Chrome 或 Edge 可以直接存到磁盘。`,
    no_guarda: "无法存储", no_guarda_que: "请检查磁盘剩余空间，然后重试。",
    mal: "文件不完整", mal_que: "收到的内容与发送的不一致。请重试。",
    pie: "通过 Undaload 发送",
  },
};
const lengua = (navigator.languages ?? [navigator.language]).map((l) => l.slice(0, 2)).find((l) => l in TEXTOS) ?? "en";
const T = TEXTOS[lengua];
document.documentElement.lang = lengua === "zh" ? "zh-Hans" : lengua;

const $ = (id) => document.getElementById(id);
const BLOQUE = 1 << 20;
/** Sin disco donde ir guardando, todo va en la memoria: más de esto puede cerrar la pestaña. */
const EN_MEMORIA = 500 * BLOQUE;
const espera = (ms) => new Promise((r) => setTimeout(r, ms));

// ── El agua ─────────────────────────────────────────────────────────────────────────────────────────────────────────────
// La de la app: puntos que crecen con un tramado ordenado y tres ondas que no se repiten. Sube con lo que llega.
const Agua = (() => {
  const CELDA = 6;
  const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((n) => (n + 0.5) / 16);
  const lienzo = $("mar");
  const pincel = lienzo.getContext("2d");
  const calma = matchMedia("(prefers-reduced-motion: reduce)");
  let ancho = 0, alto = 0, nivel = 0.2, quiere = 0.2, viva = false, pedido = 0, ultimo = 0, tiempo = 7, tintas = [];

  function colores() {
    // Los de `light-dark()` no se resuelven al leer la variable: los da un elemento que los lleve puestos.
    const muestra = document.createElement("i");
    document.body.append(muestra);
    tintas = [1, 2, 3, 4].map((n) => {
      muestra.style.color = `var(--agua-${n})`;
      return getComputedStyle(muestra).color;
    });
    muestra.remove();
  }
  function medir() {
    const caja = lienzo.getBoundingClientRect();
    const densidad = Math.min(devicePixelRatio || 1, 2);
    [ancho, alto] = [caja.width, caja.height];
    lienzo.width = Math.round(ancho * densidad);
    lienzo.height = Math.round(alto * densidad);
    pincel.setTransform(densidad, 0, 0, densidad, 0, 0);
    pintar();
    seguir();
  }
  function pintar() {
    if (alto < 24 || !tintas.length) return;
    pincel.clearRect(0, 0, ancho, alto);
    const degradado = pincel.createLinearGradient(0, 0, ancho, 0);
    tintas.forEach((t, i) => degradado.addColorStop(i / 3, t));
    pincel.fillStyle = degradado;
    pincel.beginPath();
    const bravura = (viva ? 1 : 0.7) * Math.min(1, alto / 160);
    for (let x = 0, c = 0; x < ancho; x += CELDA, c++) {
      const ola = Math.sin(x * 0.021 + tiempo * 0.9) * 9 + Math.sin(x * 0.047 - tiempo * 1.35) * 4 + Math.sin(x * 0.0093 + tiempo * 0.55) * 12;
      const orilla = alto - (alto - 26) * nivel + ola * bravura;
      for (let y = Math.max(0, Math.floor(orilla / CELDA) - 1) * CELDA, f = y / CELDA; y < alto; y += CELDA, f++) {
        const hondo = y - orilla;
        if (hondo <= -CELDA) continue;
        const nace = Math.min(1, hondo / CELDA + 1);
        const luz = Math.max(0.2, Math.exp(-Math.max(0, hondo) / 60)) + Math.sin(x * 0.03 + y * 0.05 + tiempo) * 0.06;
        const punto = Math.min(1, luz * 1.5 - BAYER[(f % 4) * 4 + (c % 4)] * 0.42);
        if (punto <= 0.05) continue;
        const r = punto * nace * CELDA * 0.42;
        pincel.moveTo(x + CELDA / 2 + r, y + CELDA / 2);
        pincel.arc(x + CELDA / 2, y + CELDA / 2, r, 0, 6.2832);
      }
    }
    pincel.fill();
  }
  function paso(ahora) {
    pedido = 0;
    const va = Math.min(0.1, (ahora - ultimo) / 1000 || 0);
    if (va >= 0.03) {
      ultimo = ahora;
      tiempo += va * (viva ? 1 : 0.45);
      nivel += (quiere - nivel) * Math.min(1, va * 3);
      pintar();
    }
    seguir();
  }
  function seguir() {
    if (pedido || document.hidden || alto < 24 || calma.matches) return;
    pedido = requestAnimationFrame(paso);
  }
  const cambia = () => { colores(); pintar(); };
  new ResizeObserver(medir).observe(lienzo);
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", cambia);
  document.addEventListener("visibilitychange", seguir);
  calma.addEventListener("change", seguir);
  cambia();
  return {
    poner(cuanto, moverse) {
      quiere = 0.2 + cuanto * 0.8;
      viva = moverse;
      if (calma.matches) { nivel = quiere; pintar(); }
      seguir();
    },
  };
})();

// ── Lo que se ve ────────────────────────────────────────────────────────────────────────────────────────────────────────
const numeros = new Intl.NumberFormat(document.documentElement.lang, { maximumFractionDigits: 1 });
function tamano(bytes) {
  // Como lo cuenta un Mac: de mil en mil.
  const nombres = ["B", "KB", "MB", "GB", "TB"];
  let n = 0;
  while (bytes >= 1000 && n < 4) { bytes /= 1000; n++; }
  return `${numeros.format(n < 2 ? Math.round(bytes) : bytes)} ${nombres[n]}`;
}
function tiempo(segundos) {
  if (segundos < 60) return T.s(Math.max(1, Math.round(segundos)));
  return segundos < 5400 ? T.min(Math.round(segundos / 60)) : T.h(numeros.format(segundos / 3600));
}

let leido = "";
/** Pone la página entera de una vez: lo que no se diga, no está. */
function ver({ antes = "", titulo = T.titulo, cuanto = "", va = null, dicho = "", salidas = false, hacer = null, otra = null, aviso = "", agua = 0, viva = false }) {
  $("antes").textContent = antes;
  $("titulo").textContent = titulo;
  $("cuanto").textContent = cuanto;
  $("dicho").textContent = dicho;
  $("aviso").textContent = aviso;
  $("salidas").hidden = !salidas;
  $("barra").hidden = va === null;
  if (va !== null) { $("barra").value = va; $("barra").setAttribute("aria-label", titulo); }
  for (const [id, que] of [["hacer", hacer], ["otra", otra]]) {
    const boton = $(id);
    boton.hidden = !que;
    boton.disabled = false;
    if (que) [boton.textContent, boton.onclick] = que;
  }
  Agua.poner(agua, viva);
  // Quien no ve la pantalla se entera de cada cambio de situación, no de cada megabyte.
  const oido = [antes, titulo, dicho].filter(Boolean).join(". ");
  if (oido !== leido) $("voz").textContent = leido = oido;
  document.title = va === null ? `${titulo} · Undaload` : `${Math.floor(va * 100)} % · ${titulo}`;
}
const [delante, enlace, detras] = T.prueba_4;
const cuarta = document.createElement("a");
cuarta.href = "https://github.com/SwonDev/Undaload/releases/latest";
cuarta.textContent = enlace;
for (const t of [[T.prueba_1], [T.prueba_2], [T.prueba_3], [delante, cuarta, detras]]) {
  const li = document.createElement("li");
  li.append(...t);
  $("salidas").append(li);
}
$("pie").textContent = T.pie;

// ── La llave del enlace ─────────────────────────────────────────────────────────────────────────────────────────────────
const textoABytes = (t) => new TextEncoder().encode(t);
const hex = (b) => Array.from(b, (n) => n.toString(16).padStart(2, "0")).join("");
const deBase64 = (t) => Uint8Array.from(atob(t.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
const aBase64 = (b) => {
  let t = "";
  for (let i = 0; i < b.length; i += 8192) t += String.fromCharCode(...b.subarray(i, i + 8192));
  return btoa(t).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
};

class Llave {
  static async leer(detras) {
    // «1.secreto.servidor~servidor»: los servidores llevan puntos.
    const [, version, secreto, servidores] = detras.match(/^(\d+)\.([^.]*)\.(.+)$/) ?? [];
    if (version !== "1" || !/^[\w-]{43}$/.test(secreto ?? "") || !servidores) return null;
    const suyos = servidores.split("~").filter((s) => /^[a-z0-9.-]+(:\d+)?$/i.test(s)).slice(0, 5);
    if (!suyos.length) return null;
    const suya = new Llave();
    suya.servidores = suyos;
    suya.base = await crypto.subtle.importKey("raw", deBase64(secreto), "HKDF", false, ["deriveBits", "deriveKey"]);
    const [mia, delMac] = await Promise.all(["navegador", "mac"].map(async (de) => ({
      sala: hex(new Uint8Array(await crypto.subtle.deriveBits(suya.#para(`sala ${de}`), suya.base, 256)).slice(0, 16)),
      clave: await crypto.subtle.deriveKey(suya.#para(`clave ${de}`), suya.base, { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]),
    })));
    return Object.assign(suya, { mia, delMac });
  }
  #para(que) {
    return { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(32), info: textoABytes(`undaload enlace 1 ${que}`) };
  }
  async cerrar(que) {
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const datos = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv }, this.mia.clave, textoABytes(JSON.stringify(que))));
    const junto = new Uint8Array(12 + datos.length);
    junto.set(iv);
    junto.set(datos, 12);
    return aBase64(junto);
  }
  async abrir(cerrado) {
    try {
      const junto = deBase64(cerrado);
      const datos = await crypto.subtle.decrypt({ name: "AES-GCM", iv: junto.slice(0, 12) }, this.delMac.clave, junto.slice(12));
      return JSON.parse(new TextDecoder().decode(datos));
    } catch {
      return null;
    }
  }
}

// ── La firma que piden los repetidores (BIP-340) ────────────────────────────────────────────────────────────────────────
// Con una clave que nace y muere con la página. No protege nada: lo que importa va cerrado con la llave del enlace.
const Firma = (() => {
  const P = 2n ** 256n - 2n ** 32n - 977n;
  const N = 0xfffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141n;
  const G = [0x79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798n, 0x483ada7726a3c4655da4fbfc0e1108a8fd17b448a68554199c47d08ffb10d4b8n];
  const m = (a, n = P) => ((a % n) + n) % n;
  function inverso(a, n = P) {
    let [r, s, x, y] = [m(a, n), n, 1n, 0n];
    while (r > 1n) { const q = s / r; [r, s] = [s - q * r, r]; [x, y] = [y - q * x, x]; }
    return m(x, n);
  }
  function suma(a, b) {
    if (!a) return b;
    if (!b) return a;
    if (a[0] === b[0] && a[1] !== b[1]) return null;
    const pendiente = a[0] === b[0] ? m(3n * a[0] * a[0] * inverso(2n * a[1])) : m((b[1] - a[1]) * inverso(b[0] - a[0]));
    const x = m(pendiente * pendiente - a[0] - b[0]);
    return [x, m(pendiente * (a[0] - x) - a[1])];
  }
  function veces(n) {
    let [r, p] = [null, G];
    for (; n > 0n; n >>= 1n) { if (n & 1n) r = suma(r, p); p = suma(p, p); }
    return r;
  }
  const bytes = (n) => Uint8Array.from(n.toString(16).padStart(64, "0").match(/../g), (h) => parseInt(h, 16));
  const numero = (b) => BigInt(`0x${hex(b)}`);
  const sha = async (...partes) => new Uint8Array(await crypto.subtle.digest("SHA-256", new Uint8Array(await new Blob(partes).arrayBuffer())));
  const marcada = async (marca, ...partes) => { const t = await sha(textoABytes(marca)); return sha(t, t, ...partes); };
  async function firmar(id, d0) {
    const p = veces(d0);
    const d = p[1] & 1n ? N - d0 : d0;
    const azar = numero(await marcada("BIP0340/aux", crypto.getRandomValues(new Uint8Array(32))));
    const k0 = m(numero(await marcada("BIP0340/nonce", bytes(d ^ azar), bytes(p[0]), id)), N);
    const r = veces(k0);
    const k = r[1] & 1n ? N - k0 : k0;
    const e = m(numero(await marcada("BIP0340/challenge", bytes(r[0]), bytes(p[0]), id)), N);
    return hex(bytes(r[0])) + hex(bytes(m(k + e * d, N)));
  }
  const clave = m(numero(crypto.getRandomValues(new Uint8Array(32))), N - 1n) + 1n;
  const quien = hex(bytes(veces(clave)[0]));
  const clase = async (sala) => { const s = await sha(textoABytes(sala)); return 20000 + ((s[0] << 8) | s[1]) % 10000; };
  return {
    clase,
    async mensaje(sala, content) {
      const [kind, tags, created_at] = [await clase(sala), [["x", sala]], Math.floor(Date.now() / 1000)];
      const id = await sha(textoABytes(JSON.stringify([0, quien, created_at, kind, tags, content])));
      return JSON.stringify(["EVENT", { id: hex(id), pubkey: quien, created_at, kind, tags, content, sig: await firmar(id, clave) }]);
    },
  };
})();

// ── Encontrarse ─────────────────────────────────────────────────────────────────────────────────────────────────────────
/** Los repetidores, mientras hace falta que los dos se digan algo. */
class Sala {
  #hilos = [];
  #oyentes = new Set();
  constructor(llave) {
    this.llave = llave;
    for (const servidor of llave.servidores) this.#llamar(servidor);
  }
  async #llamar(servidor) {
    const clase = await Firma.clase(this.llave.delMac.sala);
    let ws;
    try { ws = new WebSocket(`wss://${servidor}/`); } catch { return; }
    this.#hilos.push(ws);
    ws.onopen = () => ws.send(JSON.stringify(["REQ", "u", { kinds: [clase], "#x": [this.llave.delMac.sala] }]));
    ws.onmessage = async ({ data }) => {
      let m;
      try { m = JSON.parse(data); } catch { return; }
      if (m?.[0] !== "EVENT" || typeof m[2]?.content !== "string") return;
      const dicho = await this.llave.abrir(m[2].content);
      if (dicho) for (const oye of this.#oyentes) oye(dicho);
    };
  }
  async decir(que) {
    const mensaje = await Firma.mensaje(this.llave.mia.sala, await this.llave.cerrar(que));
    for (const ws of this.#hilos) {
      if (ws.readyState === WebSocket.OPEN) ws.send(mensaje);
      else if (ws.readyState === WebSocket.CONNECTING) ws.addEventListener("open", () => ws.send(mensaje), { once: true });
    }
  }
  oir(hacer) { this.#oyentes.add(hacer); return () => this.#oyentes.delete(hacer); }
  cerrar() { for (const ws of this.#hilos) ws.close(); }
}

const alAzar = () => hex(crypto.getRandomValues(new Uint8Array(16)));
class Problema extends Error { constructor(cual) { super(cual); this.cual = cual; } }

/** Llama al Mac y da el canal abierto. */
async function llamar(llave, quien) {
  const pc = new RTCPeerConnection({ iceServers: [{ urls: "stun:stun.cloudflare.com:3478" }] });
  const canal = pc.createDataChannel("undaload");
  canal.binaryType = "arraybuffer";
  const sala = new Sala(llave);
  try {
    await pc.setLocalDescription(await pc.createOffer());
    // Las direcciones salen en un momento; la que tarde más no merece la espera.
    if (pc.iceGatheringState !== "complete") {
      await Promise.race([espera(2500), new Promise((r) => pc.addEventListener("icegatheringstatechange", () => pc.iceGatheringState === "complete" && r()))]);
    }
    const id = alAzar();
    const contesta = new Promise((bien, mal) => sala.oir(({ sdp, no }) => {
      if (sdp?.id === id) bien(sdp.sdp);
      if (no?.id === id) mal(new Problema({ de_otro: "de_otro", ya_no_vale: "caducado" }[no.no] ?? "no_contesta"));
    }));
    contesta.catch(() => {});
    const abierto = new Promise((bien) => { canal.onopen = bien; });
    let suya = null;
    for (let vez = 0; vez < 3 && !suya; vez++) {
      await sala.decir({ id, quien, sdp: pc.localDescription.sdp });
      suya = await Promise.race([contesta, espera(3500)]);
    }
    if (!suya) throw new Problema("no_contesta");
    await pc.setRemoteDescription({ type: "answer", sdp: suya });
    if (!(await Promise.race([abierto.then(() => true), espera(12000)]))) throw new Problema("no_une");
    return { pc, canal };
  } catch (e) {
    pc.close();
    throw e;
  } finally {
    sala.cerrar();
  }
}

// ── Guardarlo ───────────────────────────────────────────────────────────────────────────────────────────────────────────
// Lo que escribe en el disco del navegador, aparte para no parar la página. Lo que hay de otra vez sirve para seguir.
const DISCO = `
let archivo, va = 0;
onmessage = async ({ data: { orden, nombre, datos, sitio } }) => {
  try {
    if (orden === "abrir") {
      const raiz = await navigator.storage.getDirectory();
      const suyo = await raiz.getFileHandle(nombre, { create: true });
      // Al recargar la página, la de antes tarda un momento en soltarlo.
      for (let vez = 0; !archivo; vez++) {
        try { archivo = await suyo.createSyncAccessHandle(); } catch (e) {
          if (vez === 15) throw e;
          await new Promise((r) => setTimeout(r, 200));
        }
      }
      va = archivo.getSize();
      postMessage({ va });
    } else if (orden === "cortar") {
      archivo.truncate(sitio); va = sitio; postMessage({ va });
    } else if (orden === "poner") {
      if (archivo.write(new Uint8Array(datos), { at: va }) !== datos.byteLength) throw new Error("lleno");
      va += datos.byteLength;
      // Lo que no se manda al disco se pierde si se cierra la pestaña.
      if (va % ${8 * BLOQUE} === 0) archivo.flush();
      postMessage({ va });
    } else { archivo?.flush(); archivo?.close(); postMessage({ va }); }
  } catch (e) { postMessage({ mal: String(e) }); }
};`;

const MARCA = "undaload-";
/** Lo a medias de otros enlaces no se queda ocupando sitio. */
async function limpiar(menos = "") {
  try {
    const raiz = await navigator.storage.getDirectory();
    for await (const nombre of raiz.keys()) {
      if (nombre.startsWith(MARCA) && nombre !== menos) await raiz.removeEntry(nombre).catch(() => {});
    }
  } catch { /* No tiene disco propio: nada que limpiar. */ }
}

/** En el sitio que elija la persona, directo. */
class EnSuSitio {
  van = 0;
  static async abrir(nombre) {
    const donde = await showSaveFilePicker({ suggestedName: nombre });
    return Object.assign(new EnSuSitio(), { hoja: await donde.createWritable() });
  }
  async poner(datos) { await this.hoja.write(datos); this.van += datos.byteLength; }
  async vaciar() { await this.hoja.seek(0); await this.hoja.truncate(0); this.van = 0; }
  async acabar() { await this.hoja.close(); return T.en_su_sitio; }
  async dejar() { await this.hoja.abort().catch(() => {}); }
}

/** En el disco del navegador, y de ahí a Descargas. */
class EnElNavegador {
  van = 0;
  static async abrir(sala, nombre, total) {
    // Hay navegadores que solo lo dan a medias: si aquí falla, va a la memoria.
    await navigator.storage.getDirectory();
    const suyo = Object.assign(new EnElNavegador(), { nombre, dentro: MARCA + sala.slice(0, 16) });
    await limpiar(suyo.dentro);
    const { quota = 0, usage = 0 } = await navigator.storage.estimate();
    const guion = URL.createObjectURL(new Blob([DISCO], { type: "text/javascript" }));
    const politica = globalThis.trustedTypes?.createPolicy("undaload-disco", { createScriptURL: (u) => u });
    suyo.obrero = new Worker(politica ? politica.createScriptURL(guion) : guion);
    suyo.van = await suyo.#pedir({ orden: "abrir", nombre: suyo.dentro });
    if (quota - usage < total - suyo.van) { await suyo.dejar(); throw new Problema("no_cabe"); }
    // Solo hay bloques enteros, salvo si se cerró a mitad de uno.
    const enteros = Math.floor(Math.min(suyo.van, total) / BLOQUE) * BLOQUE;
    if (suyo.van !== enteros) suyo.van = await suyo.#pedir({ orden: "cortar", sitio: enteros });
    return suyo;
  }
  #pedir(que, lleva = []) {
    return new Promise((bien, mal) => {
      this.obrero.onmessage = ({ data }) => ("mal" in data ? mal(new Problema("no_guarda")) : bien(data.va));
      this.obrero.onerror = () => mal(new Problema("no_guarda"));
      this.obrero.postMessage(que, lleva);
    });
  }
  async poner(datos) { this.van = await this.#pedir({ orden: "poner", datos }, [datos]); }
  async vaciar() { this.van = await this.#pedir({ orden: "cortar", sitio: 0 }); }
  async acabar() {
    await this.#pedir({ orden: "cerrar" });
    this.obrero.terminate();
    const raiz = await navigator.storage.getDirectory();
    this.archivo = await (await raiz.getFileHandle(this.dentro)).getFile();
    this.bajar();
    // Descargas hace su propia copia: con tiempo de sobra para acabarla, esta sobra.
    setTimeout(() => limpiar(), 60_000 + this.archivo.size / 20_000);
    return T.en_descargas;
  }
  bajar() {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(this.archivo);
    a.download = this.nombre;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
  }
  async dejar() {
    // Si ya no contesta, se cierra igual.
    await Promise.race([this.#pedir({ orden: "cerrar" }).catch(() => {}), espera(1000)]);
    this.obrero.terminate();
    await limpiar();
  }
}

/** En la memoria, si no hay otro sitio. */
class EnLaMemoria extends EnElNavegador {
  trozos = [];
  constructor(nombre) { super(); this.nombre = nombre; }
  async poner(datos) { this.trozos.push(datos); this.van += datos.byteLength; }
  async vaciar() { this.trozos = []; this.van = 0; }
  async acabar() { this.archivo = new Blob(this.trozos, { type: "application/octet-stream" }); this.bajar(); return T.en_descargas; }
  async dejar() { this.trozos = []; }
}

async function dondeGuardar(llave, que) {
  if ("showSaveFilePicker" in globalThis) return EnSuSitio.abrir(que.nombre);
  try {
    return await EnElNavegador.abrir(llave.mia.sala, que.nombre, que.tamano);
  } catch (e) {
    if (e instanceof Problema && e.cual === "no_cabe") throw e;
    if (que.tamano > EN_MEMORIA) throw new Problema("no_cabe");
    return new EnLaMemoria(que.nombre);
  }
}

// ── De principio a fin ──────────────────────────────────────────────────────────────────────────────────────────────────
/** Un nombre que viene de otro: sin letras que no se ven ni que lo den la vuelta. */
const limpio = (n) => (String(n).replace(/[\p{Cc}\p{Cf}\u2028\u2029/\\]/gu, "").trim().slice(0, 200) || "archivo");

/** Una conexión, hasta que acabe o se corte. Dice «cortado» para que se vuelva a llamar. */
async function recibir({ pc, canal }, estado, alSaber) {
  return new Promise((bien, mal) => {
    let [junto, lleno, cola, vigila] = [null, 0, Promise.resolve(), 0];
    const sumas = [];
    const fuera = (e) => { clearInterval(vigila); canal.onmessage = canal.onclose = null; pc.close(); e ? mal(e) : bien("cortado"); };
    canal.onclose = () => fuera();
    // Si la wifi se va, el canal tarda en enterarse.
    let callado = 0;
    vigila = setInterval(() => {
      callado = ["disconnected", "failed"].includes(pc.connectionState) ? callado + 1 : 0;
      if (callado > 5 || pc.connectionState === "closed") fuera();
    }, 1000);
    const guardar = (datos) => {
      cola = cola.then(async () => {
        sumas.push(new Uint8Array(await crypto.subtle.digest("SHA-256", datos)));
        const mide = datos.byteLength;
        await estado.sitio.poner(datos);
        estado.llegan += mide;
        if (canal.readyState === "open") canal.send(JSON.stringify({ van: estado.sitio.van }));
      }).catch(fuera);
    };
    const nuevo = () => {
      const quedan = estado.que.tamano - estado.recibidos;
      junto = new Uint8Array(Math.min(BLOQUE, quedan));
      lleno = 0;
    };
    estado.traer = () => {
      estado.recibidos = estado.sitio.van;
      sumas.length = 0;
      nuevo();
      canal.send(JSON.stringify({ trae: estado.sitio.van }));
    };
    canal.onmessage = ({ data }) => {
      if (typeof data !== "string") {
        const b = new Uint8Array(data);
        if (!junto || lleno + b.length > junto.length) return fuera(new Problema("mal"));
        junto.set(b, lleno);
        lleno += b.length;
        estado.recibidos += b.length;
        if (lleno === junto.length) { guardar(junto.buffer); nuevo(); }
        return;
      }
      const dicho = JSON.parse(data);
      if (dicho.es) alSaber({ ...dicho.es, nombre: limpio(dicho.es.nombre) });
      else if (dicho.adios) fuera(new Problema({ quitado: "quitado", caducado: "caducado" }[dicho.adios] ?? "cambiado"));
      else if (dicho.fin) {
        cola = cola.then(async () => {
          const todas = new Uint8Array(await new Blob(sumas).arrayBuffer());
          const suma = hex(new Uint8Array(await crypto.subtle.digest("SHA-256", todas)));
          if (suma !== dicho.fin || estado.sitio.van !== estado.que.tamano) throw new Problema("mal");
          estado.dicho = await estado.sitio.acabar();
          canal.send(JSON.stringify("listo"));
          clearInterval(vigila);
          canal.onclose = null;
          setTimeout(() => pc.close(), 2000);
          bien("entero");
        }).catch(fuera);
      }
    };
    if (estado.sitio) estado.traer();
  });
}

async function empezar() {
  if (!("RTCPeerConnection" in globalThis) || !crypto.subtle) {
    return ver({ titulo: T.sin_directa, dicho: T.sin_directa_que });
  }
  const llave = await Llave.leer(location.hash.slice(1)).catch(() => null);
  if (!llave) return ver({ titulo: T.incompleto, dicho: T.incompleto_que });
  // Quién es este navegador: si se corta o se recarga la página, el Mac sabe que es el mismo. Muere con la pestaña.
  let quien = null;
  try { quien = sessionStorage.getItem(llave.mia.sala); } catch { /* Sin él, solo se pierde poder recargar. */ }
  quien ??= alAzar();
  try { sessionStorage.setItem(llave.mia.sala, quien); } catch { /* Lo mismo. */ }

  const estado = { que: null, sitio: null, llegan: 0, recibidos: 0 };
  let [ritmo, antes, cuando, dibuja, despierta] = [0, 0, 0, 0, null];
  const cuenta = () => {
    const total = estado.que.tamano;
    const ahora = performance.now();
    if (ahora - cuando > 900) {
      const este = ((estado.llegan - antes) / (ahora - cuando)) * 1000;
      ritmo = cuando ? ritmo * 0.6 + este * 0.4 : 0;
      [antes, cuando] = [estado.llegan, ahora];
    }
    const van = estado.sitio.van;
    const partes = [T.de(tamano(van), tamano(total))];
    if (ritmo > 1000) partes.push(`${tamano(ritmo)}/s`, T.quedan(tiempo((total - van) / ritmo)));
    ver({ antes: T.te_mandan, titulo: estado.que.nombre, cuanto: partes.join(" · "), va: total ? van / total : 1, aviso: T.abierta, agua: total ? van / total : 1, viva: true });
  };
  const guardar = async () => {
    $("hacer").disabled = true;
    try {
      estado.sitio = await dondeGuardar(llave, estado.que);
    } catch (e) {
      // Ha cerrado el cuadro sin elegir: sigue ahí.
      if (e?.name === "AbortError") return ofrecer();
      throw e;
    }
    despierta = await navigator.wakeLock?.request("screen").catch(() => null);
    estado.llegan = 0;
    dibuja = setInterval(cuenta, 250);
    cuenta();
    estado.traer?.();
  };
  let falla = null;
  const ofrecer = () => ver({
    antes: T.te_mandan, titulo: estado.que.nombre, cuanto: tamano(estado.que.tamano), aviso: T.directo, agua: 0.12,
    hacer: [T.guardar, () => guardar().catch((e) => falla(e))],
  });

  ver({ dicho: T.buscando, viva: true });
  for (let fallos = 0; ; ) {
    let fin;
    try {
      const linea = await llamar(llave, quien);
      fallos = 0;
      fin = await Promise.race([
        recibir(linea, estado, (que) => {
          estado.que = que;
          if (!estado.sitio) ofrecer();
        }),
        new Promise((_, mal) => { falla = mal; }),
      ]);
    } catch (e) {
      const cual = e instanceof Problema ? e.cual : "no_guarda";
      // Al cerrar y volver a abrir, el Mac tarda un momento en saber que el de antes se ha ido.
      if (cual === "de_otro" && fallos++ < 3) { await espera(7000); continue; }
      if (cual === "no_contesta" || cual === "no_une") {
        fallos++;
        clearInterval(dibuja);
        if (estado.sitio) ver({ antes: T.te_mandan, titulo: estado.que.nombre, dicho: T.cortado, va: estado.sitio.van / estado.que.tamano, agua: estado.sitio.van / estado.que.tamano });
        else ver({ titulo: T.no_llego, dicho: T[cual], salidas: true, hacer: [T.reintentar, () => location.reload()] });
        await espera(Math.min(30, 2 ** fallos) * 1000);
        continue;
      }
      clearInterval(dibuja);
      despierta?.release();
      await estado.sitio?.dejar();
      const dicho = T[`${cual}_que`];
      return ver({
        titulo: T[cual], dicho: typeof dicho === "function" ? dicho(tamano(estado.que.tamano)) : dicho,
        hacer: ["no_guarda", "mal"].includes(cual) ? [T.reintentar, () => location.reload()] : null,
      });
    }
    clearInterval(dibuja);
    if (fin === "entero") {
      despierta?.release();
      const otra = estado.sitio.bajar ? [T.otra_vez, () => estado.sitio.bajar()] : null;
      return ver({ antes: T.guardado, titulo: estado.que.nombre, cuanto: tamano(estado.que.tamano), dicho: estado.dicho, otra, agua: 1 });
    }
    // Se ha cortado: se vuelve a llamar enseguida.
    if (estado.sitio) {
      ver({ antes: T.te_mandan, titulo: estado.que.nombre, dicho: T.cortado, va: estado.sitio.van / estado.que.tamano, agua: estado.sitio.van / estado.que.tamano });
      [antes, cuando, ritmo] = [estado.llegan, 0, 0];
      dibuja = 0;
      const seguir = estado.sitio;
      await espera(800);
      if (seguir === estado.sitio) dibuja = setInterval(() => estado.recibidos > estado.sitio.van || estado.llegan > antes ? cuenta() : null, 250);
    } else {
      ver({ dicho: T.buscando, viva: true });
      await espera(800);
    }
  }
}
if (!globalThis.PROBANDO) empezar();
