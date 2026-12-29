//! Cuánto tarda en decidir: recién cargado, en caliente, dormido y con la petición que se atascó.

use std::time::{Duration, Instant};

use undaload_brain::acciones::Situacion;
use undaload_brain::agente::cerebro::{Cerebro as _, Con, Dicho, Modelo};
use undaload_brain::agente::orden::Ademas;
use undaload_brain::assistant::MachineFacts;
use undaload_brain::client::ChatClient;
use undaload_brain::eleccion;
use undaload_brain::instalador::{Eleccion, Lugares, MODELO};
use undaload_brain::memoria::reservada;
use undaload_brain::servidor::{EnDisco, Servidor};

use crate::comun::{Vivo, bajando, en_disco};

/// El motor suelta la memoria a los diez minutos sin preguntas.
const HASTA_DORMIRSE: Duration = Duration::from_secs(640);

#[tokio::test]
#[ignore = "carga el modelo"]
async fn en_vivo_cuanto_tarda() {
    let mut vivo = Vivo::arrancar("tiempos").await;
    println!("— recién cargado y dos en caliente");
    for pide in ["pausa metrópolis", "sigue con sintel", "pausa metrópolis"] {
        vivo.decide(&[], pide, &bajando()).await;
    }
    println!("— la que se atascó");
    for _ in 0..10 {
        vivo.decide(&[], "llámala Sintel en 4K, a sintel", &en_disco())
            .await;
    }
    println!("— se deja a medias y se pregunta otra cosa");
    vivo.limitar(Some(Duration::from_millis(300)));
    vivo.decide(&[], "hola, ¿qué sabes hacer?", &bajando())
        .await;
    vivo.limitar(None);
    vivo.decide(&[], "pausa metrópolis", &bajando()).await;
    if std::env::var_os("UNDALOAD_DORMIR").is_some() {
        tokio::time::sleep(HASTA_DORMIRSE).await;
        println!("— tras dormirse y otra en caliente");
        for pide in ["pausa metrópolis", "sigue con sintel"] {
            vivo.decide(&[], pide, &bajando()).await;
        }
    }
    for linea in vivo.apuntes() {
        println!("{linea}");
    }
}

/// El mismo modelo con menos memoria, leyendo más del disco: lo que tarda en cargar, en decidir, en escribir y en un
/// paso de una tarea. `UNDALOAD_TOPES` son los topes, en GiB. No se carga nada que pase del techo del gestor.
#[tokio::test]
#[ignore = "carga el modelo"]
async fn en_vivo_con_menos_memoria() {
    const TECHO: f64 = 19.5;
    let topes = std::env::var("UNDALOAD_TOPES").unwrap_or_else(|_| "13,12,11".to_owned());
    let equipo = MachineFacts::probe();
    for tope in topes
        .split(',')
        .filter_map(|t| t.trim().parse::<f64>().ok())
    {
        let datos =
            std::env::temp_dir().join(format!("undaload-tope-{tope}-{}", std::process::id()));
        let lugares = Lugares::del_usuario(&datos);
        let entera = lugares
            .instalada(&equipo, Eleccion::default())
            .expect("modelo y motor en disco");
        let ajuste = eleccion::con_tope(&equipo, &entera.ajuste, tope * 1024.0).expect("cabe");
        let instalacion = lugares.con_ajuste(ajuste).expect("está entera");
        // La del anterior tarda en volver.
        let mut antes = reservada().expect("se mide");
        for _ in 0..30 {
            if antes + tope + 1.0 <= TECHO {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            antes = reservada().expect("se mide");
        }
        let e = eleccion::estimar(&equipo, &ajuste);
        println!("— tope {tope} GiB · {ajuste:?} · {e:?} · reservada antes {antes:.2}");
        if antes + tope + 1.0 > TECHO {
            println!("no se carga: pasaría de {TECHO}");
            continue;
        }
        let inicio = Instant::now();
        let servidor = Servidor::arrancar(&instalacion, &equipo, &lugares.propia, EnDisco::DePaso)
            .await
            .expect("arranca");
        println!(
            "cargado en {} ms · reservada {:.2}",
            inicio.elapsed().as_millis(),
            reservada().unwrap_or(0.0)
        );
        let vivo = Vivo::sobre(&servidor);
        for pide in [
            "Un juego para mi Mac",
            "algo parecido a Blade Runner",
            "pausa metrópolis",
            "sube un poco el límite de bajada de sintel",
            "¿por qué va tan lenta la de metrópolis?",
        ] {
            vivo.decide(&[], pide, &bajando()).await;
        }
        vivo.decide(&[], "¿qué sabes hacer?", &Situacion::default())
            .await;
        let modelo = Modelo {
            cliente: ChatClient::new()
                .with_base(&format!("{}/v1", servidor.base()))
                .with_key(servidor.clave()),
            nombre: MODELO.to_owned(),
            razona: None,
        };
        for (que, con) in [
            (
                "ponme al día la serie que sigo y luego dime qué falta",
                Con::Herramientas(Ademas::default()),
            ),
            (
                "busca subtítulos para lo último que bajé",
                Con::Herramientas(Ademas::default()),
            ),
            ("Cuenta en doce frases cómo se rodó Nosferatu.", Con::Nada),
        ] {
            let inicio = Instant::now();
            let dicho = modelo
                .contestar(
                    undaload_brain::agente::bucle::SISTEMA,
                    &[Dicho::Persona(que.to_owned())],
                    con,
                    &|_| {},
                )
                .await;
            let como = dicho.map(|c| (c.llamadas.len(), c.texto.len()));
            println!(
                "paso: {que:60} {:>6} ms {como:?}",
                inicio.elapsed().as_millis()
            );
        }
        println!(
            "velocidad {:?} · reservada {:.2}",
            servidor.velocidad(),
            reservada().unwrap_or(0.0)
        );
        let registro =
            std::fs::read_to_string(lugares.propia.join("motor.log")).unwrap_or_default();
        for linea in registro
            .lines()
            .filter(|l| l.contains("Done ·") || l.contains("xpert") || l.contains("emory"))
        {
            println!("  {linea}");
        }
        drop(vivo);
        drop(servidor);
        tokio::time::sleep(Duration::from_secs(4)).await;
        let _ = std::fs::remove_dir_all(&datos);
    }
}
