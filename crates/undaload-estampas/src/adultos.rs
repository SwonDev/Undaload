//! Lo de adultos, sin enseñar nada: solo el ambiente. Dónde, a qué hora, en qué época, de qué género. Lo dice una
//! lista cerrada de palabras y se dibuja con una lista cerrada de símbolos en la que no hay nadie.
//!
//! Quien llame ha pasado antes el filtro de menores: aquí no se decide qué se puede enseñar.

use std::sync::LazyLock;

use crate::entender::{Lexico, leer};

/// Lo único que puede salir. Ni personas, ni cuerpos, ni ropa, ni camas.
const SIMBOLOS: &[&str] = &[
    "abanico",
    "ancla",
    "anillo",
    "antifaz",
    "arbol",
    "arbol_navidad",
    "avion",
    "azotea",
    "barco",
    "bola_cristal",
    "bombilla",
    "bosque",
    "botella",
    "brindis",
    "brujula",
    "cabana",
    "calabaza",
    "camara",
    "camerino",
    "campana",
    "campanario",
    "candado",
    "carreta",
    "carretera",
    "carta",
    "casete",
    "castillo",
    "chistera",
    "coche",
    "cofre",
    "cohete",
    "copa",
    "copo",
    "corazon",
    "corona",
    "cortina",
    "crucero",
    "dados",
    "desierto",
    "diamante",
    "disco",
    "eiffel",
    "entrada",
    "espejo",
    "faro_calle",
    "flor",
    "globo",
    "gramofono",
    "helado",
    "hoguera",
    "hoja",
    "hotel",
    "huerto",
    "isla_palmera",
    "lampara",
    "libro",
    "llave",
    "luna",
    "luna_creciente",
    "luna_ventana",
    "lupa",
    "maleta",
    "mapa",
    "maquina_escribir",
    "mariposa",
    "martini",
    "mascara",
    "mascara_plumas",
    "mascaras",
    "microfono",
    "molino",
    "monedas",
    "montana",
    "murcielago",
    "musica",
    "naipes",
    "nave",
    "neon",
    "objetivo",
    "ola",
    "ovni",
    "paraguas",
    "piano",
    "pirata_barco",
    "planeta",
    "pluma",
    "proyector",
    "puente_piedra",
    "puerta",
    "radio",
    "rascacielos",
    "rayo",
    "recreativa",
    "regalo",
    "reloj",
    "rollo",
    "rosa",
    "saxofon",
    "sol",
    "sombrero",
    "tarta",
    "taza",
    "telefono",
    "telon",
    "templo",
    "terciopelo",
    "torii",
    "tren",
    "varita",
    "vela",
    "ventana",
    "volante",
];

/// Lo que sale cuando el título no dice nada del ambiente.
pub(crate) const SIN_MAS: &[&str] = &[
    "telon",
    "antifaz",
    "vela",
    "copa",
    "martini",
    "ventana+luna",
    "camara",
    "rosa",
    "llave",
    "abanico",
    "espejo",
    "luna_creciente",
    "vela+copa",
    "telon+antifaz",
    "camara+bombilla",
    "copa+rosa",
    "candado+llave",
    "ventana+vela",
    "martini+luna",
    "abanico+rosa",
    "espejo+vela",
    "carta+rosa",
    "puerta+luna",
    "mascara+telon",
    "lampara+copa",
    "botella+copa",
    "camara+telon",
    "reloj+vela",
    "gramofono+copa",
    "antifaz+luna",
];

/// Lo que puede acompañar a lo que sí dice el título.
pub(crate) const CERCA: &[&str] = &[
    "vela", "copa", "luna", "rosa", "antifaz", "llave", "lampara",
];

pub(crate) static AMBIENTE: LazyLock<Lexico> = LazyLock::new(|| {
    let [mut palabras, _] = leer(include_str!("../datos/adultos.txt"))
        .expect("el ambiente se comprueba en las pruebas");
    // Lo que no esté en la lista no sale, diga lo que diga el archivo.
    for a in palabras.values_mut() {
        a.sujetos.retain(|s| permitido(s));
        a.companero = a.companero.filter(|s| permitido(s));
    }
    palabras
});

pub(crate) fn permitido(sujeto: &str) -> bool {
    SIMBOLOS.contains(&sujeto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sujetos::{Seccion, conocido, seccion};
    use crate::{Clase, Detalle, Mapa, Obra, entender};

    fn de(titulo: &str, ambiente: bool) -> Obra<'_> {
        Obra {
            titulo,
            clase: Clase::Adultos,
            genero: None,
            autor: None,
            variacion: 0,
            ambiente,
        }
    }

    /// La puerta: ninguna palabra puede sacar algo que no esté en la lista, y en la lista no hay nadie.
    #[test]
    fn el_ambiente_solo_saca_simbolos_sin_nadie() {
        for s in SIMBOLOS {
            assert!(conocido(s).is_some(), "{s} no está dibujado");
            assert!(
                !matches!(seccion(s), Seccion::Gente | Seccion::Criaturas) || *s == "corazon",
                "{s} es alguien"
            );
        }
        for prohibido in [
            "cama", "vestido", "tacon", "zapato", "camiseta", "beso", "pareja",
        ] {
            assert!(!permitido(prohibido), "{prohibido}");
        }
        // Lo que dice el archivo, sin el filtro que lleva al leerlo.
        let [palabras, _] = leer(include_str!("../datos/adultos.txt")).unwrap();
        assert!(palabras.len() > 200);
        for (palabra, a) in &palabras {
            assert!(!a.sujetos.is_empty(), "«{palabra}» no dice qué sale");
            for s in a.sujetos.iter().chain(&a.companero) {
                assert!(permitido(s), "«{palabra}» saca {s}");
            }
        }
        for s in SIN_MAS
            .iter()
            .flat_map(|s| s.split('+'))
            .chain(CERCA.iter().copied())
        {
            assert!(permitido(s), "{s}");
        }
    }

    #[test]
    fn el_titulo_solo_da_su_ambiente_y_lo_demas_no_se_mira() {
        let playa = entender(&de("Verano en la playa", true));
        assert_eq!(playa.por, ["verano", "playa"]);
        assert!(["sol", "helado", "isla_palmera"].contains(&playa.escena.sujeto.as_str()));
        // Lo que no está en la lista no cambia nada, aunque el otro léxico lo conozca.
        for titulo in ["La enfermera y el policía", "Beso de mujer", "Zzyzx"] {
            let e = entender(&de(titulo, true));
            assert!(e.por.is_empty(), "{titulo}: {:?}", e.por);
            assert!(permitido(&e.escena.sujeto), "{titulo}");
            assert!(e.escena.companero.iter().all(|c| permitido(c)), "{titulo}");
        }
    }

    #[test]
    fn sin_permiso_para_leerlo_todas_son_la_misma() {
        let mapa = |t, ambiente| Mapa::de(&entender(&de(t, ambiente)).escena, Detalle::Poco);
        assert_eq!(mapa("Noche en París", false), mapa("Otra cosa", false));
        assert_ne!(mapa("Noche en París", true), mapa("Otra cosa", true));
        assert_eq!(
            entender(&de("Noche en París", false)).escena.sujeto,
            "pelicula"
        );
    }
}
