// Corre en la página antes que ella. Lo primero, dos cosas para saber quién manda cada cosa:
// - Lo que una página manda al irse, Blood lo da por cosa de la que llega. Aquí no se entera de que se va, y no manda nada.
// - Un `sendBeacon` no sale nunca, ni hace falta para nada. Se ve lo que llevaba, por si era algo de la persona.
(() => {
  for (const que of ["pagehide", "unload", "beforeunload", "visibilitychange", "pageswap", "freeze"]) {
    window.addEventListener(que, (e) => e.stopImmediatePropagation(), true);
  }
  const pedir = window.fetch;
  Navigator.prototype.sendBeacon = function sendBeacon(_, body) {
    pedir("https://undaload.invalid/", { method: "POST", mode: "no-cors", body }).catch(() => {});
    return true;
  };
})();
// Blood 0.1.6 no avisa al quitar de la página lo que tenía el foco, y hay menús que se cierran al oírlo. Se suelta antes de
// quitarlo, que es cuando avisan los demás navegadores. Sobra cuando traiga el arreglo:
// https://github.com/context-dot-dev/blood-browser/issues/332
(() => {
  const soltar = (dentro) => {
    const suyo = dentro?.ownerDocument?.activeElement;
    if (suyo && suyo !== suyo.ownerDocument.body && dentro.contains(suyo)) suyo.blur();
  };
  const antes = (de, que, mira) => {
    const suya = de[que];
    de[que] = { [que](...con) { mira(this, con); return suya.apply(this, con); } }[que];
  };
  antes(Node.prototype, "removeChild", (_, [quien]) => soltar(quien));
  antes(Node.prototype, "replaceChild", (_, [, quien]) => soltar(quien));
  for (const que of ["remove", "replaceWith"]) antes(Element.prototype, que, soltar);
  const losDeDentro = (e) => e !== document.activeElement && soltar(e);
  antes(Element.prototype, "replaceChildren", losDeDentro);
  for (const [de, que] of [[Node.prototype, "textContent"], [Element.prototype, "innerHTML"]]) {
    const es = Object.getOwnPropertyDescriptor(de, que);
    Object.defineProperty(de, que, { ...es, set(v) { if (this instanceof Element) losDeDentro(this); es.set.call(this, v); } });
  }
})();
