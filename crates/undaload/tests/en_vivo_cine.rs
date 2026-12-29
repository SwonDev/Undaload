//! Lo que se le puede pedir al reproductor mientras se ve algo, con el mpv de verdad: que cada orden la
//! entienda y que haga lo que dice. No usa la red si ya está instalado.
//!
//! ```sh
//! UNDALOAD_PRUEBA_DATOS=/tmp/x UNDALOAD_MUESTRAS=/tmp/m cargo test -p undaload --test en_vivo_cine -- --ignored
//! ```
//!
//! En `UNDALOAD_MUESTRAS` tienen que estar `caps.mkv`: tres capítulos, un sonido y dos subtítulos, y `otro.m4a`. Los hace
//! `scripts/muestras-de-video.sh`.

use undaload_encierro as _;

#[path = "comun/emision.rs"]
mod emision;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use emision::emitir;
use undaload_engines::componentes::{Componente, GestorComponentes};
use undaload_engines::manager::EngineManager;
use undaload_engines::store::Store;
use undaload_reproductor::{
    Aspecto, Borde, Cuadro, Imagen, Lanzador, Orden, Rayas, Repeticion, Reproductor, Revelado,
    Sentido, Suceso, Tipo, Voces,
};

struct Banco {
    r: Reproductor,
    oido: Receiver<Suceso>,
    _emision: undaload_engines::emision::Emision,
    manager: EngineManager,
}

impl Banco {
    async fn abrir(archivo: &str) -> Self {
        Self::con(archivo, false).await
    }

    /// Con un disco: lee él la imagen, y no un archivo que se le sirve.
    async fn con(archivo: &str, disco: bool) -> Self {
        let datos = PathBuf::from(std::env::var_os("UNDALOAD_PRUEBA_DATOS").expect("carpeta"));
        let muestras = PathBuf::from(std::env::var_os("UNDALOAD_MUESTRAS").expect("muestras"));
        let gestor = GestorComponentes::nuevo(&datos).solo_en_carpeta(true);
        gestor
            .reparar(Componente::Reproductor, &|_, _| {})
            .await
            .expect("instala mpv");
        let lanzador = Lanzador {
            programa: env!("CARGO_BIN_EXE_undaload-headless").into(),
            biblioteca: gestor.biblioteca_mpv().expect("mpv preparado"),
            mudo: true,
            muestra: false,
        };
        let manager = EngineManager::nueva(Store::en_memoria().expect("almacén"));
        let emision = emitir(&manager, &muestras.join(archivo)).await;
        let (contar, oido) = channel();
        let disco = disco.then(|| {
            let suyo = undaload_engines::disco::mirar(&muestras.join(archivo));
            suyo.expect("se puede ver").expect("es un disco")
        });
        let r = Reproductor::con_disco(
            &lanzador,
            emision.puerto(),
            disco.as_ref().map(|d| d.lee.as_path()),
            move |s| {
                let _ = contar.send(s);
            },
            None,
        )
        .expect("arranca");
        r.ordenar(Orden::Tamano {
            ancho: 640,
            alto: 360,
        });
        r.ordenar(match disco {
            Some(d) => Orden::AbrirDisco {
                ruta: d.ruta,
                bluray: d.clase == undaload_engines::disco::Clase::BluRay,
                desde: 0.0,
                volumen: 100.0,
                pausa: false,
            },
            None => Orden::Abrir {
                url: emision.url().to_owned(),
                desde: 0.0,
                volumen: 150.0,
                pausa: false,
                lista: false,
                de_audio: false,
            },
        });
        Self {
            r,
            oido,
            _emision: emision,
            manager,
        }
    }

    /// Espera a que se cuente algo que cumpla `que`. Que algo no se haya podido hacer, aquí es un fallo.
    fn hasta<T>(&self, nombre: &str, que: impl Fn(&Suceso) -> Option<T>) -> T {
        let limite = Instant::now() + Duration::from_secs(20);
        while let Some(queda) = limite.checked_duration_since(Instant::now()) {
            match self.oido.recv_timeout(queda) {
                Ok(Suceso::Fallo(m) | Suceso::SinHacer(m)) => panic!("esperando «{nombre}»: {m}"),
                Ok(s) => {
                    if let Some(t) = que(&s) {
                        return t;
                    }
                }
                Err(_) => break,
            }
        }
        panic!("no llegó «{nombre}»");
    }

    fn tiempo(&self, nombre: &str, vale: impl Fn(f64) -> bool) -> f64 {
        self.hasta(nombre, |s| match s {
            Suceso::Tiempo(t) if vale(*t) => Some(*t),
            _ => None,
        })
    }

    /// Lo que se ve ahora, en pequeño, cuando ya se ha pintado.
    fn imagen(&self) -> Imagen {
        std::thread::sleep(Duration::from_millis(400));
        let cuadro = self.r.cuadro().expect("hay imagen");
        cuadro.reducir(None, 640, 360).expect("se lee")
    }
}

/// Cuántos puntos cambian entre dos imágenes en una franja, de arriba abajo de 0 a 1.
fn cambia(a: &Imagen, b: &Imagen, de: f64, hasta: f64) -> usize {
    let fila = a.ancho as usize * 3;
    let (de, hasta) = (
        (f64::from(a.alto) * de) as usize * fila,
        (f64::from(a.alto) * hasta) as usize * fila,
    );
    a.rgb[de..hasta]
        .iter()
        .zip(&b.rgb[de..hasta])
        .filter(|(a, b)| a.abs_diff(**b) > 24)
        .count()
}

fn puntos_de(i: &Imagen, vale: impl Fn(&[u8; 3]) -> bool) -> usize {
    i.rgb.as_chunks::<3>().0.iter().filter(|p| vale(p)).count()
}

/// Cada frase de la muestra sale en un segundo par y dura 1,8.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_salta_de_frase_en_frase_y_oye_lo_de_otro_archivo() {
    let b = Banco::abrir("caps.mkv").await;
    b.tiempo("empieza", |t| t > 0.3);
    b.r.ordenar(Orden::Subtitulos(Some(1)));
    b.r.ordenar(Orden::Pausa(true));
    b.hasta("pausa", |s| (*s == Suceso::Pausa(true)).then_some(()));
    let ir = |segundo: f64| {
        b.r.ordenar(Orden::Ir {
            segundo,
            exacto: true,
        });
        b.tiempo("salto", |t| (t - segundo).abs() < 0.06);
        std::thread::sleep(Duration::from_millis(300));
    };
    let en = |segundo: f64| b.tiempo("frase", |t| (t - segundo).abs() < 0.1);
    ir(10.5);
    b.r.ordenar(Orden::Frase(Sentido::Adelante));
    en(12.0);
    // Con la frase ya empezada se vuelve a su principio; desde él, a la de antes.
    ir(13.6);
    b.r.ordenar(Orden::Frase(Sentido::Atras));
    en(12.0);
    std::thread::sleep(Duration::from_millis(300));
    b.r.ordenar(Orden::Frase(Sentido::Atras));
    en(10.0);

    let muestras = PathBuf::from(std::env::var_os("UNDALOAD_MUESTRAS").expect("muestras"));
    let otro = b.manager.emitir_sonido(&muestras.join("otro.m4a")).await;
    let otro = otro.expect("se sirve");
    b.r.ordenar(Orden::AnadirSonido {
        url: otro.url().to_owned(),
        titulo: "Doblaje".into(),
        elegir: true,
    });
    let suena = b.hasta("el otro sonido", |s| match s {
        Suceso::Pistas(p) => p
            .iter()
            .find(|p| p.tipo == Tipo::Audio && p.puesta && p.origen.is_some())
            .cloned(),
        _ => None,
    });
    assert_eq!(suena.titulo.as_deref(), Some("Doblaje"));
    assert_eq!(suena.origen.as_deref(), Some(otro.url()));
    let no = b.manager.emitir_sonido(&muestras.join("caps.mkv")).await;
    assert!(no.is_err(), "un vídeo no es un sonido");

    // Unos que no están en Unicode llegan ya bien escritos, desde la memoria.
    let leidos =
        undaload_engines::sueltos::leer(&muestras.join("s.es.srt"), None).expect("se leen");
    let suyos = b.manager.emitir_leidos(leidos).await.expect("se sirven");
    b.r.ordenar(Orden::AnadirSubtitulos {
        url: suyos.url().to_owned(),
        titulo: "De otro archivo".into(),
        idioma: Some("es".into()),
        elegir: true,
    });
    b.hasta("los otros subtítulos", |s| match s {
        Suceso::Pistas(p) => p
            .iter()
            .any(|p| {
                p.tipo == Tipo::Subtitulos && p.puesta && p.origen.as_deref() == Some(suyos.url())
            })
            .then_some(()),
        _ => None,
    });
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_se_mueve_por_capitulos_por_imagenes_y_se_repite() {
    let b = Banco::abrir("caps.mkv").await;
    let capitulos = b.hasta("capítulos", |s| match s {
        Suceso::Capitulos(c) if c.len() == 3 => Some(c.clone()),
        _ => None,
    });
    assert_eq!(capitulos[1].titulo.as_deref(), Some("El pueblo"));
    b.tiempo("empieza", |t| t > 0.3);

    b.r.ordenar(Orden::Pausa(true));
    b.hasta("pausa", |s| (*s == Suceso::Pausa(true)).then_some(()));
    b.r.ordenar(Orden::Ir {
        segundo: 10.0,
        exacto: true,
    });
    let t = b.tiempo("salto", |t| (t - 10.0).abs() < 0.05);
    let antes = b.imagen();
    b.r.ordenar(Orden::Fotograma(Sentido::Adelante));
    let detras = b.imagen();
    assert!(
        cambia(&antes, &detras, 0.0, 1.0) > 0,
        "ha pasado una imagen"
    );
    b.r.ordenar(Orden::Fotograma(Sentido::Atras));
    let vuelta = b.imagen();
    assert_eq!(
        cambia(&antes, &vuelta, 0.0, 1.0),
        0,
        "y ha vuelto a la misma, en {t}"
    );

    b.r.ordenar(Orden::Repetir(Repeticion::Trozo {
        desde: 20.0,
        hasta: 21.0,
    }));
    b.r.ordenar(Orden::Ir {
        segundo: 20.2,
        exacto: true,
    });
    b.r.ordenar(Orden::Pausa(false));
    b.tiempo("llega al final del trozo", |t| (20.7..21.1).contains(&t));
    b.tiempo("vuelve al principio", |t| (19.9..20.4).contains(&t));
    b.r.ordenar(Orden::Repetir(Repeticion::No));
    b.tiempo("sigue de largo", |t| t > 21.3);

    // Entero: del final al principio, sin quedarse parado.
    b.r.ordenar(Orden::Repetir(Repeticion::Entero));
    b.r.ordenar(Orden::Ir {
        segundo: 89.0,
        exacto: true,
    });
    b.tiempo("cerca del final", |t| t > 89.2);
    b.tiempo("empieza otra vez", |t| t < 1.0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_los_subtitulos_se_leen_como_se_pide_y_van_dos_a_la_vez() {
    let b = Banco::abrir("caps.mkv").await;
    b.tiempo("empieza", |t| t > 0.3);
    b.r.ordenar(Orden::Pausa(true));
    b.r.ordenar(Orden::Subtitulos(None));
    b.r.ordenar(Orden::Ir {
        segundo: 30.5,
        exacto: true,
    });
    b.tiempo("salto", |t| (t - 30.5).abs() < 0.05);
    let limpia = b.imagen();

    b.r.ordenar(Orden::Subtitulos(Some(1)));
    let abajo = b.imagen();
    assert!(cambia(&limpia, &abajo, 0.8, 1.0) > 200, "salen abajo");
    assert_eq!(cambia(&limpia, &abajo, 0.0, 0.3), 0);

    b.r.ordenar(Orden::SegundosSubtitulos(Some(2)));
    b.hasta("los segundos", |s| {
        let Suceso::Pistas(p) = s else { return None };
        let de = |id| p.iter().find(|p| p.tipo == Tipo::Subtitulos && p.id == id);
        (de(1)?.puesta && de(2)?.segunda && !de(2)?.puesta).then_some(())
    });
    let dos = b.imagen();
    assert!(cambia(&limpia, &dos, 0.0, 0.2) > 200, "los otros, arriba");
    b.r.ordenar(Orden::SegundosSubtitulos(None));

    // Amarillos, en una caja negra y a media altura.
    let amarillo = |p: &[u8; 3]| p[0] > 230 && (190..240).contains(&p[1]) && p[2] < 110;
    let aspecto = Aspecto {
        color: [255, 221, 64],
        borde: Borde::Caja,
        negrita: true,
        altura: 55.0,
        letra: "Georgia".into(),
        ..Aspecto::default()
    };
    let antes = puntos_de(&limpia, amarillo);
    b.r.ordenar(Orden::AspectoSubtitulos(aspecto.clone()));
    let caja = b.imagen();
    assert!(puntos_de(&caja, amarillo) > antes + 60, "del color pedido");
    assert!(
        cambia(&limpia, &caja, 0.35, 0.65) > 500,
        "a la altura pedida"
    );
    assert_eq!(cambia(&limpia, &caja, 0.8, 1.0), 0, "y abajo ya no hay");
    let negro = |p: &[u8; 3]| p.iter().all(|c| *c < 12);
    assert!(
        puntos_de(&caja, negro) > puntos_de(&limpia, negro) + 400,
        "con su caja"
    );

    // Otra letra se dibuja de otra forma.
    b.r.ordenar(Orden::AspectoSubtitulos(Aspecto {
        letra: "Menlo".into(),
        ..aspecto.clone()
    }));
    let otra = b.imagen();
    assert!(cambia(&caja, &otra, 0.35, 0.65) > 100, "cambia de letra");

    // La muestra sale aunque no haya subtítulos en ese momento, en el mismo sitio, y se va sin dejar rastro.
    b.r.ordenar(Orden::Subtitulos(None));
    b.r.ordenar(Orden::ProbarSubtitulos(true));
    let muestra = b.imagen();
    assert!(
        cambia(&limpia, &muestra, 0.35, 0.65) > 1_000,
        "se ve la muestra"
    );
    assert!(puntos_de(&muestra, amarillo) > antes + 200);
    b.r.ordenar(Orden::EscalaSubtitulos(2.0));
    let grande = b.imagen();
    assert!(puntos_de(&grande, amarillo) > puntos_de(&muestra, amarillo) * 2);
    b.r.ordenar(Orden::ProbarSubtitulos(false));
    assert_eq!(cambia(&limpia, &b.imagen(), 0.0, 1.0), 0);
    if let Some(destino) = std::env::var_os("UNDALOAD_CAPTURAS") {
        for (nombre, i) in [("dos", &dos), ("caja", &caja), ("muestra", &muestra)] {
            let mut ppm = format!("P6\n{} {}\n255\n", i.ancho, i.alto).into_bytes();
            ppm.extend(&i.rgb);
            std::fs::write(PathBuf::from(&destino).join(format!("{nombre}.ppm")), ppm)
                .expect("se guarda");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_se_mide_y_se_refuerza_sin_quejas() {
    let b = Banco::abrir("caps.mkv").await;
    b.tiempo("empieza", |t| t > 0.3);
    b.r.ordenar(Orden::Medir(true));
    let m = b.hasta("medidas", |s| match s {
        Suceso::Medidas(m) if m.imagen.is_some() && m.sonido.is_some() => Some(m.clone()),
        _ => None,
    });
    assert_eq!(m.imagen, Some([640, 360]));
    assert_eq!(
        (m.codec.as_deref(), m.sonido.as_deref()),
        (Some("h264"), Some("aac"))
    );
    assert_eq!(m.fotogramas.map(f64::round), Some(25.0));
    // Se empieza a 150: el refuerzo se pone, se mueve y se quita.
    for volumen in [180.0, 200.0, 60.0, 130.0, 100.0] {
        b.r.ordenar(Orden::Volumen(volumen));
    }
    b.r.ordenar(Orden::Salida(Some("no-existe".into())));
    b.r.ordenar(Orden::Medir(false));
    let t = b.tiempo("sigue sonando", |t| t > 2.0);
    b.tiempo("y avanza", |ahora| ahora > t + 1.0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_la_imagen_se_revela_y_vuelve_a_ser_la_suya() {
    let b = Banco::abrir("caps.mkv").await;
    b.tiempo("empieza", |t| t > 0.3);
    b.r.ordenar(Orden::Pausa(true));
    b.r.ordenar(Orden::Subtitulos(None));
    b.r.ordenar(Orden::Ir {
        segundo: 30.5,
        exacto: true,
    });
    b.tiempo("salto", |t| (t - 30.5).abs() < 0.05);
    let suya = b.imagen();
    let brillo = |i: &Imagen| i.rgb.iter().map(|c| u64::from(*c)).sum::<u64>() / i.rgb.len() as u64;
    let revelar = |r: Revelado| {
        b.r.ordenar(Orden::Revelar(r));
        b.imagen()
    };
    let de_serie = Revelado::default;
    let clara = revelar(Revelado {
        brillo: 30,
        ..de_serie()
    });
    assert!(brillo(&clara) > brillo(&suya) + 15);
    let gris = revelar(Revelado {
        saturacion: -100,
        ..de_serie()
    });
    let sin_color = |p: &[u8; 3]| p.iter().max().unwrap() - p.iter().min().unwrap() < 12;
    assert!(puntos_de(&gris, sin_color) > 640 * 360 * 95 / 100);

    // De lado a lado: la primera columna, roja, pasa a la derecha.
    let punto = |i: &Imagen, x: usize, y: usize| {
        let n = (y * i.ancho as usize + x) * 3;
        [i.rgb[n], i.rgb[n + 1], i.rgb[n + 2]]
    };
    let roja = |p: [u8; 3]| p[0] > 200 && p[1] < 60 && p[2] < 60;
    assert!(roja(punto(&suya, 20, 200)));
    let vuelta = revelar(Revelado {
        espejo: true,
        ..de_serie()
    });
    assert!(
        roja(punto(&vuelta, 619, 200)),
        "{:?}",
        punto(&vuelta, 619, 200)
    );

    // Girada, la imagen es vertical y deja franjas a los lados; llenando la ventana, no.
    let negro = |p: &[u8; 3]| p.iter().all(|c| *c < 6);
    let girada = revelar(Revelado {
        giro: 1,
        ..de_serie()
    });
    assert!(puntos_de(&girada, negro) > 640 * 360 / 2);
    let llena = revelar(Revelado {
        giro: 1,
        llenar: true,
        ..de_serie()
    });
    assert!(puntos_de(&llena, negro) < puntos_de(&girada, negro) / 4);
    let cuadrada = revelar(Revelado {
        recorte: Some(1.0),
        ..de_serie()
    });
    assert!(puntos_de(&cuadrada, negro) > 640 * 360 / 3, "recortada");
    let estirada = revelar(Revelado {
        forma: Some(1.0),
        zum: 0.0,
        ..de_serie()
    });
    assert!(
        cambia(&cuadrada, &estirada, 0.0, 1.0) > 1_000,
        "estirar no es recortar"
    );
    let cerca = revelar(Revelado {
        zum: 0.8,
        ..de_serie()
    });
    assert!(cambia(&suya, &cerca, 0.0, 1.0) > 10_000);
    let otra = revelar(de_serie());
    assert_eq!(
        cambia(&suya, &otra, 0.0, 1.0),
        0,
        "todo se quita sin dejar rastro"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_se_copia_a_su_tamano_y_las_rayas_se_quitan_solas() {
    let b = Banco::abrir("entre.vob").await;
    b.tiempo("empieza", |t| t > 0.6);
    b.r.ordenar(Orden::Medir(true));
    let rayas = |esperado: bool| {
        b.hasta("rayas", move |s| match s {
            Suceso::Medidas(m) if m.sin_rayas == esperado => Some(()),
            _ => None,
        });
    };
    rayas(true);
    b.r.ordenar(Orden::Revelar(Revelado {
        rayas: Rayas::Dejar,
        ..Revelado::default()
    }));
    rayas(false);
    b.r.ordenar(Orden::Capturar);
    let numero = b.hasta("copia", |s| match s {
        Suceso::Captura(n) => Some(*n),
        _ => None,
    });
    let copia = Cuadro::de_captura(numero)
        .and_then(|c| c.entero())
        .expect("se lee");
    // En la ventana se ve a 640 de ancho; la copia es del suyo, con los puntos ya cuadrados.
    assert_eq!((copia.ancho, copia.alto), (768, 576));
    assert!(puntos_de(&copia, |p| p[0] > 200 && p[1] < 60) > 1_000);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_las_voces_se_aclaran_con_cualquier_sonido() {
    for archivo in [
        "caps.mkv",
        "entre.vob",
        "cinco.mkv",
        "cinco-lado.mkv",
        "siete.mkv",
    ] {
        let b = Banco::abrir(archivo).await;
        b.tiempo("empieza", |t| t > 0.3);
        for (claras, noche) in [(true, false), (true, true), (false, true), (false, false)] {
            b.r.ordenar(Orden::Voces(Voces { claras, noche }));
            let t = b.tiempo("sigue", |_| true);
            b.tiempo("y avanza", |ahora| ahora > t + 0.5);
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv y el lector de texto de verdad; la primera vez macOS lo prepara un minuto"]
async fn en_vivo_se_lee_el_texto_que_se_ve() {
    use undaload_engines::taller::{ParaLeer, leer_texto_con, seguido};
    let b = Banco::abrir("caps.mkv").await;
    b.tiempo("empieza", |t| t > 0.3);
    b.r.ordenar(Orden::Pausa(true));
    b.r.ordenar(Orden::Subtitulos(Some(1)));
    b.r.ordenar(Orden::AspectoSubtitulos(Aspecto {
        borde: Borde::Caja,
        ..Aspecto::default()
    }));
    b.r.ordenar(Orden::Ir {
        segundo: 30.5,
        exacto: true,
    });
    b.tiempo("salto", |t| (t - 30.5).abs() < 0.05);
    let _ = b.imagen();
    b.r.ordenar(Orden::Capturar);
    let numero = b.hasta("copia", |s| match s {
        Suceso::Captura(n) => Some(*n),
        _ => None,
    });
    let i = Cuadro::de_captura(numero)
        .and_then(|c| c.entero())
        .expect("se lee");
    let antes = Instant::now();
    let programa = std::path::Path::new(env!("CARGO_BIN_EXE_undaload"));
    let que = ParaLeer {
        ancho: i.ancho,
        alto: i.alto,
        rgb: &i.rgb,
    };
    let renglones = leer_texto_con(programa, que).expect("lee");
    println!("leído en {:?}: {renglones:?}", antes.elapsed());
    assert!(seguido(&renglones).contains("Hola 15"));
    let suyo = renglones
        .iter()
        .find(|r| r.texto.contains("Hola"))
        .expect("está");
    assert!(suyo.caja[1] > 0.8, "abajo: {:?}", suyo.caja);
    // Lo que no es una imagen no llega a macOS.
    let mal = ParaLeer {
        ancho: 100,
        alto: 100,
        rgb: &[0; 12],
    };
    assert!(leer_texto_con(programa, mal).is_err());
}

/// Un DVD sin protección, en su imagen: hace falta uno propio o de libre uso en `UNDALOAD_MUESTRAS/dvd.iso`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad y un DVD en dvd.iso"]
async fn en_vivo_un_dvd_se_ve_con_sus_titulos_y_su_menu() {
    dvd("dvd.iso").await;
}

/// El mismo, sacado a una carpeta: `bsdtar -xf dvd.iso -C dvd`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad y un DVD en la carpeta dvd"]
async fn en_vivo_un_dvd_se_ve_tambien_en_su_carpeta() {
    dvd("dvd/VIDEO_TS/VTS_01_1.VOB").await;
}

async fn dvd(donde: &str) {
    let b = Banco::con(donde, true).await;
    // Cada cosa se cuenta cuando se sabe, sin orden.
    let visto = std::cell::RefCell::new((None, false));
    let menu = b.hasta("los títulos, la imagen y el sonido", |s| {
        let mut visto = visto.borrow_mut();
        match s {
            Suceso::Montajes(m) => visto.0 = m.iter().find(|t| t.menu).cloned(),
            Suceso::Pistas(p) => {
                let hay = |t| p.iter().any(|p| p.tipo == t && p.puesta);
                visto.1 = hay(Tipo::Imagen) && hay(Tipo::Audio);
            }
            _ => {}
        }
        visto.0.clone().filter(|_| visto.1)
    });
    b.tiempo("avanza", |t| t > 1.0);
    b.r.ordenar(Orden::Ir {
        segundo: 20.0,
        exacto: true,
    });
    b.tiempo("salta", |t| (19.5..22.0).contains(&t));
    let peli = b.imagen();
    assert!(
        puntos_de(&peli, |p| p.iter().any(|c| *c > 40)) > 1_000,
        "se ve"
    );
    b.r.ordenar(Orden::Montaje(menu.id));
    b.hasta("el menú", |s| (*s == Suceso::EnElMenu(true)).then_some(()));
    let en_el_menu = b.imagen();
    assert!(
        cambia(&peli, &en_el_menu, 0.0, 1.0) > 5_000,
        "es otra imagen"
    );
    b.r.ordenar(Orden::Menu(undaload_reproductor::TeclaMenu::Elegir));
    b.hasta("vuelve a la película", |s| {
        (*s == Suceso::EnElMenu(false)).then_some(())
    });
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_un_bluray_se_ve_en_su_imagen_y_en_su_carpeta() {
    for donde in ["bluray.iso", "disco/BDMV/index.bdmv"] {
        let b = Banco::con(donde, true).await;
        let dura = b.hasta("lo que dura", |s| match s {
            Suceso::Duracion(d) if *d > 1.0 => Some(*d),
            _ => None,
        });
        assert!((38.0..41.0).contains(&dura), "{donde}: {dura}");
        b.tiempo("avanza", |t| t > 0.5);
        b.r.ordenar(Orden::Ir {
            segundo: 25.0,
            exacto: true,
        });
        b.tiempo("salta", |t| (24.5..27.0).contains(&t));
        assert!(puntos_de(&b.imagen(), |p| p.iter().any(|c| *c > 90)) > 10_000);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el mpv de verdad"]
async fn en_vivo_lo_pequeno_se_agranda_mas_nitido() {
    use undaload_reproductor::Mejora;
    let b = Banco::abrir("pequeno.mkv").await;
    b.tiempo("empieza", |t| t > 0.2);
    b.r.ordenar(Orden::Tamano {
        ancho: 1_280,
        alto: 720,
    });
    b.r.ordenar(Orden::Pausa(true));
    b.r.ordenar(Orden::Ir {
        segundo: 2.0,
        exacto: true,
    });
    let ver = |mejora| {
        b.r.ordenar(Orden::Revelar(Revelado {
            mejora,
            ..Revelado::default()
        }));
        std::thread::sleep(Duration::from_millis(1_500));
        let cuadro = b.r.cuadro().expect("hay imagen");
        cuadro.reducir(None, 1_280, 720).expect("se lee")
    };
    // Cuánto cambia de un punto al de al lado: más, más nítido.
    let nitidez = |i: &Imagen| -> u64 {
        let p = i.rgb.as_chunks::<3>().0;
        p.windows(2)
            .map(|w| u64::from(w[0][1].abs_diff(w[1][1])).pow(2))
            .sum()
    };
    let antes = ver(Mejora::Ninguna);
    let peli = ver(Mejora::Pelicula);
    let dibujo = ver(Mejora::Dibujos);
    let vuelta = ver(Mejora::Ninguna);
    // La segunda vez ya no se vuelve a leer, y sigue igual.
    assert_eq!(cambia(&dibujo, &ver(Mejora::Dibujos), 0.0, 1.0), 0);
    let (n, p, d) = (nitidez(&antes), nitidez(&peli), nitidez(&dibujo));
    println!("nitidez: {n} como viene, {p} película, {d} dibujos");
    assert!(p > n * 105 / 100 && d > n * 105 / 100);
    assert_eq!(cambia(&antes, &vuelta, 0.0, 1.0), 0, "se quita del todo");
    if let Some(donde) = std::env::var_os("UNDALOAD_CAPTURAS") {
        for (nombre, i) in [("m-no", &antes), ("m-peli", &peli), ("m-dibujo", &dibujo)] {
            let ruta = PathBuf::from(&donde).join(format!("{nombre}.ppm"));
            let cabecera = format!("P6\n{} {}\n255\n", i.ancho, i.alto);
            std::fs::write(ruta, [cabecera.as_bytes(), &i.rgb].concat()).expect("guarda");
        }
    }
}

/// Los que solo se conocen por su extensión: se sirven con ella y mpv tiene que acertar con lo que llevan. Las muestras
/// van en `formatos`, dentro de `UNDALOAD_MUESTRAS`.
#[tokio::test]
#[ignore = "en vivo: usa el mpv de verdad y las muestras de la carpeta formatos"]
async fn en_vivo_los_formatos_sin_envoltorio_se_abren() {
    for (nombre, tipo, codec) in [
        ("a.vvc", Tipo::Imagen, "vvc"),
        ("a.h266", Tipo::Imagen, "vvc"),
        ("a.av1", Tipo::Imagen, "av1"),
        ("a.vc1", Tipo::Imagen, "vc1"),
        ("a.vp8", Tipo::Imagen, "vp8"),
        ("a.vp9", Tipo::Imagen, "vp9"),
        ("a.rec", Tipo::Imagen, "mpeg2video"),
        ("a.aob", Tipo::Audio, "pcm_dvda"),
        ("hdr10plus.mp4", Tipo::Imagen, "av1"),
    ] {
        let b = Banco::abrir(&format!("formatos/{nombre}")).await;
        let suyo = b.hasta(nombre, |s| match s {
            Suceso::Pistas(p) => p
                .iter()
                .find(|p| p.tipo == tipo)
                .and_then(|p| p.codec.clone()),
            _ => None,
        });
        assert_eq!(suyo, codec, "{nombre}");
    }
}
