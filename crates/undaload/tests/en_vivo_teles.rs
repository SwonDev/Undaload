//! De cada clase de descarga a cada familia de tele, en vivo: la app sin ventana, su reproductor y su
//! conversor de verdad, vídeos libres y dos teles de mentira en este Mac. No se habla con ningún aparato de
//! la red.
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x cargo test -p undaload --test en_vivo_teles -- --ignored
//! ```

use undaload_encierro as _;

mod comun;
#[path = "comun/teles.rs"]
mod teles;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use comun::{Datos, MKV};
use rune::App;
use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
use teles::{Falsa, Manera};
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::store::Descarga;
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_reproductor::Tipo;
use undaload_ui::reproduccion::{self, Fase, Publicacion, Viendo};
use undaload_ui::runtime::Entorno;
use undaload_ui::state::State;

const SINTEL: &str = "https://webtorrent.io/torrents/sintel.torrent";
/// «Big Buck Bunny», de Blender.
const PAGINA: &str = "https://www.youtube.com/watch?v=aqz-KE-bpKQ";

type Visor = HeadlessStepper<State>;

fn main() {
    if let Some(codigo) = undaload_reproductor::atender() {
        std::process::exit(codigo);
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("en vivo: instala mpv y ffmpeg y baja vídeos de Blender; pide --ignored");
        return;
    }
    let datos = Datos::preparar();
    let asincrono = tokio::runtime::Runtime::new().expect("runtime");
    let solo: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let mut b = Banco::nuevo(&datos, asincrono);
    let mut fallos = Vec::new();
    for (nombre, caso) in CASOS {
        if !solo.is_empty() && !solo.iter().any(|s| nombre.contains(s.as_str())) {
            continue;
        }
        for google in [true, false] {
            let familia = if google { "Google" } else { "estándar" };
            let antes = Instant::now();
            match caso(&mut b, google) {
                Ok(que) => println!(
                    "{nombre} · {familia}: {que} ({:.1} s)",
                    antes.elapsed().as_secs_f64()
                ),
                Err(e) => {
                    println!("{nombre} · {familia}: FALLO {e}");
                    fallos.push(format!("{nombre} · {familia}: {e}"));
                }
            }
            b.app.update(|s, _| reproduccion::cerrar(s));
        }
    }
    assert!(fallos.is_empty(), "{fallos:#?}");
}

type Caso = fn(&mut Banco, bool) -> Result<String, String>;

const CASOS: &[(&str, Caso)] = &[
    ("torrent a medias", torrent),
    ("eD2k", ed2k),
    ("directa", directa),
    ("plataforma", plataforma),
    ("música", musica),
    ("no admite el formato", no_admite),
    ("subtítulos pintados", pintados),
];

struct Banco {
    app: Visor,
    datos: PathBuf,
    asincrono: tokio::runtime::Runtime,
    torrent: Option<(String, usize)>,
}

fn paso(app: &mut Visor) {
    app.update(|_, tx| tx.request_poll());
    app.step_frame().expect("fotograma");
    std::thread::sleep(Duration::from_millis(15));
}

impl Banco {
    fn nuevo(datos: &Datos, asincrono: tokio::runtime::Runtime) -> Self {
        let gestor = GestorComponentes::nuevo(&datos.0).solo_en_carpeta(true);
        for c in [Componente::Reproductor, Componente::Conversor] {
            asincrono
                .block_on(gestor.reparar(c, &|_, _| {}))
                .expect("se instala");
        }
        for resto in ["bajadas", "sesion"] {
            let _ = std::fs::remove_dir_all(datos.0.join(resto));
        }
        let _ = std::fs::remove_file(datos.0.join("undaload.db"));
        let entorno = Entorno::en(&datos.0, &datos.0.join("bajadas")).expect("entorno");
        let config = HeadlessStepperConfig {
            size: Some((1120.0, 740.0)),
            dark: true,
            ..HeadlessStepperConfig::default()
        };
        let mut app = App::new(undaload_ui::app_spec_aislada())
            .headless_stepper(config)
            .expect("app");
        app.update(move |s, _| {
            s.entorno = entorno;
            s.preferencias.volumen = 0.0;
            s.preferencias.red_local_explicada = true;
        });
        Self {
            app,
            datos: datos.0.clone(),
            asincrono,
            torrent: None,
        }
    }

    fn hasta(
        &mut self,
        segundos: u64,
        nombre: &str,
        que: impl Fn(&Viendo) -> bool,
    ) -> Result<(), String> {
        let limite = Instant::now() + Duration::from_secs(segundos);
        loop {
            paso(&mut self.app);
            let aviso = self.app.state().aviso.as_ref().map(|a| a.texto.clone());
            let Some(v) = self.app.state().viendo.as_ref() else {
                if Instant::now() > limite {
                    return Err(format!("«{nombre}»: no se abre: {aviso:?}"));
                }
                continue;
            };
            if let Fase::Fallo(motivo) = &v.fase {
                return Err(format!("«{nombre}»: {motivo}"));
            }
            if que(v) {
                return Ok(());
            }
            if let Some(c) = &v.corte {
                return Err(format!("«{nombre}»: {}. {}", c.que, c.detalle));
            }
            if Instant::now() > limite {
                return Err(format!(
                    "«{nombre}» no llega: por el {:.1}, {:?}, {aviso:?}",
                    v.ahora(),
                    v.aparato().map(|a| &a.estado)
                ));
            }
        }
    }

    fn encender(&mut self, google: bool, manera: Manera) -> Falsa {
        let (falsa, destinos) = self.asincrono.block_on(async {
            if google {
                let f = teles::de_google("Salón", "Chromecast", manera).await;
                let d = teles::destinos(Some(&f), None).await;
                (f, d)
            } else {
                let f = teles::del_estandar("[LG] webOS TV", manera).await;
                let d = teles::destinos(None, Some(&f)).await;
                (f, d)
            }
        });
        self.app
            .update(move |s, _| s.entorno.destinos_de_tele = Some(destinos));
        falsa
    }

    /// Algo ya terminado, venga del motor que venga.
    fn terminado(&mut self, motor: EngineKind, ruta: &Path) {
        let id = format!("{motor:?}:{}", ruta.display());
        let d = Descarga {
            infohash: id.clone(),
            nombre: ruta
                .file_stem()
                .expect("nombre")
                .to_string_lossy()
                .into_owned(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: ruta.metadata().ok().map(|m| m.len()),
            ruta: Some(ruta.display().to_string()),
        };
        self.app.update(move |s, _| {
            let motores = s.entorno.motores();
            motores.store().alta(&d).expect("alta");
            s.registro = motores.store().listar().expect("registro");
            s.a_sabiendas.insert(id.clone());
            reproduccion::ver_descarga(s, &id, false);
        });
    }

    /// Lo lleva a la tele, salta y vuelve. Cuenta cómo ha ido.
    fn ida_y_vuelta(&mut self, falsa: &Falsa, salto: f64) -> Result<String, String> {
        // Al ofrecer seguir ya dice un segundo, y aún no se sabe qué trae: el botón no estaría.
        self.hasta(30, "sus pistas", Viendo::para_la_tele)?;
        // Los tráileres son cortos y la app recuerda por dónde iba el caso anterior.
        let corto = |v: &Viendo| v.duracion.is_some_and(|d| d < 100.0);
        if self.app.state().viendo.as_ref().is_some_and(corto) {
            self.app.update(|s, _| reproduccion::desde_el_principio(s));
            self.hasta(20, "el principio", |v| v.ahora() > 0.5 && v.ahora() < 5.0)?;
        }
        let antes = self.app.state().viendo.as_ref().map_or(0.0, Viendo::ahora);
        self.app.update(|s, _| reproduccion::abrir_panel_tele(s));
        self.hasta(20, "la lista", |v| {
            v.busca
                .as_ref()
                .is_some_and(|b| !b.hallazgo.teles.is_empty())
        })?;
        let pide = Instant::now();
        self.app.update(|s, _| {
            let b = s.viendo.as_ref().and_then(|v| v.busca.as_ref());
            let tele = b.expect("lista").hallazgo.teles[0].clone();
            reproduccion::elegir_tele(s, tele);
        });
        self.hasta(120, "la tele", Viendo::en_la_tele)?;
        let tarda = pide.elapsed().as_secs_f64();
        let en = self.app.state().viendo.as_ref().map_or(0.0, Viendo::ahora);
        if (en - antes).abs() > 14.0 {
            return Err(format!(
                "iba por {antes:.1} y en la tele empieza por {en:.1}"
            ));
        }
        let primera = self.lo_que_le_llega(falsa)?;
        let destino = en + salto;
        self.app
            .update(move |s, _| reproduccion::ir_a(s, destino, true));
        self.hasta(120, "el salto", |v| {
            v.en_la_tele() && v.ahora() > destino + 0.5 && v.ahora() < destino + 15.0
        })?;
        let segunda = self.lo_que_le_llega(falsa)?;
        let en = self.app.state().viendo.as_ref().map_or(0.0, Viendo::ahora);
        self.app.update(|s, _| reproduccion::volver_de_la_tele(s));
        self.hasta(60, "la vuelta", |v| {
            !v.en_la_tele() && v.ahora() > en + 0.3 && v.ahora() < en + 12.0
        })?;
        let limite = Instant::now() + Duration::from_secs(8);
        let parada = |d: &mut teles::Diario| {
            d.ha_hecho("STOP") || d.ordenes.last().is_some_and(|o| o == "Stop")
        };
        while !falsa.mirar(parada) {
            if Instant::now() > limite {
                return Err("la tele sigue en marcha".into());
            }
            paso(&mut self.app);
        }
        Ok(format!(
            "empieza en {tarda:.1} s; {primera}; tras saltar, {segunda}; vuelve por el {en:.0}"
        ))
    }

    /// Lo que se le ha dado, abierto con ffmpeg como lo abriría ella.
    fn lo_que_le_llega(&self, falsa: &Falsa) -> Result<String, String> {
        let (url, tipo) = falsa.mirar(|d| {
            let ultima = d.puestas.last().cloned().unwrap_or_default();
            let url = ultima
                .split(['"', '<', '>'])
                .find(|t| t.starts_with("http://127.0.0.1") && !t.ends_with(".srt"))
                .unwrap_or_default()
                .to_owned();
            let tipo = [
                "mpegurl",
                "video/mpeg",
                "video/mp4",
                "matroska",
                "audio/mpeg",
                "audio/flac",
            ]
            .into_iter()
            .find(|t| ultima.contains(t))
            .unwrap_or("?");
            (url, tipo)
        });
        let salida = Command::new(self.datos.join("ffmpeg/ffmpeg"))
            .args([
                "-nostdin", "-v", "error", "-i", &url, "-t", "3", "-f", "null", "-",
            ])
            .stdout(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        // Un fotograma de unos segundos después, para mirarlo.
        let _ = Command::new(self.datos.join("ffmpeg/ffmpeg"))
            .args(["-nostdin", "-v", "error", "-y", "-i", &url, "-ss", "5.5"])
            .args(["-frames:v", "1"])
            .arg(self.datos.join("lo-ultimo.png"))
            .status();
        let quejas = String::from_utf8_lossy(&salida.stderr);
        if !salida.status.success() {
            return Err(format!("{tipo}: no se puede abrir: {quejas}"));
        }
        Ok(tipo.to_owned())
    }
}

fn torrent(b: &mut Banco, google: bool) -> Result<String, String> {
    if b.torrent.is_none() {
        let archivo = b.datos.join("sintel.torrent");
        if !archivo.exists() {
            comun::bajar(SINTEL, &archivo);
        }
        let motores = b.app.state().entorno.motores();
        // Despacio: tiene que seguir bajando mientras se ve.
        motores.limites(NonZeroU32::new(3 << 19), NonZeroU32::new(64 << 10));
        let (id, detalle) = b.asincrono.block_on(async {
            let id = motores.agregar_archivo(&archivo).await.expect("se añade");
            let detalle = motores.detalle(&id).await.expect("detalle");
            (id, detalle)
        });
        let video = detalle
            .archivos
            .iter()
            .find(|a| a.ruta.extension().is_some_and(|e| e == "mp4"));
        b.torrent = Some((id, video.expect("vídeo").indice));
    }
    let (id, video) = b.torrent.clone().expect("torrent");
    let motores = b.app.state().entorno.motores();
    let detalle = b.asincrono.block_on(motores.detalle(&id)).expect("detalle");
    b.app.update(move |s, _| {
        s.descarga_abierta = Some(id);
        s.detalle = Some(Ok(detalle));
        reproduccion::ver(s, video);
    });
    b.hasta(90, "que empiece", |v| v.ahora() > 1.0 || v.ofrece.is_some())?;
    b.app.update(|s, _| reproduccion::seguir(s));
    b.hasta(30, "sus subtítulos", |v| {
        v.de(Tipo::Subtitulos).count() == 9
    })?;
    b.app.update(|s, _| {
        let v = s.viendo.as_ref().expect("abierto");
        let es = v
            .de(Tipo::Subtitulos)
            .find(|p| p.idioma.as_deref() == Some("es"));
        let id = es.expect("en español").id;
        reproduccion::elegir_pista(s, Tipo::Subtitulos, Some(id));
    });
    b.hasta(10, "los subtítulos", Viendo::con_subtitulos)?;
    let falsa = b.encender(google, Manera::default());
    let que = b.ida_y_vuelta(&falsa, 100.0)?;
    let textos = falsa.mirar(|d| d.textos.clone());
    if !textos
        .iter()
        .any(|t| t.contains(" --> ") && t.contains("pasado oscuro"))
    {
        return Err(format!("sin subtítulos: {textos:?}")
            .chars()
            .take(300)
            .collect());
    }
    let (id, video) = b.torrent.clone().expect("torrent");
    let motores = b.app.state().entorno.motores();
    let d = b.asincrono.block_on(motores.detalle(&id)).expect("detalle");
    let a = d
        .archivos
        .iter()
        .find(|a| a.indice == video)
        .expect("vídeo");
    let parte = a.bajado as f64 / a.tamano as f64 * 100.0;
    Ok(format!("{que}; con subtítulos y el {parte:.0} % bajado"))
}

fn ed2k(b: &mut Banco, google: bool) -> Result<String, String> {
    let ruta = b.datos.join(comun::MP4);
    b.terminado(EngineKind::Amule, &ruta);
    b.hasta(60, "que empiece", |v| v.ahora() > 1.0)?;
    let falsa = b.encender(google, Manera::default());
    b.ida_y_vuelta(&falsa, 15.0)
}

fn directa(b: &mut Banco, google: bool) -> Result<String, String> {
    let ruta = b.datos.join(MKV);
    b.terminado(EngineKind::Directa, &ruta);
    b.hasta(60, "sus pistas", |v| v.de(Tipo::Subtitulos).count() > 0)?;
    b.app.update(|s, _| reproduccion::seguir(s));
    b.app.update(|s, _| {
        let v = s.viendo.as_ref().expect("abierto");
        let id = v.de(Tipo::Subtitulos).next().expect("los de dentro").id;
        reproduccion::elegir_pista(s, Tipo::Subtitulos, Some(id));
    });
    b.hasta(10, "los subtítulos", Viendo::con_subtitulos)?;
    let falsa = b.encender(google, Manera::default());
    let que = b.ida_y_vuelta(&falsa, 12.0)?;
    let textos = falsa.mirar(|d| d.textos.clone());
    if textos.iter().all(|t| !t.contains(" --> ")) {
        return Err("los subtítulos de dentro no llegan".into());
    }
    Ok(format!("{que}; con los subtítulos de dentro"))
}

fn plataforma(b: &mut Banco, google: bool) -> Result<String, String> {
    b.app.update(|s, _| {
        let publicacion = Publicacion {
            pagina: PAGINA.to_owned(),
            titulo: "Publicación".to_owned(),
            de_audio: false,
            duracion: None,
            adulta: false,
            directo: None,
            episodio: false,
        };
        reproduccion::ver_en_linea(s, publicacion);
    });
    b.hasta(240, "que empiece", |v| v.ahora() > 2.0)?;
    let falsa = b.encender(google, Manera::default());
    b.ida_y_vuelta(&falsa, 10.0)
}

fn musica(b: &mut Banco, google: bool) -> Result<String, String> {
    let ruta = b.datos.join("Tema.flac");
    if !ruta.exists() {
        let hecho = Command::new(b.datos.join("ffmpeg/ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=200",
            ])
            .arg(&ruta)
            .status();
        assert!(hecho.expect("ffmpeg").success());
    }
    b.terminado(EngineKind::Directa, &ruta);
    b.hasta(60, "que suene", |v| v.ahora() > 1.0)?;
    let falsa = b.encender(google, Manera::default());
    b.ida_y_vuelta(&falsa, 60.0)
}

/// Dice que no a lo que se le da tal cual: tiene que acabar viéndose igual.
fn no_admite(b: &mut Banco, google: bool) -> Result<String, String> {
    let ruta = b.datos.join(comun::MP4);
    b.terminado(EngineKind::Directa, &ruta);
    b.hasta(60, "que empiece", |v| v.ahora() > 1.0 || v.ofrece.is_some())?;
    b.app.update(|s, _| reproduccion::seguir(s));
    let manera = Manera {
        rechaza: 1,
        ..Manera::default()
    };
    let falsa = b.encender(google, manera);
    let que = b.ida_y_vuelta(&falsa, 12.0)?;
    let veces = falsa.mirar(|d| d.puestas.len());
    if veces < 2 {
        return Err("no se le ha dado otra cosa".into());
    }
    Ok(que)
}

fn pintados(b: &mut Banco, google: bool) -> Result<String, String> {
    let ruta = b.datos.join(MKV);
    b.terminado(EngineKind::Directa, &ruta);
    b.hasta(60, "sus pistas", |v| v.de(Tipo::Subtitulos).count() > 0)?;
    b.app.update(|s, _| {
        reproduccion::seguir(s);
        let v = s.viendo.as_ref().expect("abierto");
        let id = v.de(Tipo::Subtitulos).next().expect("los de dentro").id;
        reproduccion::elegir_pista(s, Tipo::Subtitulos, Some(id));
    });
    b.hasta(10, "los subtítulos", Viendo::con_subtitulos)?;
    let falsa = b.encender(google, Manera::default());
    b.app.update(|s, _| {
        s.preferencias.teles_con_textos_pintados.extend(
            // Las de mentira se llaman por su puerto: se apuntan todas las que pueda haber.
            (1024..=u16::MAX).flat_map(|p| [format!("g:cc{p}"), format!("u:uuid:falsa-{p}")]),
        );
    });
    let que = b.ida_y_vuelta(&falsa, 12.0);
    let _ = std::fs::copy(b.datos.join("lo-ultimo.png"), b.datos.join("pintados.png"));
    b.app
        .update(|s, _| s.preferencias.teles_con_textos_pintados.clear());
    let que = que?;
    if falsa.mirar(|d| !d.textos.is_empty()) {
        return Err("también se le dan aparte".into());
    }
    Ok(que)
}
