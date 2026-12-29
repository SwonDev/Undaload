// La página del router, en el mismo mundo aparte. De los campos se cuenta cómo se llaman y si están vacíos: lo que
// llevan escrito no sale nunca de aquí, ni la clave ni ninguna otra cosa.
(() => {
  "use strict";
  const limpio = (t, n = 80) =>
    String(t ?? "").replace(/[\p{Cc}\p{Cf}\s]+/gu, " ").trim().slice(0, n);
  const seVe = (e) => {
    if (!e.isConnected || !e.checkVisibility?.({ opacityProperty: true, visibilityProperty: true })) return false;
    const c = e.getBoundingClientRect();
    return c.width >= 4 && c.height >= 4;
  };

  // Muchos routers van en marcos. Los suyos son del mismo sitio; de otro no hay, que aquí no llega nada de fuera.
  function* hojas(doc = document, x = 0, y = 0, hondo = 0) {
    yield { doc, x, y };
    if (hondo >= 4) return;
    for (const m of doc.querySelectorAll("iframe,frame")) {
      const suya = m.contentDocument;
      const c = m.getBoundingClientRect();
      if (suya?.documentElement && c.width >= 4 && c.height >= 4) {
        yield* hojas(suya, x + c.x + m.clientLeft, y + c.y + m.clientTop, hondo + 1);
      }
    }
  }

  const MANDOS =
    "a,button,input,select,textarea,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=switch],[onclick]";
  const FILA = "tr,li,[role=row],[role=listitem]";
  const DENTRO = "dialog,[role=dialog],[aria-modal=true]";
  const seEscribe = (e) =>
    e.tagName === "TEXTAREA" || (e.tagName === "INPUT" && /^(text|number|tel|search|url)$/.test(e.type));
  const clase = (e) => {
    if (e.tagName === "SELECT") return "lista";
    if (seEscribe(e)) return "texto";
    if (e.tagName === "INPUT" && /^(checkbox|radio)$/.test(e.type)) return e.type === "radio" ? "opcion" : "casilla";
    if (e.tagName === "INPUT" && !/^(button|submit|image)$/.test(e.type)) return "";
    // Un interruptor no lleva a ningún sitio: pulsarlo enciende o apaga lo que dice.
    if (e.matches("[role=switch],[role=checkbox],[role=radio],[aria-checked],[aria-pressed]")) return "";
    return "boton";
  };

  const suyo = (e) =>
    (e.getAttribute("aria-labelledby") ?? "")
      .split(/\s+/)
      .map((id) => id && e.ownerDocument.getElementById(id)?.innerText)
      .filter(Boolean)
      .join(" ") ||
    e.getAttribute("aria-label") ||
    [...(e.labels ?? [])].map((l) => l.innerText).join(" ");
  const nombre = (e) =>
    limpio(suyo(e) || (clase(e) === "boton" && (e.innerText || e.value)) || e.title || e.querySelector?.("img[alt]")?.alt);
  // El texto que hay justo antes, sin saltarse otro mando: «192.168.1. [ ]».
  function antes(e) {
    let n = e;
    while (n && n !== n.ownerDocument.body) {
      let p = n.previousSibling;
      for (; p; p = p.previousSibling) {
        if (p.nodeType === Node.ELEMENT_NODE && (p.matches(MANDOS) || p.querySelector(MANDOS))) return "";
        const t = p.nodeType === Node.TEXT_NODE ? p.data : p.nodeType === Node.ELEMENT_NODE ? p.innerText : "";
        if (t?.trim()) return limpio(t);
      }
      n = n.parentElement;
      if (n?.matches("tr,form,fieldset,table,ul")) return "";
    }
    return "";
  }
  // Cómo lo llama la página cuando no tiene etiqueta: lo de su fila, la cabecera de su columna o lo de delante.
  function rotulo(e) {
    const celda = e.closest("td,th,[role=cell],[role=gridcell]");
    const fila = celda?.parentElement;
    if (celda && fila) {
      const celdas = [...fila.children];
      const i = celdas.indexOf(celda);
      const dice = celdas.slice(0, i).reverse().find((c) => !c.querySelector("input,select,textarea") && c.innerText?.trim());
      if (dice) return limpio(dice.innerText);
      const cabecera = [...(fila.closest("table,[role=table],[role=grid]")?.querySelectorAll("tr,[role=row]") ?? [])]
        .filter((f) => f !== fila && !f.querySelector("input:not([type=hidden]),select") && f.children.length === celdas.length)
        .find((f) => f.compareDocumentPosition(fila) & Node.DOCUMENT_POSITION_FOLLOWING);
      const suya = cabecera?.children[i]?.innerText?.trim();
      if (suya) return limpio(suya);
    }
    return antes(e);
  }

  const numeros = new WeakMap();
  let siguiente = crypto.getRandomValues(new Uint32Array(1))[0] >>> 1;
  const numero = (o) => {
    if (!numeros.has(o)) numeros.set(o, siguiente++);
    return numeros.get(o);
  };
  let vistos = new Map();
  // Lo que ha escrito la guía, y qué.
  const mios = new WeakMap();

  function crudo(e) {
    const c = clase(e);
    const grupo = e.closest(DENTRO) ?? e.form ?? e.closest("form") ?? e.ownerDocument;
    const fila = e.closest(FILA);
    return {
      clase: c,
      nombre: nombre(e),
      rotulo: c === "boton" ? "" : rotulo(e),
      pegado: c === "texto" ? antes(e) : "",
      ident: limpio([e.name, e.id, e.placeholder].filter((t) => typeof t === "string").join(" "), 160),
      opciones: c === "lista" ? [...e.options].slice(0, 80).map((o) => limpio(o.text)) : [],
      elegida: c === "lista" ? Math.max(0, e.selectedIndex) : 0,
      largo: c === "texto" && e.maxLength > 0 ? e.maxLength : 0,
      // Lo suyo de la regla anterior, si el router no lo borra, también se puede volver a escribir.
      vacio: c !== "texto" || /^0?$/.test(e.value.trim()) || mios.get(e) === e.value,
      marcado: !!e.checked,
      apagado: !!e.disabled || !!e.readOnly || e.getAttribute("aria-disabled") === "true",
      grupo: numero(grupo),
      fila: fila ? numero(fila) : 0,
      en_cuadro: !!e.closest(DENTRO),
    };
  }

  const suyos = (e) =>
    [...e.querySelectorAll("input,select")]
      .map((c) => (c.tagName === "SELECT" ? c.selectedOptions[0]?.text : seEscribe(c) ? c.value : ""))
      .join(" ");
  // Lo que dice una fila: los números sueltos, las direcciones de casa y los protocolos.
  function leida(f) {
    const dice = ` ${f.innerText} ${suyos(f)} `;
    return {
      dice,
      cifras: new Set(dice.match(/(?<![\d.])\d{1,5}(?![\d.])/g) ?? []),
      ips: dice.match(/\b(?:10|172|192)\.\d{1,3}\.\d{1,3}\.\d{1,3}\b/g) ?? [],
      tcp: /\btcp/i.test(dice),
      udp: /udp\b/i.test(dice),
    };
  }
  // ¿Es esa la que puso la app? El mismo puerto y la dirección que tenía apuntada, o su nombre si el router no la enseña.
  const esLaQueSobra = (l, s) =>
    l.cifras.has(String(s.puerto.puerto)) &&
    (l.ips.length ? l.ips.every((ip) => ip === s.mac) : /\bundaload\b/i.test(l.dice)) &&
    (s.puerto.tcp || !l.tcp) && (s.puerto.udp || !l.udp);
  // Qué se dice de unos puertos en las reglas que ya hay. Solo eso sale: ni el texto de la fila ni de quién es.
  function reglas(doc, puertos, mac, sobran) {
    const salen = [];
    for (const f of doc.querySelectorAll(FILA)) {
      if (f.querySelector(FILA) || !seVe(f)) continue;
      const campos = [...f.querySelectorAll("input:not([type=hidden]):not([type=checkbox]):not([type=radio]),select")];
      // La que se está rellenando aún no es una regla, y una fila con un solo campo es de un formulario.
      if (campos.some((c) => mios.has(c)) || campos.length === 1) continue;
      const l = leida(f);
      const { dice, cifras, ips, tcp, udp } = l;
      const ambos = /\b(both|all|ambos|todos|cualquiera|beide|entrambi|tutti|tous)\b/i.test(dice) || (!tcp && !udp);
      for (const puerto of new Set([...puertos, ...sobran.map((s) => s.puerto.puerto)])) {
        if (cifras.has(String(puerto))) {
          salen.push({
            puerto,
            tcp: tcp || ambos,
            udp: udp || ambos,
            de_otro: ips.length > 0 && !ips.includes(mac),
            sobra: sobran.some((s) => s.puerto.puerto === puerto && esLaQueSobra(l, s)),
            fila: numero(f),
          });
        }
      }
    }
    return salen;
  }

  function mirar(vuelta, puertos, mac, sobran) {
    vistos = new Map();
    const v = { clave: false, titulos: [], mandos: [], reglas: [], cuadro: "" };
    const titulo = (t) => {
      const l = limpio(t);
      if (l && v.titulos.length < 60) v.titulos.push(l);
    };
    for (const { doc } of hojas()) {
      if (atendiendo) escuchar(doc);
      titulo(doc.title);
      const dicen = "h1,h2,h3,h4,legend,caption,[aria-current],[aria-selected=true],.active,.selected,.current";
      for (const t of doc.querySelectorAll(dicen)) if (seVe(t) && t.innerText.length < 80) titulo(t.innerText);
      for (const e of doc.querySelectorAll(MANDOS)) {
        if (!seVe(e)) continue;
        if (e.type === "password") v.clave = true;
        if (!clase(e) || v.mandos.length >= 600) continue;
        // De dos, uno dentro de otro, el de dentro: el de fuera suele ser el menú entero.
        if (clase(e) === "boton" && e.querySelector(MANDOS)) continue;
        const n = numero(e);
        vistos.set(n, new WeakRef(e));
        v.mandos.push({ asa: { vuelta, n }, ...crudo(e) });
      }
      v.reglas.push(...reglas(doc, puertos, mac, sobran));
      const cuadro = [...doc.querySelectorAll(DENTRO)].findLast(seVe);
      if (cuadro) v.cuadro = limpio(cuadro.innerText, 240);
    }
    return v;
  }

  // Dónde está, contando los marcos en los que va metido.
  function sitio(e) {
    const de = [...hojas()].find((h) => h.doc === e.ownerDocument);
    const c = e.getBoundingClientRect();
    return de ? [de.x + c.x, de.y + c.y, c.width, c.height] : null;
  }
  const traer = (e) => e.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
  function senalar(n) {
    const e = vistos.get(n)?.deref();
    if (!e || !seVe(e)) return null;
    traer(e);
    return sitio(e);
  }

  const IGUAL = ["clase", "nombre", "rotulo", "ident", "grupo"];
  function comprobado(n, era) {
    const e = vistos.get(n)?.deref();
    if (!e || !seVe(e) || e.type === "password") return "ya-no-esta";
    const es = crudo(e);
    if (IGUAL.some((k) => es[k] !== era[k])) return "ha-cambiado";
    if (es.apagado) return "apagado";
    traer(e);
    const c = e.getBoundingClientRect();
    const arriba = e.ownerDocument.elementFromPoint(c.x + c.width / 2, c.y + c.height / 2);
    if (!arriba || !(e.contains(arriba) || arriba.contains(e) || [...(e.labels ?? [])].some((l) => l.contains(arriba)))) {
      return "tapado";
    }
    return e;
  }
  // Con `datos`, lo que se enseñó al preguntar: si algo de eso ya no es lo que pone, no se guarda.
  function pulsar(n, era, datos) {
    // Primero el foco: al dejar un campo la página puede cambiarlo, y entonces ya no es lo que se enseñó.
    const antes = comprobado(n, era);
    if (typeof antes === "string") return antes;
    antes.focus?.({ preventScroll: true });
    const siguen = datos.every((d) => {
      const c = vistos.get(d.mando.asa.n)?.deref();
      const [como, que] = Object.entries(d.pone)[0];
      return c?.isConnected && quedo[como](c, que);
    });
    if (!siguen) return "ha-cambiado";
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    e.click();
    return "hecho";
  }

  // Quita una regla que puso la app. Justo antes de pulsar se mira que la fila siga siendo la suya: puede haberse movido.
  function quitar(n, era, sobra) {
    const e = comprobado(n, era);
    if (typeof e === "string") return e;
    const fila = e.closest(FILA);
    if (!fila || fila.querySelector(FILA) || !esLaQueSobra(leida(fila), sobra)) return "ha-cambiado";
    e.click();
    return "hecho";
  }

  const decir = (e, que) => e.dispatchEvent(new Event(que, { bubbles: true }));
  const poner = {
    texto: (e, t) => {
      e.focus({ preventScroll: true });
      e.value = t;
      e.dispatchEvent(new InputEvent("input", { bubbles: true, data: t, inputType: "insertText" }));
      for (const que of ["keyup", "change", "blur"]) decir(e, que);
    },
    opcion: (e, [i]) => {
      if (e.selectedIndex === i) return;
      e.selectedIndex = i;
      for (const que of ["input", "change"]) decir(e, que);
    },
    marcar: (e) => e.checked || e.click(),
  };
  const quedo = {
    texto: (e, t) => e.value === t,
    // En el mismo lugar puede haber ya otra: la lista de aparatos cambia sola.
    opcion: (e, [i, dice]) => e.selectedIndex === i && limpio(e.options[i]?.text) === dice,
    marcar: (e) => e.checked,
  };
  // Primero se comprueban todos: o se rellena la regla entera o no se toca nada.
  function rellenar(datos) {
    const van = [];
    for (const d of datos) {
      const e = comprobado(d.mando.asa.n, d.mando);
      if (typeof e === "string") return e;
      van.push([e, ...Object.entries(d.pone)[0]]);
    }
    for (const [e, como, que] of van) {
      mios.set(e, que);
      poner[como](e, que);
    }
    return van.every(([e, como, que]) => quedo[como](e, que)) ? "hecho" : "ha-cambiado";
  }

  // Entra con lo que ha dado la app. Solo si hay un campo de clave y nada más que uno: con dos se estaría cambiando la
  // clave, y no entrando. Lo escrito no vuelve de aquí.
  const ENTRA = /^(log ?in|log ?on|sign ?in|enter|submit|ok|entrar|acceder|acceso|iniciar( sesi[oó]n)?|aceptar|conectar|continuar|continue)$/i;
  const DE_USUARIO = /user|usuario|login|account|cuenta|name/i;
  function entrar(usuario, clave) {
    const claves = [...hojas()].flatMap(({ doc }) => [...doc.querySelectorAll("input[type=password]")].filter(seVe));
    if (claves.length !== 1 || claves[0].disabled || claves[0].readOnly) return "ya-no-esta";
    const [suya] = claves;
    const caja = suya.form ?? suya.closest(`form,${DENTRO}`) ?? suya.ownerDocument;
    if (usuario) {
      const campos = [...caja.querySelectorAll("input")].filter((e) => /^(text|email|)$/.test(e.type) && seVe(e) && !e.disabled && !e.readOnly);
      const quien = campos.find((e) => DE_USUARIO.test(`${e.name} ${e.id} ${e.autocomplete} ${nombre(e)}`)) ?? campos[0];
      if (quien) poner.texto(quien, usuario);
    }
    poner.texto(suya, clave);
    const botones = [...caja.querySelectorAll("button,input[type=submit],input[type=button],input[type=image],a,[role=button],[onclick]")]
      .filter((e) => seVe(e) && !e.disabled);
    const llamado = (e) => limpio(e.innerText || e.value || nombre(e));
    const boton = botones.find((e) => ENTRA.test(llamado(e))) ?? botones.find((e) => e.matches("[type=submit],button:not([type])"));
    if (boton) boton.click();
    else if (suya.form) suya.form.requestSubmit();
    else return "ya-no-esta";
    return "hecho";
  }

  let atendiendo = false;
  const escuchados = new WeakSet();
  function escuchar(doc) {
    if (escuchados.has(doc)) return;
    escuchados.add(doc);
    for (const que of ["pointerdown", "keydown"]) {
      const cuenta = (ev) => atendiendo && ev.isTrusted && webkit.messageHandlers.undaload.postMessage({ toca: true });
      doc.addEventListener(que, cuenta, { capture: true, passive: true });
    }
  }

  globalThis.undaloadRouter = Object.freeze({
    mirar, senalar, pulsar, quitar, rellenar, entrar,
    atender: (si) => { atendiendo = si; },
  });
})();
