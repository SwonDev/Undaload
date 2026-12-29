//! Peticiones como las diría cualquiera: con faltas, a medias y encadenadas con lo anterior.
//!
//! Las reservadas están en `reservadas.rs`: se escribieron a la vez que estas y no se miran al ajustar.

use crate::comun::{
    Caso, Vivo, app, bajando, busca, con_resultados, elige, en_disco, pasos, propone, yo,
};
use undaload_brain::acciones::{Accion, Faena};
use undaload_brain::assistant::Decision;

pub fn casos() -> Vec<Caso> {
    vec![
        Caso {
            antes: vec![
                yo("pausa la primera"),
                app("¿Pauso #1?"),
                yo("(Acepté tu propuesta.)"),
            ],
            pide: "y aora la segunda",
            ante: bajando,
            cumple: |d| matches!(d, Decision::Act(Accion::Pausar(Some(1)), _)),
        },
        Caso {
            antes: vec![
                yo("para una de las dos"),
                app("¿Pauso #1?"),
                yo("(No he contestado a tu propuesta: no se ha hecho.)"),
            ],
            pide: "esa no, la otra",
            ante: bajando,
            cumple: |d| matches!(d, Decision::Act(Accion::Pausar(Some(1)), _)),
        },
        Caso {
            antes: vec![
                yo("bajame nosferatu la de 1922"),
                app("Busco «Nosferatu 1922»."),
            ],
            pide: "mejor en español",
            ante: bajando,
            cumple: |d| {
                busca(d, &["nosferatu"])
                    && matches!(d, Decision::Search(p) if p.language.as_deref() == Some("es"))
            },
        },
        Caso {
            antes: vec![],
            pide: "kiero ver sintel",
            ante: en_disco,
            cumple: |d| propone(d, 2, Faena::Ver),
        },
        Caso {
            antes: vec![],
            pide: "vajame la peli del perro ese q espera a su amo en la estacion",
            ante: bajando,
            cumple: |d| busca(d, &["hachi"]),
        },
        Caso {
            antes: vec![yo("busca nosferatu"), app("Busco «Nosferatu 1922».")],
            pide: "bajame la segunda",
            ante: con_resultados,
            cumple: |d| elige(d, 1),
        },
        Caso {
            antes: vec![],
            pide: "para la q va al 40",
            ante: bajando,
            cumple: |d| matches!(d, Decision::Act(Accion::Pausar(Some(0)), _)),
        },
        Caso {
            antes: vec![
                yo("ke es la segunda"),
                app("#2 es un comprimido de 9 GB, ya terminado."),
            ],
            pide: "descomprimelo y dejamelo ordenadito",
            ante: en_disco,
            cumple: |d| pasos(d) == [(1, Faena::Descomprimir), (1, Faena::Ordenar)],
        },
        Caso {
            antes: vec![
                yo("busca big buck bunny en 4k"),
                app("Busco «Big Buck Bunny» 4K."),
            ],
            pide: "no, la de 1080",
            ante: bajando,
            cumple: |d| {
                busca(d, &["bunny"])
                    && matches!(d, Decision::Search(p)
                        if p.quality.as_ref().and_then(|q| q.resolution) == Some(1080))
            },
        },
        Caso {
            antes: vec![
                yo("comprueba los datos de sintel"),
                app("¿Compruebo que los datos de #2 están bien?"),
                yo("(No he contestado a tu propuesta: no se ha hecho.)"),
            ],
            pide: "¿ya lo as hecho?",
            ante: bajando,
            cumple: |d| {
                matches!(d, Decision::Reply(t) if {
                    let t = t.to_lowercase();
                    ["no ", "no,", "aún", "todavía"].iter().any(|n| t.contains(n))
                })
            },
        },
    ]
}

#[tokio::test]
#[ignore = "carga el modelo"]
async fn en_vivo_entiende_a_cualquiera() {
    let vivo = Vivo::arrancar("charla").await;
    let fallos = vivo.pasar(casos()).await;
    assert!(fallos.is_empty(), "{fallos:?}");
}
