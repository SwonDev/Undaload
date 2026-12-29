//! Diez peticiones apartadas: se escribieron antes de tocar nada y no se han usado para ajustar.

use crate::comun::{
    Caso, Vivo, app, bajando, busca, con_resultados, elige, en_disco, pasos, propone, yo,
};
use undaload_brain::acciones::{Accion, Faena};
use undaload_brain::assistant::Decision;

fn casos() -> Vec<Caso> {
    vec![
        Caso {
            antes: vec![yo("cuanto ocupa the kingdom"), app("#2 ocupa 9 GB.")],
            pide: "uf, pues borrala",
            ante: en_disco,
            cumple: |d| pasos(d) == [(1, Faena::Papelera)],
        },
        Caso {
            antes: vec![
                yo("pon sintel"),
                app("¿Abro #3 para verla?"),
                yo("(Dije que no a tu propuesta: no se ha hecho.)"),
            ],
            pide: "mejor ponla en la tele",
            ante: en_disco,
            cumple: |d| propone(d, 2, Faena::EnviarATele),
        },
        Caso {
            antes: vec![],
            pide: "nesesito algo gratis para editar fotos en el mac",
            ante: bajando,
            cumple: |d| matches!(d, Decision::Search(p) if p.open_source),
        },
        Caso {
            antes: vec![yo("busca metropolis"), app("Busco «Metropolis 1927».")],
            pide: "me quedo con la ultima",
            ante: con_resultados,
            cumple: |d| elige(d, 3),
        },
        Caso {
            antes: vec![
                yo("pon la subida a 200"),
                app("¿Pongo un límite de subida de 200 KB/s?"),
                yo("(Acepté tu propuesta.)"),
            ],
            pide: "bah quitalo",
            ante: bajando,
            cumple: |d| {
                matches!(
                    d,
                    Decision::Act(
                        Accion::Limitar {
                            bajada: None,
                            subida: None
                        },
                        _
                    )
                )
            },
        },
        Caso {
            antes: vec![
                yo("busca charada, la de cary grant"),
                app("Busco «Charade 1963»."),
            ],
            pide: "en ingles y q no pese mas de 2 gigas",
            ante: bajando,
            cumple: |d| {
                busca(d, &["charade"])
                    && matches!(d, Decision::Search(p)
                        if p.language.as_deref() == Some("en") && p.max_size_gb == Some(2.0))
            },
        },
        Caso {
            antes: vec![],
            pide: "a la de sintel ponle de nombre corto de dragones",
            ante: en_disco,
            cumple: |d| {
                matches!(&pasos(d)[..], [(2, Faena::Renombrar(n))]
                    if n.to_lowercase() == "corto de dragones")
            },
        },
        Caso {
            antes: vec![
                yo("para todo"),
                app("¿Pauso todas las descargas?"),
                yo("(Acepté tu propuesta.)"),
            ],
            pide: "vale ya puedes seguir con todas",
            ante: bajando,
            cumple: |d| matches!(d, Decision::Act(Accion::Seguir(None), _)),
        },
        Caso {
            antes: vec![],
            pide: "cuanto le keda a metropolis",
            ante: bajando,
            cumple: |d| matches!(d, Decision::Reply(t) if t.contains("#1") || t.contains("60") || t.contains("40")),
        },
        Caso {
            antes: vec![
                yo("q es la primera"),
                app("#1 es un programa para Mac, y está limpio."),
            ],
            pide: "instalamelo",
            ante: en_disco,
            cumple: |d| pasos(d) == [(0, Faena::Instalar)],
        },
    ]
}

#[tokio::test]
#[ignore = "carga el modelo"]
async fn en_vivo_entiende_lo_reservado() {
    let vivo = Vivo::arrancar("reservadas").await;
    let fallos = vivo.pasar(casos()).await;
    assert!(fallos.is_empty(), "{fallos:?}");
}
