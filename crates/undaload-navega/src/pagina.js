// Corre en un mundo aparte: ve la página y la página no lo ve a él ni puede cambiarle nada. Lo que devuelve lo
// ha escrito otro y se trata como tal.
(() => {
  "use strict";
  // En el marco de otro sitio se pone al ir a mirarlo, y puede que ya estuviera.
  if (Object.hasOwn(globalThis, "undaload")) return;
  const LARGO = 160;
  const limpio = (t, n = LARGO) =>
    String(t ?? "").replace(/[\p{Cc}\p{Cf}\s]+/gu, " ").trim().slice(0, n);
  const avisar = (que) => webkit.messageHandlers.undaload.postMessage(que);

  const seVe = (e) => {
    if (!e.isConnected || !e.checkVisibility?.({ opacityProperty: true, visibilityProperty: true })) return false;
    const c = e.getBoundingClientRect();
    return c.width >= 4 && c.height >= 4;
  };

  // ------------------------------------------------------------------ lo que se puede bajar

  const DE_ARCHIVO =
    /\.(torrent|metalink|zip|rar|7z|tar|gz|tgz|xz|bz2|zst|iso|img|dmg|pkg|exe|msi|deb|rpm|apk|jar|pdf|epub|mobi|azw3|cbz|cbr|djvu|docx?|xlsx?|pptx?|odt|ods|csv|srt|vtt|ass|mp3|m4a|m4b|flac|ogg|opus|wav|aac|mp4|m4v|mkv|webm|avi|mov|ts|gguf|safetensors)$/i;
  const DE_VIDEO = /\.(mp4|m4v|mkv|webm|avi|mov|ts|m3u8|mpd)$/i;
  const DE_AUDIO = /\.(mp3|m4a|m4b|flac|ogg|opus|wav|aac)$/i;

  // Lo que dice la propia página de adónde lleva un enlace, cuando la dirección no lo dice.
  const TIPOS = [
    [/^application\/x-bittorrent/i, "torrent"],
    [/^video\//i, "video"],
    [/^audio\//i, "audio"],
    [/^application\/(epub|pdf|zip|gzip|vnd\.|octet-stream|x-(mobi|rar|7z|tar|gzip|iso|apple))/i, "archivo"],
  ];

  const leer = (u, de = document) => {
    try {
      return new URL(u, de.baseURI);
    } catch {
      return null;
    }
  };
  const deArchivo = (u) => {
    try {
      return decodeURIComponent(u.pathname.split("/").pop() || "");
    } catch {
      return u.pathname.split("/").pop() || "";
    }
  };

  function cosas() {
    const salen = new Map();
    const poner = (clase, url, nombre) => {
      if (salen.size < 500 && url.length < 16384 && !salen.has(url)) {
        salen.set(url, { clase, url, nombre: limpio(nombre) });
      }
    };
    for (const a of document.querySelectorAll("a[href]")) {
      const crudo = a.getAttribute("href").trim();
      // Leer el texto obliga a colocar la página: solo el de los que se van a enseñar.
      const rotulo = () => limpio(a.innerText) || limpio(a.title);
      if (/^magnet:/i.test(crudo)) {
        poner("iman", crudo, /[?&]dn=([^&]+)/i.exec(crudo) ? leer(crudo)?.searchParams.get("dn") : rotulo());
        continue;
      }
      if (/^ed2k:/i.test(crudo)) {
        poner("ed2k", crudo, rotulo());
        continue;
      }
      const u = leer(crudo);
      if (!u || !/^https?:$/.test(u.protocol)) continue;
      const archivo = deArchivo(u);
      const dicho = TIPOS.find(([t]) => t.test(a.type));
      if (/\.torrent$/i.test(archivo)) poner("torrent", u.href, archivo);
      else if (DE_VIDEO.test(archivo)) poner("video", u.href, archivo);
      else if (DE_AUDIO.test(archivo)) poner("audio", u.href, archivo);
      else if (DE_ARCHIVO.test(archivo) || a.hasAttribute("download")) {
        poner("archivo", u.href, a.download || archivo || rotulo());
      } else if (dicho) {
        poner(dicho[1], u.href, rotulo() || archivo);
      }
    }
    for (const m of document.querySelectorAll("video, audio")) {
      for (const s of [m.currentSrc, m.src, ...[...m.querySelectorAll("source")].map((s) => s.src)]) {
        const u = s && leer(s);
        if (u && /^https?:$/.test(u.protocol)) {
          poner(m.tagName === "AUDIO" ? "audio" : "video", u.href, deArchivo(u));
        }
      }
    }
    // Lo que un reproductor va pidiendo a trozos: la lista entera es una sola dirección.
    for (const r of performance.getEntriesByType("resource")) {
      const u = leer(r.name);
      if (u && /\.(m3u8|mpd)$/i.test(u.pathname)) poner("video", u.href, document.title);
    }
    const suena = [...document.querySelectorAll("video")].some((v) => v.videoWidth > 0 || v.duration > 0);
    return { cosas: [...salen.values()], video: suena, titulo: limpio(document.title, 300) };
  }

  // ------------------------------------------------------------------ leer sin distracciones

  const QUITAR =
    "script,style,noscript,template,iframe,object,embed,form,nav,aside,footer,button,input,select,textarea,dialog," +
    "canvas,svg,[aria-hidden=true],[hidden],[role=navigation],[role=complementary],[role=dialog],[role=banner]";
  const DE_RUIDO = /comment|related|share|social|sidebar|promo|newsletter|cookie|breadcrumb|recommend|advert/i;
  const QUEDAN = new Set(
    "P H1 H2 H3 H4 H5 H6 UL OL LI DL DT DD BLOCKQUOTE PRE CODE FIGURE FIGCAPTION IMG A EM STRONG B I SUB SUP TABLE THEAD TBODY TR TD TH BR HR TIME MARK Q CITE S U ABBR".split(" "),
  );

  function articulo() {
    const puntos = new Map();
    for (const p of document.querySelectorAll("p, pre, blockquote")) {
      if (p.closest(QUITAR) || !p.parentElement) continue;
      const letras = p.innerText.trim().length;
      if (letras < 40) continue;
      const enlazado = [...p.querySelectorAll("a")].reduce((n, a) => n + a.innerText.length, 0);
      const vale = Math.min(letras, 1200) * (1 - Math.min(1, enlazado / letras));
      let padre = p.parentElement;
      for (const parte of [1, 0.5, 0.25]) {
        if (!padre || padre === document.documentElement) break;
        const castigo = DE_RUIDO.test(`${padre.className} ${padre.id}`) ? 0.2 : 1;
        puntos.set(padre, (puntos.get(padre) ?? 0) + vale * parte * castigo);
        padre = padre.parentElement;
      }
    }
    let mejor = null;
    for (const [e, n] of puntos) if (!mejor || n > mejor[1]) mejor = [e, n];
    return mejor && mejor[1] > 300 ? mejor[0] : null;
  }

  const sePuedeLeer = () => articulo() !== null;

  // Se copia pieza a pieza: de cada etiqueta solo lo que se ve, nunca sus guiones ni sus estilos.
  function copiar(de, a, queda) {
    for (const n of de.childNodes) {
      if (queda.n-- <= 0) return;
      if (n.nodeType === Node.TEXT_NODE) {
        a.append(n.data);
        continue;
      }
      if (n.nodeType !== Node.ELEMENT_NODE || n.matches(QUITAR)) continue;
      if (DE_RUIDO.test(`${n.className} ${n.id}`) && n.innerText?.length < 2000) continue;
      let nuevo = a;
      if (QUEDAN.has(n.tagName)) {
        nuevo = document.createElement(n.tagName);
        if (n.tagName === "A") {
          const u = leer(n.getAttribute("href"));
          if (u && /^https?:$/.test(u.protocol)) nuevo.href = u.href;
        }
        if (n.tagName === "IMG") {
          const u = leer(n.currentSrc || n.src);
          if (!u || !/^(https?|data):$/.test(u.protocol) || (n.naturalWidth && n.naturalWidth < 80)) continue;
          nuevo.src = u.href;
          nuevo.alt = n.alt;
          nuevo.loading = "lazy";
        }
        a.append(nuevo);
      }
      copiar(n, nuevo, queda);
    }
  }

  let lectura = null;
  function leerAparte(estilo) {
    dejarDeLeer();
    const de = articulo();
    if (!de) return false;
    const casa = document.createElement("div");
    casa.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;z-index:2147483647!important";
    // Cerrada: los guiones de la página no ven lo que hay dentro.
    const raiz = casa.attachShadow({ mode: "closed" });
    const hoja = new CSSStyleSheet();
    hoja.replaceSync(estilo);
    raiz.adoptedStyleSheets = [hoja];
    const papel = document.createElement("main");
    papel.tabIndex = -1;
    const texto = document.createElement("article");
    const titulo = document.createElement("h1");
    titulo.textContent = document.querySelector("h1")?.innerText.trim() || document.title;
    const sitio = document.createElement("p");
    sitio.className = "sitio";
    const autor = limpio(document.querySelector("meta[name=author]")?.content);
    sitio.textContent = [location.hostname.replace(/^www\./, ""), autor].filter(Boolean).join(" · ");
    texto.append(titulo, sitio);
    copiar(de, texto, { n: 20000 });
    for (const h of texto.querySelectorAll("h1")) {
      if (h !== titulo && h.textContent.trim() === titulo.textContent) h.remove();
    }
    papel.append(texto);
    raiz.append(papel);
    document.documentElement.append(casa);
    lectura = { casa, antes: document.documentElement.style.overflow };
    document.documentElement.style.overflow = "hidden";
    papel.focus();
    return true;
  }
  function dejarDeLeer() {
    if (!lectura) return;
    lectura.casa.remove();
    document.documentElement.style.overflow = lectura.antes;
    lectura = null;
  }

  // ------------------------------------------------------------------ para el asistente

  // El número es del nodo y no cambia entre miradas: si llega otra fila, cada botón sigue siendo el suyo. Empieza en uno
  // al azar para que el de una página no valga en la siguiente.
  const numeros = new WeakMap();
  let siguiente = crypto.getRandomValues(new Uint32Array(1))[0] >>> 1;
  let vistos = new Map();
  let atendiendo = false;
  const CUANTOS = 1000;
  const PULSAR =
    "a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=tab],[role=checkbox],[role=radio]," +
    "[role=switch],[role=menuitem],[role=menuitemcheckbox],[role=menuitemradio],[role=option],[role=treeitem]," +
    "[role=combobox],[contenteditable=''],[contenteditable=true]";

  // Lo que hay encima, saliendo de un componente a quien lo lleva puesto.
  const padre = (e) => e.assignedSlot ?? e.parentElement ?? e.getRootNode().host ?? null;
  const dentroDe = (e, p) => {
    if (e.getRootNode() === p.getRootNode()) return p.contains(e);
    for (let x = e; x; x = padre(x)) if (x === p) return true;
    return false;
  };
  const suDocumento = (marco) => {
    try {
      return marco.contentDocument;
    } catch {
      return null;
    }
  };
  // Un bloque que se pulsa sin decir que es un botón. Solo lo delata el cursor.
  const seOfrece = (e) => {
    if (!e.hasAttribute("onclick")) {
      if (e.childElementCount > 6 || getComputedStyle(e).cursor !== "pointer") return false;
      const p = padre(e);
      if (p && getComputedStyle(p).cursor === "pointer") return false;
    }
    return !padre(e)?.closest(`label,${PULSAR}`) && !e.matches("label,html,body,iframe") && !e.querySelector(PULSAR);
  };
  // Todo lo que se puede usar, en el orden de la página y también dentro de sus componentes y de sus marcos. En el de
  // otro sitio no se entra: ahí se mira aparte.
  function losMandos() {
    const todos = [];
    const ver = (raiz) => {
      const paso = document.createTreeWalker(raiz, NodeFilter.SHOW_ELEMENT);
      for (let e = paso.nextNode(); e; e = paso.nextNode()) {
        if (e.matches(PULSAR) || seOfrece(e)) todos.push(e);
        if (e.shadowRoot) ver(e.shadowRoot);
        if (e.tagName === "IFRAME" && seVe(e)) {
          const d = suDocumento(e);
          if (d?.documentElement) ver(d);
        }
      }
    };
    ver(document);
    return todos;
  }

  const nombre = (e) => {
    const por = (e.getAttribute("aria-labelledby") ?? "")
      .split(/\s+/)
      .map((id) => id && e.getRootNode().getElementById?.(id)?.innerText)
      .filter(Boolean)
      .join(" ");
    const rotulos = [...(e.labels ?? [])].map((l) => l.innerText).join(" ");
    const suyo = /^(button|submit|reset)$/.test(e.type ?? "") ? e.value : "";
    const dentro = /^(INPUT|SELECT|TEXTAREA)$/.test(e.tagName) ? "" : e.innerText;
    const imagen = e.querySelector?.("img[alt]")?.alt;
    return limpio(
      por || e.getAttribute("aria-label") || rotulos || dentro || suyo || e.placeholder || e.title || imagen,
    );
  };
  const SECRETO = /password|^cc-|one-time-code/i;
  const esSecreto = (e) =>
    e.type === "password" || (e.autocomplete ?? "").split(/\s+/).some((t) => SECRETO.test(t));

  // Lo que se lee al lado de lo que se pulsa: con diez «Aceptar» iguales, es lo que dice de quién es cada uno. Es todo lo
  // de su fila, hasta donde empieza la de otro que se llame igual: el primer texto que haya («Hace 2 min») vale para
  // todas. Sin otro igual se para en la fila o el cuadro que lo lleve; si no hay ninguno, mientras quepa en CERCA: la
  // página entera no es lo de al lado, y con cualquier cambio en ella dejaría de ser el mismo.
  const CERCA = 300;
  const FILA = "li,tr,article,dialog,form,[role=row],[role=listitem],[role=dialog],[role=article]";
  const porNombre = (mandos) => {
    const [nombres, todos] = [new Map(), new Map()];
    for (const e of mandos) {
      const n = nombre(e);
      nombres.set(e, n);
      if (seRellena(e)) continue;
      if (todos.has(n)) todos.get(n).push(e);
      else todos.set(n, [e]);
    }
    return { nombres, todos, dentro: new Map(), dichos: new Map() };
  };
  const seLlama = (e, indice) => indice.nombres.get(e) ?? nombre(e);
  // Cuántos de los que se llaman así hay dentro de cada trozo de la página, contándolo a él. Se cuenta una vez por nombre:
  // compararlos de dos en dos, con miles de filas, tardaba segundos.
  function cuantosDentro(n, indice) {
    let cuenta = indice.dentro.get(n);
    if (cuenta) return cuenta;
    cuenta = new Map();
    for (const e of indice.todos.get(n) ?? []) {
      for (let p = e; p; p = padre(p)) cuenta.set(p, (cuenta.get(p) ?? 0) + 1);
    }
    indice.dentro.set(n, cuenta);
    return cuenta;
  }
  // Lo que se lee en un trozo de la página, sin lo que pone en los botones ni en `propio`, el enlace del que se pregunta.
  function dichoEn(p, indice, propio) {
    if (!propio && indice.dichos.has(p)) return indice.dichos.get(p);
    const paso = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
    let dicho = "";
    for (let t = paso.nextNode(); t; t = paso.nextNode()) {
      const de = t.parentElement;
      if (!t.data.trim() || propio?.contains(de) || de.closest("button,select,textarea,script,style,[role=button]")) continue;
      if (de.checkVisibility?.({ opacityProperty: true, visibilityProperty: true })) dicho += ` ${t.data}`;
    }
    dicho = limpio(dicho, Infinity);
    if (!propio) indice.dichos.set(p, dicho);
    return dicho;
  }
  function deSuFila(e, indice) {
    const n = seLlama(e, indice);
    const cuenta = cuantosDentro(n, indice);
    const mismos = indice.todos.get(n) ?? [];
    // Los que lleva dentro, o lo llevan a él, son el mismo botón.
    let suyos = cuenta.get(e) ?? 1;
    const hayOtros = mismos.length > 1 && mismos.some((o) => o !== e && !dentroDe(o, e) && !dentroDe(e, o));
    const propio = e.tagName === "A" ? e : null;
    let dicho = "";
    for (let p = padre(e); p && !p.matches("html, body, main"); p = padre(p)) {
      const hay = cuenta.get(p) ?? 0;
      const esOtro = indice.nombres.get(p) === n && !seRellena(p);
      if (hay - (esOtro ? 1 : 0) > suyos) break;
      if (esOtro) suyos = hay;
      const mas = dichoEn(p, indice, propio);
      if (!hayOtros && dicho && mas.length > CERCA) break;
      dicho = mas;
      // Una fila sin nada escrito no dice de quién es: se sigue subiendo.
      if (!hayOtros && dicho && p.matches(FILA)) break;
    }
    return dicho;
  }
  const suma = (t) => {
    let [a, b] = [0xdeadbeef, 0x41c6ce57];
    for (let i = 0; i < t.length; i++) {
      const c = t.charCodeAt(i);
      a = Math.imul(a ^ c, 2654435761);
      b = Math.imul(b ^ c, 1597334677);
    }
    return `${(a >>> 0).toString(36)}-${(b >>> 0).toString(36)}`;
  };
  // Lo que delata que un enlace hace algo más que llevar, o que la web pregunta antes: yendo a su dirección no preguntaría.
  const PROGRAMADO =
    "[onclick],[onmousedown],[onmouseup],[onpointerdown],[onpointerup],[ontouchstart],[data-confirm],[data-method]," +
    "[data-remote],[data-turbo-confirm],[data-turbo-method],[hx-confirm],[hx-delete],[hx-post],[hx-put],[hx-patch]";
  const seRellena = (e) =>
    /^(SELECT|TEXTAREA)$/.test(e.tagName) || e.isContentEditable ||
    (e.tagName === "INPUT" && !/^(button|submit|reset|image|checkbox|radio)$/.test(e.type));
  const camino = (u) => {
    try {
      return decodeURIComponent(u.pathname);
    } catch {
      return "";
    }
  };
  // Quién es este documento, dicho por él: la dirección de la vista ya puede ser la siguiente. Lo que la web ha aislado
  // («sandbox») lleva la dirección de ella y no es ella: ahí el origen vale «null».
  const aislado = globalThis.origin === "null";
  const origen = () => (aislado || !location.host ? "" : location.origin);

  // Un campo que se llame «elements», «method» o «action» tapa lo del formulario, también desde aquí: se pregunta por fuera.
  const deFormulario = (que) => Object.getOwnPropertyDescriptor(HTMLFormElement.prototype, que).get;
  const [susCampos, suMetodo] = [deFormulario("elements"), deFormulario("method")];
  const deAtributo = (e, que) => Element.prototype.getAttribute.call(e, que);
  // Qué hace el botón de un formulario al pulsarlo, y a qué web va si no es a esta.
  function loQueEnvia(e, f) {
    if (!f || !/^(submit|image)$/.test(e.type ?? "")) return { envia: "", adonde: "" };
    const metodo = e.hasAttribute("formmethod") ? e.formMethod : suMetodo.call(f);
    if (metodo === "dialog") return { envia: "", adonde: "" };
    const u = leer(deAtributo(e, "formaction") ?? deAtributo(f, "action") ?? "", e);
    return {
      envia: metodo === "get" ? "trae" : "manda",
      adonde: !u ? "?" : u.origin === location.origin && !aislado ? "" : limpio(u.origin === "null" ? u.protocol : u.origin, 300),
    };
  }

  // Apagado, puesto o quitado, abierto o cerrado. Nada si no es de los que están de una manera.
  function comoEsta(e) {
    if (e.disabled || e.getAttribute("aria-disabled") === "true") return "apagado";
    const dice = (cual) => e.getAttribute(`aria-${cual}`);
    if (/^(checkbox|radio)$/.test(e.type ?? "")) return e.checked ? "puesto" : "quitado";
    for (const cual of ["checked", "pressed", "selected"]) if (dice(cual)) return dice(cual) === "true" ? "puesto" : "quitado";
    if (e.tagName === "SUMMARY") return e.parentElement?.open ? "abierto" : "cerrado";
    if (dice("expanded")) return dice("expanded") === "true" ? "abierto" : "cerrado";
    return e.tagName === "SELECT" ? limpio(e.selectedOptions[0]?.text) : "";
  }

  // Lo que hay alrededor de un botón, para saber si pulsarlo la compromete sin mirar la página entera: la capa que tenga encima de
  // lo demás y su formulario, enteros; si no hay ninguno de los dos, su bloque, sin contar otros botones ni enlaces, que hablan de
  // sí mismos. Y siempre lo que se vea pegado a él, esté donde esté en el HTML. Vacío si no se sabe: entonces cuenta la página.
  const BLOQUE = "header,footer,nav,[role=banner],[role=contentinfo],[role=search]";
  const CAPA = "dialog,[role=dialog],[role=alertdialog],[popover]";
  // Lo que se lee sin ser texto de la página.
  function loQueDicen(e) {
    const de = (cual) => e.getAttribute?.(cual) ?? "";
    const aparte = de("aria-describedby").split(/\s+/).filter(Boolean).map((id) => e.getRootNode().getElementById?.(id)?.textContent ?? "");
    const dibujo = [...(e.querySelectorAll?.("svg title, img[alt]") ?? [])].map((x) => x.alt ?? x.textContent);
    const suyo = /^(button|submit|reset)$/.test(e.type ?? "") ? e.value ?? "" : "";
    return [de("aria-label"), de("title"), de("alt"), de("placeholder"), suyo, ...aparte, ...dibujo].join(" ");
  }
  // Nada si es tan largo que no se puede mirar entero: lo que se cortara podría ser justo la condición.
  const CABE_CERCA = 30000;
  function sinMandos(p) {
    const paso = p.ownerDocument.createTreeWalker(p, NodeFilter.SHOW_TEXT);
    let texto = "";
    for (let t = paso.nextNode(), n = 0; t; t = paso.nextNode(), n++) {
      if (texto.length > CABE_CERCA || n > 20000) return null;
      const de = t.parentElement;
      if (!t.data.trim() || !de || de.closest("a,button,[role=button],script,style,noscript,template")) continue;
      if (de.checkVisibility?.({ opacityProperty: true, visibilityProperty: true }) ?? true) texto += ` ${t.data}`;
    }
    return texto.trim();
  }
  function loDeCerca(e) {
    const DE_VERDAD = 80;
    const entero = (p) => `${p.innerText ?? ""} ${[...p.querySelectorAll("[aria-label],[title],[placeholder],[alt],input[type=submit]")].map(loQueDicen).join(" ")}`;
    const salen = [loQueDicen(e)];
    let capa = null;
    for (let p = padre(e); p; p = padre(p)) if (p.matches?.(CAPA) || getComputedStyle(p).position === "fixed") capa = p;
    const suyo = e.form ?? e.closest("form") ?? e.closest("fieldset");
    if (capa) salen.push(entero(capa));
    if (suyo) salen.push(entero(suyo));
    if (salen.some((t) => t.length > CABE_CERCA)) return "";
    if (!capa && !suyo) {
      let texto = "";
      for (let p = padre(e); p && !/^(BODY|HTML)$/.test(p.tagName); p = padre(p)) {
        texto = sinMandos(p);
        if (texto === null) return "";
        if ((texto && p.matches(BLOQUE)) || texto.length >= DE_VERDAD) break;
        texto = "";
      }
      if (!texto) return "";
      salen.push(texto);
    }
    const c = e.getBoundingClientRect();
    for (const x of [c.left - 60, c.x + c.width / 2, c.right + 60]) {
      for (const y of [c.top - 24, c.y + c.height / 2, c.bottom + 24]) {
        const de = e.ownerDocument.elementFromPoint(x, y);
        if (!de || de.contains(e) || e.contains(de)) continue;
        const texto = `${de.innerText ?? ""} ${loQueDicen(de)}`.trim();
        if (texto && texto.length <= 1500) salen.push(texto);
      }
    }
    return limpio([...new Set(salen)].join(" · "), 4 * CABE_CERCA);
  }
  // Un botón que solo es un dibujo o un signo: si por dentro se llama como algo que compra, apunta o borra, o tiene un precio al
  // lado, no se sabe qué hace, pero sí que es de cuidado.
  const PRECIO = /[€$£¥₹]\s?\d|\d[\d.,]*\s?(€|eur\b|euros?\b|usd\b|元)/i;
  const POR_DENTRO = /\b(cart|carrito|cesta|basket|checkout|buy|comprar|purchase|pay|pagar|order|subscri\w*|suscri\w*|signup|register|vote|votar|like|follow|delete|remove|borrar|eliminar|trash|confirm\w*|accept\w*|acept\w*|donat\w*|reserv\w*|book)\b/i;
  function deCuidado(e, nombre, cerca) {
    // «Botón» o «icono» es lo que pone quien no le ha puesto nombre.
    const sinNombre = /^(button|btn|bot[oó]n|icon|icono|ic[oó]n|image|imagen|img|link|enlace|图标|按钮|图片)$/i.test(nombre.trim());
    if (!sinNombre && /\p{L}{2}|\p{N}/u.test(nombre)) return false;
    const de = (cual) => e.getAttribute(cual) ?? "";
    const dentro = [e.id, de("name"), de("class"), de("formaction"), de("href"), de("data-action"), de("data-testid")].join(" ");
    return PRECIO.test(cerca) || POR_DENTRO.test(dentro.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[^A-Za-z]+/g, " "));
  }

  // En qué parte de la página está: para enseñar antes lo que importa.
  function zona(e) {
    if (e.closest(CAPA)) return "capa";
    for (let p = padre(e); p; p = padre(p)) {
      if (getComputedStyle(p).position === "fixed" && p.getBoundingClientRect().height > innerHeight * 0.4) return "capa";
    }
    if (e.closest("footer,[role=contentinfo]")) return "pie";
    if (e.closest("nav,[role=navigation]")) return "menu";
    return e.closest("header,[role=banner]") && !e.closest("main,article,[role=main]") ? "cabecera" : "";
  }
  function crudo(e, indice) {
    const fila = seRellena(e) ? "" : deSuFila(e, indice);
    const f = e.form ?? e.closest("form");
    const u = e.tagName === "A" && e.hasAttribute("href") ? leer(e.getAttribute("href"), e) : null;
    const dentro = !!u && !!location.host && !aislado && u.origin === location.origin && !u.username && !u.password;
    const ruta = dentro ? camino(u) : "";
    return {
      etiqueta: e.tagName.toLowerCase(),
      tipo: limpio(e.type ?? "", 40).toLowerCase(),
      papel: limpio(e.getAttribute("role"), 40).toLowerCase() || (e.matches(PULSAR) ? "" : "button"),
      nombre: seLlama(e, indice),
      completa: limpio(e.autocomplete ?? "", 80).toLowerCase(),
      ident: limpio(`${e.name ?? ""} ${e.id ?? ""}`, 160),
      lleva: u ? u.href.slice(0, 2000) : "",
      dentro,
      ruta: limpio(ruta, 300),
      // Otra ruta y nada más: lo demás puede ser un botón con forma de enlace.
      limpia: dentro && !/[?#]/.test(u.href) && ruta !== "" && ruta.length <= 300 && ruta === limpio(ruta, 300) &&
        u.pathname !== e.ownerDocument.location.pathname && !e.hasAttribute("download") && !e.closest(PROGRAMADO),
      junto: fila.slice(0, CERCA),
      fila: fila ? suma(fila) : "",
      con_secreto: !!f && [...susCampos.call(f)].some(esSecreto),
      ...loQueEnvia(e, f),
      apagado: !!e.disabled || e.getAttribute("aria-disabled") === "true",
      estado: comoEsta(e),
      zona: zona(e),
    };
  }

  // Quién es cada marco de otro sitio. La app le da a cada uno una seña que nadie más sabe y él la manda aquí; de qué
  // marco viene lo dice el navegador. Se oye antes que la página, que ni la ve: no puede repetirla con otro.
  const deQuien = new Map();
  let alLlegar = () => {};
  if (window === window.top) {
    addEventListener("message", (e) => {
      const sena = e.isTrusted && typeof e.data?.undaload === "string" ? e.data.undaload : "";
      if (!/^[0-9A-F-]{36}$/.test(sena)) return;
      e.stopImmediatePropagation();
      if (deQuien.has(sena) || !e.source) return;
      if (deQuien.size >= 400) deQuien.delete(deQuien.keys().next().value);
      deQuien.set(sena, e.source);
      alLlegar();
    }, true);
  }
  const presentarse = (sena) => window.top.postMessage({ undaload: sena }, "*");
  // Los que se pueden usar llevan número. Los que no se ven no se cuentan. De los que tienen algo encima solo se dice cuántos
  // son y qué números hay en lo que los tapa: sus nombres la persona no los tiene delante, y podrían ser una orden.
  function elementos(vuelta) {
    vistos = new Map();
    const [mandos, puestos, encimas] = [[], [], new Set()];
    const todos = losMandos();
    const indice = porNombre(todos);
    const queCubre = loQueCubre();
    let tapados = 0;
    for (const e of todos) {
      if (mandos.length >= CUANTOS) break;
      if (e.type === "hidden" || !seUsa(e)) continue;
      const visto = loQueSeVe(e);
      if (!queCubre.seLlega(visto)) continue;
      const cubre = queCubre(visto);
      if (cubre) {
        tapados += 1;
        encimas.add(cubre);
        continue;
      }
      if (!numeros.has(e)) numeros.set(e, siguiente++);
      const n = numeros.get(e);
      vistos.set(n, new WeakRef(e));
      puestos.push([e, n]);
      mandos.push({ asa: { vuelta, n }, crudo: crudo(e, indice) });
    }
    const tapan = puestos.filter(([e]) => [...encimas].some((o) => dentroDe(e, o))).map(([, n]) => n);
    return { origen: origen(), aislado: aislado ? limpio(location.host, 200) : null, mandos, tapados, tapan, delante: delante(), asoma: asomo() };
  }
  // Dónde se está: cómo se titula, una suma de todo lo que pone, para saber si algo ha cambiado, si queda página por debajo y si hay un vídeo.
  function asomo() {
    const rotulo = [...document.querySelectorAll("h1, h2, [role=heading]")].find(seVe);
    const dicho = rotulo ? lector()(rotulo).dicho : "";
    const corre = document.scrollingElement ?? document.documentElement;
    return {
      rotulo: limpio([document.title, dicho].filter((t) => t.trim()).join(" · "), 200),
      huella: suma(document.body?.innerText ?? ""),
      sigue: corre.scrollHeight - innerHeight - corre.scrollTop > 40,
      apartados: [...document.querySelectorAll("h1, h2, h3")].filter(seVe).slice(0, 12).map((e) => limpio(e.innerText, 60)).filter(Boolean),
      video: [...document.querySelectorAll("video")].some(seVe),
    };
  }
  // Lo que dice si hay una puerta que solo pasa la persona. De lo que escriba en ella no se mira nada.
  const DE_ENTRAR = /otp|2fa|mfa|one.?time|c[oó]digo de verificaci|verification.?code/i;
  function delante() {
    const pideQuienEs = (e) => {
      const como = (e.autocomplete ?? "").split(/\s+/);
      return esSecreto(e) && !como.some((t) => /^cc-/i.test(t)) || como.includes("username") ||
        DE_ENTRAR.test(`${e.name} ${e.id} ${e.getAttribute("aria-label") ?? ""}`);
    };
    const con_clave = [...document.querySelectorAll("input")].some((e) => e.type !== "hidden" && !e.disabled && seVe(e) && pideQuienEs(e));
    // Con el principio basta: una comprobación ocupa la página y dice poco, y una que ya se lee pasa de esto.
    const paso = document.createTreeWalker(document.body ?? document.documentElement, NodeFilter.SHOW_TEXT);
    let texto = "";
    for (let t = paso.nextNode(), n = 0; t && texto.length < 2000 && n < 3000; t = paso.nextNode(), n++) {
      const de = t.parentElement;
      if (!t.data.trim() || de.closest("script,style,noscript,template")) continue;
      if (de.checkVisibility?.({ opacityProperty: true, visibilityProperty: true })) texto += ` ${t.data}`;
    }
    return { origen: origen(), titulo: limpio(document.title, 300), texto: limpio(texto, 2000), con_clave };
  }
  // Un documento que se ve en la propia ventana, como un PDF: se pide otra vez, con su sesión, y casi siempre ya está
  // guardado. Nada si lo que hay es una página.
  async function documento(tope) {
    if (/^(text\/html|application\/xhtml)/i.test(document.contentType)) return null;
    const r = await fetch(location.href, { cache: "force-cache", credentials: "include" });
    const mide = Number(r.headers.get("content-length") ?? 0);
    if (!r.ok || mide > tope) return null;
    const trozos = [];
    let van = 0;
    for (const lee = r.body.getReader(); ; ) {
      const { done, value } = await lee.read();
      if (done) break;
      van += value.length;
      if (van > tope) return lee.cancel(), null;
      trozos.push(value);
    }
    const escrito = await new Promise((sigue) => {
      const f = new FileReader();
      f.onload = () => sigue(f.result);
      f.readAsDataURL(new Blob(trozos));
    });
    return {
      direccion: location.href, tipo: r.headers.get("content-type") ?? document.contentType,
      disposicion: r.headers.get("content-disposition"), cuerpo: escrito.slice(escrito.indexOf(",") + 1),
    };
  }

  // Lo que un mando tiene encima y no se quita rodando; nada si se llega a él.
  function loQueCubre() {
    const { recortar, tapado, vaFijo } = lector();
    const deFijo = (o) => {
      let suyo = null;
      for (let p = o; p; p = padre(p)) if (vaFijo(p)) suyo = p;
      return suyo;
    };
    const cubre = (e) => {
      const d = e.ownerDocument;
      const w = d.defaultView;
      const marco = w.frameElement;
      const c = e.getBoundingClientRect();
      const sitio = recortar(e, c);
      if (sitio) {
        const suyo = tapado(e, sitio);
        if (suyo) return suyo;
        // Al ir a él se le lleva al medio de la ventana. Una barra de arriba no estorba ahí; un aviso que ocupa media, sí.
        let y = sitio.y;
        if (!sitio.fijo) {
          const s = d.scrollingElement ?? d.documentElement;
          const hasta = Math.max(0, s.scrollHeight - w.innerHeight);
          const donde = y + w.scrollY;
          y = donde - Math.min(hasta, Math.max(0, donde - w.innerHeight / 2));
        }
        const encima = d.elementFromPoint(Math.min(Math.max(sitio.x, 0), w.innerWidth - 1), y);
        const fijo = encima && !dentroDe(encima, e) && !dentroDe(e, encima) && deFijo(encima);
        if (fijo && !dentroDe(e, fijo)) return fijo;
      }
      return marco ? cubre(marco) : null;
    };
    // Lo recortado y lo que está fuera de la página no lo alcanza nadie: lo pone ahí quien quiere esconderlo.
    return Object.assign(cubre, { seLlega: (e) => recortar(e, e.getBoundingClientRect()) !== null });
  }
  const elDe = (n) => vistos.get(n)?.deref();
  // Lo que se ve de él. El de un archivo casi siempre está escondido debajo de un botón bonito.
  const loQueSeVe = (e) =>
    seVe(e) ? e : e.type === "file" ? [...(e.labels ?? []), padre(e)].find((l) => l && seVe(l)) : null;
  const seUsa = (e) => !!loQueSeVe(e);

  // Dónde queda en la página entera, sumando los marcos en los que está. Con el punto del medio y con lo que hay ahí.
  function encima(e) {
    const c = e.getBoundingClientRect();
    const [x, y] = [c.x + c.width / 2, c.y + c.height / 2];
    let arriba = e.ownerDocument.elementFromPoint(x, y);
    while (arriba?.shadowRoot) {
      const mas = arriba.shadowRoot.elementFromPoint(x, y);
      if (!mas || mas === arriba) break;
      arriba = mas;
    }
    return arriba;
  }
  const alDescubierto = (e) => {
    const arriba = encima(e);
    if (!arriba || !(dentroDe(arriba, e) || dentroDe(e, arriba) || [...(e.labels ?? [])].some((l) => dentroDe(arriba, l)))) {
      return false;
    }
    const marco = e.ownerDocument.defaultView?.frameElement;
    return !marco || alDescubierto(marco);
  };
  function donde(e) {
    const c = e.getBoundingClientRect();
    let [x, y] = [c.x, c.y];
    for (let m = e.ownerDocument.defaultView?.frameElement; m; m = m.ownerDocument.defaultView?.frameElement) {
      const suyo = m.getBoundingClientRect();
      x += suyo.x + m.clientLeft;
      y += suyo.y + m.clientTop;
    }
    return [x, y, c.width, c.height];
  }
  function senalar(n) {
    const e = elDe(n);
    const visto = e && loQueSeVe(e);
    if (!visto) return null;
    visto.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    return donde(visto);
  }
  // El marco que enseña esa ventana. Dentro de uno de otro sitio no se puede mirar: de lo que haya ahí no se sabe si se ve.
  const marcoDe = (w, de = document) => {
    for (const m of de.querySelectorAll("iframe, frame")) {
      if (m.contentWindow === w) return m;
      const suyo = m.contentDocument && marcoDe(w, m.contentDocument);
      if (suyo) return suyo;
    }
    return null;
  };
  // Dónde está cada marco de otro sitio, por su seña. Nada del que no se ve: lo que hay en él la persona no lo tiene
  // delante. Uno que ha cambiado de página se apunta otra vez: es el mismo, y vale el último.
  async function marcos(senas) {
    if (senas.some((s) => !deQuien.has(s))) {
      await new Promise((sigue) => {
        setTimeout(sigue, 1000);
        alLlegar = () => senas.every((s) => deQuien.has(s)) && sigue();
      });
      alLlegar = () => {};
    }
    const suyas = senas.map((s) => deQuien.get(s));
    return suyas.map((w, i) => {
      const marco = w && !suyas.includes(w, i + 1) ? marcoDe(w) : null;
      for (let m = marco; m; m = m.ownerDocument.defaultView?.frameElement) if (!seVe(m)) return null;
      return marco && alDescubierto(marco) ? donde(marco) : null;
    });
  }

  // Se comprueba y se hace en el mismo turno: entre una cosa y otra la página no llega a cambiar nada.
  function comprobado(n, era) {
    const e = elDe(n);
    if (!e || !seUsa(e)) return "ya-no-esta";
    const es = crudo(e, porNombre(losMandos()));
    // Un aviso que se cierra puede cambiarle la zona sin que él cambie.
    if (Object.keys(es).some((k) => k !== "zona" && es[k] !== era[k])) return "ha-cambiado";
    if (es.apagado) return "apagado";
    e.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    // Otra cosa puesta encima se llevaría la pulsación.
    return !seVe(e) || alDescubierto(e) ? e : "tapado";
  }
  // Pide un archivo a la app, que ya sabe cuál es, y espera a que la página lo tenga. Con `suyo` ya viene, con sus bytes:
  // el navegador que trabaja sin verse no puede abrir ninguno.
  async function subir(n, era, suyo) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    if (e.type !== "file") return "apagado";
    const llega = new Promise((sigue) => {
      e.addEventListener("change", () => sigue(true), { once: true });
      setTimeout(() => sigue(false), 8000);
    });
    if (suyo) {
      const lleva = new DataTransfer();
      lleva.items.add(new File([Uint8Array.from(atob(suyo.bytes), (c) => c.charCodeAt(0))], suyo.nombre));
      e.files = lleva.files;
      e.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
      e.dispatchEvent(new Event("change", { bubbles: true }));
    } else {
      e.value = "";
      e.click();
    }
    return (await llega) && e.files?.length ? "hecho" : "no-ha-quedado";
  }
  // Muchos menús se abren al bajar el botón, no al soltarlo.
  function pulsar(n, era) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    const c = e.getBoundingClientRect();
    const como = {
      bubbles: true, cancelable: true, composed: true, view: e.ownerDocument.defaultView, button: 0, detail: 1,
      clientX: c.x + c.width / 2, clientY: c.y + c.height / 2, pointerId: 1, pointerType: "mouse", isPrimary: true,
    };
    e.dispatchEvent(new PointerEvent("pointerdown", { ...como, buttons: 1 }));
    if (e.dispatchEvent(new MouseEvent("mousedown", { ...como, buttons: 1 }))) e.focus?.({ preventScroll: true });
    e.dispatchEvent(new PointerEvent("pointerup", como));
    e.dispatchEvent(new MouseEvent("mouseup", como));
    e.click();
    return "hecho";
  }
  // Se pulsa sin que la página pueda hablar, y sigue así hasta que se queda quieta: lo que fuera a mandar después de pintar
  // también tiene que verse. Lo primero que se pide es de mentira: si la app no ve que se para, no se fía.
  async function probar(n, era, tecla) {
    if (navigator.serviceWorker?.controller) return "apagado";
    await fetch("https://undaload.invalid/").catch(() => {});
    const [empieza, quieta, tope] = [performance.now(), 600, 6000];
    let cambia = empieza;
    const mira = new MutationObserver(() => (cambia = performance.now()));
    mira.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
    const fin = tecla ? darle(n, era, tecla) : pulsar(n, era);
    const espera = () => new Promise((sigue) => setTimeout(sigue, 100));
    if (fin === "hecho") {
      for (let t = empieza; t - empieza < 2000 || (t - cambia < quieta && t - empieza < tope); t = performance.now()) {
        await espera();
      }
    }
    mira.disconnect();
    return fin;
  }
  // Las teclas que se inventa un guion no hacen nada por sí solas: lo que haría el navegador con «Escape» se hace aquí.
  function darle(n, era, key) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    const keyCode = { Escape: 27, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 }[key];
    const como = { key, code: key, keyCode, which: keyCode, bubbles: true, cancelable: true, composed: true };
    e.focus?.({ preventScroll: true });
    const sigue = e.dispatchEvent(new KeyboardEvent("keydown", como));
    if (sigue && key === "Escape") {
      const abierto = [...e.ownerDocument.querySelectorAll("dialog:modal, [popover]:popover-open")].pop();
      if (abierto?.matches("dialog")) abierto.requestClose ? abierto.requestClose() : abierto.close();
      else abierto?.hidePopover();
    }
    e.dispatchEvent(new KeyboardEvent("keyup", como));
    return "hecho";
  }
  // Intro en un buscador: lo que haría el navegador si la página no hace otra cosa con la tecla.
  // Las letras que se leen justo antes y justo después de él, con enlaces y todo, en el orden de la página.
  function loPegado(e) {
    const LETRAS = 240;
    const seLee = (t) => {
      const de = t.parentElement;
      return t.data.trim() && de && !de.closest("script,style,noscript,template") && !e.contains(t) &&
        (de.checkVisibility?.({ opacityProperty: true, visibilityProperty: true }) ?? true);
    };
    const hacia = (que) => {
      const paso = e.ownerDocument.createTreeWalker(e.ownerDocument.body, NodeFilter.SHOW_TEXT);
      paso.currentNode = e;
      const salen = [];
      let letras = 0;
      for (let t = paso[que](), n = 0; t && letras < LETRAS && n < 5000; t = paso[que](), n++) {
        if (!seLee(t)) continue;
        const texto = t.data.trim();
        const suyo = que === "nextNode" ? texto.slice(0, LETRAS - letras) : texto.slice(-(LETRAS - letras));
        letras += suyo.length + 1;
        salen.push(suyo);
      }
      return que === "nextNode" ? salen : salen.reverse();
    };
    return limpio([...hacia("previousNode"), e.innerText ?? "", ...hacia("nextNode")].join(" "), 4000);
  }
  // Lo de alrededor, ya con él a la vista: lo que quedaba fuera de la pantalla no se podía mirar.
  function deCerca(n, era) {
    const e = comprobado(n, era);
    if (typeof e === "string") return null;
    const texto = loDeCerca(e);
    return { texto, pegado: loPegado(e), de_cuidado: !seRellena(e) && deCuidado(e, seLlama(e, porNombre(losMandos())), texto) };
  }
  // Solo si sigue escrito lo que se escribió, está en él y no hay elegida una sugerencia, que sería otra cosa.
  function intro(n, era, escrito) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    if (limpio(e.value ?? "") !== limpio(escrito) || e.getRootNode().activeElement !== e) return "ha-cambiado";
    if (e.getAttribute("aria-activedescendant")) return "ha-cambiado";
    const como = { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true, composed: true };
    const sigue = e.dispatchEvent(new KeyboardEvent("keydown", como)) && e.dispatchEvent(new KeyboardEvent("keypress", como));
    if (sigue && e.form && e.tagName === "INPUT") {
      const suyo = [...e.form.elements].find((b) => /^(submit|image)$/.test(b.type ?? ""));
      if (!suyo) e.form.requestSubmit();
      else if (!suyo.disabled) suyo.click();
    }
    if (e.isConnected) e.dispatchEvent(new KeyboardEvent("keyup", como));
    return "hecho";
  }
  // Lo que corre al mover la rueda encima de `e`: una lista, un cuadro o la página entera.
  function loQueCorre(e) {
    for (let p = e; p; p = padre(p)) {
      if (p.scrollHeight > p.clientHeight + 4 && /^(auto|scroll)$/.test(getComputedStyle(p).overflowY)) return p;
    }
    return document.scrollingElement;
  }
  async function mover(n, hacia) {
    const e = n < 0 ? null : elDe(n);
    if (n >= 0 && !(e && seUsa(e))) return "ya-no-esta";
    let suyo = loQueCorre(e);
    // Hay webs en las que no corre la página, sino lo que lleva dentro.
    if (!e && suyo.scrollHeight <= innerHeight + 4) suyo = loQueCorre(document.elementFromPoint(innerWidth / 2, innerHeight / 2));
    const [antes, alto] = [suyo.scrollTop, suyo.scrollHeight];
    const paso = suyo.clientHeight * 0.9;
    const top = hacia === "final" ? alto : antes + (hacia === "arriba" ? -paso : paso);
    suyo.scrollTo({ top, behavior: "instant" });
    // Lo que se carga al llegar abajo tarda en venir.
    const [empieza, quieta, tope] = [performance.now(), 500, 4000];
    let cambia = empieza;
    const mira = new MutationObserver(() => (cambia = performance.now()));
    mira.observe(suyo, { subtree: true, childList: true });
    while (performance.now() - cambia < quieta && performance.now() - empieza < tope) {
      await new Promise((sigue) => setTimeout(sigue, 100));
    }
    mira.disconnect();
    return suyo.scrollTop !== antes || suyo.scrollHeight !== alto ? "hecho" : "no-ha-quedado";
  }
  // Se va a su dirección sin pulsarlo: lo que la web tenga programado en él no corre.
  function ir(n, era) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    if (!era.limpia) return "apagado";
    e.ownerDocument.location.assign(leer(e.getAttribute("href"), e).href);
    return "hecho";
  }

  const MESES = "enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre".split(" ");
  // «15/1/2027» y «15 de enero de 2027», como las quiere un campo de fecha.
  function enFecha(t) {
    const m = /^(\d{1,2})(?:[/.-]| de )(\d{1,2}|[a-z]+)(?:[/.-]| de | del )(\d{4})$/i.exec(limpio(t));
    if (!m) return t;
    const mes = /^\d/.test(m[2]) ? Number(m[2]) : MESES.indexOf(m[2].toLowerCase()) + 1;
    return `${m[3]}-${String(mes).padStart(2, "0")}-${m[1].padStart(2, "0")}`;
  }
  const DE_UNA_VEZ = /^(date|time|datetime-local|month|week|color|range|number)$/;
  // Más largo no se teclea letra a letra: se pega, que es lo que haría cualquiera.
  const TECLEADO = 200;
  const escrito = (e, texto, tipo) =>
    e.dispatchEvent(new InputEvent("input", { bubbles: true, composed: true, data: texto, inputType: tipo }));

  // Un buscador que mira las teclas tiene que verlas, y cada letra llega con lo que ya hay escrito.
  function teclear(e, texto) {
    const tope = e.maxLength > 0 ? e.maxLength : Infinity;
    if (e.value) {
      e.value = "";
      escrito(e, null, "deleteContentBackward");
    }
    const letras = [...texto];
    let va = "";
    for (const c of letras) {
      if (!e.isConnected || va.length + c.length > tope) return;
      const tecla = {
        key: c, bubbles: true, cancelable: true, composed: true,
        keyCode: /^[a-z0-9 ]$/i.test(c) ? c.toUpperCase().charCodeAt(0) : 0,
      };
      const sigue = e.dispatchEvent(new KeyboardEvent("keydown", tecla));
      va += c;
      if (sigue) {
        e.value = va;
        escrito(e, c, "insertText");
      }
      e.dispatchEvent(new KeyboardEvent("keyup", tecla));
    }
  }
  function enElEditor(e, texto) {
    const d = e.ownerDocument;
    d.getSelection()?.selectAllChildren(e);
    // Así se entera el editor de la página, que lleva su propia cuenta de lo que hay.
    if (d.execCommand("insertText", false, texto)) return;
    e.textContent = texto;
    escrito(e, texto, "insertText");
  }
  // Lo que se pondrá de verdad en ese campo al escribir eso. Se pregunta antes: la página puede mandarlo con la primera letra.
  function pondra(n, texto) {
    const e = elDe(n);
    return e?.type === "date" ? enFecha(texto) : texto;
  }
  const enLlano = (t) => String(t).toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
  // Escribe y mira si ha quedado: hay webs que lo borran o lo recortan, y entonces no se ha escrito.
  async function rellenar(n, era, texto) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    e.focus({ preventScroll: true });
    let queda;
    if (e.tagName === "SELECT") {
      const cual = [...e.options].find((o) => limpio(o.text).toLowerCase() === limpio(texto).toLowerCase());
      if (!cual) return "sin-opcion";
      e.value = cual.value;
      escrito(e, null, "insertReplacementText");
      queda = () => e.value === cual.value;
    } else if (e.isContentEditable) {
      enElEditor(e, texto);
      queda = () => enLlano(e.innerText).includes(enLlano(texto));
    } else {
      const pone = e.type === "date" ? enFecha(texto) : texto;
      if (DE_UNA_VEZ.test(e.type) || pone.length > TECLEADO) {
        e.value = e.maxLength > 0 ? pone.slice(0, e.maxLength) : pone;
        escrito(e, pone, "insertFromPaste");
      } else {
        teclear(e, pone);
      }
      // Con sus puntos o sus espacios también vale: «600111222» queda «600 111 222».
      queda = () => (enLlano(pone) ? enLlano(e.value).includes(enLlano(pone)) : e.value === pone);
    }
    e.dispatchEvent(new Event("change", { bubbles: true }));
    await new Promise((sigue) => setTimeout(sigue, 80));
    if (!e.isConnected) return "ya-no-esta";
    return queda() ? "hecho" : "no-ha-quedado";
  }
  // Entra con la cuenta guardada para este origen. Se comprueba y se escribe en el mismo turno: que esta es la página y no
  // un marco, que es de ese origen y no de uno que se le parezca, y que el formulario se lo manda a ella. Con dos campos
  // de clave se estaría cambiando, no entrando. Lo escrito no vuelve de aquí.
  const DE_QUIEN = /user|usuario|login|email|correo|account|cuenta|identif/i;
  const ENTRA = /^(log ?in|log ?on|sign ?in|entrar|acceder|acceso|iniciar( sesi[oó]n)?|continuar|continue|siguiente|next|enviar|submit|ok)$/i;
  function entrar(de, usuario, clave) {
    if (aislado || window !== window.top || location.origin !== de) return "ya-no-esta";
    const libres = [...document.querySelectorAll("input")].filter((e) => seVe(e) && !e.disabled && !e.readOnly && alDescubierto(e));
    const claves = libres.filter((e) => e.type === "password");
    if (claves.length > 1) return "apagado";
    const suya = claves[0];
    const deTexto = libres.filter((e) => /^(text|email|tel)$/.test(e.type) && (!suya || e.form === suya.form));
    const dice = (e) => `${e.name} ${e.id} ${e.autocomplete} ${e.placeholder} ${[...(e.labels ?? [])].map((l) => l.innerText).join(" ")}`;
    const quien = deTexto.find((e) => DE_QUIEN.test(dice(e))) ?? (suya && deTexto[0]);
    // Hay webs que piden primero quién eres y la clave en la pantalla siguiente.
    if (!suya && !(quien && usuario)) return "ya-no-esta";
    const caja = (suya ?? quien).form;
    const botones = [...Element.prototype.querySelectorAll.call(caja ?? document.documentElement, "button, input[type=submit], input[type=image], [role=button]")]
      .filter((e) => seVe(e) && !e.disabled);
    const llamado = (e) => limpio(e.innerText || e.value || e.getAttribute("aria-label"));
    const boton = botones.find((e) => ENTRA.test(llamado(e))) ?? (caja && botones.find((e) => e.type === "submit"));
    const manda = boton?.getAttribute("formaction") ?? (caja && deAtributo(caja, "action"));
    if (manda && leer(manda)?.origin !== de) return "apagado";
    // En la dirección se quedaría en el historial.
    if (suya && caja && deAtributo(caja, "action") !== null && suMetodo.call(caja) === "get") return "apagado";
    if (!boton && !caja) return "ya-no-esta";
    const poner = (e, t) => {
      e.focus({ preventScroll: true });
      e.value = t;
      escrito(e, t, "insertFromPaste");
      e.dispatchEvent(new Event("change", { bubbles: true }));
    };
    if (quien && usuario) poner(quien, usuario);
    if (suya) poner(suya, clave);
    if (boton) boton.click();
    else HTMLFormElement.prototype.requestSubmit.call(caja);
    return "hecho";
  }

  // ------------------------------------------------------------------ lo que se lee

  // Solo lo que la persona tiene delante, o tendría con la rueda. Lo que una página pone transparente, diminuto, fuera,
  // tapado o del color del fondo es para quien la lee sin verla, y suele llevar una orden.
  const CABE = 40000;
  // Con menos que esto en lo principal, se mira si la página dice bastante más.
  const POCO = 800;
  const MAS = 400;
  // Lo que se tarda como mucho. Lo que quede sin mirar no se lee.
  const RATO = 3000;
  const NO_SE_LEEN = "script,style,noscript,template,select,textarea,head,title";
  const SON_IMAGEN = "img,video,canvas,svg,iframe,object,embed,picture";
  // Con menos diferencia que esta entre dos colores, de 0 a 255, no se distinguen.
  const APENAS = 16;
  const LETRA = 4;

  function lector() {
    const limite = performance.now() + RATO;
    const guardado = (hace) => {
      const ya = new Map();
      return (e) => {
        if (!ya.has(e)) ya.set(e, hace(e));
        return ya.get(e);
      };
    };
    const estilo = guardado((e) => getComputedStyle(e));
    const lienzo = new OffscreenCanvas(1, 1).getContext("2d", { willReadFrequently: true });
    const color = guardado((dicho) => {
      const m = /^rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)$/.exec(dicho);
      if (m) return [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4] ?? 1)];
      lienzo.clearRect(0, 0, 1, 1);
      lienzo.fillStyle = "#000";
      lienzo.fillStyle = dicho;
      lienzo.fillRect(0, 0, 1, 1);
      const [r, g, b, a] = lienzo.getImageData(0, 0, 1, 1).data;
      return [r, g, b, a / 255];
    });
    const sobre = (a, b) => [0, 1, 2].map((i) => a[i] * a[3] + b[i] * (1 - a[3]));
    const casiIguales = (a, b) => [0, 1, 2].every((i) => Math.abs(a[i] - b[i]) < APENAS);

    // Lo que se ve donde la página no pinta nada: blanco, o casi negro si admite el tema oscuro y está puesto.
    const lona = guardado((d) => {
      const suyos = [...d.querySelectorAll("meta[name=color-scheme],meta[name=supported-color-schemes]")];
      const admite = [estilo(d.documentElement).colorScheme, ...suyos.map((m) => m.content)].join(" ");
      const oscura =
        /\bdark\b/.test(admite) &&
        (!/\blight\b/.test(admite) || d.defaultView.matchMedia("(prefers-color-scheme: dark)").matches);
      return oscura ? [30, 30, 30] : [255, 255, 255];
    });
    // El color que tiene detrás por quien lo lleva dentro. Nada si es una imagen: ahí no se sabe.
    const fondo = guardado((e) => {
      const capas = [];
      const d = e.ownerDocument;
      for (let p = e; p; p = padre(p)) {
        const s = estilo(p);
        if (s.backgroundImage !== "none") return null;
        const suyo = color(s.backgroundColor);
        if (suyo[3] > 0) capas.push(suyo);
        if (suyo[3] >= 0.99) return capas.reduceRight((b, a) => sobre(a, b), [0, 0, 0]);
      }
      const marco = d.defaultView?.frameElement;
      const base = marco ? fondo(marco) : lona(d);
      return base && capas.reduceRight((b, a) => sobre(a, b), base);
    });
    const opacidad = guardado((e) => {
      const p = padre(e) ?? e.ownerDocument.defaultView?.frameElement;
      return Number(estilo(e).opacity) * (p ? opacidad(p) : 1);
    });
    // Las letras pueden ser un hueco por el que se ve un degradado.
    const enDegradado = guardado((e) => {
      const s = estilo(e);
      if (s.webkitBackgroundClip === "text" && s.backgroundImage !== "none") return true;
      const p = padre(e);
      return !!p && /^inline/.test(s.display) && enDegradado(p);
    });

    // Lo que pinta algo en su sitio, por si está detrás de unas letras o encima sin dejarse pulsar.
    const pintan = guardado((d) => {
      const todos = [];
      for (const e of d.querySelectorAll("*")) {
        const s = estilo(e);
        const imagen = e.matches(SON_IMAGEN) || s.backgroundImage !== "none";
        const suyo = imagen ? null : color(s.backgroundColor);
        if (imagen || suyo[3] > 0) todos.push({ e, de: e, suyo });
        for (const cual of ["::before", "::after"]) {
          const x = getComputedStyle(e, cual);
          if (x.content === "none" || x.content === "normal") continue;
          const otro = x.backgroundImage !== "none" ? null : color(x.backgroundColor);
          if (!otro || otro[3] > 0) todos.push({ e, de: null, suyo: otro });
        }
      }
      return todos;
    });
    const enElPunto = (e, x, y) => {
      const c = e.getBoundingClientRect();
      return x >= c.left && x <= c.right && y >= c.top && y <= c.bottom;
    };

    const vaFijo = guardado((e) => {
      if (/^(fixed|sticky)$/.test(estilo(e).position)) return true;
      const p = padre(e);
      return !!p && vaFijo(p);
    });
    // Se distingue de lo que tiene detrás.
    const seDistingue = (e, { x, y, fijo }) => {
      if (enDegradado(e)) return opacidad(e) >= 0.1;
      const s = estilo(e);
      const letra = [...color(s.webkitTextFillColor || s.color)];
      letra[3] *= opacidad(e);
      if (letra[3] < 0.1) return false;
      const detras = fondo(e);
      if (!detras || !casiIguales(sobre(letra, detras), detras)) return true;
      return pintan(e.ownerDocument).some(
        (p) =>
          !(p.de && dentroDe(e, p.de)) &&
          (fijo || !vaFijo(p.e)) &&
          enElPunto(p.e, x, y) &&
          (!p.suyo || !casiIguales(sobre(letra, sobre(p.suyo, detras)), sobre(p.suyo, detras))),
      );
    };

    // Lo que queda de ese trozo después de lo que recortan los que lo llevan dentro. Dice si hay que rodar algo para verlo.
    const RECORTADO =
      /^(inset\((100|[5-9]\d)(\.\d+)?%|circle\(0|ellipse\(0|polygon\(0(px|%)? 0(px|%)?(, 0(px|%)? 0(px|%)?)*\))/;
    const recortar = (e, c) => {
      let [x0, y0, x1, y1] = [c.left, c.top, c.right, c.bottom];
      let [como, fijo, rodado] = ["static", false, false];
      for (let p = e; p && !p.matches("html,body"); p = padre(p)) {
        const s = estilo(p);
        const mueve = s.transform !== "none";
        const suelto = como === "fixed" ? !mueve : como === "absolute" && s.position === "static" && !mueve;
        if (RECORTADO.test(s.clipPath)) return null;
        if (suelto) continue;
        // Con todos los lados iguales no queda nada dentro.
        if (/^rect\(([\d.]+px),? \1,? \1,? \1\)$/.test(s.clip)) return null;
        if (s.overflowX !== "visible" || s.overflowY !== "visible") {
          const suyo = p.getBoundingClientRect();
          const rueda = (v) => v === "auto" || v === "scroll";
          if (rueda(s.overflowX) && (x1 <= suyo.left || x0 >= suyo.right) && x1 > suyo.left - p.scrollLeft) {
            [x0, x1, rodado] = [suyo.left, suyo.right, true];
          }
          if (rueda(s.overflowY) && (y1 <= suyo.top || y0 >= suyo.bottom) && y1 > suyo.top - p.scrollTop) {
            [y0, y1, rodado] = [suyo.top, suyo.bottom, true];
          }
          if (s.overflowX !== "visible") [x0, x1] = [Math.max(x0, suyo.left), Math.min(x1, suyo.right)];
          if (s.overflowY !== "visible") [y0, y1] = [Math.max(y0, suyo.top), Math.min(y1, suyo.bottom)];
          if (x1 - x0 < 1 || y1 - y0 < 2) return null;
        }
        como = s.position === "absolute" || s.position === "fixed" ? s.position : "static";
        fijo ||= s.position === "fixed";
      }
      const w = e.ownerDocument.defaultView;
      const r = e.ownerDocument.scrollingElement ?? e.ownerDocument.documentElement;
      const [dx, dy] = fijo ? [0, 0] : [w.scrollX, w.scrollY];
      const [ancho, alto] = fijo
        ? [w.innerWidth, w.innerHeight]
        : [Math.max(r.scrollWidth, w.innerWidth), Math.max(r.scrollHeight, w.innerHeight)];
      if (x1 + dx <= 0 || y1 + dy <= 0 || x0 + dx >= ancho || y0 + dy >= alto) return null;
      return { x: (x0 + x1) / 2, y: (y0 + y1) / 2, fijo, rodado };
    };

    const esOpaco = (e) => {
      const s = estilo(e);
      return opacidad(e) > 0.5 && (e.matches(SON_IMAGEN) || s.backgroundImage !== "none" || color(s.backgroundColor)[3] > 0.9);
    };
    // Va encima de lo que no: el fondo de un bloque corriente se pinta siempre por debajo de las letras.
    const apilado = guardado((e) => {
      const s = estilo(e);
      if (s.position !== "static" || s.transform !== "none" || s.zIndex !== "auto" || s.opacity !== "1") return true;
      const p = padre(e);
      return !!p && apilado(p);
    });
    const puedenTapar = guardado((d) =>
      pintan(d)
        .filter((p) => p.de && esOpaco(p.e) && (p.e.matches(SON_IMAGEN) || apilado(p.e)))
        .map(({ e }) => ({ e, c: e.getBoundingClientRect() })),
    );
    // Qué lo tapa, o nada.
    const tapado = (e, { x, y, fijo, rodado }) => {
      if (rodado) return null;
      const d = e.ownerDocument;
      const w = d.defaultView;
      const ajeno = (o) => !dentroDe(o, e) && !dentroDe(e, o);
      // El aviso de las galletas, o una barra que va con la ventana, se quita de encima rodando o cerrándolo.
      const estorba = (o) => esOpaco(o) && (fijo || !vaFijo(o));
      const quizas = puedenTapar(d).filter(
        ({ e: o, c }) => x >= c.left && x <= c.right && y >= c.top && y <= c.bottom && estorba(o) && ajeno(o),
      );
      if (!quizas.length) return null;
      // El que no se deja pulsar no sale al preguntar qué hay en un punto.
      const velo = ({ e: o }) =>
        estilo(o).pointerEvents === "none" && !(Number(estilo(o).zIndex) < 0) &&
        !!(e.compareDocumentPosition(o) & Node.DOCUMENT_POSITION_FOLLOWING);
      const suVelo = quizas.find(velo);
      if (suVelo) return suVelo.e;
      // Lo que hay fuera de la ventana solo se puede mirar rodando. Se deshace en el mismo turno: no llega a verse.
      const [left, top] = [w.scrollX, w.scrollY];
      const fuera = x < 0 || y < 0 || x >= w.innerWidth || y >= w.innerHeight;
      if (fuera) w.scrollTo({ left: left + x - w.innerWidth / 2, top: top + y - w.innerHeight / 2, behavior: "instant" });
      const hay = d.elementsFromPoint(x - (w.scrollX - left), y - (w.scrollY - top));
      if (fuera) w.scrollTo({ left, top, behavior: "instant" });
      for (const o of hay) {
        if (!ajeno(o)) return null;
        if (estorba(o)) return o;
      }
      return null;
    };

    const seLee = (e, c) => {
      if (c.height < LETRA || c.width < 1) return false;
      const sitio = recortar(e, c);
      return !!sitio && seDistingue(e, sitio) && !tapado(e, sitio);
    };
    // De un texto, lo que se lee. Entero si se ve cada renglón; si no, palabra a palabra.
    const deUno = (t, e) => {
      if (!e.checkVisibility?.({ opacityProperty: true, visibilityProperty: true })) return "";
      const rango = e.ownerDocument.createRange();
      rango.selectNodeContents(t);
      // Un salto de línea ocupa un renglón sin ancho.
      const suyos = () => [...rango.getClientRects()].filter((c) => c.width > 0);
      const renglones = suyos();
      const ven = renglones.filter((c) => seLee(e, c)).length;
      if (!ven) return "";
      if (ven === renglones.length) return t.data;
      let [dicho, hasta] = ["", 0];
      for (const m of t.data.matchAll(/\S+/g)) {
        if (performance.now() > limite) break;
        rango.setStart(t, m.index);
        rango.setEnd(t, m.index + m[0].length);
        const palabra = suyos();
        if (palabra.length && palabra.every((c) => seLee(e, c))) dicho += t.data.slice(hasta, m.index) + m[0];
        else dicho += " ";
        hasta = m.index + m[0].length;
      }
      return dicho;
    };

    // Lo leído, a trozos, y lo que va delante del siguiente: unos renglones o un espacio.
    const leido = [];
    let [largo, renglones, espacio, cortado] = [0, 0, "", false];
    const salta = (n) => {
      if (largo) renglones = Math.max(renglones, n);
    };
    const pon = (texto, comoEsta) => {
      const suyo = comoEsta ? texto : texto.replace(/\s+/g, " ");
      if (!comoEsta && suyo === " ") {
        espacio ||= " ";
        return;
      }
      if (!suyo) return;
      const antes = renglones ? "\n".repeat(renglones) : largo ? espacio || (!comoEsta && suyo[0] === " " ? " " : "") : "";
      const entero = antes + (comoEsta ? suyo : suyo.trim());
      leido.push(entero);
      largo += entero.length;
      renglones = 0;
      espacio = !comoEsta && suyo.endsWith(" ") ? " " : "";
    };
    const lee = (n, e, hondo) => {
      if (cortado) return;
      if (largo > CABE || performance.now() > limite || hondo > 2000) {
        cortado = true;
        return;
      }
      if (n.nodeType === Node.TEXT_NODE) {
        const comoEsta = e && /^(pre|break-spaces)/.test(estilo(e).whiteSpace);
        if (!n.data.trim()) pon(comoEsta ? n.data : " ", comoEsta);
        else if (e) pon(deUno(n, e), comoEsta);
        return;
      }
      if (n.nodeType !== Node.ELEMENT_NODE || n.matches(NO_SE_LEEN)) return;
      if (n.tagName === "BR") return salta(renglones + 1);
      const ve = estilo(n).display;
      if (ve === "none") return;
      // Lo que no tiene sitio propio se ve como quien lo lleva dentro.
      const caja = ve === "contents" ? (e ?? n) : n;
      const celda = ve === "table-cell";
      const bloque = !celda && !/^(inline|contents|ruby)/.test(ve);
      const hueco = n.tagName === "P" ? 2 : 1;
      if (bloque) salta(hueco);
      if (n.tagName === "IFRAME") {
        const d = seVe(n) && suDocumento(n);
        if (d?.body) lee(d.body, d.body, hondo + 1);
      } else {
        const dentro = n.shadowRoot ?? n;
        const suyos = n.tagName === "SLOT" && n.assignedNodes().length ? n.assignedNodes() : dentro.childNodes;
        for (const h of suyos) lee(h, caja, hondo + 1);
      }
      if (celda) espacio = "\t";
      if (bloque) salta(hueco);
    };
    const leer = (de) => {
      lee(de, null, 0);
      return { dicho: leido.join(""), cortado };
    };
    return Object.assign(leer, { recortar, tapado, vaFijo });
  }

  function texto() {
    const nada = { dicho: "", cortado: false };
    const de = document.querySelector("main, article, [role=main]") ?? document.body;
    let { dicho, cortado } = de ? lector()(de) : nada;
    // En una portada cada noticia es un «article», y la primera no es la página. Un aviso también puede llamarse «main».
    if (dicho.length < POCO && de !== document.body && !cortado) {
      const entera = document.body ? lector()(document.body) : nada;
      if (entera.dicho.length > dicho.length * 2 + MAS) ({ dicho, cortado } = entera);
    }
    const entero = dicho.replace(/[\p{Cf}]+/gu, "").replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
    return {
      origen: origen(), titulo: limpio(document.title, 300), texto: entero.slice(0, CABE),
      cortado: cortado || entero.length > CABE,
    };
  }

  // ------------------------------------------------------------------ vídeo flotante

  function flotar() {
    const mira = [...document.querySelectorAll("video")].filter((v) => v.videoWidth > 0);
    const v = mira.sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
    if (!v || !v.webkitSupportsPresentationMode?.("picture-in-picture")) return false;
    const dentro = v.webkitPresentationMode === "picture-in-picture";
    v.webkitSetPresentationMode(dentro ? "inline" : "picture-in-picture");
    return true;
  }

  // ------------------------------------------------------------------ lo que se cuenta sin que se pregunte

  addEventListener(
    "contextmenu",
    (ev) => {
      if (!ev.isTrusted || window !== top) return;
      const camino = ev.composedPath().filter((e) => e instanceof Element);
      const a = camino.find((e) => e.matches("a[href]"));
      const m = camino.find((e) => e.matches("img, video, audio"));
      const enlace = a ? a.getAttribute("href").trim() : "";
      const deBajar = /^(magnet|ed2k):/i.test(enlace);
      const medio = m && leer(m.currentSrc || m.src);
      avisar({
        menu: {
          enlace: deBajar ? enlace : (enlace && leer(enlace)?.href) || "",
          medio: medio && /^https?:$/.test(medio.protocol) ? medio.href : "",
          imagen: m?.tagName === "IMG",
        },
      });
    },
    true,
  );
  for (const que of ["pointerdown", "keydown", "wheel"]) {
    addEventListener(que, (ev) => atendiendo && ev.isTrusted && avisar({ toca: true }), { capture: true, passive: true });
  }

  globalThis.undaload = Object.freeze({
    delante, documento, cosas, sePuedeLeer, leerAparte, dejarDeLeer, elementos, senalar, presentarse, marcos, pulsar, probar, mover, ir, pondra, deCerca, intro, rellenar, subir, entrar, texto, flotar,
    atender: (si) => { atendiendo = si; },
  });
})();
