//! Los sombreadores que están siempre a la vista, cada uno en su lámina.
//!
//! Con `El::shader`, Rune da a cada uno dos texturas y dos pasadas en cada fotograma, aunque esté quieto, y si alguno
//! lee un valor vivo recorre además el árbol entero. Con el agua en marcha eso era buena parte del gasto. Aquí cada uno
//! es un hueco de `El::effect`, como el vidrio: [`super::Pintor`] lo pinta en una lámina suya cuando cambia algo de lo
//! que lee, y si no pone la que ya tiene. El código WGSL, el tamaño y la geometría son los de Rune, así que sale lo
//! mismo punto por punto (probado a pintarlo directamente en la ventana, cambiaba el último bit de alguno).
//!
//! Sirve para los que no leen lo que tienen dentro. Los que duran un momento y los que tuercen un dibujo siguen con
//! `El::shader`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, LazyLock};

use rune::compose::{GpuHandle, PaintFrame};
use rune::render::{CLIP_WGSL, EffectSite};
use rune::{
    Color, ELEMENT_SHADER_PRELUDE_WGSL, El, Live, Pixels, ShaderSpec, ShaderUniforms, el, wgpu,
};

use super::turnos::{Turnos, escribir};

/// Marca con que se reconocen entre los huecos de Rune.
pub(super) const MARCA: u32 = 0x5449_4e54;
/// Lo que ocupa cada bloque en la memoria de la tarjeta.
const BLOQUE: usize = 496;
const HUECO: usize = 64;
/// Dibujos que se recuerdan: al pasar de ahí se olvida la mitad, los que más llevan sin salir.
const DIBUJOS: usize = 1024;
/// Fotogramas sin verse tras los que se suelta una lámina.
const SOLTAR: u64 = 120;
/// Copias de un mapa que cambia: la tarjeta puede estar leyendo aún las dos anteriores.
const COPIAS: usize = 3;
/// Las láminas crecen a saltos, para no estrenar una en cada fotograma mientras cambia de tamaño la ventana.
const SALTO: u32 = 64;

/// Pone una lámina en su hueco. Delante va `CLIP_WGSL`.
const PONER: &str = r"
struct Hueco {
    // x, y, ancho y alto en píxeles del destino, siempre enteros.
    caja: vec4<f32>,
    recorte: vec4<f32>,
    difuminado: vec4<u32>,
    // Ancho y alto del destino, y opacidad.
    marco: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: Hueco;
@group(0) @binding(1) var lamina: texture_2d<f32>;

@vertex
fn vs_poner(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = (u.caja.xy + vec2<f32>(f32(i & 1u), f32(i >> 1u)) * u.caja.zw) / u.marco.xy;
    return vec4<f32>(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
}

@fragment
fn fs_poner(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(lamina, vec2<i32>(pos.xy - u.caja.xy), 0);
    return c * clip_alpha(pos.xy, u.recorte, u.difuminado) * u.marco.z;
}
";

/// Lo que lee un sombreador: [`ShaderUniforms`], sabiendo además si dos son el mismo. Los de Rune guardan también lo que
/// valía cada valor vivo al montarlos, así que dos iguales montados en momentos distintos no se parecen.
#[derive(Clone)]
pub(super) struct Ajustes {
    suyos: ShaderUniforms,
    clave: DefaultHasher,
}

impl Ajustes {
    pub(super) fn new() -> Self {
        Self {
            suyos: ShaderUniforms::new(),
            clave: DefaultHasher::new(),
        }
    }

    fn fijo(
        mut self,
        valores: &[f32],
        poner: impl FnOnce(ShaderUniforms) -> ShaderUniforms,
    ) -> Self {
        for v in valores {
            v.to_bits().hash(&mut self.clave);
        }
        self.suyos = poner(self.suyos);
        self
    }

    /// De un valor vivo cuenta cuál es, no cuánto vale.
    fn vivo(mut self, poner: impl FnOnce(ShaderUniforms) -> ShaderUniforms) -> Self {
        self.suyos = poner(self.suyos);
        let cual = self.suyos.live_sources().last().map(Arc::as_ptr);
        cual.hash(&mut self.clave);
        self
    }

    pub(super) fn f32(self, v: f32) -> Self {
        self.fijo(&[v], |a| a.f32(v))
    }

    pub(super) fn vec2(self, v: [f32; 2]) -> Self {
        self.fijo(&v, |a| a.vec2(v))
    }

    pub(super) fn vec4(self, v: [f32; 4]) -> Self {
        self.fijo(&v, |a| a.vec4(v))
    }

    pub(super) fn color(self, c: Color) -> Self {
        self.fijo(&[c.r, c.g, c.b, c.a], |a| a.color(c))
    }

    pub(super) fn live_f32(self, v: &Live<f32>) -> Self {
        self.vivo(|a| a.live_f32(v))
    }

    pub(super) fn live_vec2(self, v: &Live<[f32; 2]>) -> Self {
        self.vivo(|a| a.live_vec2(v))
    }

    pub(super) fn live_vec4(self, v: &Live<[f32; 4]>) -> Self {
        self.vivo(|a| a.live_vec4(v))
    }

    /// Los mismos, para `El::shader`.
    pub(super) fn de_rune(self) -> ShaderUniforms {
        self.suyos
    }
}

/// Lo que se pinta en un hueco.
struct Dibujo {
    suyo: &'static ShaderSpec,
    ajustes: ShaderUniforms,
    mapa: Option<Pixels>,
    /// En qué fotograma se vio por última vez.
    visto: u64,
    /// Cuándo se usó por última vez, en orden.
    uso: u64,
}

#[derive(Default)]
struct Apuntados {
    /// Por lo que son: montar otra vez la misma vista no añade ninguno.
    dibujos: HashMap<u64, Dibujo>,
    usos: u64,
    fotograma: u64,
    /// Se ha pedido uno que ya se había olvidado: hasta qué fotograma hay que volver a montar lo que se pregunte.
    faltan: u64,
    /// Los valores vivos con que se pintó lo último.
    vivos: u64,
}

thread_local! {
    static APUNTADOS: RefCell<Apuntados> = RefCell::default();
}

/// Un punto transparente que cambia cuando se mueve algún valor vivo: es lo que pide el fotograma. Rune lo pone al
/// día en su sitio, sin recorrer lo demás.
static LATIDO: LazyLock<Pixels> = LazyLock::new(|| Pixels::from_rgba(1, 1, vec![0; 4]));

/// Pinta `pieza` con ese sombreador. La pieza no puede llevar nada dentro.
pub(super) fn con_tinta(
    pieza: El,
    suyo: &'static ShaderSpec,
    ajustes: Ajustes,
    mapa: Option<&Pixels>,
) -> El {
    let vivo = ajustes.suyos.has_live();
    let clave = APUNTADOS.with_borrow_mut(|a| a.apuntar(suyo, ajustes, mapa));
    pieza
        .effect(MARCA)
        .effect_applies_opacity(true)
        .effect_data(en_datos(clave))
        .children(vivo.then(|| el().absolute(0.0, 0.0).size(1.0, 1.0).pixels(&LATIDO)))
}

/// La clave viaja en los números que Rune guarda con el hueco, en trozos que caben enteros en un `f32`: por sus bits
/// saldrían algunos que no son iguales ni a sí mismos, y Rune creería que la pieza cambia.
const TROZO: u32 = 21;

fn en_datos(clave: u64) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| (clave >> (i * TROZO) & ((1 << TROZO) - 1)) as f32)
}

fn de_datos(datos: [f32; 4]) -> u64 {
    datos
        .iter()
        .enumerate()
        .map(|(i, n)| (*n as u64) << (i as u32 * TROZO))
        .sum()
}

impl Apuntados {
    fn apuntar(
        &mut self,
        suyo: &'static ShaderSpec,
        ajustes: Ajustes,
        mapa: Option<&Pixels>,
    ) -> u64 {
        let mut h = ajustes.clave;
        std::ptr::from_ref(suyo).hash(&mut h);
        mapa.map(|m| m.signature().0).hash(&mut h);
        let clave = h.finish();
        self.usos += 1;
        let (visto, uso) = (self.fotograma, self.usos);
        let d = self.dibujos.entry(clave).or_insert_with(|| Dibujo {
            suyo,
            ajustes: ajustes.suyos,
            mapa: mapa.cloned(),
            visto,
            uso,
        });
        (d.visto, d.uso) = (visto, uso);
        if self.dibujos.len() > DIBUJOS {
            let mut usos: Vec<u64> = self.dibujos.values().map(|d| d.uso).collect();
            let (_, medio, _) = usos.select_nth_unstable(DIBUJOS / 2);
            let medio = *medio;
            self.dibujos.retain(|_, d| d.uso > medio);
        }
        clave
    }

    /// El dibujo de un hueco que se va a pintar ahora. Si se había olvidado, pide que se vuelva a montar la vista.
    fn usar(&mut self, clave: u64) -> Option<&Dibujo> {
        self.usos += 1;
        let (visto, uso) = (self.fotograma, self.usos);
        let Some(d) = self.dibujos.get_mut(&clave) else {
            self.faltan = visto + 4;
            LATIDO.set(1, 1, vec![0; 4]);
            return None;
        };
        (d.visto, d.uso) = (visto, uso);
        Some(d)
    }

    /// Lo que valen ahora los valores vivos de lo que está a la vista, en un número.
    fn firma_viva(&self) -> u64 {
        let mut h = DefaultHasher::new();
        // Por orden de número: el del mapa cambia de una vez a otra.
        let mut vivos: Vec<_> = self
            .dibujos
            .iter()
            .filter(|(_, d)| d.ajustes.has_live() && d.visto + 8 >= self.fotograma)
            .collect();
        vivos.sort_unstable_by_key(|(cual, _)| **cual);
        for (cual, d) in vivos {
            cual.hash(&mut h);
            d.mapa.as_ref().map(Pixels::signature).hash(&mut h);
            let (valores, _) = d.ajustes.resolve();
            for v in valores.as_flattened() {
                v.to_bits().hash(&mut h);
            }
        }
        h.finish()
    }
}

/// Al acabar una vuelta: si se ha movido algo de lo que se pinta aquí, pide que se vea. Devuelve si hay que volver a
/// montar la vista.
#[must_use]
pub(crate) fn latir() -> bool {
    APUNTADOS.with_borrow_mut(|a| {
        let ahora = a.firma_viva();
        if std::mem::replace(&mut a.vivos, ahora) != ahora {
            LATIDO.set(1, 1, vec![0; 4]);
        }
        a.fotograma < a.faltan
    })
}

enum Tuberia {
    Haciendose(Receiver<Option<wgpu::RenderPipeline>>),
    Lista(wgpu::RenderPipeline),
    /// No ha compilado: no se pinta.
    Fallida,
}

/// Un bloque y lo que se lee con él.
struct Atado {
    datos: wgpu::Buffer,
    grupo: wgpu::BindGroup,
}

struct Mapa {
    generacion: u64,
    medidas: (u32, u32),
    copias: Vec<(wgpu::Texture, wgpu::TextureView)>,
    va: usize,
    /// Los de cada copia.
    atados: [Turnos<Atado>; COPIAS],
    visto: u64,
}

struct Lamina {
    mide: [u32; 2],
    vista: wgpu::TextureView,
    atadas: Turnos<Atado>,
    /// Todo lo que lee el sombreador, en un número: con lo mismo, sale lo mismo.
    firma: Option<u64>,
    visto: u64,
}

/// Lo que hace falta en la tarjeta gráfica.
pub(super) struct Taller {
    /// Lo que lee un sombreador, y lo que hace falta para poner su lámina.
    moldes: [wgpu::BindGroupLayout; 2],
    disposicion: wgpu::PipelineLayout,
    tuberias: Vec<(usize, wgpu::TextureFormat, Tuberia)>,
    /// Las de poner láminas, por formato del destino.
    ponen: Vec<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    lineal: wgpu::Sampler,
    vacio: wgpu::TextureView,
    sin_mapa: Turnos<Atado>,
    mapas: HashMap<u64, Mapa>,
    /// Por dibujo y cuántas veces ha salido ya en la ventana.
    laminas: HashMap<(u64, u32), Lamina>,
    /// La lámina de cada hueco de este fotograma, por su puesto, y en qué píxeles va.
    de_cada_uno: HashMap<u32, ((u64, u32), [f32; 4])>,
    /// Con qué se compila fuera del hilo de la ventana.
    asa: Option<GpuHandle>,
    fotograma: u64,
}

fn textura(
    device: &wgpu::Device,
    [width, height]: [u32; 2],
    format: wgpu::TextureFormat,
    para: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tinta"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | para,
        view_formats: &[],
    })
}

/// Una tubería que pinta sin mirar lo de debajo, o mezclándolo con `mezcla`.
fn tuberia(
    device: &wgpu::Device,
    disposicion: &wgpu::PipelineLayout,
    fuente: String,
    [vertices, puntos]: [&str; 2],
    formato: wgpu::TextureFormat,
    mezcla: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let modulo = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("tinta"),
        source: wgpu::ShaderSource::Wgsl(fuente.into()),
    });
    let topology = if mezcla.is_some() {
        wgpu::PrimitiveTopology::TriangleStrip
    } else {
        wgpu::PrimitiveTopology::TriangleList
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("tinta"),
        layout: Some(disposicion),
        vertex: wgpu::VertexState {
            module: &modulo,
            entry_point: Some(vertices),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &modulo,
            entry_point: Some(puntos),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: formato,
                blend: mezcla,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// El sombreador con el preámbulo de Rune, como lo compila Rune.
fn sombreador(
    device: &wgpu::Device,
    disposicion: &wgpu::PipelineLayout,
    suyo: &ShaderSpec,
    formato: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let fuente = format!("{ELEMENT_SHADER_PRELUDE_WGSL}\n{}", suyo.source());
    let entradas = ["rune_vs_main", suyo.entry_point()];
    tuberia(device, disposicion, fuente, entradas, formato, None)
}

fn imagen(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn bloque(binding: u32, bytes: usize) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(bytes as u64),
        },
        count: None,
    }
}

fn reservar(device: &wgpu::Device, bytes: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tinta"),
        size: bytes as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn trozo(datos: &wgpu::Buffer, bytes: usize) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
        buffer: datos,
        offset: 0,
        size: wgpu::BufferSize::new(bytes as u64),
    })
}

/// Una lámina en la que quepa, sin pintar.
fn nueva(device: &wgpu::Device, formato: wgpu::TextureFormat, usa: [u32; 2]) -> Lamina {
    let mide = usa.map(|n| n.next_multiple_of(SALTO));
    let para = wgpu::TextureUsages::RENDER_ATTACHMENT;
    let vista =
        textura(device, mide, formato, para).create_view(&wgpu::TextureViewDescriptor::default());
    Lamina {
        mide,
        vista,
        atadas: Turnos::default(),
        firma: None,
        visto: 0,
    }
}

/// Un bloque para un sombreador, con el mapa que lee. Lo fijo: el molde, el hueco de lo que no hay y cómo se muestrea.
fn atar(
    device: &wgpu::Device,
    (molde, vacio, lineal): (&wgpu::BindGroupLayout, &wgpu::TextureView, &wgpu::Sampler),
    mapa: &wgpu::TextureView,
) -> Atado {
    let datos = reservar(device, BLOQUE);
    let vista = |binding, v| wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(v),
    };
    let grupo = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tinta"),
        layout: molde,
        entries: &[
            vista(0, vacio),
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(lineal),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: trozo(&datos, BLOQUE),
            },
            vista(3, mapa),
            vista(4, vacio),
            vista(5, vacio),
            vista(6, vacio),
        ],
    });
    Atado { datos, grupo }
}

/// Un bloque para poner una lámina.
fn atar_puesta(
    device: &wgpu::Device,
    molde: &wgpu::BindGroupLayout,
    lamina: &wgpu::TextureView,
) -> Atado {
    let datos = reservar(device, HUECO);
    let grupo = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tinta"),
        layout: molde,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: trozo(&datos, HUECO),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(lamina),
            },
        ],
    });
    Atado { datos, grupo }
}

/// Los números de un bloque, tal como los lee la tarjeta.
fn bytes<const N: usize>(numeros: &[f32]) -> [u8; N] {
    let mut sale = [0_u8; N];
    for (trozo, n) in sale.as_chunks_mut::<4>().0.iter_mut().zip(numeros) {
        *trozo = n.to_ne_bytes();
    }
    sale
}

/// Lo que se ve de la caja de un hueco, en píxeles enteros: x, y, ancho y alto. Rune recorta igual sus láminas, y de
/// dónde empiezan depende el último bit de cada posición.
fn a_la_vista([x, y, ancho, alto]: [f32; 4], recorte: [f32; 4], ventana: (u32, u32)) -> [f32; 4] {
    let de = [
        x.max(recorte[0]).max(0.0).floor(),
        y.max(recorte[1]).max(0.0).floor(),
    ];
    let a = [
        (x + ancho).min(recorte[2]).min(ventana.0 as f32).ceil(),
        (y + alto).min(recorte[3]).min(ventana.1 as f32).ceil(),
    ];
    [
        de[0],
        de[1],
        (a[0] - de[0]).max(0.0),
        (a[1] - de[1]).max(0.0),
    ]
}

impl Taller {
    pub(super) fn nuevo(device: &wgpu::Device) -> Self {
        let muestras = wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        // El primero es el de Rune para los suyos.
        let moldes = [
            vec![
                imagen(0),
                muestras,
                bloque(2, BLOQUE),
                imagen(3),
                imagen(4),
                imagen(5),
                imagen(6),
            ],
            vec![bloque(0, HUECO), imagen(1)],
        ]
        .map(|entries| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("tinta"),
                entries: &entries,
            })
        });
        let vacio = textura(
            device,
            [1, 1],
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::COPY_DST,
        );
        Self {
            disposicion: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("tinta"),
                bind_group_layouts: &[Some(&moldes[0])],
                immediate_size: 0,
            }),
            moldes,
            tuberias: Vec::new(),
            ponen: Vec::new(),
            lineal: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("tinta"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            vacio: vacio.create_view(&wgpu::TextureViewDescriptor::default()),
            sin_mapa: Turnos::default(),
            mapas: HashMap::new(),
            laminas: HashMap::new(),
            de_cada_uno: HashMap::new(),
            asa: None,
            fotograma: 0,
        }
    }

    /// Antes de pintar la ventana: pone al día las láminas que hayan cambiado.
    pub(super) fn preparar(&mut self, f: &mut PaintFrame<'_>) {
        if self.asa.is_none() && crate::sistema::con_ventana() {
            self.asa = f.gpu_handle();
        }
        self.fotograma += 1;
        let hasta = self.fotograma.saturating_sub(SOLTAR);
        self.mapas.retain(|_, m| m.visto >= hasta);
        self.laminas.retain(|_, l| l.visto >= hasta);
        self.de_cada_uno.clear();
        APUNTADOS.with_borrow_mut(|a| a.fotograma += 1);
        let huecos: Vec<_> = f
            .effect_slots()
            .filter(|p| p.mark == MARCA && p.opacity > 0.0)
            .map(|p| {
                (
                    p.index,
                    de_datos(p.data),
                    [p.rect, p.instance.clip],
                    p.scale,
                )
            })
            .collect();
        let mut veces: HashMap<u64, u32> = HashMap::new();
        for (puesto, cual, cajas, escala) in huecos {
            let vez = veces.entry(cual).or_default();
            let clave = (cual, *vez);
            *vez += 1;
            if let Some(donde) = self.poner_al_dia(f, clave, cajas, escala) {
                self.de_cada_uno.insert(puesto, (clave, donde));
            }
        }
    }

    /// Deja la lámina con lo que toca y dice en qué píxeles va. Nada si aún no se puede pintar.
    fn poner_al_dia(
        &mut self,
        f: &mut PaintFrame<'_>,
        clave: (u64, u32),
        [caja, recorte]: [[f32; 4]; 2],
        escala: f32,
    ) -> Option<[f32; 4]> {
        let (suyo, (valores, cuantos), mapa) = APUNTADOS.with_borrow_mut(|a| {
            let d = a.usar(clave.0)?;
            Some((d.suyo, d.ajustes.resolve(), d.mapa.clone()))
        })?;
        let en_pixeles = a_la_vista(caja, recorte, f.size);
        let usa = [en_pixeles[2] as u32, en_pixeles[3] as u32];
        let tope = f.device.limits().max_texture_dimension_2d;
        if usa.contains(&0) || usa.iter().any(|n| *n > tope) {
            return None;
        }
        if !self.lista(f.device, suyo, f.format) {
            return None;
        }
        let zona = match &mapa {
            Some(m) => self.subir(f.device, f.queue, m)?,
            None => (0, 0),
        };
        let zona = [zona.0 as f32, zona.1 as f32];
        let mut d = [0.0_f32; BLOQUE / 4];
        d[0..12].copy_from_slice(&[
            caja[2] / escala,
            caja[3] / escala,
            caja[2].max(1.0),
            caja[3].max(1.0),
            en_pixeles[0] - caja[0],
            en_pixeles[1] - caja[1],
            en_pixeles[2],
            en_pixeles[3],
            escala,
            0.0,
            f32::from_bits(cuantos),
            f32::from_bits(u32::from(f.srgb_blend())),
        ]);
        d[12..76].copy_from_slice(valores.as_flattened());
        d[76..86].copy_from_slice(&[
            0.0, 0.0, zona[0], zona[1], 0.0, 0.0, caja[2], caja[3], zona[0], zona[1],
        ]);
        let datos: [u8; BLOQUE] = bytes(&d);
        let firma = {
            let mut h = DefaultHasher::new();
            datos.hash(&mut h);
            mapa.as_ref().map(Pixels::signature).hash(&mut h);
            h.finish()
        };
        let mut lamina = self
            .laminas
            .remove(&clave)
            .filter(|l| l.mide[0] >= usa[0] && l.mide[1] >= usa[1])
            .unwrap_or_else(|| nueva(f.device, f.format, usa));
        lamina.visto = self.fotograma;
        let igual = lamina.firma.replace(firma) == Some(firma);
        let vista = lamina.vista.clone();
        self.laminas.insert(clave, lamina);
        if igual {
            return Some(en_pixeles);
        }
        let (turnos, vista_del_mapa) = match &mapa {
            Some(m) => {
                let m = self.mapas.get_mut(&m.signature().0)?;
                (&mut m.atados[m.va], &m.copias[m.va].1)
            }
            None => (&mut self.sin_mapa, &self.vacio),
        };
        let atado = turnos.tomar(self.fotograma, || {
            let fijo = (&self.moldes[0], &self.vacio, &self.lineal);
            atar(f.device, fijo, vista_del_mapa)
        });
        escribir(f.device, f.queue, &atado.datos, &datos);
        let atado = atado.grupo.clone();
        let tuberia = self.tuberia(suyo, f.format)?;
        #[cfg(test)]
        pruebas::PINTADAS.set(pruebas::PINTADAS.get() + 1);
        let mut pasada = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tinta"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &vista,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pasada.set_viewport(0.0, 0.0, en_pixeles[2], en_pixeles[3], 0.0, 1.0);
        pasada.set_scissor_rect(0, 0, usa[0], usa[1]);
        pasada.set_pipeline(tuberia);
        pasada.set_bind_group(0, &atado, &[]);
        pasada.draw(0..3, 0..1);
        Some(en_pixeles)
    }

    /// ¿Queda alguno compilándose? Hay que volver a mirar en el siguiente fotograma.
    pub(super) fn compilando(&self) -> bool {
        self.tuberias
            .iter()
            .any(|(.., t)| matches!(t, Tuberia::Haciendose(_)))
    }

    /// Suelta las láminas: las que hagan falta se pintan otra vez.
    pub(super) fn soltar(&mut self) -> bool {
        let habia = !self.laminas.is_empty();
        self.laminas.clear();
        habia
    }

    /// Pone en su hueco la lámina que le toca.
    pub(super) fn pintar(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pasada: &mut wgpu::RenderPass<'_>,
        s: &EffectSite<'_>,
    ) {
        let Some((clave, caja)) = self.de_cada_uno.get(&s.index) else {
            return;
        };
        if !self.laminas.contains_key(clave) {
            return;
        }
        if !self.ponen.iter().any(|(f, _)| *f == s.format) {
            let disposicion = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("tinta: poner"),
                bind_group_layouts: &[Some(&self.moldes[1])],
                immediate_size: 0,
            });
            let pone = tuberia(
                device,
                &disposicion,
                format!("{CLIP_WGSL}\n{PONER}"),
                ["vs_poner", "fs_poner"],
                s.format,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            );
            self.ponen.push((s.format, pone));
        }
        let Some((_, pone)) = self.ponen.iter().find(|(f, _)| *f == s.format) else {
            return;
        };
        let i = s.instance;
        let [ox, oy] = s.origin;
        let mut d = [0.0_f32; HUECO / 4];
        d[0..8].copy_from_slice(&[
            caja[0] - ox,
            caja[1] - oy,
            caja[2],
            caja[3],
            i.clip[0] - ox,
            i.clip[1] - oy,
            i.clip[2] - ox,
            i.clip[3] - oy,
        ]);
        d[8..12].copy_from_slice(&i.fade.map(f32::from_bits));
        d[12..15].copy_from_slice(&[s.size[0] as f32, s.size[1] as f32, s.opacity]);
        let Some(l) = self.laminas.get_mut(clave) else {
            return;
        };
        let atada = l.atadas.tomar(self.fotograma, || {
            atar_puesta(device, &self.moldes[1], &l.vista)
        });
        escribir(device, queue, &atada.datos, &bytes::<HUECO>(&d));
        pasada.set_pipeline(pone);
        pasada.set_bind_group(0, &atada.grupo, &[]);
        pasada.draw(0..4, 0..1);
    }

    fn tuberia(
        &self,
        suyo: &'static ShaderSpec,
        formato: wgpu::TextureFormat,
    ) -> Option<&wgpu::RenderPipeline> {
        let clave = std::ptr::from_ref(suyo).addr();
        self.tuberias.iter().find_map(|(c, f, t)| match t {
            Tuberia::Lista(t) if *c == clave && *f == formato => Some(t),
            _ => None,
        })
    }

    /// ¿Está compilado? La primera vez lo pone a compilar: con ventana, en otro hilo.
    fn lista(
        &mut self,
        device: &wgpu::Device,
        suyo: &'static ShaderSpec,
        formato: wgpu::TextureFormat,
    ) -> bool {
        let clave = std::ptr::from_ref(suyo).addr();
        let puesta = self
            .tuberias
            .iter_mut()
            .find(|(c, f, _)| *c == clave && *f == formato);
        if let Some((.., tuberia)) = puesta {
            if let Tuberia::Haciendose(llega) = tuberia {
                match llega.try_recv() {
                    Ok(Some(t)) => *tuberia = Tuberia::Lista(t),
                    Ok(None) | Err(TryRecvError::Disconnected) => *tuberia = Tuberia::Fallida,
                    Err(TryRecvError::Empty) => {}
                }
            }
            return matches!(tuberia, Tuberia::Lista(_));
        }
        let tuberia = if let Some(asa) = self.asa.clone() {
            let (dice, llega) = channel();
            let disposicion = self.disposicion.clone();
            let hilo = std::thread::Builder::new().name("tinta".to_owned());
            let puesto = hilo.spawn(move || {
                let hecha = asa.with(|d, _| sombreador(d, &disposicion, suyo, formato));
                // Si ya no la espera nadie, sobra.
                let _ = dice.send(hecha);
            });
            match puesto {
                Ok(_) => Tuberia::Haciendose(llega),
                Err(_) => Tuberia::Fallida,
            }
        } else {
            Tuberia::Lista(sombreador(device, &self.disposicion, suyo, formato))
        };
        let lista = matches!(tuberia, Tuberia::Lista(_));
        self.tuberias.push((clave, formato, tuberia));
        lista
    }

    /// Deja el mapa en la tarjeta, si es nuevo o ha cambiado, y dice cuánto mide.
    fn subir(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mapa: &Pixels,
    ) -> Option<(u32, u32)> {
        let (id, generacion) = mapa.signature();
        let medidas = mapa.size();
        if medidas.0 == 0 || medidas.1 == 0 {
            return None;
        }
        let mut suyo = self
            .mapas
            .remove(&id)
            .filter(|m| m.medidas == medidas)
            .unwrap_or_else(|| Mapa {
                generacion: generacion.wrapping_add(1),
                medidas,
                copias: Vec::new(),
                va: 0,
                atados: Default::default(),
                visto: 0,
            });
        suyo.visto = self.fotograma;
        if suyo.generacion != generacion {
            // Los que no cambian se quedan con una sola.
            suyo.va = if suyo.copias.len() < COPIAS {
                let copia = textura(
                    device,
                    [medidas.0, medidas.1],
                    wgpu::TextureFormat::Rgba8UnormSrgb,
                    wgpu::TextureUsages::COPY_DST,
                );
                let vista = copia.create_view(&wgpu::TextureViewDescriptor::default());
                suyo.copias.push((copia, vista));
                suyo.copias.len() - 1
            } else {
                (suyo.va + 1) % COPIAS
            };
            suyo.generacion = generacion;
            mapa.with_rgba(|ancho, alto, rgba| {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &suyo.copias[suyo.va].0,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(ancho * 4),
                        rows_per_image: Some(alto),
                    },
                    wgpu::Extent3d {
                        width: ancho,
                        height: alto,
                        depth_or_array_layers: 1,
                    },
                );
            })?;
        }
        self.mapas.insert(id, suyo);
        Some(medidas)
    }
}

#[cfg(test)]
mod pruebas {
    use std::cell::Cell;

    use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
    use rune::{App, AppSpec, ElementShader};

    use super::*;
    use crate::vista::Pintor;

    thread_local! {
        /// Láminas pintadas en este hilo.
        pub(super) static PINTADAS: Cell<u32> = const { Cell::new(0) };
    }

    /// Lee un valor, un mapa y dónde está cada punto: si cambiara el último bit de alguno, se vería.
    static PRUEBA: LazyLock<ShaderSpec> = LazyLock::new(|| {
        ShaderSpec::new(
            "@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let p = in.uv * u_rune.size;
    let zona = u_rune.tex[0].atlas_uv;
    let m = textureLoad(t_tex0, vec2<i32>(zona.xy + clamp(in.uv, vec2<f32>(0.0), vec2<f32>(0.99)) * zona.zw), 0);
    let d = length(fract(p / 3.5) - 0.5);
    let a = 1.0 - smoothstep(0.2, 0.45, d + 0.1 * sin(p.x * 0.7 + u_rune.params[0].x));
    return rune_from_srgb(vec4<f32>(m.r, fract(p.y * 0.013), u_rune.params[0].y, a * 0.9));
}
",
        )
    });
    static MAPA: LazyLock<Pixels> = LazyLock::new(|| {
        let puntos = (0..6_u8).flat_map(|i| [i * 50, 0, 0, 255]).collect();
        Pixels::from_rgba(3, 2, puntos)
    });

    struct Caso {
        con_tinta: bool,
        vivo: Live<f32>,
    }

    fn vista(c: &Caso, _: &mut rune::Cx<Caso>) -> El {
        let ajustes = Ajustes::new().live_f32(&c.vivo).f32(0.6);
        // En medio, saliéndose por abajo, a medio píxel y a medio fundir, con las esquinas recortadas.
        let sitios = [
            ([10.0, 8.0, 90.0, 70.0], 1.0),
            ([110.0, 60.0, 80.0, 90.0], 1.0),
            ([20.25, 88.75, 60.5, 20.25], 0.6),
        ];
        el().size(200.0, 120.0)
            .fill(Color::srgb_u8(40, 60, 80))
            .children(
                sitios
                    .into_iter()
                    .enumerate()
                    .map(|(i, ([x, y, w, h], ve))| {
                        let pieza = el().absolute(0.0, 0.0).w_full().h_full();
                        let pieza = if c.con_tinta {
                            super::con_tinta(pieza, &PRUEBA, ajustes.clone(), Some(&MAPA))
                        } else {
                            pieza.shader(
                                ElementShader::new(&*PRUEBA)
                                    .texture(&MAPA)
                                    .uniforms(ajustes.clone().de_rune())
                                    .hide_while_compiling(),
                            )
                        };
                        el().key(format!("{i}"))
                            .absolute(x, y)
                            .size(w, h)
                            .clip_rounded(9.0)
                            .opacity(ve)
                            .child(pieza)
                    }),
            )
    }

    fn visor(con_tinta: bool) -> HeadlessStepper<Caso> {
        let mut visor = visor_recien_abierto(con_tinta);
        visor.step_frames(60).expect("arranque");
        visor
    }

    fn visor_recien_abierto(con_tinta: bool) -> HeadlessStepper<Caso> {
        fn iniciar() -> Caso {
            Caso {
                con_tinta: false,
                vivo: Live::new(0.3),
            }
        }
        let app = App::new(AppSpec::new("tinta", (200.0, 120.0), iniciar, vista))
            .effect_compositor(Pintor::default());
        let ajustes = HeadlessStepperConfig::default()
            .scale(2.0)
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(app, ajustes).expect("visor");
        visor.update(move |c, tx| {
            c.con_tinta = con_tinta;
            tx.instant();
        });
        visor
    }

    #[test]
    fn sale_lo_mismo_que_con_el_sombreador_de_rune() {
        let (mut suyo, mut nuestro) = (visor(false), visor(true));
        for vivo in [0.3, 1.7, 40.2] {
            let [a, b] = [&mut suyo, &mut nuestro].map(|v| {
                v.update(move |c, _| {
                    c.vivo.set(vivo);
                });
                v.step_frames(2).expect("fotogramas");
                v.step_and_read_rgba().expect("fotograma").0.bytes
            });
            let color = |p: &[u8]| p.as_chunks::<4>().0.iter().any(|p| p[0] != p[1]);
            assert!(color(&a), "no se ha pintado nada");
            let cambian = a.iter().zip(&b).filter(|(a, b)| a != b).count();
            let donde: Vec<_> = (0..a.len() / 4)
                .filter(|i| a[i * 4..i * 4 + 4] != b[i * 4..i * 4 + 4])
                .map(|i| (i % 400, i / 400))
                .collect();
            assert_eq!(cambian, 0, "con {vivo}: {donde:?}");
        }
    }

    /// Con la primera copia Metal reserva unos 50 MB: no se hace ninguna, ni al arrancar ni moviéndose.
    #[test]
    fn la_grafica_no_tiene_que_copiar_lo_que_se_escribe() {
        use super::super::turnos::pruebas::COPIADAS;
        COPIADAS.set(0);
        PINTADAS.set(0);
        let mut v = visor_recien_abierto(true);
        // Quieta mientras arranca, y luego moviéndose.
        for i in 0..90_u16 {
            v.update(move |c, _| {
                c.vivo.set(f32::from(i.saturating_sub(60)) * 0.1);
            });
            // Se lee cada fotograma, también al arrancar: así, como con una ventana, no se adelanta a la tarjeta.
            v.step_and_read_rgba().expect("fotograma");
        }
        assert!(PINTADAS.get() >= 80, "{}", PINTADAS.get());
        assert_eq!(COPIADAS.get(), 0);
    }

    #[test]
    fn lo_que_no_cambia_no_se_vuelve_a_pintar() {
        let mut v = visor(true);
        PINTADAS.set(0);
        v.step_frames(20).expect("quieto");
        assert_eq!(PINTADAS.get(), 0, "quieto");
        v.update(|c, _| {
            c.vivo.set(2.0);
        });
        v.step_frames(10).expect("movido");
        assert_eq!(PINTADAS.get(), 3, "una vez cada uno");
    }

    /// Los de Rune guardan lo que valía cada valor vivo: sin mirar de cuál se trata, cada montaje apuntaría otro.
    #[test]
    fn montar_otra_vez_la_misma_vista_no_apunta_nada_nuevo() {
        let vivo = Live::new(1.0);
        let uno = |fijo: f32| {
            let ajustes = Ajustes::new().live_f32(&vivo).f32(fijo);
            APUNTADOS.with_borrow_mut(|a| a.apuntar(&PRUEBA, ajustes, Some(&MAPA)))
        };
        let primero = uno(0.5);
        for i in 0..50_u8 {
            vivo.set(f32::from(i) + 2.0);
            assert_eq!(uno(0.5), primero);
        }
        assert_ne!(uno(0.6), primero);
        for i in 0..5 * DIBUJOS {
            uno(i as f32 + 10.0);
            uno(0.5);
        }
        APUNTADOS.with_borrow(|a| {
            assert!(a.dibujos.len() <= DIBUJOS && a.dibujos.contains_key(&primero));
        });
    }

    #[test]
    fn con_el_haz_en_marcha_las_caratulas_se_quedan_como_estan() {
        let ajustes = HeadlessStepperConfig::default()
            .size(1120.0, 740.0)
            .scene("biblioteca-llena")
            .gpu_timestamps(false);
        let mut v = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        v.step_frames(600).expect("asentar");
        PINTADAS.set(0);
        v.step_frames(30).expect("quieta");
        let van = PINTADAS.get();
        assert!(
            (1..=60).contains(&van),
            "{van} láminas en treinta fotogramas"
        );
    }
}
