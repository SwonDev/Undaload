//! Varios resultados a la vez: se marcan como en el Finder y en Descargas, y se hace lo mismo con todos.

use std::collections::HashSet;

use rune::{Key, KeyEvent, LiveRegion, Tx};

use crate::agrupar::Linea;
use crate::biblioteca::Toque;
use crate::consultor;
use crate::formato;
use crate::runtime;
use crate::state::{Pantalla, Resultado, State, Tono};

/// Con menos no sale nada nuevo: para uno ya están su fila y su menú.
const VARIOS: usize = 2;

/// Lo marcado en los resultados, por la clave de su línea.
#[derive(Debug, Default)]
pub struct Marcados {
    lineas: HashSet<String>,
    /// Desde cuál se cuenta al estirar con ⇧.
    ancla: Option<String>,
}

impl Marcados {
    pub fn hay(&self) -> bool {
        !self.lineas.is_empty()
    }

    /// ¿Son varios? Entonces salen la barra y las casillas.
    pub fn varios(&self) -> bool {
        self.lineas.len() >= VARIOS
    }

    pub fn tiene(&self, clave: &str) -> bool {
        self.lineas.contains(clave)
    }

    pub fn cuantos(&self) -> usize {
        self.lineas.len()
    }

    /// Deja solo los que siguen a la vista.
    pub(crate) fn al_cambiar(&mut self, siguen: impl Fn(&str) -> bool) {
        self.lineas.retain(|clave| siguen(clave));
    }
}

/// Lo que se puede hacer con unos cuantos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obra {
    Descargar,
    Seguir,
    Copiar,
}

impl Obra {
    pub const TODAS: [Self; 3] = [Self::Descargar, Self::Seguir, Self::Copiar];

    pub fn clave(self) -> &'static str {
        match self {
            Self::Descargar => "descargar-marcados",
            Self::Seguir => "seguir-marcados",
            Self::Copiar => "copiar-marcados",
        }
    }

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Descargar => t!("Descargar"),
            Self::Seguir => t!("Seguir"; "a alguien"),
            Self::Copiar => t!("Copiar los enlaces"),
        }
    }
}

/// Las líneas que se pueden marcar, con su clave: las cabeceras no.
fn renglones(s: &State) -> Vec<(String, Linea)> {
    s.lineas
        .iter()
        .filter(|l| matches!(l, Linea::Obra(_) | Linea::Copia(..)))
        .map(|&l| (s.clave_de_linea(l), l))
        .collect()
}

/// Lo que hay en una línea: de una obra, la copia que se propone; de una serie de fotos o de un archivo partido, todas.
fn de_linea(s: &State, linea: Linea) -> Vec<&Resultado> {
    let copias = match linea {
        Linea::Obra(g) => match s.grupos.get(g) {
            Some(obra) if obra.van_todas() => obra.copias.clone(),
            Some(obra) => vec![obra.recomendada],
            None => Vec::new(),
        },
        Linea::Copia(_, i) => vec![i],
        _ => Vec::new(),
    };
    copias
        .into_iter()
        .filter_map(|i| s.resultados.get(i))
        .collect()
}

/// Los marcados, en el orden en que se ven y sin repetir.
pub fn marcados(s: &State) -> Vec<&Resultado> {
    let mut vistos = HashSet::new();
    renglones(s)
        .into_iter()
        .filter(|(clave, _)| s.marcados.tiene(clave))
        .flat_map(|(_, linea)| de_linea(s, linea))
        .filter(|r| vistos.insert(r.clave()))
        .collect()
}

/// ¿Se puede descargar sin preguntar nada? Lo demás se queda marcado: se hace desde su ficha.
fn de_un_toque(s: &State, r: &Resultado) -> bool {
    let hay_que_elegir = r.es_rehecho() || r.proyecto.is_some() || r.partida().is_some();
    let falta_lo_de_video = || {
        consultor::pagina_de_video(&r.hit).is_some()
            && !s.entorno.motores().videos().is_some_and(|v| v.listo())
    };
    !hay_que_elegir
        && r.descargable()
        && r.aviso.is_none()
        && !crate::descarga::ya_no_esta(s, r)
        && s.descarga_de(r).is_none()
        && !s.altas.contains_key(&r.clave())
        && !falta_lo_de_video()
}

/// Las series de lo marcado que aún no se siguen.
fn por_seguir(s: &State, suyos: &[&Resultado]) -> Vec<String> {
    let mut series: Vec<String> = Vec::new();
    for serie in suyos
        .iter()
        .filter_map(|r| crate::cobertura::serie_para_seguir(s, r))
    {
        let ya = series.iter().any(|otra| otra.eq_ignore_ascii_case(serie));
        if !ya && !runtime::sigue_serie(s, serie) {
            series.push(serie.to_owned());
        }
    }
    series
}

/// ¿Sirve de algo con lo que hay marcado?
pub fn se_puede(s: &State, suyos: &[&Resultado], obra: Obra) -> bool {
    match obra {
        Obra::Descargar => suyos.iter().any(|r| de_un_toque(s, r)),
        Obra::Seguir => !por_seguir(s, suyos).is_empty(),
        Obra::Copiar => suyos.iter().any(|r| r.direccion_para_compartir().is_some()),
    }
}

/// Lo hace con todos los que lo admiten.
pub fn hacer(s: &mut State, obra: Obra, tx: &mut Tx) {
    let suyos = marcados(s);
    match obra {
        Obra::Descargar => {
            let lista: Vec<Resultado> = suyos
                .into_iter()
                .filter(|r| de_un_toque(s, r))
                .cloned()
                .collect();
            runtime::descargar_todas(s, &lista);
            // Los que no se han podido pedir siguen marcados: se ve cuáles son.
            let pedidos: HashSet<String> = renglones(s)
                .into_iter()
                .filter(|(_, linea)| {
                    let suyos = de_linea(s, *linea);
                    suyos
                        .iter()
                        .all(|r| s.altas.contains_key(&r.clave()) || s.descarga_de(r).is_some())
                })
                .map(|(clave, _)| clave)
                .collect();
            s.marcados.al_cambiar(|clave| !pedidos.contains(clave));
        }
        Obra::Seguir => {
            let series = por_seguir(s, &suyos);
            runtime::seguir_series(s, series);
        }
        Obra::Copiar => {
            let enlaces: Vec<String> = suyos
                .iter()
                .filter_map(|r| r.direccion_para_compartir())
                .collect();
            let n = enlaces.len();
            tx.copy(enlaces.join("\n"));
            s.avisar(
                Tono::Bien,
                if n == 1 {
                    t!("Enlace copiado").to_owned()
                } else {
                    tf!("{n} enlaces copiados")
                },
            );
        }
    }
}

/// Los suelta. Dice si había alguno.
pub fn soltar(s: &mut State) -> bool {
    s.marcados.ancla = None;
    !std::mem::take(&mut s.marcados.lineas).is_empty()
}

/// Se ha pulsado una fila con ⌘ o con ⇧, o su casilla.
pub fn tocar(s: &mut State, clave: &str, toque: Toque) {
    let renglones = renglones(s);
    let de = |clave: &str| renglones.iter().position(|(suya, _)| suya == clave);
    let Some(aqui) = de(clave) else { return };
    // Mientras se marca, lo que llega no mueve la lista.
    s.sujetar_lista();
    // La ficha abierta cuenta como el primero: es el que se estaba mirando.
    if !s.marcados.hay()
        && toque != Toque::Sola
        && let Some(abierta) = s.ficha().map(Resultado::clave)
        && let Some(i) = renglones
            .iter()
            .position(|(_, linea)| de_linea(s, *linea).iter().any(|r| r.clave() == abierta))
    {
        s.marcados.lineas.insert(renglones[i].0.clone());
        s.marcados
            .ancla
            .get_or_insert_with(|| renglones[i].0.clone());
        if i == aqui {
            return;
        }
    }
    match toque {
        Toque::Sola => {
            s.marcados.lineas = HashSet::from([clave.to_owned()]);
            s.marcados.ancla = Some(clave.to_owned());
        }
        Toque::Suma => {
            if !s.marcados.lineas.remove(clave) {
                s.marcados.lineas.insert(clave.to_owned());
            }
            s.marcados.ancla = Some(clave.to_owned());
        }
        Toque::Hasta => {
            let desde = s.marcados.ancla.as_deref().and_then(de).unwrap_or(aqui);
            s.marcados.ancla.get_or_insert_with(|| clave.to_owned());
            s.marcados.lineas =
                sin_sus_copias(&renglones[desde.min(aqui)..=desde.max(aqui)]).collect();
        }
    }
}

/// Lo mismo, sin perderlo de vista: la barra acorta la lista, y el que se acaba de marcar no se queda detrás.
pub fn tocar_a_la_vista(s: &mut State, clave: &str, toque: Toque, tx: &mut Tx) {
    tocar(s, clave, toque);
    if s.marcados.tiene(clave) {
        tx.scroll_into_view_in("resultados", clave.to_owned());
    }
}

/// Con una obra marcada, sus copias desplegadas no: sería descargar lo mismo varias veces.
fn sin_sus_copias(tramo: &[(String, Linea)]) -> impl Iterator<Item = String> + '_ {
    let obras: HashSet<usize> = tramo
        .iter()
        .filter_map(|(_, linea)| match linea {
            Linea::Obra(g) => Some(*g),
            _ => None,
        })
        .collect();
    tramo
        .iter()
        .filter(move |(_, linea)| !matches!(linea, Linea::Copia(g, _) if obras.contains(g)))
        .map(|(clave, _)| clave.clone())
}

/// Al pulsar una fila: con ⌘ la marca y con ⇧ marca hasta ella. Dice si era para eso; si no, los suelta.
pub fn al_pulsar(s: &mut State, clave: &str, tx: &mut Tx) -> bool {
    let mods = tx.mods();
    let toque = if mods.shift {
        Toque::Hasta
    } else if mods.cmd {
        Toque::Suma
    } else {
        soltar(s);
        return false;
    };
    tocar_a_la_vista(s, clave, toque, tx);
    true
}

/// «3 marcados».
pub fn cuenta(n: usize) -> String {
    match n {
        1 => t!("1 marcado").to_owned(),
        n => tf!("{} marcados", formato::cantidad(n as u64)),
    }
}

fn decirlo(s: &State, tx: &mut Tx) {
    tx.announce(cuenta(s.marcados.cuantos()), LiveRegion::Polite);
}

/// Las teclas con una fila delante: ⇧ con las flechas y ⌘Espacio, como en Descargas.
pub fn tecla(s: &mut State, clave: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(&ev.key, Key::Text(t) if t.as_str() == " ") && ev.mods.cmd {
        tocar(s, clave, Toque::Suma);
        decirlo(s, tx);
        return true;
    }
    let solo_mayusculas = ev.mods.shift && !ev.mods.cmd && !ev.mods.ctrl && !ev.mods.alt;
    if !solo_mayusculas || !matches!(ev.key, Key::Up | Key::Down) {
        return false;
    }
    let renglones = renglones(s);
    let Some(aqui) = renglones.iter().position(|(suya, _)| suya == clave) else {
        return false;
    };
    let otra = if matches!(ev.key, Key::Down) {
        renglones.get(aqui + 1)
    } else {
        aqui.checked_sub(1).and_then(|i| renglones.get(i))
    };
    let Some((otra, _)) = otra else { return true };
    if !s.marcados.hay() {
        tocar(s, clave, Toque::Sola);
    }
    tocar(s, otra, Toque::Hasta);
    decirlo(s, tx);
    s.fila_activa = Some(otra.clone());
    tx.scroll_into_view(otra.clone());
    tx.focus_when_shown_in(otra.clone(), "abrir-ficha", true);
    true
}

/// ⌘A y Escape, esté donde esté el teclado mientras no se escriba.
pub fn atajos(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let en_lista = s.pantalla == Pantalla::Buscar
        && s.dialogo.is_none()
        && !crate::vista::se_ve_por_obra(s)
        && !s.lineas.is_empty();
    if !en_lista {
        return false;
    }
    if matches!(ev.key, Key::Escape) {
        return soltar(s);
    }
    if !ev.is_command('a') || tx.text_focused() {
        return false;
    }
    s.marcados.lineas = sin_sus_copias(&renglones(s)).collect();
    decirlo(s, tx);
    true
}

#[cfg(test)]
mod tests;
