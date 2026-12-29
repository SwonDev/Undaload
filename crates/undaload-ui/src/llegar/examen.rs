//! Analizar un archivo, una carpeta o un disco, aunque no haya venido de aquí; cuando se pide o a su hora.
//!
//! El motor ([`undaload_engines::examen`]) solo mira. Quitar algo es otra cosa: se pide desde el informe, archivo a
//! archivo, y va a la Papelera por su diario. Lo guardado es de este Mac y no viaja con la copia de los ajustes.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rune::Tx;
use serde::{Deserialize, Serialize};
use undaload_engines::examen::{self, Avance, Encargo, Encontrado, Informe};
use undaload_engines::guardado;

use super::{Cuadro, Noticia};
use crate::avisos_del_mac::{AvisoDelMac, Destino};
use crate::consultor::ahora;
use crate::errores::Sujeto;
use crate::formato;
use crate::runtime::Evento;
use crate::state::{Dialogo, State, Tono};

/// Cada cuánto se pregunta si ya toca. El reloj de una espera larga no cuenta lo que duerme el Mac.
const RONDA: Duration = Duration::from_secs(300);
/// Lo que vale lo mirado antes: después, la lista de virus sabe cosas nuevas y se mira todo otra vez.
const VALE: i64 = 30 * 86_400;
/// Las horas que se ofrecen.
pub const HORAS: [(u32, &str); 3] = [(3, "3:00"), (14, "14:00"), (21, "21:00")];

/// Cada cuánto se mira solo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cada {
    #[default]
    Nunca,
    Dia,
    Semana,
}

impl Cada {
    pub const TODAS: [Self; 3] = [Self::Nunca, Self::Dia, Self::Semana];

    pub fn nombre(self) -> &'static str {
        match self {
            Self::Nunca => t!("Nunca"),
            Self::Dia => t!("Diario"),
            Self::Semana => t!("Semanal"),
        }
    }
}

/// Lo que se guarda.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guardado {
    /// Lo que no se mira nunca.
    pub menos: Vec<PathBuf>,
    pub cada: Cada,
    pub hora: u32,
    /// Qué se mira a su hora; vacía, la carpeta de Descargas.
    pub que: PathBuf,
    /// Cuándo se miró solo la última vez, en segundos Unix.
    ultima: i64,
    /// El de lo que se mira solo a su hora: se guarda para leerlo después.
    pub informe: Option<Informe>,
}

impl Default for Guardado {
    fn default() -> Self {
        Self {
            menos: Vec::new(),
            cada: Cada::Nunca,
            hora: HORAS[1].0,
            que: PathBuf::new(),
            ultima: 0,
            informe: None,
        }
    }
}

/// Lo que se está mirando.
#[derive(Clone, Debug)]
pub struct EnMarcha {
    pub que: PathBuf,
    pub avance: Arc<Avance>,
    /// Empezó solo, a su hora: si no encuentra nada, no se dice.
    callado: bool,
    numero: u64,
}

impl EnMarcha {
    /// Uno por la mitad, para las escenas.
    pub(crate) fn de_muestra(que: PathBuf, avance: Arc<Avance>) -> Self {
        Self {
            que,
            avance,
            callado: false,
            numero: 0,
        }
    }
}

#[derive(Debug, Default)]
pub struct Examen {
    pub guardado: Guardado,
    /// El de lo último que ha pedido la persona. No se guarda: qué ha mirado y dónde es cosa suya, y se va al cerrar la app.
    pub pedido: Option<Informe>,
    pub en_marcha: Option<EnMarcha>,
    /// Lo que se está llevando a la Papelera.
    pub quitando: Option<PathBuf>,
    /// Lo que ya se ha quitado desde el informe que se ve.
    pub quitados: Vec<PathBuf>,
    /// El que avisa de que ya toca.
    despertador: Option<tokio::task::AbortHandle>,
}

impl Examen {
    /// El último que hay que enseñar.
    pub fn informe(&self) -> Option<&Informe> {
        self.pedido.as_ref().or(self.guardado.informe.as_ref())
    }
}

fn ruta(s: &State) -> Option<PathBuf> {
    s.entorno.junto_a_ajustes("analisis.json")
}

pub(super) fn leer(s: &mut State) {
    let guardado = ruta(s).and_then(|r| guardado::leer(&r, |b| serde_json::from_slice(b).ok()));
    s.llegar.examen.guardado = guardado.unwrap_or_default();
    poner_despertador(s);
}

fn guardar(s: &State) {
    let Some(ruta) = ruta(s) else { return };
    let datos = serde_json::to_vec_pretty(&s.llegar.examen.guardado);
    s.entorno.en_fila(move || {
        let datos = datos.map_err(Into::into);
        if let Err(e) = datos.and_then(|datos| guardado::guardar(&ruta, &datos)) {
            undaload_sistema::diario::anotar("análisis", e);
        }
    });
}

/// ¿Toca ya? A su hora o, si el Mac dormía, en cuanto despierte ese mismo día.
fn toca(g: &Guardado, ahora: i64, hora_de_aqui: u32) -> bool {
    // Con unas horas de margen: el de ayer pudo empezar un rato más tarde.
    let hace = match g.cada {
        Cada::Nunca => return false,
        Cada::Dia => 20 * 3_600,
        Cada::Semana => 6 * 86_400 + 20 * 3_600,
    };
    ahora - g.ultima >= hace && hora_de_aqui >= g.hora
}

fn poner_despertador(s: &mut State) {
    if let Some(d) = s.llegar.examen.despertador.take() {
        d.abort();
    }
    let g = s.llegar.examen.guardado.clone();
    if g.cada == Cada::Nunca {
        return;
    }
    let buzon = s.entorno.buzon();
    let tarea = s.entorno.runtime.spawn(async move {
        loop {
            tokio::time::sleep(RONDA).await;
            if toca(&g, ahora(), formato::hora_del_dia()) {
                buzon.enviar(Evento::Llegar(Noticia::TocaAnalizar));
                return;
            }
        }
    });
    s.llegar.examen.despertador = Some(tarea.abort_handle());
}

/// Cambia lo programado o lo que no se mira.
pub fn cambiar(s: &mut State, cambio: impl FnOnce(&mut Guardado)) {
    cambio(&mut s.llegar.examen.guardado);
    guardar(s);
    poner_despertador(s);
}

/// Lo que se mira a su hora.
pub fn que_programado(s: &State) -> PathBuf {
    let elegida = &s.llegar.examen.guardado.que;
    if elegida.as_os_str().is_empty() {
        s.entorno.carpeta_de_descargas()
    } else {
        elegida.clone()
    }
}

pub(super) fn ya_toca(s: &mut State) {
    let que = que_programado(s);
    s.llegar.examen.guardado.ultima = ahora();
    guardar(s);
    poner_despertador(s);
    empezar(s, que, true);
}

/// Abre el cuadro: por dónde va, el último informe o qué se quiere mirar.
pub fn abrir(s: &mut State) {
    s.abrir(Dialogo::Llegar(Cuadro::Analizar));
}

/// Pide qué mirar con el selector del sistema: vale un archivo, una carpeta o un disco.
pub fn elegir(_: &mut State, tx: &mut Tx) {
    let opciones = rune::FileDialogOptions {
        allow_directories: true,
        confirm_label: Some(t!("Analizar").to_owned()),
        ..rune::FileDialogOptions::default()
    };
    tx.open_file(
        opciones,
        |s: &mut State, respuesta, _: &mut Tx| match respuesta {
            Ok(Some(ruta)) => pedir(s, ruta),
            Ok(None) => {}
            Err(e) => crate::runtime::sin_selector(s, &e, t!("archivos")),
        },
    );
}

/// La persona quiere mirar eso, y lo ve.
pub fn pedir(s: &mut State, que: PathBuf) {
    if let Some(m) = &s.llegar.examen.en_marcha {
        let nombre = nombre(&m.que);
        s.avisar(
            Tono::Mal(Sujeto::llamado(&nombre)),
            t!("Espera a que acabe lo que se está analizando"),
        );
        abrir(s);
        return;
    }
    empezar(s, que, false);
    if s.llegar.examen.en_marcha.is_some() {
        abrir(s);
    }
}

fn empezar(s: &mut State, que: PathBuf, callado: bool) {
    if s.llegar.examen.en_marcha.is_some() {
        return;
    }
    let g = &s.llegar.examen.guardado;
    // De lo que salió entero y sin nada malo hace poco, solo se repite lo que haya cambiado.
    let cambiado_desde = s
        .llegar
        .examen
        .informe()
        .filter(|i| i.que == que && i.completo() && i.malos.is_empty())
        .filter(|i| ahora() - i.empezo < VALE)
        .map(|i| i.empezo);
    let encargo = Encargo {
        que: que.clone(),
        menos: g.menos.clone(),
        cambiado_desde,
    };
    let (numero, avance) = (s.entorno.numero(), Arc::new(Avance::default()));
    let (suyo, buzon) = (avance.clone(), s.entorno.buzon());
    let hay = s.entorno.con_analizador(move |gate, _, dentro| {
        let gate = gate.de_fondo();
        // Si no lo ha pedido nadie, usa lo que sobre del Mac. Quien lo pide lo está esperando.
        let _sin_prisa = callado.then(crate::sistema::SinPrisa::nueva);
        let fin = dentro
            .block_on(examen::mirar(&gate, &encargo, &suyo))
            .map_err(undaload_engines::fallos::en_frase);
        buzon.enviar(Evento::Llegar(Noticia::Analizado(
            numero,
            fin.map(Box::new),
        )));
    });
    if !hay {
        s.avisar(
            Tono::Mal(Sujeto::Archivo(que)),
            t!("Undaload no puede escribir en su carpeta, así que no hay dónde analizarlo"),
        );
        return;
    }
    s.llegar.examen.en_marcha = Some(EnMarcha {
        que,
        avance,
        callado,
        numero,
    });
}

pub fn parar(s: &mut State) {
    if let Some(m) = &s.llegar.examen.en_marcha {
        m.avance.parar();
    }
}

/// Se refresca lo que va contando, mientras se ve.
pub(super) fn latir(s: &State, tx: &mut Tx) -> bool {
    let se_ve = matches!(s.dialogo, Some(Dialogo::Llegar(Cuadro::Analizar)));
    if !se_ve || s.llegar.examen.en_marcha.is_none() {
        return false;
    }
    crate::reloj::Reloj::Examen.en(tx, Duration::from_millis(500));
    true
}

pub(super) fn recibir(s: &mut State, numero: u64, fin: Result<Box<Informe>, String>) {
    let Some(m) = s.llegar.examen.en_marcha.take_if(|m| m.numero == numero) else {
        return;
    };
    let nombre = nombre(&m.que);
    let i = match fin {
        Ok(i) => *i,
        Err(motivo) => {
            s.avisar(
                Tono::Mal(Sujeto::llamado(&nombre)),
                tf!("No se ha podido analizar: {motivo}"),
            );
            return;
        }
    };
    let dicho = resumen(&i);
    let malo = !i.malos.is_empty();
    s.llegar.examen.quitados.clear();
    if m.callado {
        s.llegar.examen.pedido = None;
        cambiar(s, |g| g.informe = Some(i));
    } else {
        s.llegar.examen.pedido = Some(i);
    }
    if matches!(s.dialogo, Some(Dialogo::Llegar(Cuadro::Analizar))) {
        return;
    }
    if malo {
        s.poner_aviso(crate::errores::Aviso {
            texto: t!("El análisis ha encontrado malware. No se ha tocado nada").to_owned(),
            detalle: String::new(),
            tono: Tono::Mal(Sujeto::llamado(&nombre)),
            hasta: None,
            lleva: Some(crate::errores::Lleva::Informe),
        });
        crate::sistema::avisar(
            s.permiso_avisos,
            &AvisoDelMac::nuevo(
                "analisis",
                t!("Hay malware en lo que se ha analizado"),
                &dicho_fuera(s, &nombre),
                Destino::Informe,
            ),
        );
    } else if !m.callado {
        s.avisar_de(Tono::Bien, dicho, &nombre);
    }
}

/// Lo que dice macOS, que lo puede leer cualquiera: cuál es, si se puede decir.
fn dicho_fuera(s: &State, nombre: &str) -> String {
    let que_hacer = t!("No se ha tocado nada: mira el informe y decide");
    if crate::fuera::se_calla(s, || crate::avisos_del_mac::es_de_adultos(nombre)) {
        que_hacer.to_owned()
    } else {
        format!("{nombre}. {que_hacer}")
    }
}

/// Cómo se llama lo que se mira.
pub fn nombre(que: &Path) -> String {
    match que.file_name() {
        Some(n) => n.to_string_lossy().into_owned(),
        None => t!("El disco del Mac").to_owned(),
    }
}

fn archivos(n: usize) -> String {
    match n {
        1 => t!("1 archivo").to_owned(),
        n => tf!("{} archivos", formato::cantidad(n as u64)),
    }
}

/// Lo que ha salido, en una frase que no promete más de lo que sabe.
pub fn resumen(i: &Informe) -> String {
    let mirados = archivos(i.mirados + i.iguales);
    if i.cuantos_malos > 0 {
        return match i.cuantos_malos {
            1 => tf!("1 con malware entre {mirados}"),
            n => tf!("{n} con malware entre {mirados}"),
        };
    }
    let mut dicho = if i.con_antivirus || i.mirados == 0 && i.iguales > 0 {
        tf!("Sin malware conocido en {mirados}")
    } else {
        tf!("Nada raro en {mirados}, pero sin la lista de virus")
    };
    if i.parado {
        dicho.push_str(t!(", hasta que lo paraste"));
    } else if i.cuantos_sin_mirar > 0 {
        dicho.push_str(&tf!(". Sin mirar, {}", i.cuantos_sin_mirar));
    }
    dicho
}

/// Lleva a la Papelera uno de los del informe.
pub fn quitar(s: &mut State, e: Encontrado) {
    if s.llegar.examen.quitando.is_some() {
        return;
    }
    s.llegar.examen.quitando = Some(e.ruta.clone());
    let buzon = s.entorno.buzon();
    let a_medias = s.entorno.a_medias();
    s.entorno.runtime.spawn_blocking(move || {
        let _a_medias = a_medias;
        let fin = examen::a_la_papelera(&e);
        buzon.enviar(Evento::Llegar(Noticia::Quitado(e.ruta, fin)));
    });
}

pub(super) fn recibir_quitado(s: &mut State, ruta: PathBuf, fin: Result<(), String>) {
    s.llegar.examen.quitando = None;
    let suyo = nombre(&ruta);
    match fin {
        Ok(()) => {
            s.llegar.examen.quitados.push(ruta);
            s.avisar_de(Tono::Bien, t!("En la Papelera del Mac"), &suyo);
        }
        Err(causa) => s.avisar(
            Tono::Mal(Sujeto::llamado(&suyo)),
            tf!("No se ha quitado: {causa}"),
        ),
    }
}

/// Añade algo a lo que no se mira.
pub fn excluir(s: &mut State, ruta: PathBuf) {
    if !s.llegar.examen.guardado.menos.contains(&ruta) {
        cambiar(s, |g| g.menos.push(ruta));
    }
}

/// Sus motivos en una frase. Cada uno se traduce suelto: los motores los dicen en español, y juntos no se reconocen.
pub fn por_que(e: &Encontrado) -> String {
    let suyos: Vec<String> = e
        .por_que
        .iter()
        .map(|p| crate::idioma::dicho(p.as_str()))
        .collect();
    suyos.join(". ")
}

/// El informe entero, para guardarlo o enviarlo a quien pueda ayudar.
pub fn en_texto(i: &Informe) -> String {
    use std::fmt::Write as _;
    let cuando = |t: i64| {
        let (dia, hora) = formato::dia_y_hora(t);
        format!("{dia} {hora}")
    };
    let mut t = tf!(
        "Análisis de Undaload\n\nQué: {}\nEmpezó: {}\nAcabó: {}{}\n{}\n",
        i.que.display(),
        cuando(i.empezo),
        cuando(i.acabo),
        if i.parado { t!(" (lo paraste)") } else { "" },
        resumen(i),
    );
    let _ = writeln!(
        t,
        "{}",
        tf!(
            "Antivirus: {}",
            match (i.con_antivirus, i.firmas) {
                (true, Some(f)) => tf!(
                    "sí, con la lista de virus del {}",
                    formato::fecha(i64::try_from(f).unwrap_or(0))
                ),
                (true, None) => t!("sí").to_owned(),
                (false, _) => t!("no se ha podido usar").to_owned(),
            }
        )
    );
    for (titulo, lista, cuantos) in [
        (t!("Con malware"), &i.malos, i.cuantos_malos),
        (
            t!("Raros, sin que conste que sean malos"),
            &i.dudosos,
            i.cuantos_dudosos,
        ),
    ] {
        if cuantos == 0 {
            continue;
        }
        let _ = writeln!(t, "\n{titulo}: {cuantos}");
        for e in lista {
            let _ = writeln!(
                t,
                "- {}\n  {}\n  SHA-256: {}",
                e.ruta.display(),
                por_que(e),
                e.sha256
            );
        }
    }
    if i.cuantos_sin_mirar > 0 {
        let _ = writeln!(
            t,
            "{}",
            tf!("\nSin mirar, o no enteros: {}", i.cuantos_sin_mirar)
        );
        for x in &i.sin_mirar {
            let _ = writeln!(
                t,
                "- {}: {}",
                x.ruta.display(),
                crate::idioma::dicho(x.por_que.as_str())
            );
        }
    }
    for (cuantos, que) in [
        (i.en_nube, t!("solo están en iCloud")),
        (i.excluidos, t!("has dicho que no se miren")),
        (i.iguales, t!("no han cambiado desde el análisis anterior")),
    ] {
        if cuantos > 0 {
            let _ = writeln!(t, "\n{cuantos} {que}");
        }
    }
    t
}

/// Quita el informe que se ve, y del disco si estaba guardado. No toca los archivos.
pub fn olvidar_informe(s: &mut State) {
    s.llegar.examen.pedido = None;
    s.llegar.examen.quitados.clear();
    if s.llegar.examen.guardado.informe.is_some() {
        cambiar(s, |g| g.informe = None);
    }
}

pub fn guardar_informe(s: &mut State, tx: &mut Tx) {
    let Some(i) = s.llegar.examen.informe() else {
        return;
    };
    let texto = en_texto(i);
    let (dia, _) = formato::dia_y_hora(i.acabo);
    let nombre = tf!("Análisis {dia}.txt");
    crate::visor::documento::guardar_donde_diga(tx, nombre, move |ruta| {
        std::fs::write(ruta, texto).map_err(|e| undaload_engines::fallos::causa(&e))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn informe() -> Informe {
        Informe {
            que: "/x/Descargas".into(),
            empezo: 1_700_000_000,
            acabo: 1_700_000_600,
            mirados: 1_200,
            con_antivirus: true,
            ..Informe::default()
        }
    }

    #[test]
    fn a_su_hora_y_una_vez_y_apagado_nunca() {
        const DIA: i64 = 86_400;
        let g = |cada, ultima| Guardado {
            cada,
            hora: 14,
            ultima,
            ..Guardado::default()
        };
        let ahora = 1_700_000_000;
        assert!(!toca(&g(Cada::Nunca, 0), ahora, 23));
        assert!(!toca(&g(Cada::Dia, 0), ahora, 13));
        assert!(toca(&g(Cada::Dia, 0), ahora, 14));
        assert!(
            toca(&g(Cada::Dia, ahora - DIA), ahora, 22),
            "dormía a las dos"
        );
        assert!(
            !toca(&g(Cada::Dia, ahora - 3_600), ahora, 15),
            "ya se ha hecho hoy"
        );
        assert!(!toca(&g(Cada::Semana, ahora - 5 * DIA), ahora, 15));
        assert!(toca(&g(Cada::Semana, ahora - 7 * DIA), ahora, 15));
        assert_eq!(Guardado::default().cada, Cada::Nunca, "viene apagado");
    }

    #[test]
    fn el_resumen_no_promete_mas_de_lo_que_sabe() {
        assert_eq!(
            resumen(&informe()),
            "Sin malware conocido en 1.200 archivos"
        );
        let sin = Informe {
            con_antivirus: false,
            ..informe()
        };
        assert!(resumen(&sin).contains("sin la lista de virus"));
        let parado = Informe {
            parado: true,
            ..informe()
        };
        assert!(resumen(&parado).contains("paraste"));
        let malo = Informe {
            cuantos_malos: 2,
            ..informe()
        };
        assert_eq!(resumen(&malo), "2 con malware entre 1.200 archivos");
    }

    /// Con dos motivos salían los dos en español, con la app en inglés o en chino.
    #[test]
    fn varios_motivos_juntos_tambien_se_traducen() {
        let dudoso = Encontrado {
            ruta: "/x/factura.pdf.exe".into(),
            sha256: "a".repeat(64),
            por_que: vec![
                "Se hace pasar por un documento y es un programa".into(),
                "Trae una nota de las que acompañan a las descargas falsas".into(),
            ],
        };
        let en = undaload_idioma::con(undaload_idioma::Idioma::Ingles, || por_que(&dudoso));
        for espanol in ["Se hace pasar", "Trae una nota"] {
            assert!(!en.contains(espanol), "{en}");
        }
        assert_eq!(por_que(&dudoso), dudoso.por_que.join(". "));
    }

    #[test]
    fn encontrar_algo_se_dice_y_no_se_toca() {
        let mut s = State::default();
        let numero = s.entorno.numero();
        s.llegar.examen.en_marcha = Some(EnMarcha {
            que: "/x/Descargas".into(),
            avance: Arc::default(),
            callado: true,
            numero,
        });
        let i = Informe {
            cuantos_malos: 1,
            malos: vec![Encontrado {
                ruta: "/x/Descargas/malo.exe".into(),
                sha256: "a".repeat(64),
                por_que: vec!["Está en la lista de virus".into()],
            }],
            ..informe()
        };
        assert!(en_texto(&i).contains("malo.exe"));
        recibir(&mut s, numero, Ok(Box::new(i)));
        let aviso = s.aviso.as_ref().expect("se dice");
        assert!(aviso.texto.contains("No se ha tocado nada"));
        assert_eq!(aviso.lleva, Some(crate::errores::Lleva::Informe));
        assert!(s.llegar.examen.quitando.is_none());
        // Si no hay nada y empezó solo, no interrumpe.
        let mut s = State::default();
        s.llegar.examen.en_marcha = Some(EnMarcha {
            que: "/x".into(),
            avance: Arc::default(),
            callado: true,
            numero: 7,
        });
        recibir(&mut s, 7, Ok(Box::new(informe())));
        assert!(s.aviso.is_none() && s.llegar.examen.guardado.informe.is_some());
    }

    #[test]
    fn lo_que_pide_la_persona_no_se_guarda_y_todo_informe_se_puede_quitar() {
        let mut s = State::default();
        let termina = |s: &mut State, que: &str, callado: bool| {
            s.llegar.examen.en_marcha = Some(EnMarcha {
                que: que.into(),
                avance: Arc::default(),
                callado,
                numero: 7,
            });
            let suyo = Informe {
                que: que.into(),
                ..informe()
            };
            recibir(s, 7, Ok(Box::new(suyo)));
        };
        let se_ve = |s: &State| s.llegar.examen.informe().map(|i| i.que.clone());
        termina(&mut s, "/x/suelto.zip", false);
        assert_eq!(se_ve(&s), Some("/x/suelto.zip".into()));
        assert!(s.llegar.examen.guardado.informe.is_none(), "se ha guardado");
        // El de su hora sí se guarda, y es el que se ve si es el último.
        termina(&mut s, "/x/Descargas", true);
        assert_eq!(se_ve(&s), Some("/x/Descargas".into()));
        termina(&mut s, "/x/suelto.zip", false);
        assert_eq!(se_ve(&s), Some("/x/suelto.zip".into()));
        let guardado = s.llegar.examen.guardado.informe.as_ref();
        assert_eq!(guardado.map(|i| i.que.clone()), Some("/x/Descargas".into()));
        olvidar_informe(&mut s);
        assert_eq!(se_ve(&s), None);
        assert!(s.llegar.examen.guardado.informe.is_none());
    }
}
