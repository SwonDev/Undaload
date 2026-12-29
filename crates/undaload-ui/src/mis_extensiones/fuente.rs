//! Una fuente de la persona: dice qué dirección hay que pedir y entiende lo que contesta. Quien la pide es la app, al servidor que se
//! aceptó y a ninguno más; lo que da pasa por el mismo filtro que lo de cualquier otra web suya.

use std::sync::Arc;

use undaload_extensiones::trato::{Entrada, Salida};
use undaload_extensiones::{Clase, Encerrada, Extension};
use undaload_sources::category::Category;
use undaload_sources::rank;

use super::{Cuadro, Noticia, obrero, paradas};
use crate::consultor::InfraRed;
use crate::embudo::Lote;
use crate::state::State;
use crate::webs;

/// Las que hay que preguntar en una búsqueda.
pub(crate) fn encendidas(s: &State) -> Vec<(String, Arc<Extension>)> {
    if paradas(s) {
        return Vec::new();
    }
    let una = |p: &super::Puesta| (p.id.clone(), Arc::clone(&p.x));
    s.mis_extensiones.de(Clase::Fuente).map(una).collect()
}

/// Lo que da esa. Si no va, la noticia de por qué: verdadero, si es culpa suya y no del servidor.
#[expect(clippy::result_large_err, reason = "la noticia sale una vez, si falla")]
pub(crate) async fn buscar(
    id: String,
    x: Arc<Extension>,
    texto: String,
    categoria: Option<Category>,
    infra: Arc<InfraRed>,
) -> Result<Lote, Noticia> {
    // Lo que no se busca en ningún sitio no se le manda tampoco a ella.
    if rank::consulta_vetada(&texto, categoria) {
        return Ok(Lote::default());
    }
    preguntar(x, texto, categoria, &infra)
        .await
        .map_err(|no| Noticia::Dice(id, String::new(), Err(no)))
}

async fn preguntar(
    x: Arc<Extension>,
    texto: String,
    categoria: Option<Category>,
    infra: &InfraRed,
) -> Result<Lote, (String, bool)> {
    let e = Entrada {
        busca: Some(texto.clone()),
        ..Entrada::default()
    };
    let (viva, salida) = llamar(None, Arc::clone(&x), e).await?;
    let Some(pide) = salida.pide else {
        return Err((t!("no dice qué hay que pedir").to_owned(), true));
    };
    let suyo = webs::preguntar_a(&pide, infra)
        .await
        .map_err(|m| (m, false))?;
    let e = Entrada {
        respuesta: Some(suyo.texto.clone()),
        ..Entrada::default()
    };
    let (_, salida) = llamar(Some(viva), x, e).await?;
    let hay = salida
        .resultados
        .iter()
        .map(|r| (r.nombre.as_str(), r.tamano, r.enlace.as_str()));
    let hits = suyo
        .resultados(hay, &texto, categoria)
        .map_err(|m| (m, false))?;
    Ok(webs::lote_de(hits))
}

/// Una llamada en su hilo: lanzar el proceso y esperarlo no es cosa del de la red.
async fn llamar(
    viva: Option<Encerrada>,
    x: Arc<Extension>,
    e: Entrada,
) -> Result<(Encerrada, Salida), (String, bool)> {
    let hecho = tokio::task::spawn_blocking(move || {
        let e = e.para(&x.ficha);
        let mut viva = match viva {
            Some(viva) => viva,
            None => obrero::encerrar(&x).map_err(obrero::de_quien_es)?,
        };
        let v = viva.llamar(&e).map_err(obrero::de_quien_es)?;
        let salida = Salida::leer(&x.ficha, &e, v).map_err(|m| (m, true))?;
        Ok((viva, salida))
    });
    hecho
        .await
        .unwrap_or_else(|e| Err((undaload_engines::fallos::frase(&e), false)))
}

/// ¿Habla con un aparato de casa que la persona no ha escrito? Una que llega de otro podría apuntar a su router: hasta que
/// ella no escriba esa dirección, no se pone.
pub fn falta_escribirla(c: &Cuadro) -> bool {
    let Some(red) = c.x.as_ref().and_then(|x| x.ficha.red.as_deref()) else {
        return false;
    };
    let dicha = c.pedido.as_ref().is_some_and(|p| p.contains(red));
    webs::es_de_casa(red) && !dicha && !c.texto.has_history() && c.cambia.is_none()
}

#[cfg(test)]
mod tests {
    use rune::TextEdit;

    use super::*;
    use crate::mis_extensiones::Paso;

    fn cuadro(red: &str, pedido: Option<&str>) -> Cuadro {
        let archivo = format!(
            "nombre: Casa\nclase: fuente\nlee: nada\nhace: nada\nred: {red}\n---\nfunction haz(e) {{ return {{}}; }}\n"
        );
        Cuadro {
            numero: 0,
            texto: TextEdit::new(&archivo),
            x: Some(Extension::leer(&archivo).expect("vale")),
            cambia: None,
            paso: Paso::Lista(Vec::new()),
            codigo: false,
            pedido: pedido.map(str::to_owned),
        }
    }

    #[test]
    fn la_de_otro_no_puede_hablar_con_un_aparato_de_casa_sin_que_se_escriba() {
        for casa in [
            "192.168.1.1",
            "192.168.1.50:8080",
            "10.0.0.2",
            "127.0.0.1:9117",
            "localhost",
        ] {
            assert!(falta_escribirla(&cuadro(casa, None)), "{casa}");
            assert!(!super::super::se_puede_poner(&cuadro(casa, None)), "{casa}");
            assert!(falta_escribirla(&cuadro(casa, Some("busca en mi casa"))));
            let dicho = format!("busca también en http://{casa}/buscar");
            assert!(!falta_escribirla(&cuadro(casa, Some(&dicho))), "{casa}");
        }
        assert!(!falta_escribirla(&cuadro("libros.example.org", None)));
    }
}
