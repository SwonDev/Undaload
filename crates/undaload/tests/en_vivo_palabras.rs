//! Pasar a texto lo que se dice, buscar dónde empieza cada frase y traducir, con macOS y el conversor de verdad. No usa
//! la red: los idiomas tienen que estar ya puestos en este Mac.
//!
//! ```sh
//! scripts/piezas.sh /tmp/piezas
//! UNDALOAD_LENGUA=/tmp/piezas/MacOS/undaload-lengua UNDALOAD_PRUEBA_DATOS=/tmp/x UNDALOAD_MUESTRAS=/tmp/m \
//!   cargo test -p undaload --test en_vivo_palabras -- --ignored
//! ```
//!
//! En `UNDALOAD_MUESTRAS` tienen que estar `hablado.mkv` y `hablado.srt`: los hace `scripts/muestras-de-video.sh`.

use undaload_encierro as _;

use std::cell::Cell;
use std::path::PathBuf;

use undaload_engines::componentes::GestorComponentes;
use undaload_engines::frases::{self, Donde};
use undaload_engines::lengua::{Lengua, NoTraduce, en_srt};

fn de(variable: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("falta {variable}")))
}

async fn conversor() -> PathBuf {
    let gestor = GestorComponentes::nuevo(de("UNDALOAD_PRUEBA_DATOS")).solo_en_carpeta(true);
    gestor
        .asegurar_conversor(&|_, _| {})
        .await
        .expect("conversor")
}

/// Cuándo empieza y qué dice cada una de las de la muestra.
fn las_de_verdad() -> Vec<(f64, String)> {
    let texto = std::fs::read_to_string(de("UNDALOAD_MUESTRAS").join("hablado.srt")).expect("srt");
    texto
        .split("\n\n")
        .filter_map(|b| {
            let mut lineas = b.lines().skip(1);
            let hora = lineas.next()?.split(" --> ").next()?.replace(',', ".");
            let segundos = hora
                .split(':')
                .fold(0.0, |t, p| t * 60.0 + p.parse::<f64>().unwrap_or(0.0));
            Some((segundos, lineas.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

fn llanas(texto: &str) -> Vec<String> {
    texto
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa lo que oye macOS"]
async fn en_vivo_saca_los_subtitulos_de_lo_que_se_dice() {
    let lengua = Lengua::en(de("UNDALOAD_LENGUA"));
    let hay = lengua.idiomas().await.expect("contesta");
    let suyo = hay
        .el_que_oye("es", &["es-ES".to_owned()])
        .expect("español");
    let va = Cell::new(0.0);
    let video = de("UNDALOAD_MUESTRAS").join("hablado.mkv");
    let empieza = std::time::Instant::now();
    let salen = lengua
        .escuchar(&conversor().await, &video, None, suyo, |t| va.set(t))
        .await
        .expect("oye");
    println!("{:?}\n{}", empieza.elapsed(), en_srt(&salen));
    assert!(va.get() > 0.0, "cuenta por dónde va");
    let verdad = las_de_verdad();
    let (dicho, oido): (Vec<String>, Vec<String>) = (
        verdad.iter().flat_map(|(_, t)| llanas(t)).collect(),
        salen.iter().flat_map(|f| llanas(&f.texto)).collect(),
    );
    let bien = dicho.iter().filter(|p| oido.contains(p)).count();
    assert!(
        bien * 10 >= dicho.len() * 8,
        "{bien} de {}: {oido:?}",
        dicho.len()
    );
    // Y a su hora: casi todas empiezan donde empieza alguna de las de verdad.
    let a_su_hora = salen
        .iter()
        .filter(|f| verdad.iter().any(|(t, _)| (t - f.de).abs() < 0.7))
        .count();
    assert!(
        a_su_hora * 10 >= salen.len() * 7,
        "{a_su_hora} de {}",
        salen.len()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa el conversor de verdad"]
async fn en_vivo_encuentra_donde_empieza_cada_frase() {
    let video = de("UNDALOAD_MUESTRAS").join("hablado.mkv");
    let ffmpeg = conversor().await;
    let verdad = las_de_verdad();
    let mut bien = 0;
    for (t, dice) in verdad.iter().skip(1).take(6) {
        let oidas = frases::escuchar(&ffmpeg, &video, t - 0.9, true)
            .await
            .expect("oye");
        match oidas.desde(t - 0.9, true) {
            Donde::En(x) if (x - t).abs() < 0.6 => bien += 1,
            otra => println!("{t} «{dice}»: {otra:?}"),
        }
    }
    assert!(bien >= 4, "{bien} de 6");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "en vivo: usa lo que traduce macOS"]
async fn en_vivo_traduce_y_dice_por_que_no() {
    let lengua = Lengua::en(de("UNDALOAD_LENGUA"));
    let texto = "It was a dark night, and nobody was at the lighthouse.";
    let sale = lengua.traducir(texto, "es", None).await.expect("traduce");
    println!("{sale:?}");
    assert_eq!(sale.de, "en");
    assert!(sale.texto.to_lowercase().contains("faro"), "{sale:?}");
    let corta = lengua
        .traducir("whale", "es", Some("en"))
        .await
        .expect("traduce");
    assert_eq!(corta.texto.to_lowercase(), "ballena");
    let igual = lengua
        .traducir("Era una noche muy oscura en el faro.", "es", None)
        .await;
    assert_eq!(igual, Err(NoTraduce::Igual));
}
