//! Lo que Undine recuerda de la persona de un día para otro: lo que apunta ella al hablar, y verlo, corregirlo y borrarlo en Ajustes.
//!
//! No sale de este Mac. De lo hablado en privado no se apunta ni se mira nada, y una clave no se apunta nunca.

use rune::TextEdit;
use undaload_brain::agente::aprender;
pub(crate) use undaload_engines::apuntes::Pendiente;
use undaload_engines::apuntes::{Apunte, Apuntes, Origen, Sitio, Traslado};

use crate::errores::Sujeto;
use crate::runtime::{self, Buzon, Evento};
use crate::state::{Dialogo, State, Tono};

/// Lo que se ve de sus apuntes.
#[derive(Debug, Default)]
pub struct Apuntados {
    /// Con qué se guardan. Se prepara la primera vez y no arranca nada hasta que haga falta.
    con: Option<Apuntes>,
    /// Los que hay, si se han pedido ver en Ajustes.
    pub lista: Option<Vec<Apunte>>,
    /// Se están leyendo.
    pub mirando: bool,
    /// Se ha pulsado «Borrar todo» y falta decir que sí.
    pub por_borrar: bool,
    /// Se ha pulsado «Borrar» en ese, y falta decir que sí.
    pub borrando: Option<i64>,
    /// Todos, como estaban la última vez que se leyeron: con ellos empieza una charla sin esperar a nadie.
    sabidos: Option<Vec<Apunte>>,
    /// Lo que se dejó sin mirar en otras conversaciones.
    pub(crate) pendientes: Vec<Pendiente>,
    /// Se estropeó lo apuntado y se está sacando otra vez de las conversaciones: lo que falta por mirar. Nada, si no se ha perdido nada.
    pub(crate) rescatados: Option<Vec<Pendiente>>,
    /// Las veces que se ha puesto a mirar: lo que llegue de una que se dejó no vale.
    pub(crate) veces: u64,
}

fn suyos(s: &mut State) -> Option<Apuntes> {
    if s.recuerda.con.is_none() {
        s.recuerda.con = donde_estan(s);
    }
    s.recuerda.con.clone()
}

/// Donde se guardan, sin preparar nada.
pub(crate) fn donde_estan(s: &State) -> Option<Apuntes> {
    if let Some(con) = &s.recuerda.con {
        return Some(con.clone());
    }
    // Con los datos de la app: si se quita entera, se va también lo que sabe.
    let gestor = s.entorno.componentes()?.clone();
    let datos = gestor.carpeta().to_path_buf();
    let cuaderno = datos.join("cuaderno-de-undine");
    let en_engram = datos.join("apuntes-de-undine");
    Some(Apuntes::nuevos(gestor, cuaderno, en_engram))
}

/// Ha llegado lo de una copia: se vuelve a leer.
pub(crate) fn han_llegado(s: &mut State) {
    s.recuerda.sabidos = None;
    preparar(s);
}

/// Lo de una copia que se puede traer: el archivo lo ha podido tocar cualquiera.
pub(crate) fn que_valgan(mut de: Traslado) -> Traslado {
    let junto = |a: &Apunte| format!("{}: {}", a.tema, a.dice);
    for a in &mut de.apuntes {
        (a.tema, a.dice) = (a_la_vista(&a.tema), a_la_vista(&a.dice));
        a.de.donde.retain(|d| !aprender::es_secreto(&d.dicho));
    }
    de.apuntes.retain(|a| !aprender::es_secreto(&junto(a)));
    for p in &mut de.pendientes {
        for (_, texto) in &mut p.turnos {
            *texto = a_la_vista(texto);
        }
        // Lo que se le hubiera preguntado no se enseña, así que tampoco entra: un «sí» a solas no dice nada de ella.
        p.turnos
            .retain(|(suya, texto)| *suya && !aprender::es_secreto(texto));
    }
    de.pendientes.retain(|p| !p.turnos.is_empty());
    de
}

/// En una línea y sin letras que no se ven: lo que se enseña antes de traerlo tiene que ser lo que se trae.
fn a_la_vista(texto: &str) -> String {
    let se_ve = |c: &char| !matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}');
    let texto: String = texto.chars().filter(se_ve).collect();
    let palabras = texto.split(|c: char| c.is_whitespace() || c.is_control());
    let palabras: Vec<&str> = palabras.filter(|p| !p.is_empty()).collect();
    palabras.join(" ")
}

/// Uno por línea, para enseñarlos: los apuntes y, con sus palabras, lo que aún no se ha mirado.
pub(crate) fn uno_a_uno(de: &Traslado) -> Vec<String> {
    let apuntes = de.apuntes.iter().map(|a| format!("{}: {}", a.tema, a.dice));
    let suyos = de.pendientes.iter().flat_map(|p| &p.turnos);
    let suyos = suyos.filter(|(suya, _)| *suya);
    let suyos = suyos.map(|(_, texto)| format!("«{texto}»"));
    apuntes.chain(suyos).collect()
}

/// Con esos apuntes, que no son los de la persona.
#[cfg(test)]
pub(crate) fn con_estos(s: &mut State, con: Apuntes) {
    s.recuerda.con = Some(con);
}

/// Lo que se habla ahora viene de un móvil, y no ha dejado que ahí se sepa lo que recuerda. Puede ser otra persona de la casa: ni se le cuenta
/// lo que sabe de ella, ni se apunta lo que diga.
pub(crate) fn desde_un_movil(s: &State) -> bool {
    let ahora = crate::directo::pregunta_de_ahora(s).and_then(|i| s.mensajes.get(i));
    let ultima = || {
        s.mensajes
            .iter()
            .rfind(|m| m.rol == crate::state::Rol::Usuario)
    };
    !s.preferencias.recuerda_en_el_movil && ahora.or_else(ultima).is_some_and(|m| m.desde_movil)
}

/// Con qué apunta y busca Undine en esta charla. Nada en privado, si la persona no quiere que recuerde, o con un modelo de Internet: lo que
/// ha contado otros días no sale de casa.
pub(crate) fn en_esta_charla(s: &mut State) -> Option<Apuntes> {
    let en_privado = crate::conversaciones::para_preguntar(s).en_privado;
    let fuera = s.asistente.direccion_elegida.as_deref();
    let fuera = fuera.filter(|_| s.asistente.motor_elegido);
    let fuera = fuera.is_some_and(|d| !crate::calidad::es_de_casa(d));
    if en_privado || fuera || !s.preferencias.que_recuerde || desde_un_movil(s) {
        return None;
    }
    suyos(s)
}

/// Apunta algo que ha pedido el modelo. Lo que se le contesta si no se ha podido, en inglés, como el resto de lo que lee.
///
/// # Errors
/// Si lleva una clave, no cabe o el programa no va.
pub(crate) async fn apuntar(
    con: &Apuntes,
    tema: &str,
    dice: &str,
    donde: Option<Sitio>,
) -> Result<Apunte, String> {
    let junto = format!("{tema}: {dice}");
    if aprender::es_secreto(&junto) {
        return Err("Not saved: passwords and keys are never kept.".to_owned());
    }
    let de = Origen {
        donde: donde.into_iter().collect(),
        delicado: false,
    };
    con.guardar_de(tema, dice, de)
        .await
        .map_err(|e| format!("Not saved: {}", undaload_engines::fallos::en_frase(e)))
}

/// Lo que hay escrito, vuelto a leer: lo apuntado y lo que falta por mirar.
pub(crate) async fn releer(con: &Apuntes, buzon: &Buzon) {
    match (con.todos().await, con.pendientes().await) {
        (Ok(todos), Ok(faltan)) => {
            let rescatados = con.rescatados().await.unwrap_or_default();
            buzon.enviar(Evento::Sabidos(todos, faltan, rescatados));
        }
        (Err(e), _) | (_, Err(e)) => undaload_sistema::diario::anotar("apuntes", e),
    }
}

/// Al entrar en el asistente: que lo que se sabe esté leído antes de que escriba nada.
pub(crate) fn preparar(s: &mut State) {
    if s.recuerda.sabidos.is_some() {
        return;
    }
    let Some(con) = en_esta_charla(s) else { return };
    let buzon = s.entorno.buzon();
    let carpeta = s.entorno.junto_a_ajustes(crate::conversaciones::CARPETA);
    s.entorno.lanzar(async move {
        releer(&con, &buzon).await;
        if let Some(carpeta) = carpeta {
            match rescatar(&con, carpeta).await {
                Ok(true) => releer(&con, &buzon).await,
                Ok(false) => {}
                Err(e) => undaload_sistema::diario::anotar("apuntes", e),
            }
        }
        // Lo que quedara a medias al cerrar la app.
        if con.hay() {
            con.pasar_luego();
        }
    });
}

/// Si se ha estropeado lo apuntado y Engram tampoco lo tiene, se busca en las conversaciones lo que contó. Se deja a la espera, y se mira en
/// las pausas como lo demás. Dice si faltaba algo.
async fn rescatar(con: &Apuntes, carpeta: std::path::PathBuf) -> undaload_engines::Result<bool> {
    let Some(desde) = con.falta_algo().await? else {
        return Ok(false);
    };
    let contado = move || crate::conversaciones::lo_contado(&carpeta);
    let contado = tokio::task::spawn_blocking(contado).await?;
    con.rescatar(contado, &desde).await?;
    Ok(con.hay())
}

/// ¿Se está recuperando lo que se sabía?
pub(crate) fn recuperando(s: &State) -> bool {
    s.recuerda.rescatados.is_some()
}

/// Los que hay, si ya se han leído.
pub(crate) fn sabidos(s: &State) -> Option<&[Apunte]> {
    s.recuerda.sabidos.as_deref()
}

/// Se han vuelto a leer.
pub(crate) fn se_sabe(s: &mut State, todos: Vec<Apunte>, faltan: Vec<Pendiente>) {
    // Si los tiene delante en Ajustes, que vea lo que hay.
    if s.recuerda.lista.is_some() {
        s.recuerda.lista = Some(todos.clone());
    }
    s.recuerda.sabidos = Some(todos);
    s.recuerda.pendientes = faltan;
}

/// Deja escrito lo que ha contado en esta charla y aún no se ha mirado: si la app se cierra de golpe, tampoco se pierde.
pub(crate) fn dejar_escrito(s: &mut State, suyo: Pendiente) {
    let Some(con) = en_esta_charla(s) else { return };
    s.recuerda.pendientes.retain(|p| p.charla != suyo.charla);
    s.recuerda.pendientes.push(suyo.clone());
    s.entorno.en_fila(move || {
        if let Err(e) = con.dejar_pendiente(suyo) {
            undaload_sistema::diario::anotar("apuntes", undaload_engines::fallos::en_frase(e));
        }
    });
}

/// Se han borrado esas conversaciones: lo que contó en ellas y no se ha mirado se va también.
pub(crate) fn sin_lo_de(s: &mut State, charlas: &[String]) {
    let pendientes = &mut s.recuerda.pendientes;
    pendientes.retain(|p| !charlas.contains(&p.charla));
    if let Some(rescatados) = &mut s.recuerda.rescatados {
        rescatados.retain(|p| !charlas.contains(&p.charla));
    }
    let Some(con) = suyos(s) else { return };
    let charlas = charlas.to_vec();
    s.entorno.en_fila(move || {
        if let Err(e) = con.sin_lo_de(&charlas) {
            undaload_sistema::diario::anotar("apuntes", undaload_engines::fallos::en_frase(e));
        }
    });
}

/// Lo borra de verdad: el apunte y lo que contó con esas palabras y aún no se ha mirado.
pub(crate) async fn olvidar(con: &Apuntes, suyo: &Apunte) -> undaload_engines::Result<()> {
    let dichos: Vec<String> = suyo.de.donde.iter().map(|d| d.dicho.clone()).collect();
    let es = move |texto: &str| dichos.iter().any(|d| aprender::lo_dice(texto, d));
    con.borrar(suyo.id, es).await
}

/// La app se cierra. Lo que no se ha mirado se mira la próxima vez.
pub(crate) fn al_salir(s: &mut State) {
    crate::directo::al_dejarla(s);
}

/// Olvida uno de verdad: el apunte y lo que escribió, allí donde lo escribió. El apunte se borra aparte, con su programa.
pub(crate) fn olvidar_lo_que_dijo(s: &mut State, suyo: &Apunte) {
    olvidar_donde_lo_dijo(s, suyo);
    crate::conversaciones::que_no_vuelva(s, Some(&suyo.dice));
}

fn olvidar_donde_lo_dijo(s: &mut State, suyo: &Apunte) {
    for sitio in &suyo.de.donde {
        let rescatados = s.recuerda.rescatados.iter_mut().flatten();
        for p in s.recuerda.pendientes.iter_mut().chain(rescatados) {
            p.turnos
                .retain(|(suya, texto)| !suya || !aprender::lo_dice(texto, &sitio.dicho));
        }
        crate::conversaciones::olvidar_lo_dicho(s, &sitio.charla, &sitio.dicho);
    }
    crate::copia::de_antes::olvidar_apunte(s, &suyo.tema);
    crate::directo::contarselo_otra_vez(s);
    if let Some(sabidos) = &mut s.recuerda.sabidos {
        sabidos.retain(|a| a.id != suyo.id);
    }
}

/// Lo que se borra con él y de cuándo, para decirlo antes.
pub(crate) fn que_se_borra(suyo: &Apunte) -> Option<String> {
    let hay = suyo.de.donde.iter();
    let hay = hay.filter(|d| !d.dicho.is_empty() && !d.charla.is_empty());
    let suyos: Vec<String> = hay
        .map(|d| tf!("{}, «{}»", crate::formato::fecha(d.cuando), d.dicho))
        .collect();
    (!suyos.is_empty()).then(|| {
        let suyos = suyos.join("; ");
        tf!("También se borra lo que escribiste, su respuesta y donde Undine lo repitiera: {suyos}. El resto de las charlas se queda.")
    })
}

/// Lee los que hay, para verlos en Ajustes.
pub(crate) fn ver(s: &mut State) {
    crate::directo::a_ver_lo_que_sabe(s);
    let Some(con) = suyos(s) else { return };
    s.recuerda.mirando = true;
    (s.recuerda.por_borrar, s.recuerda.borrando) = (false, None);
    let buzon = s.entorno.buzon();
    s.entorno.lanzar(async move {
        buzon.enviar(Evento::Apuntados(
            con.todos()
                .await
                .map_err(undaload_engines::fallos::en_frase),
        ));
    });
}

/// Deja de enseñarlos.
pub(crate) fn plegar(s: &mut State) {
    s.recuerda.lista = None;
    (s.recuerda.por_borrar, s.recuerda.borrando) = (false, None);
}

pub(crate) fn recibir(s: &mut State, leidos: Result<Vec<Apunte>, String>) {
    s.recuerda.mirando = false;
    match leidos {
        Ok(lista) => {
            s.recuerda.sabidos = Some(lista.clone());
            s.recuerda.lista = Some(lista);
        }
        Err(motivo) => s.avisar(
            Tono::Mal(Sujeto::llamado(t!("Lo que recuerda de ti"))),
            motivo,
        ),
    }
}

/// Lo que se hace con ellos, y después se vuelven a leer.
fn cambiar<F>(s: &mut State, cambio: impl FnOnce(Apuntes) -> F)
where
    F: Future<Output = undaload_engines::Result<()>> + Send + 'static,
{
    let Some(con) = suyos(s) else { return };
    s.recuerda.por_borrar = false;
    let (hecho, buzon) = (cambio(con.clone()), s.entorno.buzon());
    s.entorno.lanzar(async move {
        let leidos = match hecho.await {
            Ok(()) => con.todos().await,
            Err(e) => Err(e),
        };
        buzon.enviar(Evento::Apuntados(
            leidos.map_err(undaload_engines::fallos::en_frase),
        ));
    });
}

pub(crate) fn borrar(s: &mut State, id: i64) {
    s.recuerda.borrando = None;
    let suyo = s.recuerda.lista.iter().flatten().find(|a| a.id == id);
    let Some(suyo) = suyo.cloned() else { return };
    olvidar_lo_que_dijo(s, &suyo);
    // Se quita ya de la vista; si algo falla, vuelve con el aviso.
    if let Some(lista) = &mut s.recuerda.lista {
        lista.retain(|a| a.id != id);
    }
    cambiar(s, move |con| async move { olvidar(&con, &suyo).await });
}

pub(crate) fn borrar_todos(s: &mut State) {
    let todos = s.recuerda.lista.clone().unwrap_or_default();
    for suyo in &todos {
        olvidar_donde_lo_dijo(s, suyo);
    }
    s.recuerda.pendientes.clear();
    s.recuerda.rescatados = None;
    crate::conversaciones::que_no_vuelva(s, None);
    cambiar(s, |con| async move { con.borrar_todos().await });
}

/// Abre el cuadro para corregir uno.
pub(crate) fn pedir_cambio(s: &mut State, apunte: &Apunte) {
    s.abrir(Dialogo::Apunte {
        id: apunte.id,
        tema: apunte.tema.clone(),
        texto: TextEdit::new(apunte.dice.clone()),
    });
}

/// Guarda lo corregido.
pub(crate) fn corregir(s: &mut State) {
    let Some(Dialogo::Apunte { id, texto, .. }) = s.dialogo.take() else {
        return;
    };
    let dice = texto.text.trim().to_owned();
    if dice.is_empty() {
        return borrar(s, id);
    }
    let suyo = s.recuerda.lista.iter_mut().flatten().find(|a| a.id == id);
    let decia = suyo.map(|suyo| std::mem::replace(&mut suyo.dice, dice.clone()));
    // Lo que estaba mal no puede volver de la conversación.
    if let Some(decia) = decia {
        crate::conversaciones::que_no_vuelva(s, Some(&decia));
    }
    cambiar(s, move |con| async move {
        con.corregir(id, &dice).await.map(|_| ())
    });
}

/// Que se pueda preguntar desde un móvil lo que sabe de ella, o que no.
pub(crate) fn alternar_en_el_movil(s: &mut State) {
    runtime::preferir(s, |p| p.recuerda_en_el_movil = !p.recuerda_en_el_movil);
}

/// Que recuerde o que no. Al quitarlo, lo apuntado se queda hasta que se borre: se dice al lado.
pub(crate) fn alternar(s: &mut State) {
    runtime::preferir(s, |p| p.que_recuerde = !p.que_recuerde);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El archivo lo ha podido tocar cualquiera: lo que se enseña es lo que entra, y las claves ni se enseñan ni entran.
    #[test]
    fn de_una_copia_se_ensena_lo_mismo_que_se_trae() {
        let apunte = |tema: &str, dice: &str| Apunte {
            tema: tema.to_owned(),
            dice: dice.to_owned(),
            ..Apunte::default()
        };
        let de = Traslado {
            apuntes: vec![
                apunte("equipo", "Es del\n\n\nBetis\u{202e}"),
                apunte("wifi", "La clave del wifi es Pez-Azul-7731"),
            ],
            pendientes: vec![
                Pendiente {
                    charla: "a".to_owned(),
                    cuando: 7,
                    turnos: vec![
                        (false, "¿Y qué más?".to_owned()),
                        (true, "vivo en Soria".to_owned()),
                        (true, "mi pin es 4471".to_owned()),
                    ],
                },
                Pendiente {
                    charla: "b".to_owned(),
                    cuando: 8,
                    turnos: vec![(true, "mi pin es 4471".to_owned())],
                },
            ],
        };
        let vale = que_valgan(de);
        assert_eq!(
            uno_a_uno(&vale),
            ["equipo: Es del Betis", "«vivo en Soria»"]
        );
        assert_eq!((vale.apuntes.len(), vale.pendientes.len()), (1, 1));
        assert_eq!(vale.pendientes[0].turnos.len(), 1, "ni lo que no se enseña");
        assert_eq!(vale.apuntes[0].dice, "Es del Betis");
    }

    #[test]
    fn en_privado_o_sin_permiso_no_hay_con_que_apuntar() {
        let mut s = State::default();
        let nuevo = || Some(Apuntes::con_programa("/no/existe", "/no/existe/apuntes"));
        s.recuerda.con = nuevo();
        assert!(en_esta_charla(&mut s).is_some());
        s.preferencias.privada = true;
        assert!(en_esta_charla(&mut s).is_none(), "búsqueda privada");
        s.preferencias.privada = false;
        s.preferencias.que_recuerde = false;
        assert!(en_esta_charla(&mut s).is_none(), "no quiere que recuerde");
        s.preferencias.que_recuerde = true;
        s.asistente.motor_elegido = true;
        for (direccion, vale) in [
            ("http://127.0.0.1:1234/v1", true),
            ("http://192.168.1.20:1234/v1", true),
            ("https://api.example.com/v1", false),
        ] {
            s.asistente.direccion_elegida = Some(direccion.to_owned());
            assert_eq!(en_esta_charla(&mut s).is_some(), vale, "{direccion}");
        }
    }

    #[tokio::test]
    async fn una_clave_no_se_apunta_ni_llega_al_programa() {
        // Sin programa: si llegara, lo que diría es que no está.
        let con = Apuntes::con_programa("/no/existe", "/no/existe/apuntes");
        for (tema, dice) in [
            ("wifi", "la clave del wifi es Gato-4417-luna"),
            ("cuenta", "usuario: ana, contraseña: Xk29!pqLm"),
        ] {
            let fallo = apuntar(&con, tema, dice, None)
                .await
                .expect_err("no se apunta");
            assert!(fallo.contains("never kept"), "{fallo}");
        }
    }
}
