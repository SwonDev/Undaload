//! Lo que hace falta para medir el contrato de Undine: qué hay para encontrar, y cuándo se ha quedado quieta la app.
//! No sale nada a la red: lo que se busca lo contesta un indexador de mentira, como el que puede añadir cualquiera.

pub(crate) mod contrato;
pub(crate) mod modelo_malo;

mod encargos {
    use crate::state::State;

    /// ¿Queda algo en marcha?
    pub(super) fn trabaja(s: &State) -> bool {
        s.pensando
            || s.hueco.hay()
            || crate::agente::en_marcha(s).is_some()
                && !s.agente.trabajos.iter().any(|t| t.permiso.is_some())
            || s.mensajes
                .iter()
                .any(|m| m.consejo.as_ref().is_some_and(|c| c.mirando))
            || !s.lista_al_dia()
            || s.busqueda.as_ref().is_some_and(|b| {
                b.pendientes() > 0
                    || b.trayendo > 0
                    || b.fichando
                    || b.afinando
                    || b.vuelta.esperando > 0
                    || b.rondas.en_marcha()
                    || b.pedido.is_some() && b.dictamen.is_none()
            })
    }
}

pub(crate) mod hasta_el_final {
    use std::fmt::Write as _;
    use std::sync::Arc;

    use undaload_sources::magnet::decode_component;
    use undaload_sources::net::{HttpTransport, Request, Response, TransportError};
    use undaload_sources::publicacion;
    use undaload_sources::rank::plegar;
    use undaload_sources::torznab::TorznabConfig;

    use crate::state::State;

    /// Dónde está el indexador. No existe: lo contesta [`Mundo`].
    pub(crate) const INDEXADOR: &str = "http://indexador.prueba/";

    /// El segundo, para cuando importa cuánto tarda cada uno.
    pub(crate) const OTRO: &str = "http://otro.prueba/";

    /// Lo tiene puesto, como quien lo ha añadido en Ajustes.
    pub(crate) fn con_indexador(s: &mut State) {
        let suyo = TorznabConfig::nueva("suyo", "El suyo", format!("{INDEXADOR}api"), "");
        s.entorno.indexadores_mut().push(suyo);
    }

    /// Con los dos puestos.
    pub(crate) fn con_dos_indexadores(s: &mut State) {
        con_indexador(s);
        let otro = TorznabConfig::nueva("otro", "El otro", format!("{OTRO}api"), "");
        s.entorno.indexadores_mut().push(otro);
    }

    /// Lo que hay para encontrar, por líneas: título, gigas y cuánta gente lo comparte.
    pub(crate) struct Mundo(Vec<(String, f64, u64)>);

    fn letras(texto: &str) -> Vec<String> {
        plegar(texto)
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect()
    }

    impl Mundo {
        pub(crate) fn leer(tabla: &str) -> Arc<Self> {
            let fila = |l: &str| {
                let mut partes = l.split('\t');
                let titulo = partes.next()?.trim().to_owned();
                let gb = partes.next()?.trim().parse().ok()?;
                Some((titulo, gb, partes.next()?.trim().parse().ok()?))
            };
            Arc::new(Self(tabla.lines().map(|l| fila(l).expect(l)).collect()))
        }

        /// Como un indexador corriente: lo que lleva todas las palabras.
        fn busca(&self, que: &str) -> String {
            let palabras = letras(que);
            let mut salen = String::new();
            for (n, (titulo, gb, gente)) in self.0.iter().enumerate() {
                let suyas = letras(titulo);
                if palabras.is_empty() || !palabras.iter().all(|p| suyas.contains(p)) {
                    continue;
                }
                let serie = publicacion::leer(titulo, false).numero.is_some();
                let (clase, hash) = (if serie { 5000 } else { 2000 }, format!("{:040x}", n + 1));
                let bytes = (gb * 1e9) as u64;
                write!(
                    salen,
                    r#"<item><title>{titulo}</title><guid>{hash}</guid><size>{bytes}</size>
<torznab:attr name="category" value="{clase}"/><torznab:attr name="infohash" value="{hash}"/>
<torznab:attr name="magneturl" value="magnet:?xt=urn:btih:{hash}"/>
<torznab:attr name="seeders" value="{gente}"/><torznab:attr name="leechers" value="1"/></item>"#
                )
                .expect("es texto");
            }
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed"><channel>{salen}</channel></rss>"#
            )
        }
    }

    #[async_trait::async_trait]
    impl HttpTransport for Mundo {
        async fn get(&self, pregunta: Request) -> Result<Response, TransportError> {
            let de = |clave: &str| {
                let suya = [INDEXADOR, OTRO]
                    .iter()
                    .find_map(|d| pregunta.url.strip_prefix(d))?;
                suya.split(['?', '&']).find_map(|p| p.strip_prefix(clave))
            };
            // Todo cabe en la primera página.
            let sigue = de("offset=").is_some_and(|o| o != "0");
            let (status, body) = match de("q=") {
                Some(_) if sigue => (200, self.busca("")),
                Some(que) => (200, self.busca(&decode_component(que))),
                None => (404, String::new()),
            };
            Ok(Response {
                status,
                headers: Vec::new(),
                body: body.into_bytes(),
            })
        }
    }
}
