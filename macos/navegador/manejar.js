// Lo que ve y toca Undine en una página, cuando la persona ha encendido «Que Undine use este navegador». Se ejecuta en su propio
// mundo: la página no lo ve ni puede cambiarlo. Qué se puede tocar no se decide aquí, sino en Undaload.
//
// Se inyecta como función: no puede usar nada de fuera.
export function manejar(pide) {
  const TOPE = 600;
  const LETRAS = 1500;
  // Lo que cabe en un recado: el navegador y Undaload no dejan pasar más de 256 KB, y en chino cada letra ocupa tres.
  const EN_TOTAL = 50_000;
  const corto = (t, n = LETRAS) => (t ?? "").replace(/\s+/g, " ").trim().slice(0, n);
  const seVe = (e) => {
    if (e.closest("[aria-hidden=true],[inert]")) return false;
    return e.checkVisibility ? e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) : e.getClientRects().length > 0;
  };
  // Aquí tampoco se lee un código de un solo uso ni el de una tarjeta.
  const SECRETO = /password|one-time-code|cc-number|cc-csc|cc-exp/i;
  const esSecreto = (e) => e.type === "password" || SECRETO.test(e.getAttribute("autocomplete") || "");
  const rol = (e) => (e.getAttribute("role") || "").split(" ")[0];
  const deRol = { button: "boton", link: "enlace", checkbox: "interruptor", switch: "interruptor", radio: "pestana", tab: "pestana", menuitem: "boton", option: "otro", textbox: "parrafo", searchbox: "texto", slider: "regulador", combobox: "lista" };

  function papel(e) {
    const t = e.localName;
    if (t === "input") {
      if (esSecreto(e)) return "secreto";
      if (["button", "submit", "reset", "image"].includes(e.type)) return "boton";
      if (e.type === "checkbox") return "interruptor";
      if (e.type === "radio") return "pestana";
      if (e.type === "range") return "regulador";
      return ["hidden", "file"].includes(e.type) ? null : "texto";
    }
    if (t === "textarea" || e.isContentEditable) return "parrafo";
    if (t === "select") return "lista";
    if (t === "button" || t === "summary") return "boton";
    if (t === "a" && e.href) return "enlace";
    return deRol[rol(e)] ?? null;
  }

  function nombre(e) {
    const de = (id) => corto(document.getElementById(id)?.textContent, 160);
    const suyo = (e.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean).map(de).join(" ");
    const etiqueta = [...(e.labels ?? [])].map((l) => l.textContent).join(" ");
    const dentro = e.localName === "input" || e.localName === "select" || e.localName === "textarea" ? "" : e.innerText;
    const imagen = e.querySelector?.("img[alt]")?.alt;
    const de_boton = e.localName === "input" && ["button", "submit", "reset"].includes(e.type) ? e.value || e.type : "";
    return corto(suyo || e.getAttribute("aria-label") || etiqueta || de_boton || dentro || e.placeholder || e.title || imagen || "", 160);
  }

  function valor(e, p) {
    if (p === "secreto") return "";
    if (p === "interruptor" || (p === "pestana" && "checked" in e)) return (e.checked ?? e.getAttribute("aria-checked") === "true") ? "sí" : "no";
    if (p === "pestana") return e.getAttribute("aria-selected") === "true" ? "sí" : "no";
    if (e.localName === "select") return corto(e.selectedOptions[0]?.textContent);
    if (p === "texto" || p === "regulador") return corto(String(e.value ?? ""));
    return p === "parrafo" ? corto(e.value ?? e.innerText) : "";
  }

  function leer() {
    const [suyos, controles] = [[], []];
    let [aMedias, letras] = [false, 0];
    const poner = (c, e) => {
      letras += c.rotulo.length + (c.valor?.length ?? 0);
      if (controles.length >= TOPE || letras > EN_TOTAL) return (aMedias = true);
      controles.push(c);
      suyos.push(e);
    };
    const andar = (nodo, sinTexto = false) => {
      for (const h of nodo.childNodes) {
        if (aMedias) return;
        if (h.nodeType === Node.TEXT_NODE) {
          const t = corto(h.data);
          if (t && !sinTexto && seVe(h.parentElement)) poner({ papel: "letrero", rotulo: t }, null);
          continue;
        }
        if (h.nodeType !== Node.ELEMENT_NODE || ["script", "style", "noscript", "template", "svg", "head"].includes(h.localName)) continue;
        const p = papel(h);
        if (p && seVe(h)) {
          poner({ papel: p, rotulo: p === "secreto" ? "" : nombre(h), valor: valor(h, p), activo: !h.disabled && h.getAttribute("aria-disabled") !== "true" }, h);
          continue;
        }
        // El texto de una etiqueta ya sale con su campo.
        const suyo = h.localName === "label" ? h.control : null;
        if (suyo && !h.contains(suyo)) continue;
        andar(h.shadowRoot ?? h, sinTexto || suyo !== null);
      }
    };
    andar(document.body ?? document.documentElement);
    const vez = (globalThis.undaloadVez ?? 0) + 1;
    globalThis.undaloadVez = vez;
    globalThis.undaloadSuyos = suyos;
    return { bien: true, vez, titulo: corto(document.title, 160), direccion: location.href, controles, aMedias };
  }

  function escribir(e, texto) {
    e.focus();
    if (e.isContentEditable) {
      getSelection().selectAllChildren(e);
      return document.execCommand("insertText", false, texto);
    }
    // Con el `value` de siempre, React y otros no se enteran.
    const de = e.localName === "textarea" ? HTMLTextAreaElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(de.prototype, "value").set.call(e, texto);
    e.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: texto }));
    e.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  }

  function tocar({ vez, n, toque, texto }) {
    if (toque === "abajo" || toque === "arriba") {
      scrollBy({ top: (toque === "abajo" ? 0.8 : -0.8) * innerHeight, behavior: "instant" });
      return { bien: true };
    }
    // Con una lectura vieja, ese número ya es de otra cosa.
    if (vez !== globalThis.undaloadVez) return { bien: false };
    const e = globalThis.undaloadSuyos?.[n];
    if (!e?.isConnected || !seVe(e) || papel(e) === "secreto") return { bien: false };
    e.scrollIntoView({ block: "center", behavior: "instant" });
    if (toque === "pulsar") {
      e.focus?.();
      e.click();
      return { bien: true };
    }
    if (toque === "intro") {
      const formulario = e.form;
      if (!formulario) return { bien: false };
      formulario.requestSubmit();
      return { bien: true };
    }
    if (toque === "poner" && e.localName === "select") {
      const suya = [...e.options].find((o) => corto(o.textContent).toLowerCase() === texto.toLowerCase() || o.value === texto);
      if (!suya) return { bien: false };
      e.value = suya.value;
      e.dispatchEvent(new Event("input", { bubbles: true }));
      e.dispatchEvent(new Event("change", { bubbles: true }));
      return { bien: true };
    }
    if (toque === "poner") return { bien: escribir(e, texto) === true };
    if (toque === "escribir") return { bien: escribir(e, (e.value ?? e.innerText ?? "") + texto) === true };
    return { bien: false };
  }

  return pide.que === "leer" ? leer() : tocar(pide);
}
