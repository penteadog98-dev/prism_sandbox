
mod diag;
mod prism;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::render::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::render::render_asset::RenderAssetUsages;
use bevy::window::WindowPlugin;
use prism::{build_prism_collider, PrismShape};
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

// ---------------------------------------------------------------------------
// Parâmetros ajustáveis (mexa aqui para calibrar desempenho e visual)
// ---------------------------------------------------------------------------

/// Meia-largura do chão em células (chão = (2*R+1) x (2*R+1) células).
const GROUND_RADIUS: i32 = 32;
/// Bolha de Presença: raio horizontal (em células) sempre ativo ao redor do jogador.
const PRESENCE_RADIUS: i32 = 3;
/// Bolha de Presença: raio vertical (em células).
const PRESENCE_RADIUS_Y: i32 = 3;
/// Intervalo (segundos) entre cada "passo" da Onda de Energia.
const WAVE_STEP_SECONDS: f32 = 0.09;
/// Alcance horizontal máximo da onda a partir do jogador (em células).
const WAVE_RANGE: i32 = 16;
/// Duração (segundos) do brilho de flash quando um prisma acende.
const FLASH_SECONDS: f32 = 1.2;
/// Intervalo mínimo (segundos) entre atualizações de cor na malha (~15 Hz).
const COLOR_UPDATE_SECONDS: f32 = 0.066;

/// TESTE A/B:
/// true  = Teste A: comportamento original.
/// false = Teste B: desativa atualizações dinâmicas das cores.
const DYNAMIC_COLOR_UPDATES: bool = true;

/// Distância da câmera em relação ao jogador (antes de aplicar a rotação).
const CAMERA_OFFSET: Vec3 = Vec3::new(0.0, 9.0, 14.0);
/// Velocidade de rotação da câmera pelos botões (rad/s).
const CAMERA_TURN_SPEED: f32 = 1.8;

fn sky_color() -> Color {
    Color::srgb(0.53, 0.74, 0.93)
}

// ---------------------------------------------------------------------------
// Dados do mundo
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct WorldCell {
    shape: PrismShape,
    energized: bool,
    has_collider: bool,
    /// Instante (Time::elapsed_secs) em que a célula acendeu.
    lit_at: f32,
    /// Número do passo da onda em que acendeu (define a cor).
    wave_step: u32,
}

impl WorldCell {
    fn dormant(shape: PrismShape) -> Self {
        Self {
            shape,
            energized: false,
            has_collider: false,
            lit_at: 0.0,
            wave_step: 0,
        }
    }
}

#[derive(Resource, Default)]
struct VoxelWorld {
    cells: HashMap<IVec3, WorldCell>,
    /// Anel atual da Onda de Energia (flood fill em camadas).
    frontier: Vec<IVec3>,
    /// Células vizinhas da onda que ainda estão fora do alcance do jogador.
    pending: HashSet<IVec3>,
    visited: HashSet<IVec3>,
    /// Células acesas recentemente (brilho de flash em andamento).
    flashing: Vec<IVec3>,
    /// Faixa de vértices [início, fim) de cada célula dentro da malha única.
    ranges: HashMap<IVec3, (usize, usize)>,
    /// Sombreamento fixo por vértice (calculado uma vez ao montar a malha).
    shades: Vec<f32>,
    wave_step: u32,
    wave_timer: f32,
    color_timer: f32,
    collider_dirty: bool,
    last_presence: Option<IVec3>,
    lit_count: usize,
    /// Diagnóstico: quantas vezes `update_cell_colors` realmente gravou cores na malha.
    mesh_color_updates: u64,
}

impl VoxelWorld {
    /// Acende uma célula (se existir e ainda estiver dormente).
    fn energize(&mut self, pos: IVec3, now: f32) -> bool {
        let step = self.wave_step;
        if let Some(cell) = self.cells.get_mut(&pos) {
            if !cell.energized {
                cell.energized = true;
                cell.lit_at = now;
                cell.wave_step = step;
                self.flashing.push(pos);
                self.collider_dirty = true;
                self.lit_count += 1;
                return true;
            }
        }
        false
    }
}

#[derive(Resource)]
struct WorldMeshHandle(Handle<Mesh>);

/// Colliders prontos (um por formato) para evitar recalcular o convex hull a cada célula.
#[derive(Resource)]
struct PrismColliders {
    full: Collider,
    ramp_pos_x: Collider,
    ramp_neg_x: Collider,
    wall_diag: Collider,
}

impl PrismColliders {
    fn new() -> Self {
        Self {
            full: build_prism_collider(PrismShape::FullCube),
            ramp_pos_x: build_prism_collider(PrismShape::RampPosX),
            ramp_neg_x: build_prism_collider(PrismShape::RampNegX),
            wall_diag: build_prism_collider(PrismShape::WallDiag),
        }
    }

    fn get(&self, shape: PrismShape) -> Collider {
        match shape {
            PrismShape::FullCube => self.full.clone(),
            PrismShape::RampPosX => self.ramp_pos_x.clone(),
            PrismShape::RampNegX => self.ramp_neg_x.clone(),
            PrismShape::WallDiag => self.wall_diag.clone(),
        }
    }
}

#[derive(Resource, Default)]
struct CameraRig {
    yaw: f32,
}

#[derive(Component)]
struct Player;

#[derive(Component)]
struct WorldMeshEntity;

#[derive(Component)]
struct WorldCamera;

#[derive(Component)]
struct HudText;

#[derive(Component)]
struct CellColliderEntity(IVec3);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum TouchAction {
    Forward,
    Backward,
    Left,
    Right,
    Jump,
    CamLeft,
    CamRight,
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

fn main() {
    App::new()
        .add_plugins(diag::DiagPlugin)
        .insert_resource(ClearColor(sky_color()))
        .insert_resource(AmbientLight {
            color: Color::WHITE,
            brightness: 450.0,
            ..default()
        })
        .insert_resource(PrismColliders::new())
        .init_resource::<VoxelWorld>()
        .init_resource::<CameraRig>()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Prism Sandbox".into(),
                    fit_canvas_to_parent: true,
                    prevent_default_event_handling: true,
                    ..default()
                }),
                ..default()
            }),
            PhysicsPlugins::default(),
        ))
        .add_systems(
            Startup,
            (
                setup_scene,
                setup_touch_ui,
                diag::probe_begin(diag::Probe::Terrain),
                generate_terrain,
                diag::probe_end(diag::Probe::Terrain),
                diag::probe_begin(diag::Probe::Mesh),
                build_world_mesh,
                diag::probe_end(diag::Probe::Mesh),
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                player_input,
                diag::probe_begin(diag::Probe::Wave),
                update_energy_wave,
                diag::probe_end(diag::Probe::Wave),
                diag::probe_begin(diag::Probe::Colliders),
                update_presence_colliders,
                diag::probe_end(diag::Probe::Colliders),
                diag::probe_begin(diag::Probe::Colors),
                update_cell_colors,
                diag::probe_end(diag::Probe::Colors),
                camera_follow,
                update_hud,
            )
                .chain(),
        )
        .run();
}

// ---------------------------------------------------------------------------
// Cena: céu, névoa, câmera e jogador
// ---------------------------------------------------------------------------

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Luz simples SEM sombras (só afeta o jogador; o mundo é unlit).
    commands.spawn((
        DirectionalLight {
            illuminance: 9_000.0,
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(15.0, 25.0, 15.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Câmera: sem MSAA, sem tonemapping, sem dither, com névoa de horizonte.
    commands.spawn((
        WorldCamera,
        Camera3d::default(),
        Msaa::Off,
        Tonemapping::None,
        DebandDither::Disabled,
        Projection::Perspective(PerspectiveProjection {
            fov: 60.0 * PI / 180.0,
            near: 0.1,
            far: 160.0,
            ..default()
        }),
        DistanceFog {
            color: sky_color(),
            falloff: FogFalloff::Linear {
                start: 22.0,
                end: 70.0,
            },
            ..default()
        },
        Transform::from_translation(CAMERA_OFFSET + Vec3::new(0.5, 4.0, 0.5))
            .looking_at(Vec3::new(0.5, 4.0, -3.0), Vec3::Y),
    ));

    // Jogador
    commands.spawn((
        Player,
        RigidBody::Dynamic,
        Collider::capsule(0.3, 0.8),
        LockedAxes::ROTATION_LOCKED,
        Friction::new(0.0),
        Transform::from_xyz(0.5, 4.0, 0.5),
        Mesh3d(meshes.add(Capsule3d::new(0.3, 0.8))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.98, 0.45, 0.15),
            perceptual_roughness: 0.8,
            ..default()
        })),
    ));
}

// ---------------------------------------------------------------------------
// Terreno
// ---------------------------------------------------------------------------

fn generate_terrain(mut world: ResMut<VoxelWorld>) {
    let world = &mut *world;

    for x in -GROUND_RADIUS..=GROUND_RADIUS {
        for z in -GROUND_RADIUS..=GROUND_RADIUS {
            // Planície (altura 0) com um platô (altura 1) entre x = -4 e x = 6,
            // com rampa de subida em x = -4 e rampa de descida em x = 6.
            let height = if (-4..=6).contains(&x) { 1 } else { 0 };

            for y in 0..height {
                world.cells.insert(
                    IVec3::new(x, y, z),
                    WorldCell::dormant(PrismShape::FullCube),
                );
            }

            let shape = if x == -4 {
                PrismShape::RampPosX
            } else if x == 6 {
                PrismShape::RampNegX
            } else if z == 6 && (-3..=5).contains(&x) && x % 2 == 0 {
                PrismShape::WallDiag
            } else {
                PrismShape::FullCube
            };

            world
                .cells
                .insert(IVec3::new(x, height, z), WorldCell::dormant(shape));
        }
    }
}
// ---------------------------------------------------------------------------
// Malha única do mundo (geometria estática + cores de vértice dinâmicas)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct MeshData {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
    shades: Vec<f32>,
}

impl MeshData {
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, factor: f32) {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let light = Vec3::new(0.35, 0.85, 0.40).normalize();
        let shade = (0.42 + 0.58 * normal.dot(light).max(0.0)) * factor;
        let base = self.positions.len() as u32;
        self.positions
            .extend_from_slice(&[a.to_array(), b.to_array(), c.to_array()]);
        self.normals.extend_from_slice(&[normal.to_array(); 3]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2]);
        self.shades.extend_from_slice(&[shade; 3]);
    }

    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, factor: f32) {
        self.tri(a, b, c, factor);
        self.tri(a, c, d, factor);
    }
}

fn is_full(cells: &HashMap<IVec3, WorldCell>, pos: IVec3) -> bool {
    cells
        .get(&pos)
        .map_or(false, |c| c.shape == PrismShape::FullCube)
}

/// Gera a geometria de uma célula com Face Culling (omite faces coladas em cubos cheios).
/// FullCube = Metade A (x >= z) + Metade B (x < z), divididas pela diagonal.
fn append_cell(
    cells: &HashMap<IVec3, WorldCell>,
    pos: IVec3,
    shape: PrismShape,
    d: &mut MeshData,
) {
    let o = pos.as_vec3();

    let b00 = o + Vec3::new(0.0, 0.0, 0.0);
    let b10 = o + Vec3::new(1.0, 0.0, 0.0);
    let b11 = o + Vec3::new(1.0, 0.0, 1.0);
    let b01 = o + Vec3::new(0.0, 0.0, 1.0);

    let t00 = o + Vec3::new(0.0, 1.0, 0.0);
    let t10 = o + Vec3::new(1.0, 1.0, 0.0);
    let t11 = o + Vec3::new(1.0, 1.0, 1.0);
    let t01 = o + Vec3::new(0.0, 1.0, 1.0);

    let checker = if (pos.x + pos.z) & 1 == 0 { 1.0 } else { 0.92 };
    let half_a = checker;
    let half_b = checker * 0.84;

    let hide_top = is_full(cells, pos + IVec3::Y);
    let hide_bottom = pos.y == 0 || is_full(cells, pos + IVec3::NEG_Y);
    let hide_nz = is_full(cells, pos + IVec3::NEG_Z);
    let hide_pz = is_full(cells, pos + IVec3::Z);
    let hide_nx = is_full(cells, pos + IVec3::NEG_X);
    let hide_px = is_full(cells, pos + IVec3::X);

    match shape {
        PrismShape::FullCube => {
            if !hide_top {
                d.tri(t00, t11, t10, half_a);
                d.tri(t00, t01, t11, half_b);
            }
            if !hide_bottom {
                d.tri(b00, b10, b11, half_a);
                d.tri(b00, b11, b01, half_b);
            }
            if !hide_nz {
                d.quad(b00, t00, t10, b10, half_a);
            }
            if !hide_px {
                d.quad(b10, t10, t11, b11, half_a);
            }
            if !hide_pz {
                d.quad(b11, t11, t01, b01, half_b);
            }
            if !hide_nx {
                d.quad(b01, t01, t00, b00, half_b);
            }
        }
        PrismShape::RampPosX => {
            d.quad(b00, b01, t11, t10, checker);
            if !hide_bottom {
                d.quad(b00, b10, b11, b01, checker);
            }
            if !hide_px {
                d.quad(b10, t10, t11, b11, checker);
            }
            d.tri(b00, t10, b10, checker);
            d.tri(b01, b11, t11, checker);
        }
        PrismShape::RampNegX => {
            d.quad(t00, t01, b11, b10, checker);
            if !hide_bottom {
                d.quad(b00, b10, b11, b01, checker);
            }
            if !hide_nx {
                d.quad(b00, t00, t01, b01, checker);
            }
            d.tri(b00, b10, t00, checker);
            d.tri(b01, t01, b11, checker);
        }
        PrismShape::WallDiag => {
            if !hide_top {
                d.tri(t00, t11, t10, half_a);
            }
            if !hide_bottom {
                d.tri(b00, b10, b11, half_a);
            }
            if !hide_nz {
                d.quad(b00, t00, t10, b10, half_a);
            }
            if !hide_px {
                d.quad(b10, t10, t11, b11, half_a);
            }
            d.quad(b11, t11, t00, b00, half_b);
        }
    }
}

/// Cor (RGB linear) de uma célula. Dormente = escuro; energizada = cor da onda + flash.
fn cell_tint(cell: &WorldCell, now: f32) -> [f32; 3] {
    if !cell.energized {
        return [0.045, 0.060, 0.110];
    }

    let hue = (170.0 + cell.wave_step as f32 * 6.0) % 360.0;
    let base = Color::hsl(hue, 0.70, 0.52).to_linear();

    let age = (now - cell.lit_at).max(0.0);
    let flash = (1.0 - age / FLASH_SECONDS).clamp(0.0, 1.0);
    let f = flash * flash;

    let mix = 0.75 * f;
    let gain = 1.0 + 0.7 * f;
    [
        (base.red + (1.0 - base.red) * mix) * gain,
        (base.green + (1.0 - base.green) * mix) * gain,
        (base.blue + (1.0 - base.blue) * mix) * gain,
    ]
}

fn build_world_mesh(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let world = &mut *world;

    let mut data = MeshData::default();
    let mut ranges: HashMap<IVec3, (usize, usize)> = HashMap::new();

    for (&pos, cell) in world.cells.iter() {
        let start = data.positions.len();
        append_cell(&world.cells, pos, cell.shape, &mut data);
        let end = data.positions.len();
        if end > start {
            ranges.insert(pos, (start, end));
        }
    }

    // Cores iniciais: todos os prismas começam dormentes (escuros).
    let mut colors: Vec<[f32; 4]> = vec![[0.0, 0.0, 0.0, 1.0]; data.positions.len()];
    for (&pos, &(start, end)) in ranges.iter() {
        if let Some(cell) = world.cells.get(&pos) {
            let tint = cell_tint(cell, 0.0);
            for v in start..end {
                let s = data.shades[v];
                colors[v] = [tint[0] * s, tint[1] * s, tint[2] * s, 1.0];
            }
        }
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, data.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, data.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(data.indices));

    world.ranges = ranges;
    world.shades = data.shades;

    let handle = meshes.add(mesh);
    commands.insert_resource(WorldMeshHandle(handle.clone()));
    commands.spawn((
        WorldMeshEntity,
        Mesh3d(handle),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        })),
        Transform::default(),
    ));
}

// ---------------------------------------------------------------------------
// Onda de Energia + Bolha de Presença
// ---------------------------------------------------------------------------

fn grid_of(p: Vec3) -> IVec3 {
    IVec3::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32)
}

fn in_wave_range(cell: IVec3, center: IVec3) -> bool {
    let dx = cell.x - center.x;
    let dz = cell.z - center.z;
    dx * dx + dz * dz <= WAVE_RANGE * WAVE_RANGE
}

fn update_energy_wave(
    time: Res<Time>,
    mut world: ResMut<VoxelWorld>,
    player_query: Query<&Transform, With<Player>>,
) {
    let world = &mut *world;
    let Ok(player_tf) = player_query.get_single() else {
        return;
    };

    let now = time.elapsed_secs();
    let pg = grid_of(player_tf.translation);

    // Bolha de Presença: acende na hora tudo ao redor do jogador (só quando ele troca de célula).
    if world.last_presence != Some(pg) {
        world.last_presence = Some(pg);
        for dx in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
            for dz in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
                for dy in -PRESENCE_RADIUS_Y..=PRESENCE_RADIUS_Y {
                    let pos = pg + IVec3::new(dx, dy, dz);
                    if world.cells.contains_key(&pos) {
                        world.energize(pos, now);
                        world.pending.remove(&pos);
                        if world.visited.insert(pos) {
                            world.frontier.push(pos);
                        }
                    }
                }
            }
        }
    }

    // Onda de Energia: um anel por passo de tempo.
    world.wave_timer += time.delta_secs();
    if world.wave_timer < WAVE_STEP_SECONDS {
        return;
    }
    world.wave_timer = 0.0;

    if world.frontier.is_empty() && world.pending.is_empty() {
        return;
    }
    world.wave_step += 1;

    const NEIGHBORS: [IVec3; 10] = [
        IVec3::X,
        IVec3::NEG_X,
        IVec3::Z,
        IVec3::NEG_Z,
        IVec3::Y,
        IVec3::NEG_Y,
        IVec3::new(1, 1, 0),
        IVec3::new(-1, 1, 0),
        IVec3::new(1, -1, 0),
        IVec3::new(-1, -1, 0),
    ];

    let current = std::mem::take(&mut world.frontier);
    let mut next: Vec<IVec3> = Vec::new();

    for pos in current {
        world.energize(pos, now);

        for offset in NEIGHBORS {
            let n = pos + offset;
            if !world.cells.contains_key(&n) || world.visited.contains(&n) {
                continue;
            }
            if in_wave_range(n, pg) {
                world.visited.insert(n);
                next.push(n);
            } else {
                world.pending.insert(n);
            }
        }
    }

    // Células que estavam fora de alcance e agora o jogador chegou perto.
    let ready: Vec<IVec3> = world
        .pending
        .iter()
        .copied()
        .filter(|p| in_wave_range(*p, pg))
        .collect();
    for p in ready {
        world.pending.remove(&p);
        if world.visited.insert(p) {
            next.push(p);
        }
    }

    world.frontier = next;
}
// ---------------------------------------------------------------------------
// Colliders só dentro da Bolha de Presença
// ---------------------------------------------------------------------------

fn update_presence_colliders(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    prism_colliders: Res<PrismColliders>,
    player_query: Query<&Transform, With<Player>>,
    existing: Query<(Entity, &CellColliderEntity)>,
    mut last_grid: Local<Option<IVec3>>,
) {
    let world = &mut *world;
    let Ok(player_tf) = player_query.get_single() else {
        return;
    };

    let pg = grid_of(player_tf.translation);
    if *last_grid == Some(pg) && !world.collider_dirty {
        return;
    }
    *last_grid = Some(pg);
    world.collider_dirty = false;

    for (entity, cell_col) in &existing {
        let dist = (cell_col.0 - pg).abs();
        if dist.x > PRESENCE_RADIUS || dist.y > PRESENCE_RADIUS_Y || dist.z > PRESENCE_RADIUS {
            commands.entity(entity).despawn();
            if let Some(cell) = world.cells.get_mut(&cell_col.0) {
                cell.has_collider = false;
            }
        }
    }

    for dx in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
        for dy in -PRESENCE_RADIUS_Y..=PRESENCE_RADIUS_Y {
            for dz in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
                let pos = pg + IVec3::new(dx, dy, dz);
                if let Some(cell) = world.cells.get_mut(&pos) {
                    if cell.energized && !cell.has_collider {
                        cell.has_collider = true;
                        commands.spawn((
                            CellColliderEntity(pos),
                            RigidBody::Static,
                            prism_colliders.get(cell.shape),
                            Transform::from_translation(pos.as_vec3()),
                        ));
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Atualização das cores (só vértices das células em flash, ~15 Hz)
// ---------------------------------------------------------------------------

fn update_cell_colors(
    time: Res<Time>,
    mut world: ResMut<VoxelWorld>,
    mesh_handle: Option<Res<WorldMeshHandle>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let world = &mut *world;
    // TESTE A/B:
    // No Teste B, retorna antes de acessar ou modificar o asset Mesh.
    if !DYNAMIC_COLOR_UPDATES {
        return;
    }

    let Some(mesh_handle) = mesh_handle else {
        return;
    };

    if world.flashing.is_empty() {
        world.color_timer = 0.0;
        return;
    }

    world.color_timer += time.delta_secs();
    if world.color_timer < COLOR_UPDATE_SECONDS {
        return;
    }
    world.color_timer = 0.0;

    let Some(mesh) = meshes.get_mut(&mesh_handle.0) else {
        return;
    };
    let Some(VertexAttributeValues::Float32x4(colors)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
    else {
        return;
    };

    let now = time.elapsed_secs();
    let flashing = std::mem::take(&mut world.flashing);
    let mut still_flashing: Vec<IVec3> = Vec::with_capacity(flashing.len());
    let mut wrote_colors = false;

    for pos in flashing {
        let Some(cell) = world.cells.get(&pos) else {
            continue;
        };
        if let Some(&(start, end)) = world.ranges.get(&pos) {
            let tint = cell_tint(cell, now);
            for v in start..end {
                let s = world.shades[v];
                colors[v] = [tint[0] * s, tint[1] * s, tint[2] * s, 1.0];
            }
            wrote_colors = true;
        }
        if now - cell.lit_at < FLASH_SECONDS {
            still_flashing.push(pos);
        }
    }

    world.flashing = still_flashing;

    // Conta somente quando ao menos uma cor foi realmente gravada na malha.
    if wrote_colors {
        world.mesh_color_updates += 1;
    }
}

// ---------------------------------------------------------------------------
// Câmera
// ---------------------------------------------------------------------------

fn camera_follow(
    time: Res<Time>,
    rig: Res<CameraRig>,
    player_query: Query<&Transform, (With<Player>, Without<WorldCamera>)>,
    mut camera_query: Query<&mut Transform, (With<WorldCamera>, Without<Player>)>,
) {
    let Ok(player_tf) = player_query.get_single() else {
        return;
    };
    let Ok(mut cam_tf) = camera_query.get_single_mut() else {
        return;
    };

    let rot = Quat::from_rotation_y(rig.yaw);
    let target = player_tf.translation;
    let desired = target + rot * CAMERA_OFFSET;

    let k = 1.0 - (-10.0 * time.delta_secs()).exp();
    cam_tf.translation = cam_tf.translation.lerp(desired, k);

    let look_at = target + Vec3::new(0.0, 0.5, 0.0) + rot * Vec3::new(0.0, 0.0, -3.0);
    cam_tf.look_at(look_at, Vec3::Y);
}

// ---------------------------------------------------------------------------
// Controles de toque (Bevy UI) + teclado
// ---------------------------------------------------------------------------

fn spawn_touch_button(
    parent: &mut ChildBuilder,
    action: TouchAction,
    label: &str,
    node: Node,
    color: Color,
) {
    parent
        .spawn((Button, action, node, BackgroundColor(color)))
        .with_children(|btn| {
            btn.spawn((
                Text::new(label),
                TextFont {
                    font_size: 22.0,
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
        });
}

fn button_node(left: Option<f32>, right: Option<f32>, bottom: f32, width: f32, height: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: left.map_or(Val::Auto, Val::Px),
        right: right.map_or(Val::Auto, Val::Px),
        bottom: Val::Px(bottom),
        width: Val::Px(width),
        height: Val::Px(height),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn button_idle_color(action: TouchAction) -> Color {
    match action {
        TouchAction::Jump => Color::srgba(0.2, 0.85, 0.6, 0.45),
        TouchAction::CamLeft | TouchAction::CamRight => Color::srgba(0.3, 0.5, 1.0, 0.40),
        _ => Color::srgba(1.0, 1.0, 1.0, 0.28),
    }
}

fn setup_touch_ui(mut commands: Commands) {
    commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        })
        .with_children(|root| {
            // HUD (FPS e prismas acesos)
            root.spawn((
                HudText,
                Text::new("FPS --"),
                TextFont {
                    font_size: 18.0,
                    ..default()
                },
                TextColor(Color::WHITE),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(10.0),
                    top: Val::Px(8.0),
                    ..default()
                },
            ));

            // Movimento (esquerda)
            spawn_touch_button(
                root,
                TouchAction::Forward,
                "^",
                button_node(Some(92.0), None, 156.0, 64.0, 64.0),
                button_idle_color(TouchAction::Forward),
            );
            spawn_touch_button(
                root,
                TouchAction::Backward,
                "v",
                button_node(Some(92.0), None, 20.0, 64.0, 64.0),
                button_idle_color(TouchAction::Backward),
            );
            spawn_touch_button(
                root,
                TouchAction::Left,
                "<",
                button_node(Some(20.0), None, 88.0, 64.0, 64.0),
                button_idle_color(TouchAction::Left),
            );
            spawn_touch_button(
                root,
                TouchAction::Right,
                ">",
                button_node(Some(164.0), None, 88.0, 64.0, 64.0),
                button_idle_color(TouchAction::Right),
            );

            // Pular (direita)
            spawn_touch_button(
                root,
                TouchAction::Jump,
                "PULAR",
                button_node(None, Some(24.0), 50.0, 110.0, 74.0),
                button_idle_color(TouchAction::Jump),
            );

            // Câmera (direita, acima do pulo)
            spawn_touch_button(
                root,
                TouchAction::CamLeft,
                "C<",
                button_node(None, Some(82.0), 146.0, 52.0, 56.0),
                button_idle_color(TouchAction::CamLeft),
            );
            spawn_touch_button(
                root,
                TouchAction::CamRight,
                "C>",
                button_node(None, Some(24.0), 146.0, 52.0, 56.0),
                button_idle_color(TouchAction::CamRight),
            );
        });
}
fn player_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut rig: ResMut<CameraRig>,
    mut buttons: Query<(&Interaction, &TouchAction, &mut BackgroundColor), With<Button>>,
    mut players: Query<&mut LinearVelocity, With<Player>>,
) {
    let Ok(mut vel) = players.get_single_mut() else {
        return;
    };

    let mut dir = Vec3::ZERO;
    let mut yaw_input = 0.0_f32;
    let mut jump_pressed = keys.just_pressed(KeyCode::Space);

    if keys.pressed(KeyCode::KeyW) {
        dir.z -= 1.0;
    }
    if keys.pressed(KeyCode::KeyS) {
        dir.z += 1.0;
    }
    if keys.pressed(KeyCode::KeyA) {
        dir.x -= 1.0;
    }
    if keys.pressed(KeyCode::KeyD) {
        dir.x += 1.0;
    }
    if keys.pressed(KeyCode::KeyQ) {
        yaw_input -= 1.0;
    }
    if keys.pressed(KeyCode::KeyE) {
        yaw_input += 1.0;
    }

    for (interaction, action, mut bg) in &mut buttons {
        let pressed = *interaction == Interaction::Pressed;
        if pressed {
            match action {
                TouchAction::Forward => dir.z -= 1.0,
                TouchAction::Backward => dir.z += 1.0,
                TouchAction::Left => dir.x -= 1.0,
                TouchAction::Right => dir.x += 1.0,
                TouchAction::Jump => jump_pressed = true,
                TouchAction::CamLeft => yaw_input -= 1.0,
                TouchAction::CamRight => yaw_input += 1.0,
            }
        }

        let wanted = if pressed {
            Color::srgba(1.0, 1.0, 1.0, 0.60)
        } else {
            button_idle_color(*action)
        };
        if bg.0 != wanted {
            bg.0 = wanted;
        }
    }

    rig.yaw += yaw_input * CAMERA_TURN_SPEED * time.delta_secs();

    // O movimento é relativo à direção da câmera.
    let world_dir = Quat::from_rotation_y(rig.yaw) * dir;
    let move_vec = world_dir.normalize_or_zero() * 5.0;
    vel.x = move_vec.x;
    vel.z = move_vec.z;

    if jump_pressed && vel.y.abs() < 0.1 {
        vel.y = 6.5;
    }
}

// ---------------------------------------------------------------------------
// HUD
// ---------------------------------------------------------------------------

fn update_hud(
    time: Res<Time>,
    world: Res<VoxelWorld>,
    mut hud: Query<&mut Text, With<HudText>>,
    mut acc: Local<(f32, u32)>,
) {
    acc.0 += time.delta_secs();
    acc.1 += 1;
    if acc.0 < 0.5 {
        return;
    }
    let fps = acc.1 as f32 / acc.0;
    acc.0 = 0.0;
    acc.1 = 0;

    for mut text in &mut hud {
        text.0 = format!("FPS {:.0}  |  acesos {}/{}", fps, world.lit_count, world.cells.len());
    }
}