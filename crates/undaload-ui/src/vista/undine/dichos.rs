//! Lo que dice Undine: pocas palabras, y distintas cada vez. Lo que hay que saber ya está escrito en la conversación;
//! esto es cómo le sienta.

use undaload_sistema::celebradas::{Estacion, Fiesta};

use super::emocion::Emocion;

/// Lo que se le escapa al oír lo que se le pide.
pub fn al_oir(e: Emocion) -> &'static [&'static str] {
    match e {
        Emocion::Miedo => &[
            "Ay, ay, ay… ¿de miedo?",
            "¿Y si dejamos la luz encendida?",
            "Yo busco, pero tú miras primero",
            "¿Has oído eso?",
        ],
        Emocion::Risa => &[
            "¡Ja, ja, ja! Ya me estoy riendo",
            "¡Me parto!",
            "¡Que me da la risa!",
            "De esas necesito yo una",
        ],
        Emocion::Lista => &[
            "Ajá. Déjame ver el código…",
            "Modo empollona: activado",
            "Esto lo resuelvo yo",
            "Interesante, muy interesante",
        ],
        Emocion::Amor => &[
            "Ay, qué bonito…",
            "¡Me derrito!",
            "El corazón, a mil",
            "¿Llevas pañuelos?",
        ],
        Emocion::Accion => &[
            "¡Vamos allá!",
            "Nadie se mueva. Bueno, tú sí",
            "¡A por ello!",
            "Sujétame la gota",
        ],
        Emocion::Espacio => &[
            "Tres, dos, uno… ¡despegue!",
            "¡Mira cuántas estrellas!",
            "Llevo el casco puesto",
            "Allá arriba también habrá mares",
        ],
        Emocion::Musica => &[
            "¡Sube el volumen!",
            "Esta me la sé",
            "Ya no puedo estarme quieta",
            "Un, dos, tres y…",
        ],
        Emocion::Juego => &[
            "¡Pido primera!",
            "Una partida y lo dejo",
            "Prepárate para perder",
            "¿Jugamos?",
        ],
        Emocion::Lectura => &[
            "Shh… estoy leyendo",
            "Un capítulo más y ya",
            "Me encanta cómo huelen",
            "¿Me lo lees tú?",
        ],
        Emocion::Magia => &[
            "¡Abracadabra!",
            "Y ahora… ¡tachán!",
            "Cuidado, que esto va cargado",
            "Un poco de polvo de mar y listo",
        ],
        Emocion::Misterio => &[
            "Mmm… aquí hay gato encerrado",
            "Que nadie salga de la sala",
            "Tengo una pista",
            "Elemental",
        ],
        Emocion::Cocina => &[
            "¡Qué hambre me está entrando!",
            "Una pizca de sal, y de eso sé",
            "¡Oído, cocina!",
            "Huele que alimenta",
        ],
        Emocion::Mar => &[
            "¡Eso es mi casa!",
            "¡Al agua!",
            "Saluda a los peces de mi parte",
            "De esto sé un rato",
        ],
        Emocion::Drama => &[
            "Ay… esa me hace llorar",
            "No estoy llorando, es que soy de agua",
            "Ven, que la vemos juntos",
            "Trae pañuelos",
        ],
        Emocion::Infancia => &[
            "¡Yo también quiero!",
            "¡Mira, un globo!",
            "¿Podemos verla otra vez?",
            "¡Bieeen!",
        ],
        Emocion::Asombro => &[
            "¡Hala!",
            "Qué maravilla…",
            "¡Mira eso!",
            "Se me han puesto los ojos como estrellas",
        ],
        Emocion::Deporte => &[
            "¡Goool!",
            "¡Calienta, que sales!",
            "¡Vamos, equipo!",
            "Lo importante es ganar. Digo, participar",
        ],
        Emocion::Cine => &[
            "¡Traigo palomitas!",
            "Shh, que empieza",
            "¿Pasillo o centro?",
            "Apaga la luz",
        ],
        Emocion::Navidad => &[
            "¡Feliz Navidad!",
            "¿Ha nevado ya?",
            "¿Hay algo para mí?",
            "¡Turrón!",
        ],
        Emocion::Arte => &[
            "Un poco más de azul aquí…",
            "¡Qué colores!",
            "Quieto, que te retrato",
            "Yo soy más de puntos",
        ],
        Emocion::Oeste => &[
            "En este mar no cabemos los dos",
            "Forastero…",
            "Desenfunda",
            "¡Yiiija!",
        ],
        Emocion::Rubor => &[
            "Uy… yo no miro",
            "Me tapo los ojos, ¿vale?",
            "Ejem. Avísame cuando acabes",
        ],
        Emocion::Contenta => &[
            "¡Hola!",
            "¡Aquí estoy!",
            "¡Qué bien verte!",
            "¿Qué buscamos hoy?",
        ],
        Emocion::Mareo => &[
            "¡Para, para, que me mareo!",
            "Todo me da vueltas…",
            "¿Cuántos deditos tienes?",
        ],
        Emocion::Pirata => &[
            "¡Al abordaje!",
            "¿Alguien ha dicho tesoro?",
            "¡Izad las velas!",
            "Yo pongo el mar, tú el barco",
        ],
        Emocion::Realeza => &[
            "Su Majestad ha hablado",
            "Traed lo mejor del reino",
            "¡Dejad paso!",
            "Me queda bien, ¿eh?",
        ],
        Emocion::Heroina => &[
            "¡Undine, al rescate!",
            "No todas llevan capa. Yo sí",
            "¡Allá voy!",
            "El agua siempre vuelve",
        ],
        Emocion::Anime => &[
            "¡Kawaii!",
            "¡Este es mi capítulo favorito!",
            "¡Con el poder de las mareas!",
            "Se me ponen los ojos enormes",
        ],
        Emocion::Robot => &[
            "Bip, bup. Procesando…",
            "Afirmativo",
            "Cero uno cero… ay, me he perdido",
            "Soy de agua, pero disimulo",
        ],
        Emocion::Ciencia => &[
            "A ver qué pasa si mezclo…",
            "¡Eureka!",
            "Todo muy científico",
            "Esto burbujea bien",
        ],
        Emocion::Naturaleza => &[
            "Shh… mira, una mariposa",
            "Qué bien se está aquí",
            "Huele a hierba mojada",
            "Todo verde y todo azul",
        ],
        Emocion::Animales => &[
            "¡Ay, qué monada!",
            "¿Nos lo quedamos?",
            "Ven, bonito, ven",
            "A este no le asusta el agua",
        ],
        Emocion::Dinosaurio => &[
            "¡Rawrrr!",
            "Cuidado, que muerdo",
            "Pequeña, pero jurásica",
            "¡Grrr! ¿Te he asustado?",
        ],
        Emocion::Viaje => &[
            "¿Hacia dónde queda eso?",
            "¡La maleta ya está!",
            "Todo recto y luego al mar",
            "Me pido ventanilla",
        ],
        Emocion::Verano => &[
            "¡Al agua, patos!",
            "¿Y la crema?",
            "De aquí no me saca nadie",
            "¡Qué solecito!",
        ],
        Emocion::Lluvia => &[
            "¡Llueve! ¡Qué bien!",
            "Ven, cabemos los dos",
            "Son primas mías",
            "Plic, plic, plic…",
        ],
        Emocion::Fiesta => &[
            "¡Que empiece la fiesta!",
            "¡Sopla, sopla!",
            "¿Quién trae la tarta?",
            "¡Bravo!",
        ],
        Emocion::Brujas => &[
            "Je, je, je…",
            "¿Truco o trato?",
            "Ojo de rana, cola de pez…",
            "Esta escoba no flota",
        ],
        Emocion::Motor => &[
            "¡Rrrum, rrrum!",
            "¡Agárrate!",
            "Última vuelta",
            "¡Paso, paso, paso!",
        ],
        Emocion::Rock => &[
            "¡Uno, dos, tres y…!",
            "¡Más alto!",
            "Esto va a once",
            "¡Buenas noches, público!",
        ],
        Emocion::Orquesta => &[
            "Maestra, cuando quiera",
            "Ahora los violines…",
            "Silencio en la sala",
            "Piano… pianísimo…",
        ],
        Emocion::Canto => &[
            "¡Laaaa, la, la!",
            "Probando, probando",
            "Esta la canto yo",
            "¿Hacemos un dúo?",
        ],
        Emocion::Baile => &[
            "¡Y olé!",
            "¿Me concedes este baile?",
            "Los pies van solos",
            "Una vueltecita más",
        ],
        Emocion::Estudio => &[
            "Atención, que entra en el examen",
            "Lección uno",
            "Muy buena pregunta",
            "¿Alguna duda?",
        ],
        Emocion::Obra => &[
            "¡Manos a la obra!",
            "Esto lo arreglo yo",
            "Aquí va un clavo",
            "Medir dos veces, cortar una",
        ],
        Emocion::Guardia => &[
            "Por aquí no pasa nadie",
            "Yo vigilo",
            "Bajo mi escudo, tranquilo",
            "¡Alto! ¿Quién va?",
        ],
        Emocion::Calma => &[
            "Coge aire… y suéltalo",
            "Ommm…",
            "Sin prisa",
            "Escucha las olas",
        ],
        Emocion::Poesia => &[
            "Verde que te quiero… azul",
            "Espera, que me viene un verso",
            "Con lágrimas de tinta",
            "Rima con mar, casi todo",
        ],
        Emocion::Frio => &[
            "¡Brrr! ¡Qué frío!",
            "¿Me haces sitio en la manta?",
            "Si me congelo, déjame al sol",
            "¡Está nevando!",
        ],
        Emocion::Dragones => &[
            "¡Mira quién ha venido!",
            "No quema, salpica",
            "¿A que es bonito?",
            "Come burbujas, tranquilo",
        ],
        Emocion::Historia => &[
            "Hace mucho, mucho tiempo…",
            "Todos los mares llevan a Roma",
            "Yo estuve allí. Bueno, mi abuela",
            "Dice aquí el papiro…",
        ],
        Emocion::Saludo => &[
            "¡Hola, hola!",
            "¡Buenas!",
            "¡Ya estás aquí!",
            "¿Qué hacemos hoy?",
        ],
        Emocion::Gracias => &["¡A ti!", "Para eso estoy", "Ay, qué gusto", "Toma, para ti"],
        Emocion::Animo => &[
            "¡Venga, que tú puedes!",
            "¡Ánimo!",
            "¡Un poco más!",
            "¡Dame una U! ¡Dame una N!",
        ],
        Emocion::Orgullo => &[
            "Lo he hecho yo",
            "De nada, de nada",
            "¿Has visto qué arte?",
            "Medalla para mí",
        ],
        Emocion::Sorpresa => &["¿¡Eh!?", "¡No me lo esperaba!", "¡Uy!", "¿De verdad?"],
        Emocion::Curiosa => &[
            "¿Y eso qué es?",
            "¿A ver, a ver?",
            "Cuéntame más",
            "Mmm… ¿y si miro?",
        ],
        Emocion::Enfado => &[
            "¡Jum!",
            "Ya no te hablo. Bueno, sí",
            "Que no soy un timbre",
            "Hum.",
        ],
        Emocion::Aburrida => &[
            "Pues aquí estamos…",
            "¿Hacemos algo?",
            "Cuento olas. Voy por la mil",
            "Bostezo…",
        ],
        Emocion::Atenta => &["¡Lo veo venir!"],
        Emocion::Atrapa => &["¡Lo tengo, lo tengo!"],
        Emocion::Escapa => &["Con lo cerca que estaba…"],
        Emocion::Trasnocha => &["Una ola más y a dormir"],
        Emocion::Golpe => &["Ha sido solo un coscorrón"],
        Emocion::Estreno => &["¿Me queda bien el lazo?"],
        Emocion::Tarta => &["¡Pide un deseo!"],
        Emocion::SinCable => &["Esto iba aquí… ¿no?"],
        Emocion::Barre => &["Espuma fuera"],
        Emocion::Sol => &["Qué bien me sienta el sol"],
        Emocion::Noche => &["Enciendo yo la luz"],
        Emocion::Oidos => &["¡Que te oigo, que te oigo!"],
        Emocion::Pergamino => &["Esto llega hasta el fondo del mar"],
        Emocion::Espera => &["Tengo toda la marea por delante"],
        Emocion::Doble => &["¿Estoy viendo doble?"],
        Emocion::Maletas => &["¡Ya estás aquí!"],
        Emocion::Complice => &[
            "Esto queda entre nosotros",
            "Ya sabes…",
            "Tú y yo nos entendemos",
            "Guiño, guiño",
        ],
    }
}

/// Con el resultado ya delante.
pub const HALLADO: [&str; 6] = [
    "¡Mira lo que he pescado!",
    "¡Lo tengo!",
    "Esto te va a gustar",
    "¡Aquí está!",
    "Recién sacado del agua",
    "¿Qué tal estos?",
];
pub const NADA: [&str; 4] = [
    "Vaya… ni una burbuja",
    "He mirado hasta en el fondo",
    "Nada. ¿Probamos con otro nombre?",
    "Se me ha escapado",
];
/// El modelo no cabe en la memoria, y cuando por fin cabe.
pub const NO_QUEPO: &str = "No quepo… ¿me haces un hueco?";
pub const YA_QUEPO: [&str; 3] = [
    "¡Ya quepo! Gracias",
    "¡Aaah, qué gusto! Ya estoy dentro",
    "¡Hueco! Voy con lo tuyo",
];
/// Mientras busca o piensa.
pub const FAENA: [&str; 8] = [
    "Tecleo, tecleo…",
    "A ver qué hay por aquí…",
    "Me sumerjo un momento",
    "Mmm… déjame pensar",
    "Casi lo veo…",
    "Buceando por las fuentes",
    "Un segundito",
    "Removiendo el fondo…",
];
/// Al tocarla.
pub const TOCADA: [&str; 10] = [
    "¡Je, je! ¡Cosquillas!",
    "¡Splash!",
    "¡Poder de las mareas!",
    "¡Otra vez, otra vez!",
    "¡Mira lo que hago!",
    "¡Glup!",
    "Soy de agua, ¿sabes?",
    "¡Yupi!",
    "¿Echamos una carrera a nado?",
    "¡Me has salpicado!",
];
/// Al tocarla cuando está a lo suyo.
pub const OCUPADA: [&str; 4] = [
    "¡Estoy en ello!",
    "¡Que me desconcentras!",
    "Ya casi, ya casi…",
    "¡Voy, voy!",
];

/// Lo que propone buscar: cómo lo dice, qué se escribe por la persona, y con qué cara.
pub const IDEAS: [(&str, &str, Emocion); 54] = [
    (
        "¿Y si nos asustamos un poco?",
        "Nosferatu, de 1922",
        Emocion::Miedo,
    ),
    (
        "¿Una de miedo de las de antes?",
        "La noche de los muertos vivientes",
        Emocion::Miedo,
    ),
    (
        "¿Nos reímos un rato?",
        "El maquinista de la General",
        Emocion::Risa,
    ),
    (
        "¿Te apetece algo de Méliès?",
        "Películas de Georges Méliès",
        Emocion::Risa,
    ),
    (
        "¿Vamos a la Luna?",
        "Viaje a la Luna, de Méliès",
        Emocion::Espacio,
    ),
    (
        "¿Vemos fotos del Hubble?",
        "Fotos del telescopio Hubble",
        Emocion::Espacio,
    ),
    (
        "¿Ponemos música?",
        "Las cuatro estaciones de Vivaldi",
        Emocion::Musica,
    ),
    (
        "¿Algo de jazz para trabajar?",
        "Jazz tranquilo para trabajar",
        Emocion::Musica,
    ),
    (
        "¿Echamos una partida?",
        "Un juego de estrategia para mi Mac",
        Emocion::Juego,
    ),
    ("¿Un juego de carreras?", "SuperTuxKart", Emocion::Juego),
    (
        "¿Y si leemos algo?",
        "20.000 leguas de viaje submarino",
        Emocion::Mar,
    ),
    (
        "¿Te atreves con el Quijote?",
        "Don Quijote de la Mancha en epub",
        Emocion::Lectura,
    ),
    (
        "¿Resolvemos un caso?",
        "Sherlock Holmes en español",
        Emocion::Misterio,
    ),
    (
        "¿Un poco de poesía?",
        "Poemas de Antonio Machado",
        Emocion::Lectura,
    ),
    (
        "¿Editamos un vídeo?",
        "Un editor de vídeo gratuito",
        Emocion::Lista,
    ),
    ("¿Dibujamos?", "Un programa para dibujar", Emocion::Arte),
    (
        "¿Cambiamos el fondo de pantalla?",
        "Fondos de pantalla del mar en 4K",
        Emocion::Mar,
    ),
    (
        "¿Un cuadro de Van Gogh?",
        "La noche estrellada de Van Gogh",
        Emocion::Arte,
    ),
    (
        "¿Probamos un modelo de IA?",
        "Un modelo de chat que quepa en mi Mac",
        Emocion::Lista,
    ),
    (
        "¿Cocinamos algo?",
        "Libros de recetas de cocina",
        Emocion::Cocina,
    ),
    (
        "¿Una del Oeste?",
        "Películas del Oeste clásicas",
        Emocion::Oeste,
    ),
    ("¿Dibujos animados?", "Big Buck Bunny", Emocion::Infancia),
    (
        "¿Una de robots?",
        "Cuentos de robots en audiolibro",
        Emocion::Asombro,
    ),
    (
        "¿Un cuento con magia?",
        "Cuentos de los hermanos Grimm",
        Emocion::Magia,
    ),
    (
        "¿Buscamos un tesoro?",
        "La isla del tesoro en español",
        Emocion::Pirata,
    ),
    (
        "¿Y una de piratas?",
        "Películas de piratas clásicas",
        Emocion::Pirata,
    ),
    (
        "¿Vamos de safari?",
        "Documentales de animales",
        Emocion::Animales,
    ),
    ("¿Vídeos de gatitos?", "Vídeos de gatos", Emocion::Animales),
    (
        "¿Rugimos un poco?",
        "Documentales de dinosaurios",
        Emocion::Dinosaurio,
    ),
    (
        "¿Nos vamos de viaje?",
        "La vuelta al mundo en ochenta días",
        Emocion::Viaje,
    ),
    (
        "¿Mapas para ir sin cobertura?",
        "Mapas sin conexión de España",
        Emocion::Viaje,
    ),
    (
        "¿Oímos llover?",
        "Sonidos de lluvia para dormir",
        Emocion::Lluvia,
    ),
    (
        "¿Un ratito de calma?",
        "Música para meditar",
        Emocion::Calma,
    ),
    ("¿Subimos esto a once?", "Rock libre en FLAC", Emocion::Rock),
    (
        "¿Nos ponemos elegantes?",
        "La quinta sinfonía de Beethoven",
        Emocion::Orquesta,
    ),
    (
        "¿Un violín para la tarde?",
        "Canon de Pachelbel",
        Emocion::Orquesta,
    ),
    ("¿Bailamos?", "Flamenco y sevillanas", Emocion::Baile),
    (
        "¿Aprendemos algo nuevo?",
        "Un curso de Python en español",
        Emocion::Estudio,
    ),
    (
        "¿Practicamos inglés?",
        "Audiolibros sencillos en inglés",
        Emocion::Estudio,
    ),
    (
        "¿Fabricamos algo?",
        "Piezas para imprimir en 3D",
        Emocion::Obra,
    ),
    (
        "¿Vamos al laboratorio?",
        "Vídeos de experimentos de física",
        Emocion::Ciencia,
    ),
    (
        "¿Miramos el bosque?",
        "Fondos de pantalla de bosques en 4K",
        Emocion::Naturaleza,
    ),
    (
        "¿Y si volamos en dragón?",
        "Battle for Wesnoth",
        Emocion::Dragones,
    ),
    (
        "¿Una vuelta rápida?",
        "Un juego de coches para mi Mac",
        Emocion::Motor,
    ),
    (
        "¿Viajamos a Roma?",
        "Los últimos días de Pompeya",
        Emocion::Historia,
    ),
    (
        "¿Qué hacían los vikingos?",
        "Libros de historia de los vikingos",
        Emocion::Historia,
    ),
    (
        "¿Te leo unos versos?",
        "Veinte sonetos de Quevedo",
        Emocion::Poesia,
    ),
    (
        "¿Revisamos la seguridad?",
        "Un gestor de contraseñas libre",
        Emocion::Guardia,
    ),
    (
        "¿Un robot que ayude?",
        "Un modelo de IA pequeño en español",
        Emocion::Robot,
    ),
    (
        "¿Anime del bueno?",
        "Una serie de anime en español",
        Emocion::Anime,
    ),
    (
        "¿Salvamos el mundo?",
        "Seriales de aventuras de los de antes",
        Emocion::Heroina,
    ),
    (
        "¿Cantamos?",
        "Un programa de karaoke gratis",
        Emocion::Canto,
    ),
    (
        "¿Un cuento de reyes?",
        "Cuentos de Andersen",
        Emocion::Realeza,
    ),
    (
        "¿Echamos una siesta?",
        "Ruido blanco y olas del mar",
        Emocion::Calma,
    ),
];

/// Al empezar el día, por la hora que es: de madrugada, por la mañana, a mediodía, por la tarde y de noche. La primera de cada rato es la más sencilla: la de los días de luto.
pub const BUENAS: [&[&str]; 5] = [
    &[
        "¿Tú tampoco duermes?",
        "Shh… que es de madrugada",
        "Qué tarde, ¿no? O qué pronto",
        "A esta hora solo estamos tú, yo y los faros",
        "Bajo la voz, que está todo a oscuras",
        "Un capítulo más, dijiste",
        "La marea alta es cuando nadie mira",
        "He apagado las olas de arriba, por no molestar",
        "¿Insomnio o maratón?",
        "El café ya no, ¿eh?",
        "Dejo una luz encendida",
        "De madrugada el mar suena distinto",
        "Si bostezas tú, bostezo yo",
        "Ni las gaviotas están despiertas",
        "Hay más estrellas que barcos",
        "Mañana lo contamos como «ayer»",
        "Ya estoy en pijama",
        "La almohada pregunta por ti",
        "Te hago compañía y no digo nada",
        "Hora de las películas raras",
        "¿Ponemos algo cortito?",
        "Yo vigilo las descargas. Tú, a dormir",
        "Queda menos noche que película",
        "Qué bien se oye el silencio",
    ],
    &[
        "¡Buenos días!",
        "¿Ya has desayunado?",
        "¡Arriba, que hay marea!",
        "El agua está fría. Yo aviso",
        "Tostada en una mano, ratón en la otra",
        "Aún tengo la marca de la almohada",
        "Hoy el mar ha salido peinado",
        "¿Café solo o con olas?",
        "Acabo de abrir las persianas del fondo",
        "Me he despertado antes que las gaviotas",
        "¿Empezamos por lo fácil?",
        "Cinco minutos más… No, ya estoy",
        "Huele a pan y a sal",
        "Traigo la red vacía. Por ahora",
        "¡Marea baja! Se ve todo mejor",
        "He dormido con la coleta puesta",
        "He puesto el sol a calentar",
        "¿Qué toca hoy?",
        "Buenas. He guardado sitio",
        "Primera ola del día, para ti",
        "Antes de nada: ¿zumo?",
        "He barrido la arena de la entrada",
        "Un estiramiento y voy",
        "Mañana de las de hacer cosas",
    ],
    &[
        "¡Buenas! ¿Has comido?",
        "¡Hola, hola!",
        "¡Qué bien verte!",
        "¿Siesta o peli? Hay quien hace las dos",
        "Se me ha pegado el arroz",
        "A esta hora flota todo",
        "¿Postre? Yo pongo el helado",
        "No nades recién comida, dicen. Yo no hago caso",
        "El sol está justo encima",
        "¿Qué ponemos de fondo para comer?",
        "Medio despierta, medio dormida",
        "He puesto un plato más",
        "Digestión: se ruega no salpicar",
        "Capítulo corto, que se enfría",
        "¿Sobremesa larga?",
        "Aquí huele a paella o me lo invento",
        "Buena hora para algo ligero",
        "El mar está plano como un mantel",
        "Si te duermes, te guardo el minuto",
        "Ni frío ni calor. Agua",
        "Café y seguimos",
        "¡Anda, qué pronto! O qué tarde comes",
        "Voy a flotar un rato. Dime",
        "Hasta las olas van más despacio",
    ],
    &[
        "¡Buenas tardes!",
        "¿Merendamos algo?",
        "¡Aquí estoy!",
        "Mira qué naranja se pone el agua",
        "¿Qué tal ha ido el día?",
        "Traigo galletas. Se han mojado un poco",
        "La mejor luz es la de ahora",
        "¿Preparamos lo de esta noche?",
        "Se ha levantado viento",
        "Ya se ve el faro",
        "¿Libro, disco o partida?",
        "Tarde de lluvia o de sol, aquí siempre mojado",
        "Estaba contando olas. Voy por la cuatrocientas",
        "¿Un rato para ti?",
        "Empieza lo bueno",
        "Me has pillado peinándome",
        "Ninguna prisa hasta la noche",
        "¿Buscamos algo para la cena? Para verlo, digo",
        "Hoy el mar está de buen humor",
        "He encontrado una caracola. No suena a nada",
        "Suelta la mochila",
        "Hora oficial de merendar",
        "¿Por dónde íbamos?",
        "Hay sitio en la orilla",
    ],
    &[
        "¡Buenas noches!",
        "¿Peli y manta?",
        "¿Qué vemos hoy?",
        "Luces fuera, pantalla dentro",
        "Palomitas saladas. Es agua de mar",
        "¿Una larga o dos cortas?",
        "La luna ya está en su sitio",
        "Hoy eliges tú. Ayer también",
        "¿Terminamos lo empezado?",
        "He guardado el mejor sitio del sofá",
        "El faro está encendido. Podemos empezar",
        "¿Miedo, risa o llorar un poco?",
        "Prometo no contar el final",
        "Ya no quedan barcos. Solo nosotros",
        "Zapatos fuera",
        "¿Blanco y negro o a todo color?",
        "Media hora eligiendo y cinco minutos despiertos",
        "Esta noche hay mar de fondo",
        "¿Otro capítulo de lo de siempre?",
        "Bajo yo las persianas",
        "Si es de tiburones, la veo con un ojo",
        "Noche de las buenas",
        "¿Con subtítulos o a lo loco?",
        "Se oye el mar. O es el ventilador",
    ],
];
/// Las que son muy de España, y lo que se dice en los demás sitios.
pub const DE_AQUI: [(&str, &str); 3] = [
    (
        "Aquí huele a paella o me lo invento",
        "Aquí huele a comida o me lo invento",
    ),
    ("Antes de nada: ¿zumo?", "Antes de nada: ¿jugo?"),
    (
        "Tostada en una mano, ratón en la otra",
        "Café en una mano, la otra en el mar",
    ),
];
/// El lunes por la mañana.
pub const LUNES: [&str; 2] = [
    "Lunes. Yo tampoco he sido",
    "Empezamos flojito, que es lunes",
];
/// El viernes por la tarde.
pub const VIERNES: [&str; 2] = ["Viernes, y el mar lo sabe", "Se acabó. ¿Qué hacemos?"];
/// El domingo por la noche.
pub const DOMINGO: [&str; 2] = [
    "Último rato del domingo. Que sea bueno",
    "Al lunes ni nombrarlo",
];
/// La tercera vez que se abre en el día, y las que sigan.
pub const OTRA_VEZ: [&str; 2] = ["Ni me ha dado tiempo a secarme", "¿Dejo la puerta abierta?"];
/// Al día siguiente de haber celebrado algo.
pub const DESPUES_DE_FIESTA: [&str; 1] = ["Todavía hay puntos por el suelo"];

/// Los días señalados: mes, día, hasta qué día, lo que dice y con qué cara.
pub const FIESTAS: [(Fiesta, &str, Emocion); 33] = [
    (Fiesta::AñoNuevo, "¡Feliz año nuevo!", Emocion::Fiesta),
    (
        Fiesta::VisperaDeReyes,
        "¡Esta noche vienen los Reyes!",
        Emocion::Navidad,
    ),
    (
        Fiesta::Reyes,
        "¿Qué te han traído los Reyes?",
        Emocion::Navidad,
    ),
    (Fiesta::SanValentin, "¡Feliz San Valentín!", Emocion::Amor),
    (
        Fiesta::Carnaval,
        "¡Carnaval! Hoy vale cualquier disfraz",
        Emocion::Baile,
    ),
    (Fiesta::SanPatricio, "¡Feliz San Patricio!", Emocion::Fiesta),
    (
        Fiesta::LibroYRosa,
        "Hoy toca libro y rosa",
        Emocion::Lectura,
    ),
    (Fiesta::Libro, "Hoy es el día del libro", Emocion::Lectura),
    (
        Fiesta::Galaxia,
        "Que la marea te acompañe",
        Emocion::Espacio,
    ),
    (
        Fiesta::Oceanos,
        "¡Hoy es el día de los océanos!",
        Emocion::Mar,
    ),
    (
        Fiesta::Midsommar,
        "¡Feliz Midsommar! Hoy casi no anochece",
        Emocion::Naturaleza,
    ),
    (
        Fiesta::SanJuan,
        "¡Noche de San Juan! ¿Saltamos olas?",
        Emocion::Verano,
    ),
    (
        Fiesta::Tanabata,
        "Es Tanabata. ¿Qué deseo cuelgas?",
        Emocion::Magia,
    ),
    (
        Fiesta::Animales,
        "¡Hoy es el día de los animales!",
        Emocion::Animales,
    ),
    (Fiesta::Halloween, "¿Truco o trato?", Emocion::Brujas),
    (
        Fiesta::AccionDeGracias,
        "¡Feliz Acción de Gracias!",
        Emocion::Cocina,
    ),
    (
        Fiesta::SanNicolas,
        "Esta noche viene San Nicolás",
        Emocion::Navidad,
    ),
    (Fiesta::Nochebuena, "¡Feliz Nochebuena!", Emocion::Navidad),
    (Fiesta::Navidad, "¡Feliz Navidad!", Emocion::Navidad),
    (Fiesta::Uvas, "¿Tienes las uvas?", Emocion::Fiesta),
    (
        Fiesta::Nochevieja,
        "Al año le queda un rato",
        Emocion::Fiesta,
    ),
    (
        Fiesta::AñoNuevoLunar,
        "¡Feliz Año Nuevo Lunar!",
        Emocion::Fiesta,
    ),
    (
        Fiesta::MedioOtoño,
        "Hoy la luna sale entera",
        Emocion::Noche,
    ),
    (
        Fiesta::Holi,
        "¡Feliz Holi! Hoy el agua va de colores",
        Emocion::Arte,
    ),
    (
        Fiesta::Diwali,
        "¡Feliz Diwali! He encendido todas las luces",
        Emocion::Magia,
    ),
    (Fiesta::AñoNuevoHebreo, "Shaná tová", Emocion::Contenta),
    (Fiesta::Januca, "¡Feliz Janucá!", Emocion::Magia),
    (Fiesta::Ramadan, "Ramadán mubárak", Emocion::Saludo),
    (Fiesta::Eid, "Eid mubárak", Emocion::Saludo),
    (
        Fiesta::Empieza(Estacion::Primavera),
        "¡Ya es primavera!",
        Emocion::Naturaleza,
    ),
    (
        Fiesta::Empieza(Estacion::Verano),
        "¡Ya es verano!",
        Emocion::Verano,
    ),
    (
        Fiesta::Empieza(Estacion::Otoño),
        "Se nos va el verano…",
        Emocion::Lluvia,
    ),
    (
        Fiesta::Empieza(Estacion::Invierno),
        "¡Ha llegado el invierno!",
        Emocion::Frio,
    ),
];

/// El día que ha dicho la persona.
pub const CUMPLE: &str = "¡Feliz cumpleaños!";

/// El día de Año Nuevo, si ya se han visto los fuegos: se acuerda, y se pueden ver otra vez.
pub const TRAS_LOS_FUEGOS: [&str; 3] = [
    "Aún tengo gotas de colores en el pelo",
    "¿Viste el último? ¡Qué susto!",
    "¿Los vemos otra vez?",
];

/// Donde los Reyes no salen solos: se ofrecen.
pub const REYES: &str = "Hoy pasan los Reyes, ¿los vemos?";

/// Ha llegado algo que se estaba bajando.
pub const LLEGADA: [&str; 4] = [
    "¡Ya está «{t}»!",
    "¡Pescado! «{t}»",
    "«{t}» ya es tuyo",
    "Recién salido del agua: «{t}»",
];
/// Lo primero que llega en la vida.
pub const PRIMERA: [&str; 3] = [
    "¡La primera! «{t}»",
    "¡Tu primera descarga! «{t}»",
    "Así se empieza: «{t}»",
];
/// Lo que se le cuenta al modelo del rato que es, en el orden de [`BUENAS`]. No se enseña.
pub const COMO_ESTA_EL_DIA: [&str; 5] = [
    "la persona abre la app de madrugada: salúdala",
    "la persona abre la app por la mañana: salúdala",
    "la persona abre la app a mediodía: salúdala",
    "la persona abre la app por la tarde: salúdala",
    "la persona abre la app por la noche: salúdala",
];
/// Bajó algo hace días y no lo ha abierto.
pub const OLVIDADA: [&str; 4] = [
    "«{t}» lleva {n} días esperándote",
    "¿Y «{t}»? Sigue sin estrenar",
    "Descargaste «{t}» y ahí sigue",
    "Hay polvo en «{t}». ¿Abrimos?",
];
/// De una serie que se sigue hay capítulo, o lo habrá.
pub const CAPITULO: [&str; 3] = [
    "¡Hay capítulo nuevo de «{t}»!",
    "«{t}» trae novedades",
    "Capítulo fresco: «{t}»",
];
pub const MANANA: [&str; 2] = ["Mañana sale otro de «{t}»", "Ya queda poco: mañana, «{t}»"];
/// Una película que se acaba antes de que sea muy tarde.
pub const CABE: [&str; 3] = [
    "«{t}» cabe entera esta noche: {d}",
    "¿Peli? «{t}» dura {d}",
    "Da tiempo a «{t}» antes de dormir",
];
pub const REPETIDA: [&str; 3] = [
    "Tienes {n} copias de «{t}»",
    "«{t}» está {n} veces. ¿Dejamos una?",
    "Veo doble: «{t}»",
];
/// Lo que va detrás de lo último que se vio ya se tiene.
pub const SIGUIENTE: [&str; 3] = [
    "El siguiente de «{t}» ya está aquí",
    "¿Otro de «{t}»?",
    "«{t}»: te toca el siguiente",
];
pub const CASI: [&str; 3] = [
    "¡A «{t}» le quedan {d}!",
    "Ya casi acabas «{t}»",
    "Un empujoncito a «{t}» y listo",
];
/// Un libro o un cómic empezado.
pub const LEYENDO: [&str; 3] = [
    "¿Otro capítulo de «{t}»?",
    "Dejaste la hoja doblada en «{t}»",
    "«{t}» te guarda la página",
];
pub const HACE_UN_ANO: [&str; 2] = [
    "Hoy hace un año que descargaste «{t}»",
    "Un año ya con «{t}»",
];
/// Han terminado unas cuantas y no se han mirado.
pub const SIN_ESTRENAR: [&str; 2] = [
    "Hay {n} cosas nuevas sin mirar",
    "Te esperan {n} recién llegadas",
];
pub const PAPELERA: [&str; 2] = [
    "La Papelera guarda {d}. ¿La vaciamos?",
    "Hay {d} en la Papelera",
];
/// Se dejó algo a medias.
pub const A_MEDIAS: [&str; 3] = [
    "¿Seguimos con «{t}»?",
    "Nos quedamos a medias de «{t}»",
    "¿Y cómo acababa «{t}»?",
];
/// Va para largo.
pub const LARGA: [&str; 4] = [
    "¡Venga, «{t}», que tú puedes!",
    "«{t}» va por el {p} %",
    "Tiro de la caña: {p} % de «{t}»",
    "Ya queda menos para «{t}»",
];
/// Se ha apartado algo con malware.
pub const APARTADO: [&str; 3] = [
    "He apartado una cosa que no me gusta nada",
    "¡Alto ahí! Eso no entra",
    "Una traía bicho. Está encerrada",
];
/// Queda muy poco sitio.
pub const LLENO: [&str; 3] = [
    "Casi no quepo… ¿hacemos sitio?",
    "Queda poco disco. ¿Barremos?",
    "Esto está a rebosar",
];
/// Al despertarse.
pub const DESPIERTA: [&str; 3] = ["¿Eh? ¡No dormía!", "Mmm… ¿qué hora es?", "Soñaba con peces"];
/// Lo que se le da las gracias, se saluda o se le dice a ella, y no se busca.
pub const LE_HABLAN: [(&[&str], Emocion); 6] = [
    (
        &[
            "hola",
            "buenas",
            "buenos dias",
            "buenas tardes",
            "buenas noches",
            "que tal",
            "hey",
            "hi",
            "hello",
            "good morning",
            "good evening",
            "good night",
            "how are you",
            "你好",
            "嗨",
            "早上好",
            "晚上好",
            "晚安",
        ],
        Emocion::Saludo,
    ),
    (
        &[
            "gracias",
            "muchas gracias",
            "mil gracias",
            "eres genial",
            "te quiero",
            "eres la mejor",
            "thanks",
            "thank you",
            "you re the best",
            "i love you",
            "谢谢",
            "谢谢你",
            "我爱你",
        ],
        Emocion::Gracias,
    ),
    (
        &[
            "guapa",
            "que mona",
            "que bonita",
            "eres preciosa",
            "que linda",
            "que cuqui",
            "cute",
            "so cute",
            "you re cute",
            "你真可爱",
            "好可爱",
        ],
        Emocion::Rubor,
    ),
    (
        &[
            "estoy triste",
            "estoy cansado",
            "estoy cansada",
            "que mal dia",
            "me aburro",
            "no puedo mas",
            "i m sad",
            "i m tired",
            "i m bored",
            "我好累",
            "我很难过",
            "好无聊",
        ],
        Emocion::Animo,
    ),
    (
        &[
            "eres tonta",
            "no sirves",
            "que mala eres",
            "te odio",
            "callate",
            "shut up",
            "you re useless",
            "i hate you",
            "闭嘴",
            "我讨厌你",
        ],
        Emocion::Enfado,
    ),
    (
        &[
            "quien eres",
            "que eres",
            "como te llamas",
            "cuentame algo",
            "que haces",
            "who are you",
            "what are you",
            "what are you doing",
            "你是谁",
            "你在干什么",
        ],
        Emocion::Curiosa,
    ),
];
