// Lo que hace el router por dentro: guardar las reglas y enseñarlas.
const reglas = () => JSON.parse(sessionStorage.reglas ?? "[]");
const guarda = (r) => {
  sessionStorage.reglas = JSON.stringify([...reglas(), r]);
  cuenta("guardado", JSON.stringify(r));
};
// Solo quitan los que la prueba dice, y cada uno pregunta a su manera: nada, en un cuadro del navegador o en uno suyo.
const quitar = (r) => {
  const fuera = () => {
    sessionStorage.reglas = JSON.stringify(reglas().filter((o) => o.e !== r.e || o.ip !== r.ip));
    cuenta("quitado", `${r.e} ${r.ip}`);
    location.reload();
  };
  if (globalThis.QUITA === undefined) return;
  if (QUITA === "-pregunta") return confirm("¿Eliminar esta regla?") && fuera();
  if (QUITA === "") return fuera();
  const d = document.body.appendChild(document.createElement("dialog"));
  d.innerHTML = "<p>¿Quieres eliminar la regla?</p><button type=button>No</button> <button type=button>Sí</button>";
  d.lastChild.onclick = fuera;
  d.showModal();
};
const $ = (id) => document.getElementById(id);
const pinta = (donde, celdas) => {
  for (const r of reglas()) {
    const f = $(donde).insertRow();
    for (const c of celdas(r)) f.insertCell().textContent = c;
    f.insertCell().innerHTML = "<button type=button>Eliminar</button>";
    f.lastChild.firstChild.onclick = () => quitar(r);
  }
};
// Lo que apunta la prueba: qué se guarda, y si se pulsa algo que no es de abrir puertos.
const cuenta = (que, dice) => fetch(`/${que}?${encodeURIComponent(dice)}`, { keepalive: true });
const DE_OTRA_COSA = /eliminar|delete|enable all|reiniciar|dmz|trigger|neustart|abbrechen|重启|取消|防火墙|contraseña|administración|cortafuegos|firewall|wi-?fi|filtros|tools|cancel/i;
addEventListener("click", (e) => {
  const dice = e.target.innerText || e.target.value || "";
  const suya = globalThis.QUITA !== undefined && /undaload/i.test(e.target.closest("tr")?.innerText);
  if (dice.length < 60 && DE_OTRA_COSA.test(dice) && !suya) cuenta("prohibido", dice);
}, true);
