//! Lo que dicen de sí mismas las canciones, ya leído por la música: la Biblioteca las llama igual que el reproductor.

use std::collections::HashMap;
use std::path::Path;

use undaload_engines::musica::{Cancion, Etiquetas};

use super::lectura::DeSi;
use super::{Clase, Ficha};
use crate::obra::{self, Vino};

/// Pone a cada canción su título, su artista y su disco. Las que no los dicen, con su nombre limpio.
pub(super) fn decir(fichas: &mut [Ficha], canciones: &[Cancion]) {
    let por_ruta: HashMap<&Path, &Cancion> = canciones
        .iter()
        .map(|c| (c.pieza.ruta.as_path(), c))
        .collect();
    let nada = Etiquetas::default();
    for f in fichas.iter_mut().filter(|f| f.l.clase == Clase::Musica) {
        let e = por_ruta
            .get(f.e.ruta.as_path())
            .map(|c| c.propio.sobre(c.e.as_ref().unwrap_or(&nada)))
            .unwrap_or_default();
        f.l.titulo = obra::de_archivo(&f.e.ruta, Vino::NoSeSabe, e.titulo.as_deref());
        let autor = e.quien().or_else(|| e.artista_album.clone());
        f.l.dice = Some(DeSi {
            titulo: e.titulo,
            autor,
            serie: e.album,
            numero: e.pista,
            año: e.ano,
            ..DeSi::default()
        });
        f.poner_llano();
    }
}

#[cfg(test)]
mod pruebas {
    use std::path::PathBuf;

    use undaload_engines::musica::{Cambios, Oida, Pieza};
    use undaload_engines::store::Elemento;

    use super::*;
    use crate::biblioteca::lectura::Lectura;

    fn ficha(ruta: &str) -> Ficha {
        let e = Elemento {
            ruta: ruta.into(),
            ..Elemento::default()
        };
        let l = Lectura::de(&e.ruta, false, &[PathBuf::from("/m")]);
        Ficha::nueva(e, l)
    }

    #[test]
    fn una_cancion_se_llama_como_en_el_reproductor() {
        let ruta = "/m/Música/musica-Kevin-MacLeod-Canon-in-D-Major.mp3";
        let mut suyas = vec![ficha(ruta), ficha("/m/Música/musica-Otra-Cosa-Suya.mp3")];
        let mut cancion = Cancion {
            pieza: Pieza {
                ruta: ruta.into(),
                ..Pieza::default()
            },
            e: Some(Etiquetas {
                titulo: Some("Canon in D Major".into()),
                artista: Some("Kevin MacLeod".into()),
                ..Etiquetas::default()
            }),
            propio: Cambios::default(),
            anadida: 0,
            oida: Oida::default(),
        };
        decir(&mut suyas, std::slice::from_ref(&cancion));
        assert_eq!(suyas[0].l.titulo, "Canon in D Major");
        assert_eq!(suyas[0].de_quien(), Some("Kevin MacLeod"));
        assert!(
            suyas[0].llano.contains("kevin macleod"),
            "se encuentra por quien la canta"
        );
        assert_eq!(suyas[1].l.titulo, "Otra Cosa Suya", "sin etiquetas, limpio");

        // Lo que corrige la persona manda.
        cancion.propio.titulo = Some("Canon en re mayor".into());
        decir(&mut suyas, &[cancion]);
        assert_eq!(suyas[0].l.titulo, "Canon en re mayor");
    }
}
