use std::path::Path;

use super::*;
use crate::biblioteca::Lectura;

const BASE: &str = "/yo/Undaload";

fn fichas(rutas: &[&str]) -> Vec<Ficha> {
    let raices = [PathBuf::from(BASE)];
    let elemento = |(r, id): (&&str, i64)| Elemento {
        id,
        ruta: Path::new(BASE).join(r),
        ..Elemento::default()
    };
    rutas
        .iter()
        .zip(1..)
        .map(elemento)
        .map(|e| {
            let l = Lectura::de(&e.ruta, false, &raices);
            Ficha::nueva(e, l)
        })
        .collect()
}

fn van(fichas: &[Ficha]) -> Vec<i64> {
    a_adultos(fichas, &[PathBuf::from(BASE)])
}

fn van_de(rutas: &[&str]) -> Vec<i64> {
    van(&fichas(rutas))
}

/// Quien sale o el estudio, escrito como se escriba.
#[test]
fn con_quien_sale_o_su_estudio_van_a_adultos() {
    let ya = "Adultos/[Estudio Marejada] Nadia Farol - Una tarde.mp4";
    for llega in [
        "Nadia Farol - Pleasure Curves.wmv",
        "nadia farol - otra tarde.mp4",
        "Nadia_Farol_-_Otra_Tarde.mp4",
        "Películas/Berta Quilla & Nadia Farol - Dos tardes.mkv",
        "[Estudio Marejada] Una noche cualquiera.mp4",
        "[Estudio Marejada] Berta Quilla - En casa/video.mp4",
    ] {
        assert_eq!(van_de(&[ya, llega]), [2], "{llega}");
    }
    // También por el nombre de uno que está en otra carpeta.
    let ya = "Nadia Farol - Horny Stepmom.mp4";
    assert_eq!(van_de(&[ya, "Nadia Farol - Lunes.mp4"]), [2]);
}

/// Una palabra, unas palabras corrientes o el mismo título no bastan.
#[test]
fn lo_corriente_no_basta() {
    for (ya, llega) in [
        ("Adultos/Nadia - Una tarde.mp4", "Nadia - Mi cumpleaños.mp4"),
        (
            "Adultos/Full Movie - Una tarde.mp4",
            "Full Movie - Faros.mp4",
        ),
        (
            "Adultos/[Dual Audio] Una tarde.mp4",
            "[Dual Audio] Faros.mkv",
        ),
        (
            "Adultos/Nadia Farol - Una tarde.mp4",
            "Berta Quilla - Una tarde.mp4",
        ),
        (
            "Adultos/Nadia Farol - Una tarde.mp4",
            "Una tarde con Nadia Farol.mp4",
        ),
        ("Adultos/una casa - tarde.mp4", "Una Casa - Tarde.mp4"),
        // Una parodia lleva el nombre de lo que imita.
        (
            "Adultos/Capitana Marea - A Porn Parody.mp4",
            "Capitana Marea - El viaje.mkv",
        ),
        // Una película publicada, con su año.
        (
            "Adultos/Nadia Farol - Una tarde.mp4",
            "Nadia Farol - El viaje (1977).mkv",
        ),
    ] {
        assert!(van_de(&[ya, llega]).is_empty(), "{ya} / {llega}");
    }
    // Con el año, sí si coinciden quien sale y el estudio.
    let ya = "Adultos/[Estudio Marejada] Nadia Farol - Una tarde.mp4";
    let llega = "[Estudio Marejada] Nadia Farol - El viaje (2019).mkv";
    assert_eq!(van_de(&[ya, llega]), [2]);
}

/// Si ese nombre es también el de quien canta o el de una serie, no dice nada de nadie.
#[test]
fn un_nombre_que_tambien_es_de_otra_cosa_no_cuenta() {
    let ya = "Adultos/Nadia Farol - Una tarde.mp4";
    let llega = "Nadia Farol - En directo.mp4";
    assert_eq!(van_de(&[ya, llega]), [2]);
    for otra in ["Nadia Farol - Mareas.mp3", "Nadia Farol - S01E02.mkv"] {
        assert!(van_de(&[ya, llega, otra]).is_empty(), "{otra}");
    }
}

/// Lo que la persona saca no vuelve, ni arrastra a los de su nombre; y lo deducido no lleva a otros.
#[test]
fn lo_que_dice_la_persona_manda() {
    let mut f = fichas(&[
        "Adultos/Nadia Farol - Una tarde.mp4",
        "Nadia Farol - Lunes.mp4",
        "Nadia Farol - Martes.mp4",
    ]);
    assert_eq!(van(&f), [2, 3]);
    f[1].e.adulto = Some(false);
    assert!(van(&f).is_empty());

    let mut f = fichas(&[
        "Nadia Farol & Berta Quilla - Lunes.mp4",
        "Berta Quilla - Martes.mp4",
    ]);
    (f[0].e.adulto, f[0].adulta) = (Some(true), true);
    assert_eq!(van(&f), [2], "lo ha dicho la persona");
    f[0].e.adulto_deducido = true;
    assert!(van(&f).is_empty());
}

/// Va en el hilo de la Biblioteca, cada vez que cambia algo.
#[test]
fn con_diez_mil_archivos_no_se_nota() {
    let rutas: Vec<String> = (0..10_000)
        .map(|i| match i % 10 {
            0 => format!("Adultos/Nadia Farol{} - Tarde {i}.mp4", "a".repeat(i % 7)),
            _ => format!("Berta Quilla - Paseo {i}.mp4"),
        })
        .collect();
    let rutas: Vec<&str> = rutas.iter().map(String::as_str).collect();
    let f = fichas(&rutas);
    let reloj = std::time::Instant::now();
    assert!(van(&f).is_empty());
    println!("{:?}", reloj.elapsed());
    // Sin optimizar y con el Mac ocupado: solo caza que deje de ser proporcional.
    assert!(reloj.elapsed() < std::time::Duration::from_secs(4));
}
