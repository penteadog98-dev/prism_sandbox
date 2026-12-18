mod chunks;
mod diag;
mod player;
mod player_ui;
mod prism;
mod scripting;
mod terrain;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use bevy::window::WindowPlugin;
use player::Player;
use prism::{build_prism_collider, PrismShape};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Parâmetros ajustáveis
// ---------------------------------------------------------------------------

/// Colisão provisória: raio horizontal (em células) com colliders ao redor do jogador.
const COLLIDER_RADIUS: i32 = 3;
/// Colisão provisória: raio vertical (em células).
const COLLIDER_RADIUS_Y: i32 = 3;

fn sky_color() -> Color {
    Color::srgb(0.53, 0.74, 0.93)
}

/// Cor única e provisória do terreno (o sombreamento por face continua fixo na malha).
fn terrain_color() -> Color {
    Color::srgb(0.42, 0.62, 0.38)
}

// ---------------------------------------------------------------------------
// Dados do mundo (provisório: será substituído pela estrutura de Chunks)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct WorldCell {
    shape: PrismShape,
    has_collider: bool,
}

impl WorldCell {
    fn new(shape: PrismShape) -> Self {
        Self {
            shape,
            has_collider: false,
        }
    }
}

#[derive(Resource, Default)]
struct VoxelWorld {
    cells: HashMap<IVec3, WorldCell>,
    /// Quantidade de vértices da malha única (usada pelo diagnóstico).
    vertex_count: usize,
}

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

#[derive(Component)]
struct WorldMeshEntity;

#[derive(Component)]
struct CellColliderEntity(IVec3);

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

fn main() {
    App::new()
        .add_plugins((diag::DiagPlugin, scripting::ScriptingPlugin))
        .insert_resource(ClearColor(sky_color()))
        .insert_resource(AmbientLight {
            color: Color::WHITE,
            brightness: 450.0,
            ..default()
        })
        .insert_resource(PrismColliders::new())
        .init_resource::<VoxelWorld>()
        .init_resource::<player::CameraRig>()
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
                player::setup_scene,
                player_ui::setup_touch_ui,
                diag::probe_begin(diag::Probe::Terrain),
                terrain::generate_terrain,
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
                player::toggle_mouse_capture,
                player::player_input,
                diag::probe_begin(diag::Probe::Colliders),
                update_cell_colliders,
                diag::probe_end(diag::Probe::Colliders),
                player::camera_follow,
                player_ui::update_hud,
            )
                .chain(),
        )
        .run();
}

// ---------------------------------------------------------------------------
// Malha única do mundo (geometria estática, cor de vértice fixa)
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

fn build_world_mesh(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let world = &mut *world;

    let mut data = MeshData::default();
    for (&pos, cell) in world.cells.iter() {
        append_cell(&world.cells, pos, cell.shape, &mut data);
    }

    // Cor estática do terreno multiplicada pelo sombreamento fixo de cada vértice.
    let base = terrain_color().to_linear();
    let colors: Vec<[f32; 4]> = data
        .shades
        .iter()
        .map(|&s| [base.red * s, base.green * s, base.blue * s, 1.0])
        .collect();

    world.vertex_count = data.positions.len();

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, data.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, data.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(data.indices));

    commands.spawn((
        WorldMeshEntity,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        })),
        Transform::default(),
    ));
}

// ---------------------------------------------------------------------------
// Colisão provisória: um collider por célula numa janela ao redor do jogador.
// Será substituída pela malha de colisão única por Chunk (Etapa 10).
// ---------------------------------------------------------------------------

fn grid_of(p: Vec3) -> IVec3 {
    IVec3::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32)
}

fn update_cell_colliders(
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
    if *last_grid == Some(pg) {
        return;
    }
    *last_grid = Some(pg);

    for (entity, cell_col) in &existing {
        let dist = (cell_col.0 - pg).abs();
        if dist.x > COLLIDER_RADIUS || dist.y > COLLIDER_RADIUS_Y || dist.z > COLLIDER_RADIUS {
            commands.entity(entity).despawn();
            if let Some(cell) = world.cells.get_mut(&cell_col.0) {
                cell.has_collider = false;
            }
        }
    }

    for dx in -COLLIDER_RADIUS..=COLLIDER_RADIUS {
        for dy in -COLLIDER_RADIUS_Y..=COLLIDER_RADIUS_Y {
            for dz in -COLLIDER_RADIUS..=COLLIDER_RADIUS {
                let pos = pg + IVec3::new(dx, dy, dz);
                if let Some(cell) = world.cells.get_mut(&pos) {
                    if !cell.has_collider {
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
