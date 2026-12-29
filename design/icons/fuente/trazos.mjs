// Geometría compartida por todos los iconos. Unidades de viewBox.
import paper from "paper";
import { PaperOffset } from "paperjs-offset";

paper.setup(new paper.Size(48, 48));

const n = (x) => +x.toFixed(2);

export const caja = (x, y, an, al, r) => {
  const [a, b, c, d] = Array.isArray(r) ? r : [r, r, r, r];
  const esquina = (radio, dx, dy) => (radio ? `A${radio} ${radio} 0 0 1 ${n(dx)} ${n(dy)}` : "");
  return (
    `M${n(x + a)} ${n(y)}H${n(x + an - b)}${esquina(b, x + an, y + b)}` +
    `V${n(y + al - c)}${esquina(c, x + an - c, y + al)}` +
    `H${n(x + d)}${esquina(d, x, y + al - d)}V${n(y + a)}${esquina(a, x + a, y)}Z`
  );
};

export const circulo = (x, y, r) =>
  `M${n(x - r)} ${n(y)}A${r} ${r} 0 0 1 ${n(x + r)} ${n(y)}A${r} ${r} 0 0 1 ${n(x - r)} ${n(y)}Z`;

// La misma marea para todos: periodo, fase y altura fijos en el lienzo, no en cada icono.
export const marea = (y, lado = 24) => {
  const k = lado / 24;
  const medio = 6.25 * k;
  const alto = 1.265 * k;
  let x = -5.2 * k;
  let d = `M${n(x)} ${n(y)}`;
  for (let signo = -1; x < lado + 4; signo = -signo) {
    d += `C${n(x + medio * 0.3642)} ${n(y + signo * alto)} ${n(x + medio * 0.6358)} ${n(y + signo * alto)} ${n(x + medio)} ${n(y)}`;
    x += medio;
  }
  return `${d}V${lado * 2}H${-lado}Z`;
};

export const forma = (d) => {
  const varios = new paper.CompoundPath(d);
  const una = varios.children.length === 1 ? varios.children[0].clone() : varios.clone();
  una.remove();
  varios.remove();
  return una;
};

// El contorno de un trazo, para restarlo de un macizo.
export const contorno = (d, grueso) =>
  d
    .split(/(?=M)/)
    .map((parte) => PaperOffset.offsetStroke(forma(parte), grueso / 2, { cap: "round", join: "round" }))
    .reduce((a, b) => a.unite(b));

export const crecer = (d, cuanto) => PaperOffset.offset(forma(d), cuanto, { join: "round" });

export const datos = (figura) =>
  figura.pathData
    .replace(/-?\d*\.?\d+(e-?\d+)?/g, (m) => ` ${n(+m)}`)
    .replace(/,/g, " ")
    .replace(/([a-zA-Z]) /g, "$1")
    .replace(/ +/g, " ")
    .replace(/ -/g, "-")
    .trim();
