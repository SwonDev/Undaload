//! Cambiar lo que dicen las canciones: se ve cómo queda antes de hacerlo, y se puede deshacer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use undaload_engines::fallos::HaFallado as _;
use undaload_engines::musica::{Cambios, Etiquetado, Etiquetas, Vuelta};

use super::{Noticia, mirar_otra_vez, poner_propio, reagrupar, taller};
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{State, Tono};

/// Cambios que se pueden deshacer, por tandas.
const MAX_VUELTAS: usize = 20;

/// Un campo de la edición.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Campo {
    Titulo,
    Artista,
    Album,
    ArtistaAlbum,
    Genero,
    Ano,
    Pista,
    Disco,
    Letra,
}

impl Campo {
    /// Los que se cambian de una canción, en el orden en que se ven.
    pub const DE_UNA: [Self; 9] = [
        Self::Titulo,
        Self::Artista,
        Self::Album,
        Self::ArtistaAlbum,
        Self::Genero,
        Self::Ano,
        Self::Disco,
        Self::Pista,
        Self::Letra,
    ];
    /// Los que tiene sentido cambiar en varias a la vez.
    pub const DE_VARIAS: [Self; 6] = [
        Self::Artista,
        Self::Album,
        Self::ArtistaAlbum,
        Self::Genero,
        Self::Ano,
        Self::Disco,
    ];

    /// Su nombre.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Titulo => t!("Título"),
            Self::Artista => t!("Artista"),
            Self::Album => t!("Disco"),
            Self::ArtistaAlbum => t!("Artista del disco"),
            Self::Genero => t!("Género"),
            Self::Ano => t!("Año"),
            Self::Pista => t!("Número"),
            Self::Disco => t!("Número de disco"),
            Self::Letra => t!("Letra"; "de una canción"),
        }
    }

    /// Con qué se reconoce su campo.
    pub fn clave(self) -> &'static str {
        match self {
            Self::Titulo => "etiqueta-titulo",
            Self::Artista => "etiqueta-artista",
            Self::Album => "etiqueta-disco",
            Self::ArtistaAlbum => "etiqueta-artista-disco",
            Self::Genero => "etiqueta-genero",
            Self::Ano => "etiqueta-ano",
            Self::Pista => "etiqueta-numero",
            Self::Disco => "etiqueta-numero-disco",
            Self::Letra => "etiqueta-letra",
        }
    }

    /// Lo que dice una canción en ese campo.
    pub fn de(self, e: &Etiquetas) -> String {
        let texto = |t: &Option<String>| t.clone().unwrap_or_default();
        let numero = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        match self {
            Self::Titulo => texto(&e.titulo),
            Self::Artista => e.quien().unwrap_or_default(),
            Self::Album => texto(&e.album),
            Self::ArtistaAlbum => texto(&e.artista_album),
            Self::Genero => texto(&e.genero),
            Self::Ano => numero(e.ano.map(u32::from)),
            Self::Pista => numero(e.pista),
            Self::Disco => numero(e.disco),
            Self::Letra => texto(&e.letra),
        }
    }

    fn en(self, c: &mut Cambios) -> &mut Option<String> {
        match self {
            Self::Titulo => &mut c.titulo,
            Self::Artista => &mut c.artista,
            Self::Album => &mut c.album,
            Self::ArtistaAlbum => &mut c.artista_album,
            Self::Genero => &mut c.genero,
            Self::Ano => &mut c.ano,
            Self::Pista => &mut c.pista,
            Self::Disco => &mut c.disco,
            Self::Letra => &mut c.letra,
        }
    }
}

/// Un campo a medio cambiar.
#[derive(Clone, Debug)]
pub struct Fila {
    /// Cuál.
    pub campo: Campo,
    /// Lo escrito.
    pub texto: TextEdit,
    /// Lo que decían: nada si unas dicen una cosa y otras otra.
    pub decia: Option<String>,
}

/// Unas etiquetas que se están cambiando.
#[derive(Clone, Debug)]
pub struct Edicion {
    /// Las canciones, con lo que dicen.
    pub canciones: Vec<(PathBuf, Etiquetas)>,
    /// Los campos.
    pub filas: Vec<Fila>,
    /// Alguna se comparte: en esa el cambio solo se verá aquí.
    pub compartidas: usize,
    /// Se están escribiendo.
    pub escribiendo: bool,
}

impl Edicion {
    fn nueva(canciones: Vec<(PathBuf, Etiquetas)>) -> Self {
        let campos: &[Campo] = if canciones.len() == 1 {
            &Campo::DE_UNA
        } else {
            &Campo::DE_VARIAS
        };
        let filas = campos
            .iter()
            .map(|campo| {
                let mut dichos = canciones.iter().map(|(_, e)| campo.de(e));
                let primero = dichos.next().unwrap_or_default();
                let decia = dichos.all(|d| d == primero).then_some(primero);
                Fila {
                    campo: *campo,
                    texto: TextEdit::new(decia.as_deref().unwrap_or_default()),
                    decia,
                }
            })
            .collect();
        Self {
            canciones,
            filas,
            compartidas: 0,
            escribiendo: false,
        }
    }

    /// Lo que se cambia: solo lo que se ha tocado.
    pub fn cambios(&self) -> Cambios {
        let mut c = Cambios::default();
        for f in &self.filas {
            let escrito = f.texto.text.trim();
            let cambia = match &f.decia {
                Some(decia) => decia.trim() != escrito,
                // Las que dicen cosas distintas se quedan así si no se escribe nada.
                None => !escrito.is_empty(),
            };
            if cambia {
                *f.campo.en(&mut c) = Some(escrito.to_owned());
            }
        }
        c
    }

    /// Antes y después de cada campo que cambia, para enseñarlo. De varias canciones, cuántas cambian.
    pub fn vista_previa(&self) -> Vec<(Campo, String, String, usize)> {
        let c = self.cambios();
        self.filas
            .iter()
            .filter_map(|f| {
                let mut distintas = self.canciones.iter().filter_map(|(_, e)| {
                    let (antes, despues) = (f.campo.de(e), f.campo.de(&c.sobre(e)));
                    (antes != despues).then_some((antes, despues))
                });
                let (antes, despues) = distintas.next()?;
                let antes = f
                    .decia
                    .clone()
                    .map_or_else(|| t!("Varios").to_owned(), |_| antes);
                Some((f.campo, antes, despues, 1 + distintas.count()))
            })
            .collect()
    }
}

/// Una tanda de cambios hecha.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hecho {
    /// Cómo se dice.
    pub que: String,
    vueltas: Vec<Vuelta>,
    /// Lo que decía la persona de las que se comparten.
    propias: BTreeMap<PathBuf, Cambios>,
}

/// Cómo ha ido.
#[derive(Debug, Default)]
pub struct Resultado {
    escritas: Vec<Vuelta>,
    solo_aqui: Vec<PathBuf>,
    cambios: Cambios,
    fallo: Option<String>,
    cuantas_fallan: usize,
    /// Era para deshacer: lo que dicen ahora.
    devueltas: Option<Vec<(PathBuf, Etiquetas)>>,
    /// Las que no se han podido deshacer y siguen ahí.
    sin_volver: Vec<PathBuf>,
    que: String,
}

/// Dónde se guardan los originales de lo que se cambia.
pub(super) fn carpeta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("musica-originales")
}

pub(super) fn limpiar(carpeta: &Path, hechos: &[Hecho]) {
    let vivos: Vec<Vuelta> = hechos.iter().flat_map(|h| h.vueltas.clone()).collect();
    undaload_engines::musica::limpiar_originales(carpeta, &vivos);
}

/// Abre la edición de unas canciones.
pub fn editar(s: &mut State, rutas: &[PathBuf]) {
    let canciones: Vec<(PathBuf, Etiquetas)> = rutas
        .iter()
        .filter_map(|r| {
            let c = s.musica.ficha(r)?;
            Some((r.clone(), c.propio.sobre(c.e.as_ref()?)))
        })
        .collect();
    if canciones.is_empty() {
        s.avisar(
            Tono::Mal(rutas.first().map_or(Sujeto::LaApp, Sujeto::archivo)),
            t!("Aún no se han leído sus etiquetas, o su formato no las tiene"),
        );
        return;
    }
    let una = (canciones.len() == 1).then(|| canciones[0].0.clone());
    s.musica.edicion = Some(Edicion::nueva(canciones));
    let Some(ruta) = una else {
        contar_compartidas(s);
        return;
    };
    contar_compartidas(s);
    // La letra no está en la biblioteca: se le pide al archivo.
    let Some(taller) = taller(s, false) else {
        return;
    };
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        let suya = ruta.clone();
        let e = tokio::task::spawn_blocking(move || {
            let doc = undaload_engines::taller::abrir(&taller, &suya).ok()?;
            let e = doc
                .cancion(undaload_engines::taller::Urgencia::Ya)
                .esperar();
            e.ok().map(Box::new)
        })
        .await
        .ok()
        .flatten();
        buzon.enviar(Evento::Musica(Noticia::ParaEditar(ruta, e)));
    });
}

/// La de la cola que suena.
pub fn de_lo_que_suena(s: &mut State) {
    let ruta = super::ficha_de_lo_que_suena(s).map(|c| c.pieza.ruta.clone());
    if let Some(ruta) = ruta {
        editar(s, &[ruta]);
    }
}

fn contar_compartidas(s: &mut State) {
    use undaload_engines::EngineKind::{Amule, Rqbit};
    let Some(e) = &s.musica.edicion else { return };
    let compartida = |r: &PathBuf| {
        s.registro.iter().any(|d| {
            matches!(d.motor, Rqbit | Amule)
                && d.ruta.as_ref().is_some_and(|suya| r.starts_with(suya))
        })
    };
    let cuantas = e.canciones.iter().filter(|(r, _)| compartida(r)).count();
    if let Some(e) = &mut s.musica.edicion {
        e.compartidas = cuantas;
    }
}

pub(super) fn recibir_lo_que_decia(s: &mut State, ruta: &Path, e: Option<Etiquetas>) {
    let propio = s.musica.ficha(ruta).map(|c| c.propio.clone());
    let (Some(edicion), Some(e)) = (&mut s.musica.edicion, e) else {
        return;
    };
    if edicion.canciones.len() != 1 || edicion.canciones[0].0 != ruta {
        return;
    }
    let e = propio.unwrap_or_default().sobre(&e);
    for f in &mut edicion.filas {
        // Lo que ya se haya tocado, se queda.
        let sin_tocar = f.decia.as_deref() == Some(f.texto.text.as_str());
        let dice = f.campo.de(&e);
        if sin_tocar {
            f.texto = TextEdit::new(&*dice);
        }
        f.decia = Some(dice);
    }
    edicion.canciones[0].1 = e;
}

/// Deja de editar sin cambiar nada.
pub fn cancelar(s: &mut State) {
    s.musica.edicion.take_if(|e| !e.escribiendo);
}

/// Escribe los cambios.
pub fn aplicar(s: &mut State) {
    let Some(e) = s.musica.edicion.as_mut().filter(|e| !e.escribiendo) else {
        return;
    };
    let cambios = e.cambios();
    if cambios.vacio() {
        s.musica.edicion = None;
        return;
    }
    e.escribiendo = true;
    let rutas: Vec<PathBuf> = e.canciones.iter().map(|(r, _)| r.clone()).collect();
    let que = if rutas.len() == 1 {
        let titulo = e.canciones[0].1.titulo.clone();
        titulo.unwrap_or_else(|| crate::obra::de_cancion(&rutas[0]))
    } else {
        tf!("{} canciones", formato::cantidad(rutas.len() as u64))
    };
    let (Some(taller), Some(originales)) = (taller(s, false), carpeta(s)) else {
        s.musica.edicion = None;
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no se pueden cambiar las etiquetas"),
        );
        return;
    };
    let gestor = s.entorno.componentes().cloned();
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        // Si está, comprueba que el sonido no cambia. No se instala solo para esto.
        let ffmpeg = gestor
            .as_ref()
            .and_then(|g| g.detectar(undaload_engines::componentes::Componente::Conversor))
            .map(|i| i.ruta);
        let mut r = Resultado {
            cambios: cambios.clone(),
            que,
            ..Resultado::default()
        };
        for ruta in rutas {
            let fin = undaload_engines::musica::etiquetar(
                &almacen,
                &taller,
                ffmpeg.as_deref(),
                &ruta,
                &cambios,
                &originales,
            )
            .await;
            match fin {
                Ok(Etiquetado::Escrito(vuelta)) => r.escritas.push(*vuelta),
                Ok(Etiquetado::SoloAqui) => r.solo_aqui.push(ruta),
                Err(e) => {
                    r.cuantas_fallan += 1;
                    r.fallo
                        .get_or_insert_with(|| undaload_engines::fallos::en_frase(e));
                }
            }
        }
        buzon.enviar(Evento::Musica(Noticia::Etiquetadas(Box::new(r))));
    });
}

/// Hay algo que deshacer, y qué.
pub fn se_puede_deshacer(s: &State) -> Option<&str> {
    s.musica.vueltas.last().map(|h| h.que.as_str())
}

/// Deja como estaban las últimas que se cambiaron.
pub fn deshacer(s: &mut State) {
    // De una en una: lo de antes cuenta con que lo de después ya se ha quitado.
    if s.musica.deshaciendo.is_some() || s.musica.vueltas.is_empty() {
        return;
    }
    let Some(taller) = taller(s, false) else {
        s.avisar(
            Tono::Mal(Sujeto::LaApp),
            t!("Ahora no se pueden cambiar las etiquetas"),
        );
        return;
    };
    let Some(hecho) = s.musica.vueltas.pop() else {
        return;
    };
    // En la base sigue apuntado, y sus originales no se tiran hasta haberlos devuelto.
    s.musica.deshaciendo = Some(hecho.clone());
    let propias: Vec<_> = hecho.propias.clone().into_iter().collect();
    if !propias.is_empty() {
        poner_propio(s, propias);
    }
    let (almacen, buzon) = (s.entorno.motores().store().clone(), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let mut r = Resultado {
            que: hecho.que,
            ..Resultado::default()
        };
        let mut devueltas = Vec::new();
        for v in hecho.vueltas {
            let ruta = v.ruta.clone();
            match undaload_engines::musica::devolver(&almacen, &taller, v).await {
                Ok(e) => devueltas.push((ruta, e)),
                Err(e) => {
                    if ruta.symlink_metadata().is_ok() {
                        r.sin_volver.push(ruta);
                    }
                    r.cuantas_fallan += 1;
                    r.fallo
                        .get_or_insert_with(|| undaload_engines::fallos::en_frase(e));
                }
            }
        }
        r.devueltas = Some(devueltas);
        buzon.enviar(Evento::Musica(Noticia::Etiquetadas(Box::new(r))));
    });
}

pub(super) fn recibir(s: &mut State, r: Resultado) {
    if let Some(devueltas) = r.devueltas {
        for (ruta, e) in devueltas {
            mirar_otra_vez(s, &ruta, e);
        }
        // Las que no han podido volver se pueden pedir otra vez: cuando dejen de compartirse, por ejemplo.
        if let Some(mut hecho) = s.musica.deshaciendo.take() {
            hecho.vueltas.retain(|v| r.sin_volver.contains(&v.ruta));
            hecho.propias.retain(|ruta, _| r.sin_volver.contains(ruta));
            if !hecho.vueltas.is_empty() {
                s.musica.vueltas.push(hecho);
            }
        }
        guardar_vueltas(s);
        reagrupar(s);
        match r.fallo {
            None => s.avisar(Tono::Bien, tf!("Como estaba: {}", r.que)),
            Some(motivo) => s.avisar(
                Tono::Mal(Sujeto::llamado(&r.que)),
                tf!("No se pudo deshacer del todo: {motivo}"),
            ),
        }
        return;
    }
    s.musica.edicion = None;
    let mut hecho = Hecho {
        que: r.que.clone(),
        ..Hecho::default()
    };
    for v in r.escritas {
        // Lo escrito ya está en el archivo: lo que la persona había dicho aparte de eso, sobra.
        let propio = s.musica.ficha(&v.ruta).map(|c| c.propio.clone());
        if let Some(propio) = propio.filter(|p| !p.vacio()) {
            hecho.propias.insert(v.ruta.clone(), propio);
            poner_propio(s, vec![(v.ruta.clone(), Cambios::default())]);
        }
        mirar_otra_vez(s, &v.ruta, v.e.clone());
        hecho.vueltas.push(v);
    }
    let mut propios = Vec::new();
    for ruta in r.solo_aqui {
        let antes = s
            .musica
            .ficha(&ruta)
            .map(|c| c.propio.clone())
            .unwrap_or_default();
        propios.push((ruta.clone(), encima(&antes, &r.cambios)));
        hecho.propias.insert(ruta, antes);
    }
    let solo_aqui = propios.len();
    if !propios.is_empty() {
        poner_propio(s, propios);
    }
    reagrupar(s);
    let hechas = hecho.vueltas.len() + solo_aqui;
    if hechas > 0 {
        s.musica.vueltas.push(hecho);
        let sobran = s.musica.vueltas.len().saturating_sub(MAX_VUELTAS);
        s.musica.vueltas.drain(..sobran);
        guardar_vueltas(s);
    }
    match (r.fallo, hechas) {
        (Some(motivo), 0) => s.avisar(
            Tono::Mal(Sujeto::llamado(&r.que)),
            tf!("No se han cambiado: {motivo}"),
        ),
        (Some(motivo), _) => s.avisar(
            Tono::Mal(Sujeto::llamado(&r.que)),
            tf!("{} no se han podido cambiar: {motivo}", r.cuantas_fallan),
        ),
        (None, _) if solo_aqui > 0 => s.avisar_de(
            Tono::Bien,
            t!("Cambiadas aquí"),
            t!("El archivo sigue igual, porque se comparte y cambiarlo lo rompería"),
        ),
        (None, _) => s.avisar(Tono::Bien, t!("Etiquetas cambiadas")),
    }
}

/// Unos cambios puestos sobre otros.
fn encima(antes: &Cambios, nuevos: &Cambios) -> Cambios {
    let mut c = antes.clone();
    let mut n = nuevos.clone();
    for campo in Campo::DE_UNA {
        if let Some(valor) = campo.en(&mut n).take() {
            *campo.en(&mut c) = Some(valor);
        }
    }
    c
}

fn guardar_vueltas(s: &State) {
    let m = &s.musica;
    let vueltas: Vec<Hecho> = m.vueltas.iter().chain(&m.deshaciendo).cloned().collect();
    let Ok(texto) = serde_json::to_string(&vueltas) else {
        return;
    };
    let (almacen, carpeta) = (s.entorno.motores().store().clone(), carpeta(s));
    s.entorno.en_fila(move || {
        // Sin apuntarlas, las que constan siguen siendo las de antes, y sus originales hacen falta para deshacerlas.
        let sin_apuntar = almacen
            .guardar_estado_de_musica("vueltas", &texto)
            .ha_fallado("música");
        if !sin_apuntar && let Some(carpeta) = carpeta {
            limpiar(&carpeta, &vueltas);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base_rota::EnDisco;

    fn dice(titulo: &str, artista: &str) -> Etiquetas {
        Etiquetas {
            titulo: Some(titulo.into()),
            artista: Some(artista.into()),
            ..Etiquetas::default()
        }
    }

    fn escribir(e: &mut Edicion, campo: Campo, texto: &str) {
        let f = e.filas.iter_mut().find(|f| f.campo == campo).expect("está");
        f.texto = TextEdit::new(texto);
    }

    #[test]
    fn solo_se_cambia_lo_que_se_toca() {
        let mut e = Edicion::nueva(vec![("/a".into(), dice("Uno", "Ana"))]);
        assert!(e.cambios().vacio() && e.vista_previa().is_empty());
        escribir(&mut e, Campo::Titulo, "  Dos ");
        escribir(&mut e, Campo::Artista, "");
        let c = e.cambios();
        assert_eq!(
            (c.titulo.as_deref(), c.artista.as_deref()),
            (Some("Dos"), Some(""))
        );
        assert_eq!(c.album, None);
        let previa = e.vista_previa();
        assert_eq!(previa[0], (Campo::Titulo, "Uno".into(), "Dos".into(), 1));
        assert_eq!(previa[1], (Campo::Artista, "Ana".into(), String::new(), 1));
    }

    #[test]
    fn en_varias_lo_distinto_se_queda_si_no_se_escribe_nada() {
        let mut e = Edicion::nueva(vec![
            ("/a".into(), dice("Uno", "Ana")),
            ("/b".into(), dice("Dos", "Bea")),
            ("/c".into(), dice("Tres", "Bea")),
        ]);
        assert!(e.filas.iter().all(|f| f.campo != Campo::Titulo));
        assert_eq!(e.filas[0].decia, None);
        assert!(e.cambios().vacio());
        escribir(&mut e, Campo::Artista, "Bea");
        let previa = e.vista_previa();
        assert_eq!(previa, [(Campo::Artista, "Varios".into(), "Bea".into(), 1)]);
        // Un año que no lo es no cambia nada, y se ve antes de aplicarlo.
        escribir(&mut e, Campo::Artista, "");
        escribir(&mut e, Campo::Ano, "mañana");
        assert!(e.vista_previa().is_empty());
    }

    /// Un cambio hecho, con su original guardado.
    fn con_uno_hecho(datos: &EnDisco) -> (State, PathBuf) {
        let mut s = State {
            entorno: datos.entorno(),
            ..State::default()
        };
        let suya = carpeta(&s).expect("carpeta");
        std::fs::create_dir_all(&suya).expect("crearla");
        let original = suya.join("1.flac");
        std::fs::write(&original, b"original").expect("original");
        let vuelta = serde_json::json!({
            "ruta": "/musica/1.flac", "guardado": original, "tamano": 1, "modificado": 1,
            "decia": Cambios::default(), "e": Etiquetas::default(),
        });
        s.musica.vueltas = vec![Hecho {
            que: "Uno".into(),
            vueltas: vec![serde_json::from_value(vuelta).expect("vuelta")],
            propias: BTreeMap::new(),
        }];
        guardar_vueltas(&s);
        al_acabar(&s);
        assert!(original.exists());
        (s, original)
    }

    fn al_acabar(s: &State) {
        s.entorno.fin_de_la_fila().recv().expect("la fila");
    }

    /// En la base siguen las de antes: al abrir otra vez se podrían pedir, y sin el original no se puede.
    #[test]
    fn si_no_se_apunta_lo_que_se_puede_deshacer_no_se_tira_ningun_original() {
        let datos = EnDisco::nuevo("vueltas-sin-apuntar");
        let (mut s, original) = con_uno_hecho(&datos);
        datos.sin_dejar("INSERT ON musica_estado");
        s.musica.vueltas.clear();
        guardar_vueltas(&s);
        al_acabar(&s);
        assert!(original.exists());
        datos.dejar();
        guardar_vueltas(&s);
        al_acabar(&s);
        assert!(!original.exists(), "ya no lo puede pedir nadie");
    }

    /// Se tiraba al pedirlo, antes de usarlo: se volvía escribiendo las etiquetas y no al archivo que era.
    #[test]
    fn el_original_no_se_tira_hasta_haberlo_devuelto() {
        let datos = EnDisco::nuevo("vueltas-en-marcha");
        let (mut s, original) = con_uno_hecho(&datos);
        let ruta = PathBuf::from("/musica/1.flac");
        deshacer(&mut s);
        assert!(s.musica.vueltas.is_empty());
        // Mientras tanto se apunta otra cosa.
        guardar_vueltas(&s);
        al_acabar(&s);
        assert!(original.exists(), "aún se está devolviendo");
        let apuntado = s.entorno.motores().store().estado_de_musica("vueltas");
        assert!(apuntado.expect("leer").expect("está").contains("1.flac"));

        // No se ha podido, y la canción sigue ahí: se puede volver a pedir.
        let fin = |sin_volver| Resultado {
            devueltas: Some(Vec::new()),
            sin_volver,
            ..Resultado::default()
        };
        recibir(&mut s, fin(vec![ruta]));
        al_acabar(&s);
        assert!(original.exists() && se_puede_deshacer(&s) == Some("Uno"));

        deshacer(&mut s);
        recibir(&mut s, fin(Vec::new()));
        al_acabar(&s);
        assert!(!original.exists() && se_puede_deshacer(&s).is_none());
    }

    #[test]
    fn si_no_se_entiende_lo_guardado_tampoco() {
        let datos = EnDisco::nuevo("vueltas-ilegibles");
        let (mut s, original) = con_uno_hecho(&datos);
        let leer = |s: &mut State| {
            crate::musica::traer::base(s);
            let limite = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < limite {
                if let Some(Evento::Musica(n @ Noticia::Base(_))) = s.entorno.siguiente_evento() {
                    crate::musica::traer::recibir(s, n);
                    al_acabar(s);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("no se lee");
        };
        let motores = s.entorno.motores();
        let guardar = |que: &str| {
            let hecho = motores.store().guardar_estado_de_musica("vueltas", que);
            hecho.expect("guardar");
        };
        guardar(r#"[{"de una versión":"posterior"}]"#);
        leer(&mut s);
        assert!(original.exists() && s.musica.vueltas.is_empty());
        guardar("[]");
        leer(&mut s);
        assert!(!original.exists(), "no hay ninguna que lo pida");
    }

    #[test]
    fn unos_cambios_encima_de_otros() {
        let antes = Cambios {
            titulo: Some("A".into()),
            genero: Some("Jazz".into()),
            ..Cambios::default()
        };
        let nuevos = Cambios {
            titulo: Some("B".into()),
            ..Cambios::default()
        };
        let c = encima(&antes, &nuevos);
        assert_eq!(
            (c.titulo.as_deref(), c.genero.as_deref()),
            (Some("B"), Some("Jazz"))
        );
    }
}
