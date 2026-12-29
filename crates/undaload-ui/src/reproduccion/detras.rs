//! Lo que viene después de lo que se ve: el episodio siguiente o lo que la persona haya puesto a continuación,
//! cuándo se pasa solo y cuándo se para.
//!
//! Al acabar, el siguiente empieza solo a los pocos segundos, y se puede decir que no. Tras unos cuantos
//! seguidos sin que nadie toque nada, se pregunta si hay alguien.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::Fase;
use super::elegir::{PorAbrir, SUYO};
use super::seguir::{Siguiente, siguiente_de, siguiente_en_la_serie};
use crate::errores::Sujeto;
use crate::formato;
use crate::musica::Dormir;
use crate::runtime::Evento;
use crate::state::{State, Tono};
use serde::{Deserialize, Serialize};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::store::ruta_movida;

/// Lo que se espera antes de pasar solo al siguiente.
pub const ESPERA: Duration = Duration::from_secs(8);
/// Episodios seguidos sin tocar nada hasta que se pregunta.
const SEGUIDOS: u8 = 3;
/// Más no es una lista: es la Biblioteca.
const TOPE: usize = 500;
/// Los minutos que se ofrecen para parar solo.
pub const MINUTOS: [u64; 6] = [15, 30, 45, 60, 90, 120];
/// Con qué clave se guarda en la base.
const CLAVE: &str = "cola-de-video";
/// A partir de qué hora es de noche, y hasta cuándo.
const NOCHE: (u32, u32) = (22, 6);

/// Algo que se ha puesto a continuación.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PorVer {
    /// Para moverlo y quitarlo. Se pone al añadirlo.
    #[serde(default)]
    pub n: u64,
    /// La descarga de la que es, si lo es.
    pub descarga: Option<String>,
    /// Dónde está. De una descarga entera no se sabe: se abre lo que toque.
    pub ruta: Option<PathBuf>,
    /// Título visible.
    pub titulo: String,
    /// Para adultos: con el candado echado no se lee cómo se llama.
    #[serde(default)]
    pub adulta: bool,
    /// Se puso con la búsqueda privada: está mientras la app siga abierta, y no se guarda ni al apagarla.
    #[serde(skip)]
    pub privado: bool,
}

/// En qué punto está el paso al siguiente.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Paso {
    /// Nada: se está viendo, o no se pasa solo.
    #[default]
    Quieto,
    /// Pasará a esa hora.
    A(Instant),
    /// Lleva muchos seguidos: se pregunta.
    Preguntando,
}

/// Lo que viene después.
#[derive(Debug, Default)]
pub struct Detras {
    cola: Vec<PorVer>,
    numero: u64,
    paso: Paso,
    turno: u64,
    seguidos: u8,
}

/// Lo de ver que llega desde fuera del hilo de la interfaz.
#[derive(Debug)]
pub enum Noticia {
    /// Ha pasado la espera.
    Pasar(u64),
    /// Lo que se guardó la última vez.
    Guardada(Vec<PorVer>),
    /// Una imagen o un texto que se pidió copiar.
    Copiado(super::captura::Hecho),
    /// Algo de la búsqueda de subtítulos con ese número.
    Traer(u64, super::traer::Llega),
    /// Dónde están las cabeceras de unos episodios, y por cuál se preguntó.
    Cabeceras(String, super::tramos::Sabidos),
    /// Con qué está hecho un archivo.
    Tecnica(PathBuf, Box<undaload_engines::tecnica::Tecnica>),
    /// El sonido de otro archivo, para el vídeo de ese número.
    Sonido(u64, Box<super::ajenos::Llega>),
    /// Unos subtítulos que se habían elegido no se pueden poner, y por qué.
    NoSePone(u64, String),
    /// Algo de los subtítulos que se sacan del sonido del vídeo de ese número.
    Oido(u64, super::oido::Llega),
    /// Algo de la copia arreglada del vídeo de ese número.
    Arreglo(u64, super::arreglar::Llega),
    /// Las frases que hay alrededor de un segundo de lo que se oye. Sin nada, no se ha podido escuchar.
    Frases {
        pide: u64,
        segundo: f64,
        adelante: bool,
        oido: Option<undaload_engines::frases::Frases>,
    },
}

impl Detras {
    /// Lo que se ha puesto a continuación.
    pub fn cola(&self) -> &[PorVer] {
        &self.cola
    }

    /// En qué punto está el paso.
    pub fn paso(&self) -> Paso {
        self.paso
    }

    pub(super) fn tocado(&mut self) {
        self.seguidos = 0;
    }

    fn quieto(&mut self) {
        self.paso = Paso::Quieto;
        self.turno += 1;
    }

    /// Lo que pone ahora la persona.
    fn anadir(&mut self, mut nuevos: Vec<PorVer>, privado: bool) {
        for p in &mut nuevos {
            p.privado = privado;
        }
        self.poner(nuevos, true);
    }

    fn poner(&mut self, mut nuevos: Vec<PorVer>, delante: bool) {
        for p in &mut nuevos {
            self.numero += 1;
            p.n = self.numero;
        }
        // Volver a ponerlo es querer que cambie de sitio.
        let mismo = |a: &PorVer, b: &PorVer| (&a.descarga, &a.ruta) == (&b.descarga, &b.ruta);
        self.cola.retain(|p| !nuevos.iter().any(|x| mismo(x, p)));
        if delante {
            nuevos.append(&mut self.cola);
            self.cola = nuevos;
        } else {
            self.cola.append(&mut nuevos);
        }
        self.cola.truncate(TOPE);
    }
}

/// Lee lo que quedó por ver la última vez.
pub(crate) fn empezar(s: &mut State) {
    super::tramos::empezar(s);
    let (motores, buzon) = (s.entorno.motores(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let leida = tokio::task::spawn_blocking(move || {
            let texto = motores.store().estado_de_musica(CLAVE).ok().flatten()?;
            serde_json::from_str::<Vec<PorVer>>(&texto).ok()
        })
        .await
        .ok()
        .flatten();
        if let Some(cola) = leida.filter(|c| !c.is_empty()) {
            buzon.enviar(Evento::Cine(Noticia::Guardada(cola)));
        }
    });
}

/// Lo de `de` está ahora en `a`: lo que se iba a ver de ahí, también.
pub(crate) fn se_mueve(s: &mut State, de: &Path, a: &Path) {
    let mut alguno = false;
    for p in &mut s.cine.detras.cola {
        if let Some(ahora) = p.ruta.as_deref().and_then(|r| ruta_movida(r, de, a)) {
            p.ruta = Some(ahora);
            alguno = true;
        }
    }
    if alguno {
        guardar(s);
    }
}

fn guardar(s: &State) {
    // En privado no queda lo que se va a ver.
    if s.preferencias.privada {
        return;
    }
    let suyas = s.cine.detras.cola.iter().filter(|p| !p.privado);
    let Ok(texto) = serde_json::to_string(&suyas.collect::<Vec<_>>()) else {
        return;
    };
    let almacen = s.entorno.motores().store().clone();
    s.entorno.en_fila(move || {
        let _ = almacen
            .guardar_estado_de_musica(CLAVE, &texto)
            .ha_fallado("reproductor");
    });
}

/// Atiende lo que ha acabado.
pub(crate) fn recibir(s: &mut State, noticia: Noticia) {
    match noticia {
        Noticia::Pasar(turno) => {
            if turno == s.cine.detras.turno && matches!(s.cine.detras.paso, Paso::A(_)) {
                pasar(s);
            }
        }
        Noticia::Copiado(hecho) => s.cine.copiado = Some(hecho),
        Noticia::Traer(pide, llega) => super::traer::recibir(s, pide, llega),
        Noticia::Cabeceras(suya, nuevas) => super::tramos::recibir(s, &suya, nuevas),
        Noticia::Sonido(numero, llega) => super::ajenos::recibir_sonido(s, numero, *llega),
        Noticia::NoSePone(numero, motivo) => super::ajenos::no_se_pone(s, numero, motivo),
        Noticia::Oido(numero, llega) => super::oido::recibir(s, numero, llega),
        Noticia::Arreglo(numero, llega) => super::arreglar::recibir(s, numero, llega),
        Noticia::Frases {
            pide,
            segundo,
            adelante,
            oido,
        } => super::saltos::recibir(s, pide, (segundo, adelante), oido),
        Noticia::Tecnica(ruta, t) => s.cine.tecnicas.poner(ruta, Some(*t)),
        Noticia::Guardada(cola) => {
            // Lo que se haya puesto mientras se leía va delante.
            let nuevas = std::mem::take(&mut s.cine.detras.cola);
            s.cine.detras.poner(cola, false);
            s.cine.detras.poner(nuevas, true);
            repensar(s);
        }
    }
}

/// Lo que va detrás de un archivo: lo que haya puesto la persona o, si no, el episodio siguiente.
pub(super) fn toca(
    s: &State,
    id: &str,
    indice: usize,
    ruta: &Path,
    archivos: &[undaload_engines::detalle::Archivo],
) -> Option<Siguiente> {
    let suya = s.cine.detras.cola.first().map(|p| Siguiente {
        indice: 0,
        titulo: p.titulo.clone(),
        en_otra: None,
        de_la_cola: Some(p.n),
    });
    let en_la_misma = || {
        let que = siguiente_de(indice, archivos)?;
        let suyo = archivos.iter().find(|a| a.indice == que.indice)?;
        Some(Siguiente {
            titulo: s.titulo_de_archivo(id, &suyo.ruta, archivos),
            ..que
        })
    };
    suya.or_else(en_la_misma)
        .or_else(|| siguiente_en_la_serie(s, id, ruta))
}

/// La lista ha cambiado: lo que va detrás de lo que se ve puede ser otro.
fn repensar(s: &mut State) {
    let Some(v) = s
        .viendo
        .as_ref()
        .filter(|v| !v.de_audio && v.en_linea.is_none())
    else {
        return;
    };
    let siguiente = toca(s, &v.id, v.indice, &v.ruta, &v.archivos);
    if let Some(v) = &mut s.viendo {
        v.siguiente = siguiente;
    }
    if s.viendo.as_ref().is_some_and(|v| v.siguiente.is_none()) {
        s.cine.detras.quieto();
    }
}

/// Pone algo detrás de lo que se está viendo, delante de lo demás. Si no se ve nada, se abre ya lo primero.
pub fn a_continuacion(s: &mut State, nuevos: Vec<PorVer>) {
    if nuevos.is_empty() {
        return;
    }
    let dicho = match &nuevos[..] {
        [uno] if uno.adulta => t!("Puesto a continuación").to_owned(),
        [uno] => tf!("A continuación: «{}»", uno.titulo),
        varios => tf!("{} vídeos puestos a continuación", varios.len()),
    };
    let privado = s.preferencias.privada;
    s.cine.detras.anadir(nuevos, privado);
    guardar(s);
    let viendose = s
        .viendo
        .as_ref()
        .is_some_and(|v| !v.de_audio && !matches!(v.fase, Fase::Fallo(_)));
    if viendose {
        repensar(s);
        if let Some(v) = &mut s.viendo {
            v.decir(dicho.clone());
        }
        s.avisar(Tono::Bien, dicho);
    } else {
        abrir_el_primero(s, false);
    }
}

/// Lo mueve a otro puesto de la lista.
pub fn mover(s: &mut State, n: u64, a: usize) {
    let cola = &mut s.cine.detras.cola;
    let Some(de) = cola.iter().position(|p| p.n == n) else {
        return;
    };
    let suyo = cola.remove(de);
    let a = a.min(cola.len());
    cola.insert(a, suyo);
    guardar(s);
    repensar(s);
}

/// Lo sube o lo baja un puesto.
pub fn empujar(s: &mut State, n: u64, pasos: isize) {
    let puesto = s.cine.detras.cola.iter().position(|p| p.n == n);
    if let Some(de) = puesto {
        mover(s, n, de.saturating_add_signed(pasos));
    }
}

/// Lo quita de la lista.
pub fn quitar(s: &mut State, n: u64) {
    s.cine.detras.cola.retain(|p| p.n != n);
    guardar(s);
    repensar(s);
}

/// La deja vacía.
pub fn vaciar(s: &mut State) {
    s.cine.detras.cola.clear();
    guardar(s);
    repensar(s);
}

/// Una descarga ya no está: lo suyo sale de la lista.
pub(super) fn purgar(s: &mut State, id: &str) {
    let antes = s.cine.detras.cola.len();
    s.cine
        .detras
        .cola
        .retain(|p| p.descarga.as_deref() != Some(id));
    if s.cine.detras.cola.len() != antes {
        guardar(s);
        repensar(s);
    }
}

/// Enseña la lista o la quita.
pub fn alternar_lista(s: &mut State) {
    s.cine.lista = !s.cine.lista;
}

/// Lo abre y lo saca de la lista.
pub fn abrir_este(s: &mut State, n: u64) {
    let cola = &mut s.cine.detras.cola;
    let Some(de) = cola.iter().position(|p| p.n == n) else {
        return;
    };
    let suyo = cola.remove(de);
    s.cine.detras.quieto();
    guardar(s);
    abrir(s, suyo, false);
}

/// Abre lo primero de la lista. Si `solo`, nadie lo ha pedido ahora: sigue por donde iba sin preguntar.
pub(super) fn abrir_el_primero(s: &mut State, solo: bool) {
    if s.cine.detras.cola.is_empty() {
        return;
    }
    let suyo = s.cine.detras.cola.remove(0);
    guardar(s);
    abrir(s, suyo, solo);
}

fn abrir(s: &mut State, suyo: PorVer, solo: bool) {
    s.cine.lista = false;
    let en_privado = solo && (suyo.privado || s.viendo.as_ref().is_some_and(|v| v.en_privado));
    let id = match (&suyo.descarga, &suyo.ruta) {
        (Some(id), _) => id.clone(),
        (None, Some(ruta)) => super::elegir::de_suyo(ruta),
        (None, None) => return,
    };
    let que = PorAbrir {
        ruta: suyo.ruta,
        en_su_sitio: true,
        de_corrido: solo,
        en_privado,
        ..PorAbrir::de(&id, false)
    };
    if !super::elegir::pedir(s, que) {
        // La descarga ya no está: se dice, y lo que iba detrás de ella pasa a ser lo siguiente.
        s.avisar(
            Tono::Mal(Sujeto::llamado(&suyo.titulo)),
            t!("Ya no está en tus descargas"),
        );
        repensar(s);
    }
}

/// Ha llegado al final, o ha salido de él.
pub(super) fn al_acabar(s: &mut State, acabado: bool) {
    s.cine.detras.quieto();
    let Some(v) = s.viendo.as_mut().filter(|v| !v.de_audio) else {
        return;
    };
    if !acabado {
        return;
    }
    if s.musica.dormir == Some(Dormir::AlAcabar) {
        s.musica.dormir = None;
        s.cine.detras.tocado();
        v.decir(t!("Hasta aquí, como pediste"));
        return;
    }
    if v.siguiente.is_none() || !s.preferencias.cine.seguido {
        return;
    }
    if s.cine.detras.seguidos >= SEGUIDOS {
        s.cine.detras.paso = Paso::Preguntando;
        return;
    }
    let turno = s.cine.detras.turno;
    s.cine.detras.paso = Paso::A(Instant::now() + ESPERA);
    let buzon = s.entorno.buzon();
    // El reloj de verdad, no los fotogramas: con la ventana tapada también pasa.
    s.entorno.lanzar(async move {
        tokio::time::sleep(ESPERA).await;
        buzon.enviar(Evento::Cine(Noticia::Pasar(turno)));
    });
}

/// Pasa solo al siguiente.
fn pasar(s: &mut State) {
    s.cine.detras.quieto();
    s.cine.detras.seguidos += 1;
    super::seguir::pasar_al_siguiente(s, true);
}

/// Con la cuenta en marcha hasta esa hora o, sin ella, preguntando si hay alguien. Para las escenas.
pub(crate) fn contar_de_muestra(s: &mut State, hasta: Option<Instant>) {
    s.cine.detras.paso = hasta.map_or(Paso::Preguntando, Paso::A);
}

/// No pasa: se queda donde está.
pub fn quedarse(s: &mut State) {
    s.cine.tocado();
    s.cine.detras.quieto();
}

/// «Sí, sigo aquí».
pub fn sigo_aqui(s: &mut State) {
    s.cine.tocado();
    s.cine.detras.quieto();
    super::seguir::pasar_al_siguiente(s, true);
}

/// Segundos que faltan para que pase solo.
pub fn faltan(s: &State) -> Option<u64> {
    match s.cine.detras.paso {
        Paso::A(hora) => {
            let falta = hora.saturating_duration_since(Instant::now());
            Some((falta.as_secs_f64().ceil() as u64).max(1))
        }
        _ => None,
    }
}

/// Late con la app: la cuenta atrás se escribe cada segundo.
pub(super) fn latir(s: &State, tx: &mut rune::Tx) -> bool {
    let contando = matches!(s.cine.detras.paso, Paso::A(_));
    if contando {
        crate::reloj::Reloj::CuentaAtras.en(tx, Duration::from_millis(250));
    }
    contando
}

/// Avanza lo que se ve: puede tocar parar al acabar el capítulo.
pub(super) fn al_tiempo(s: &mut State) {
    let Some(v) = s.viendo.as_ref().filter(|v| !v.de_audio && !v.pausa) else {
        return;
    };
    if let Some(Dormir::AlCapitulo(fin)) = s.musica.dormir
        && v.tiempo >= fin - 0.2
    {
        s.musica.dormir = None;
        super::alternar_pausa(s);
    }
}

/// Se ha abierto algo de noche y la persona quiere que se pare solo: se pone.
pub(crate) fn al_abrir(s: &mut State) {
    let noche = &s.preferencias.cine.noche;
    if !noche.siempre || s.musica.dormir.is_some() || !es_de_noche(formato::hora_del_dia()) {
        return;
    }
    let minutos = noche.minutos;
    crate::musica::dormir_en(s, minutos);
}

fn es_de_noche(hora: u32) -> bool {
    hora >= NOCHE.0 || hora < NOCHE.1
}

/// Lo que se elige en el menú para que se pare solo.
pub(super) fn parar(s: &mut State, cuando: &str) {
    match cuando {
        "" => crate::musica::dormir(s, None),
        "este" => crate::musica::dormir(s, Some(Dormir::AlAcabar)),
        "capitulo" => {
            let fin = s.viendo.as_ref().and_then(super::capitulos::acaba);
            crate::musica::dormir(s, fin.map(Dormir::AlCapitulo));
        }
        "noche" => alternar_noche(s),
        minutos => {
            if let Ok(minutos) = minutos.parse() {
                crate::musica::dormir_en(s, minutos);
            }
        }
    }
}

/// Que se ponga solo cada noche, o que deje de hacerlo.
pub fn alternar_noche(s: &mut State) {
    let siempre = !s.preferencias.cine.noche.siempre;
    crate::runtime::preferir(s, |p| p.cine.noche.siempre = siempre);
    if siempre {
        al_abrir(s);
    }
    let minutos = s.preferencias.cine.noche.minutos;
    if let Some(v) = &mut s.viendo {
        v.decir(if siempre {
            tf!(
                "Cada noche, desde las {}, se apagará a los {minutos} min",
                NOCHE.0
            )
        } else {
            t!("Ya no se apagará solo cada noche").to_owned()
        });
    }
}

/// Cuándo se para, para decirlo.
pub fn cuando_para(s: &State) -> Option<String> {
    Some(match s.musica.dormir? {
        Dormir::A(hora, _) => {
            let falta = hora.saturating_duration_since(Instant::now());
            tf!(
                "Se para en {} min",
                (falta.as_secs_f64() / 60.0).ceil().max(1.0)
            )
        }
        Dormir::AlAcabar => t!("Se para al acabar este").to_owned(),
        Dormir::AlCapitulo(_) => t!("Se para al acabar el capítulo").to_owned(),
    })
}

/// Lo que se pone a continuación de una descarga: sus vídeos en orden, si se conocen, o ella entera.
pub fn de_descarga(s: &State, id: &str) -> Vec<PorVer> {
    let mut suyos: Vec<_> = s
        .biblioteca
        .de_la_descarga(id)
        .into_iter()
        .filter(|e| super::Clase::de(&e.ruta) == Some(super::Clase::Video) && !e.falta)
        .filter(|e| !super::es_muestra(&e.ruta))
        .collect();
    suyos.sort_by_key(|e| super::natural(&formato::llano(&e.ruta.to_string_lossy())));
    if !suyos.is_empty() {
        return suyos
            .into_iter()
            .map(|e| de_archivo(s, Some(id), &e.ruta))
            .collect();
    }
    s.fila_por_id(id)
        .map(|f| PorVer {
            n: 0,
            descarga: Some(f.id.clone()),
            ruta: None,
            titulo: f.titulo(),
            adulta: crate::continuar::es_adulta(s, &f.id, Path::new(&f.nombre)),
            privado: false,
        })
        .into_iter()
        .collect()
}

/// Lo que se ha abierto junto con lo que ya se está abriendo: va detrás, sin decirlo.
pub(crate) fn poner_detras(s: &mut State, nuevos: Vec<PorVer>) {
    let privado = s.preferencias.privada;
    s.cine.detras.anadir(nuevos, privado);
    guardar(s);
}

/// Lo que se pone a continuación de un archivo.
pub fn de_archivo(s: &State, descarga: Option<&str>, ruta: &Path) -> PorVer {
    let id = descarga.map_or_else(|| format!("{SUYO}{}", ruta.display()), str::to_owned);
    PorVer {
        n: 0,
        descarga: descarga.map(str::to_owned),
        ruta: Some(ruta.to_owned()),
        titulo: s.titulo_de_archivo(&id, ruta, &[]),
        adulta: crate::continuar::es_adulta(s, &id, ruta),
        privado: false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::Viendo;
    use super::*;

    fn por_ver(titulo: &str) -> PorVer {
        PorVer {
            n: 0,
            descarga: None,
            ruta: Some(format!("/v/{titulo}.mkv").into()),
            titulo: titulo.into(),
            adulta: false,
            privado: false,
        }
    }

    fn viendo(siguiente: bool) -> State {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "suyo:/v/Uno.mkv", 0, Path::new("/v/Uno.mkv"));
        v.mostrar(90.0, 90.0, 1.0);
        v.siguiente = siguiente.then(|| Siguiente {
            indice: 1,
            titulo: "Dos".into(),
            en_otra: None,
            de_la_cola: None,
        });
        v.de_prueba();
        s.viendo = Some(v);
        s
    }

    fn titulos(s: &State) -> Vec<&str> {
        s.cine.detras.cola.iter().map(|p| &*p.titulo).collect()
    }

    #[test]
    fn lo_puesto_va_delante_del_episodio_y_se_ordena() {
        let mut s = viendo(true);
        a_continuacion(&mut s, vec![por_ver("B"), por_ver("C")]);
        a_continuacion(&mut s, vec![por_ver("A")]);
        assert_eq!(titulos(&s), ["A", "B", "C"]);
        let sigue = |s: &State| {
            let v = s.viendo.as_ref().expect("abierto");
            v.siguiente.as_ref().map(|x| x.titulo.clone())
        };
        assert_eq!(sigue(&s).as_deref(), Some("A"));
        let n = s.cine.detras.cola[2].n;
        empujar(&mut s, n, -1);
        assert_eq!(titulos(&s), ["A", "C", "B"]);
        mover(&mut s, n, 0);
        assert_eq!(
            (titulos(&s), sigue(&s)),
            (vec!["C", "A", "B"], Some("C".into()))
        );
        // Volver a ponerlo no lo repite.
        a_continuacion(&mut s, vec![por_ver("B")]);
        assert_eq!(titulos(&s), ["B", "C", "A"]);
        quitar(&mut s, n);
        assert_eq!(titulos(&s), ["B", "A"]);
        vaciar(&mut s);
        assert_eq!(sigue(&s), None, "este no tiene otro detrás");
    }

    /// Lo puesto en privado se guardaba al tocar la lista después de salir.
    #[test]
    fn lo_puesto_en_privado_no_se_guarda_ni_al_salir() {
        let mut s = viendo(true);
        let guardada = |s: &State| {
            let _ = s.entorno.fin_de_la_fila().recv();
            let texto = s.entorno.motores().store().estado_de_musica(CLAVE);
            let texto = texto.ok().flatten().unwrap_or_default();
            let cola: Vec<PorVer> = serde_json::from_str(&texto).unwrap_or_default();
            cola.into_iter().map(|p| p.titulo).collect::<Vec<_>>()
        };
        s.preferencias.privada = true;
        a_continuacion(&mut s, vec![por_ver("Privado")]);
        s.preferencias.privada = false;
        a_continuacion(&mut s, vec![por_ver("Normal")]);
        assert_eq!(titulos(&s), ["Normal", "Privado"], "aquí siguen los dos");
        assert_eq!(guardada(&s), ["Normal"]);
        // Ponerlo otra vez, ya fuera, es querer que se quede.
        a_continuacion(&mut s, vec![por_ver("Privado")]);
        assert_eq!(guardada(&s), ["Privado", "Normal"]);
    }

    #[test]
    fn al_acabar_se_cuenta_y_se_puede_decir_que_no() {
        let mut s = viendo(true);
        al_acabar(&mut s, true);
        assert_eq!(faltan(&s), Some(ESPERA.as_secs()));
        quedarse(&mut s);
        assert_eq!(s.cine.detras.paso(), Paso::Quieto);
        // El aviso de la cuenta anterior ya no vale.
        let turno = s.cine.detras.turno - 1;
        recibir(&mut s, Noticia::Pasar(turno));
        assert_eq!(s.cine.detras.seguidos, 0);
        // Sin nada detrás, o sin querer que pase solo, no se cuenta.
        s.preferencias.cine.seguido = false;
        al_acabar(&mut s, true);
        assert_eq!(faltan(&s), None);
        let mut s = viendo(false);
        al_acabar(&mut s, true);
        assert_eq!(faltan(&s), None);
    }

    #[test]
    fn tras_tres_sin_tocar_nada_se_pregunta() {
        let mut s = viendo(true);
        s.cine.detras.seguidos = SEGUIDOS;
        al_acabar(&mut s, true);
        assert_eq!(s.cine.detras.paso(), Paso::Preguntando);
        // Tocar cualquier cosa es seguir ahí.
        s.cine.tocado();
        al_acabar(&mut s, true);
        assert!(faltan(&s).is_some());
    }

    #[test]
    fn si_se_pidio_parar_al_acabar_no_pasa_al_siguiente() {
        let mut s = viendo(true);
        parar(&mut s, "este");
        al_acabar(&mut s, true);
        assert_eq!((faltan(&s), s.musica.dormir), (None, None));
    }

    #[test]
    fn la_noche_empieza_a_las_diez_y_acaba_a_las_seis() {
        let de_noche: Vec<u32> = (0..24).filter(|h| es_de_noche(*h)).collect();
        assert_eq!(de_noche, [0, 1, 2, 3, 4, 5, 22, 23]);
    }
}
