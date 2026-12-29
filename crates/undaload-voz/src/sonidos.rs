//! Los sonidos de la app, los gestos de Undine y la música. Todo es agua, cristal y la voz de Perla, en la misma escala.

/// Lo que se puede oír.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sonido {
    /// Se manda un mensaje.
    Envia,
    /// Empieza a buscar.
    Busca,
    /// Llega lo primero de una búsqueda.
    Llega,
    /// Empieza una descarga.
    Empieza,
    /// Se para.
    Para,
    /// Y sigue.
    Sigue,
    /// Termina una descarga.
    Termina,
    /// Algo no se ha podido hacer.
    Falla,
    /// Algo se va a la Papelera o de una lista.
    Papelera,
    /// Y vuelve.
    Deshace,
    /// Se vacía entera.
    Vacia,
    /// Se enciende el modo privado.
    PrivadoSi,
    /// Se apaga.
    PrivadoNo,
    /// Tor ha conectado.
    TorSi,
    /// Tor se ha perdido.
    TorNo,
    /// Se manda a la tele.
    Tele,
    /// Un momento grande.
    Logro,
    /// Undine sale del agua.
    UndineSale,
    /// Y vuelve a entrar.
    UndineEntra,
    /// La música de la primera vez, a la medida de Undine cuando se presenta.
    Entradilla,
    /// La app se ha actualizado y está lista.
    AlDia,
    /// Se ha acabado de preparar por primera vez.
    Empezamos,
    /// Algo que hace Undine sin palabras.
    Undine(Gesto),
}

/// Lo que hace Undine con la voz cuando no dice nada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gesto {
    Saluda,
    Despide,
    Piensa,
    Busca,
    Encuentra,
    NoEncuentra,
    Duda,
    Sorpresa,
    Risa,
    Alegria,
    Orgullo,
    Verguenza,
    Pena,
    Animo,
    Asiente,
    Bosteza,
    Duerme,
    Despierta,
    Tararea,
    Tocada,
    Mareo,
    Miedo,
    Enfado,
    Estornudo,
    Ternura,
    Espera,
    Asombro,
    Frio,
    Esfuerzo,
}

impl Gesto {
    /// Todos.
    pub const TODOS: [Self; 29] = [
        Self::Saluda,
        Self::Despide,
        Self::Piensa,
        Self::Busca,
        Self::Encuentra,
        Self::NoEncuentra,
        Self::Duda,
        Self::Sorpresa,
        Self::Risa,
        Self::Alegria,
        Self::Orgullo,
        Self::Verguenza,
        Self::Pena,
        Self::Animo,
        Self::Asiente,
        Self::Bosteza,
        Self::Duerme,
        Self::Despierta,
        Self::Tararea,
        Self::Tocada,
        Self::Mareo,
        Self::Miedo,
        Self::Enfado,
        Self::Estornudo,
        Self::Ternura,
        Self::Espera,
        Self::Asombro,
        Self::Frio,
        Self::Esfuerzo,
    ];
}

impl Sonido {
    /// Todos menos los de Undine.
    pub const TODOS: [Self; 22] = [
        Self::Envia,
        Self::Busca,
        Self::Llega,
        Self::Empieza,
        Self::Para,
        Self::Sigue,
        Self::Termina,
        Self::Falla,
        Self::Papelera,
        Self::Deshace,
        Self::Vacia,
        Self::PrivadoSi,
        Self::PrivadoNo,
        Self::TorSi,
        Self::TorNo,
        Self::Tele,
        Self::Logro,
        Self::UndineSale,
        Self::UndineEntra,
        Self::Entradilla,
        Self::AlDia,
        Self::Empezamos,
    ];

    /// Sus tomas. Lo que se repite tiene varias, para que no canse.
    pub(crate) fn tomas(self) -> &'static [&'static [u8]] {
        match self {
            Self::Envia => &[
                include_bytes!("../audios/sonidos/enviar-1.m4a"),
                include_bytes!("../audios/sonidos/enviar-2.m4a"),
                include_bytes!("../audios/sonidos/enviar-3.m4a"),
            ],
            Self::Busca => &[
                include_bytes!("../audios/sonidos/buscar-1.m4a"),
                include_bytes!("../audios/sonidos/buscar-2.m4a"),
                include_bytes!("../audios/sonidos/buscar-3.m4a"),
            ],
            Self::Llega => &[
                include_bytes!("../audios/sonidos/llega-1.m4a"),
                include_bytes!("../audios/sonidos/llega-2.m4a"),
            ],
            Self::Empieza => &[
                include_bytes!("../audios/sonidos/empieza-1.m4a"),
                include_bytes!("../audios/sonidos/empieza-2.m4a"),
                include_bytes!("../audios/sonidos/empieza-3.m4a"),
            ],
            Self::Para => &[
                include_bytes!("../audios/sonidos/para-1.m4a"),
                include_bytes!("../audios/sonidos/para-2.m4a"),
            ],
            Self::Sigue => &[
                include_bytes!("../audios/sonidos/sigue-1.m4a"),
                include_bytes!("../audios/sonidos/sigue-2.m4a"),
            ],
            Self::Termina => &[
                include_bytes!("../audios/sonidos/termina-1.m4a"),
                include_bytes!("../audios/sonidos/termina-2.m4a"),
                include_bytes!("../audios/sonidos/termina-3.m4a"),
            ],
            Self::Falla => &[
                include_bytes!("../audios/sonidos/falla-1.m4a"),
                include_bytes!("../audios/sonidos/falla-2.m4a"),
            ],
            Self::Papelera => &[
                include_bytes!("../audios/sonidos/papelera-1.m4a"),
                include_bytes!("../audios/sonidos/papelera-2.m4a"),
            ],
            Self::Deshace => &[
                include_bytes!("../audios/sonidos/deshacer-1.m4a"),
                include_bytes!("../audios/sonidos/deshacer-2.m4a"),
            ],
            Self::Vacia => &[
                include_bytes!("../audios/sonidos/vacia-1.m4a"),
                include_bytes!("../audios/sonidos/vacia-2.m4a"),
            ],
            Self::PrivadoSi => &[include_bytes!("../audios/sonidos/privado-si-1.m4a")],
            Self::PrivadoNo => &[include_bytes!("../audios/sonidos/privado-no-1.m4a")],
            Self::TorSi => &[include_bytes!("../audios/sonidos/tor-si-1.m4a")],
            Self::TorNo => &[include_bytes!("../audios/sonidos/tor-no-1.m4a")],
            Self::Tele => &[include_bytes!("../audios/sonidos/tele-1.m4a")],
            Self::Logro => &[
                include_bytes!("../audios/sonidos/logro-1.m4a"),
                include_bytes!("../audios/sonidos/logro-2.m4a"),
            ],
            Self::UndineSale => &[
                include_bytes!("../audios/sonidos/undine-sale-1.m4a"),
                include_bytes!("../audios/sonidos/undine-sale-2.m4a"),
            ],
            Self::UndineEntra => &[
                include_bytes!("../audios/sonidos/undine-entra-1.m4a"),
                include_bytes!("../audios/sonidos/undine-entra-2.m4a"),
            ],
            Self::Entradilla => &[include_bytes!("../audios/sonidos/entradilla.m4a")],
            Self::AlDia => &[include_bytes!("../audios/sonidos/al-dia.m4a")],
            Self::Empezamos => &[include_bytes!("../audios/sonidos/empezamos.m4a")],
            Self::Undine(Gesto::Saluda) => &[
                include_bytes!("../audios/sonidos/gesto-saluda-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-saluda-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-saluda-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-saluda-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-saluda-5.m4a"),
            ],
            Self::Undine(Gesto::Despide) => &[
                include_bytes!("../audios/sonidos/gesto-despide-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-despide-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-despide-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-despide-4.m4a"),
            ],
            Self::Undine(Gesto::Piensa) => &[
                include_bytes!("../audios/sonidos/gesto-piensa-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-piensa-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-piensa-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-piensa-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-piensa-5.m4a"),
            ],
            Self::Undine(Gesto::Busca) => &[
                include_bytes!("../audios/sonidos/gesto-busca-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-busca-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-busca-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-busca-4.m4a"),
            ],
            Self::Undine(Gesto::Encuentra) => &[
                include_bytes!("../audios/sonidos/gesto-encuentra-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-encuentra-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-encuentra-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-encuentra-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-encuentra-5.m4a"),
            ],
            Self::Undine(Gesto::NoEncuentra) => &[
                include_bytes!("../audios/sonidos/gesto-no-encuentra-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-no-encuentra-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-no-encuentra-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-no-encuentra-4.m4a"),
            ],
            Self::Undine(Gesto::Duda) => &[
                include_bytes!("../audios/sonidos/gesto-duda-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-duda-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-duda-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-duda-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-duda-5.m4a"),
            ],
            Self::Undine(Gesto::Sorpresa) => &[
                include_bytes!("../audios/sonidos/gesto-sorpresa-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-sorpresa-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-sorpresa-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-sorpresa-4.m4a"),
            ],
            Self::Undine(Gesto::Risa) => &[
                include_bytes!("../audios/sonidos/gesto-risa-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-risa-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-risa-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-risa-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-risa-5.m4a"),
            ],
            Self::Undine(Gesto::Alegria) => &[
                include_bytes!("../audios/sonidos/gesto-alegria-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-alegria-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-alegria-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-alegria-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-alegria-5.m4a"),
            ],
            Self::Undine(Gesto::Orgullo) => &[
                include_bytes!("../audios/sonidos/gesto-orgullo-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-orgullo-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-orgullo-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-orgullo-4.m4a"),
            ],
            Self::Undine(Gesto::Verguenza) => &[
                include_bytes!("../audios/sonidos/gesto-verguenza-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-verguenza-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-verguenza-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-verguenza-4.m4a"),
            ],
            Self::Undine(Gesto::Pena) => &[
                include_bytes!("../audios/sonidos/gesto-pena-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-pena-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-pena-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-pena-4.m4a"),
            ],
            Self::Undine(Gesto::Animo) => &[
                include_bytes!("../audios/sonidos/gesto-animo-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-animo-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-animo-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-animo-4.m4a"),
            ],
            Self::Undine(Gesto::Asiente) => &[
                include_bytes!("../audios/sonidos/gesto-asiente-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-asiente-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-asiente-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-asiente-4.m4a"),
            ],
            Self::Undine(Gesto::Bosteza) => &[
                include_bytes!("../audios/sonidos/gesto-bosteza-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-bosteza-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-bosteza-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-bosteza-4.m4a"),
            ],
            Self::Undine(Gesto::Duerme) => &[
                include_bytes!("../audios/sonidos/gesto-duerme-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-duerme-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-duerme-3.m4a"),
            ],
            Self::Undine(Gesto::Despierta) => &[
                include_bytes!("../audios/sonidos/gesto-despierta-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-despierta-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-despierta-3.m4a"),
            ],
            Self::Undine(Gesto::Tararea) => &[
                include_bytes!("../audios/sonidos/gesto-tararea-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-tararea-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-tararea-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-tararea-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-tararea-5.m4a"),
            ],
            Self::Undine(Gesto::Tocada) => &[
                include_bytes!("../audios/sonidos/gesto-tocada-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-tocada-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-tocada-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-tocada-4.m4a"),
                include_bytes!("../audios/sonidos/gesto-tocada-5.m4a"),
            ],
            Self::Undine(Gesto::Mareo) => &[
                include_bytes!("../audios/sonidos/gesto-mareo-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-mareo-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-mareo-3.m4a"),
            ],
            Self::Undine(Gesto::Miedo) => &[
                include_bytes!("../audios/sonidos/gesto-miedo-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-miedo-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-miedo-3.m4a"),
            ],
            Self::Undine(Gesto::Enfado) => &[
                include_bytes!("../audios/sonidos/gesto-enfado-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-enfado-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-enfado-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-enfado-4.m4a"),
            ],
            Self::Undine(Gesto::Estornudo) => &[
                include_bytes!("../audios/sonidos/gesto-estornudo-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-estornudo-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-estornudo-3.m4a"),
            ],
            Self::Undine(Gesto::Ternura) => &[
                include_bytes!("../audios/sonidos/gesto-ternura-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-ternura-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-ternura-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-ternura-4.m4a"),
            ],
            Self::Undine(Gesto::Espera) => &[
                include_bytes!("../audios/sonidos/gesto-espera-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-espera-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-espera-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-espera-4.m4a"),
            ],
            Self::Undine(Gesto::Asombro) => &[
                include_bytes!("../audios/sonidos/gesto-asombro-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-asombro-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-asombro-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-asombro-4.m4a"),
            ],
            Self::Undine(Gesto::Frio) => &[
                include_bytes!("../audios/sonidos/gesto-frio-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-frio-2.m4a"),
            ],
            Self::Undine(Gesto::Esfuerzo) => &[
                include_bytes!("../audios/sonidos/gesto-esfuerzo-1.m4a"),
                include_bytes!("../audios/sonidos/gesto-esfuerzo-2.m4a"),
                include_bytes!("../audios/sonidos/gesto-esfuerzo-3.m4a"),
                include_bytes!("../audios/sonidos/gesto-esfuerzo-4.m4a"),
            ],
        }
    }

    /// Lo hace ella con su voz: va con el volumen y el interruptor de la voz.
    #[must_use]
    pub fn es_gesto(self) -> bool {
        matches!(self, Self::Undine(_))
    }

    /// Son grandes y salen poco: no se bajan aunque acabe de sonar otro.
    pub(crate) fn es_grande(self) -> bool {
        matches!(
            self,
            Self::Termina | Self::Logro | Self::Falla | Self::TorNo | Self::Entradilla
        )
    }
}
