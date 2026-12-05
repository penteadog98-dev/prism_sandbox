mod prism;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_asset::RenderAssetUsages;
use prism::{build_prism_collider, PrismShape};
use std::collections::{HashMap, HashSet, VecDeque};

const PRESENCE_RADIUS: i32 = 4;
const ENERGY_BUDGET_PER_FRAME: usize = 35;

#[derive(Clone, Copy, Debug)]
pub struct WorldCell {
    pub shape: PrismShape,
    pub energized: bool,
    pub has_collider: bool,
}

#[derive(Resource, Default)]
pub struct VoxelWorld {
    pub cells: HashMap<IVec3, WorldCell>,
    pub wave_queue: VecDeque<IVec3>,
    pub visited: HashSet<IVec3>,
    pub mesh_dirty: bool,
}

#[derive(Component)]
struct Player;

#[derive(Component)]
struct WorldMeshEntity;

#[derive(Component)]
struct CellColliderEntity(IVec3);

#[derive(Component, Clone, Copy)]
enum TouchAction {
    Forward,
    Backward,
    Left,
    Right,
    Jump,
}

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PhysicsPlugins::default()))
        .init_resource::<VoxelWorld>()
        .add_systems(Startup, (setup_scene, setup_touch_ui, generate_simple_terrain).chain())

        .add_systems(
            Update,
            (
                player_movement,
                update_energy_wave,
                update_presence_bubble_colliders,
                rebuild_world_mesh,
            )
                .chain(),
        )
        .run();
}

fn setup_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        DirectionalLight {
            illuminance: 15_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(15.0, 25.0, 15.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    commands.spawn((
        WorldMeshEntity,
        Mesh3d(meshes.add(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        ))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.25, 0.75, 0.65),
            perceptual_roughness: 0.6,
            ..default()
        })),
        Transform::default(),
    ));

    commands
        .spawn((
            Player,
            RigidBody::Dynamic,
            Collider::capsule(0.3, 0.8),
            LockedAxes::ROTATION_LOCKED,
            Friction::new(0.0),
            Transform::from_xyz(0.5, 4.0, 0.5),
            Mesh3d(meshes.add(Capsule3d::new(0.3, 0.8))),
            MeshMaterial3d(materials.add(Color::srgb(0.95, 0.4, 0.2))),
        ))
        .with_children(|parent| {
            parent.spawn((
                Camera3d::default(),
                Transform::from_xyz(0.0, 6.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
            ));
        });
}

fn generate_simple_terrain(mut world: ResMut<VoxelWorld>) {
    let radius = 18;

    for x in -radius..=radius {
        for z in -radius..=radius {
            let height = if x < -4 {
                0
            } else if x < 2 {
                1
            } else if x < 8 {
                2
            } else {
                1
            };

            for y in 0..height {
                world.cells.insert(
                    IVec3::new(x, y, z),
                    WorldCell {
                        shape: PrismShape::FullCube,
                        energized: false,
                        has_collider: false,
                    },
                );
            }

            let shape = if x == -4 || x == 2 {
                PrismShape::RampPosX
            } else if x == 8 {
                PrismShape::RampNegX
            } else if z == 6 && x % 2 == 0 {
                PrismShape::WallDiag
            } else {
                PrismShape::FullCube
            };

            world.cells.insert(
                IVec3::new(x, height, z),
                WorldCell {
                    shape,
                    energized: false,
                    has_collider: false,
                },
            );
        }
    }

    let start_pos = IVec3::new(0, 1, 0);
    world.wave_queue.push_back(start_pos);
    world.visited.insert(start_pos);
}

fn update_energy_wave(mut world: ResMut<VoxelWorld>) {
    let mut awakened = 0;

    while awakened < ENERGY_BUDGET_PER_FRAME {
        let Some(pos) = world.wave_queue.pop_front() else {
            break;
        };

        if let Some(cell) = world.cells.get_mut(&pos) {
            if !cell.energized {
                cell.energized = true;
                awakened += 1;
                world.mesh_dirty = true;
            }
        }

        let offsets = [
            IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z,
            IVec3::Y, IVec3::NEG_Y,
            IVec3::new(1, 1, 0), IVec3::new(-1, 1, 0),
            IVec3::new(1, -1, 0), IVec3::new(-1, -1, 0),
        ];

        for offset in offsets {
            let next = pos + offset;
            if world.cells.contains_key(&next) && world.visited.insert(next) {
                world.wave_queue.push_back(next);
            }
        }
    }
}

fn update_presence_bubble_colliders(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    player_query: Query<&Transform, With<Player>>,
    existing_colliders: Query<(Entity, &CellColliderEntity)>,
) {
    let Ok(player_tf) = player_query.get_single() else {
        return;
    };

    let p_grid = IVec3::new(
        player_tf.translation.x.floor() as i32,
        player_tf.translation.y.floor() as i32,
        player_tf.translation.z.floor() as i32,
    );

    for (entity, cell_col) in &existing_colliders {
        let dist = (cell_col.0 - p_grid).abs();
        if dist.x > PRESENCE_RADIUS || dist.y > PRESENCE_RADIUS || dist.z > PRESENCE_RADIUS {
            commands.entity(entity).despawn();
            if let Some(cell) = world.cells.get_mut(&cell_col.0) {
                cell.has_collider = false;
            }
        }
    }

    for dx in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
        for dy in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
            for dz in -PRESENCE_RADIUS..=PRESENCE_RADIUS {
                let pos = p_grid + IVec3::new(dx, dy, dz);
                if let Some(cell) = world.cells.get_mut(&pos) {
                    if cell.energized && !cell.has_collider {
                        cell.has_collider = true;
                        let collider = build_prism_collider(cell.shape);
                        commands.spawn((
                            CellColliderEntity(pos),
                            RigidBody::Static,
                            collider,
                            Transform::from_translation(pos.as_vec3()),
                        ));
                    }
                }
            }
        }
    }
}

fn rebuild_world_mesh(
    mut world: ResMut<VoxelWorld>,
    mut meshes: ResMut<Assets<Mesh>>,
    query: Query<&Mesh3d, With<WorldMeshEntity>>,
) {
    if !world.mesh_dirty {
        return;
    }
    world.mesh_dirty = false;

    let Ok(mesh_handle) = query.get_single() else {
        return;
    };

    let mut pos_buf = Vec::new();
    let mut norm_buf = Vec::new();
    let mut idx_buf = Vec::new();

    for (&grid_pos, cell) in &world.cells {
        if !cell.energized {
            continue;
        }
        let o = grid_pos.as_vec3();
        append_prism_geometry(cell.shape, o, &mut pos_buf, &mut norm_buf, &mut idx_buf);
    }

    if let Some(mesh) = meshes.get_mut(&mesh_handle.0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos_buf);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, norm_buf);
        mesh.insert_indices(Indices::U32(idx_buf));
    }
}

fn push_tri(p: &mut Vec<[f32; 3]>, n: &mut Vec<[f32; 3]>, i: &mut Vec<u32>, a: Vec3, b: Vec3, c: Vec3) {
    let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
    let base = p.len() as u32;
    p.extend_from_slice(&[a.to_array(), b.to_array(), c.to_array()]);
    n.extend_from_slice(&[normal, normal, normal]);
    i.extend_from_slice(&[base, base + 1, base + 2]);
}

fn push_quad(p: &mut Vec<[f32; 3]>, n: &mut Vec<[f32; 3]>, i: &mut Vec<u32>, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
    push_tri(p, n, i, a, b, c);
    push_tri(p, n, i, a, c, d);
}

fn append_prism_geometry(
    shape: PrismShape,
    o: Vec3,
    p: &mut Vec<[f32; 3]>,
    n: &mut Vec<[f32; 3]>,
    i: &mut Vec<u32>,
) {
    let b00 = o + Vec3::new(0.0, 0.0, 0.0);
    let b10 = o + Vec3::new(1.0, 0.0, 0.0);
    let b11 = o + Vec3::new(1.0, 0.0, 1.0);
    let b01 = o + Vec3::new(0.0, 0.0, 1.0);

    let t00 = o + Vec3::new(0.0, 1.0, 0.0);
    let t10 = o + Vec3::new(1.0, 1.0, 0.0);
    let t11 = o + Vec3::new(1.0, 1.0, 1.0);
    let t01 = o + Vec3::new(0.0, 1.0, 1.0);

    match shape {
        PrismShape::FullCube => {
            push_quad(p, n, i, t00, t01, t11, t10);
            push_quad(p, n, i, b00, b10, b11, b01);
            push_quad(p, n, i, b00, t00, t10, b10);
            push_quad(p, n, i, b11, t11, t01, b01);
            push_quad(p, n, i, b10, t10, t11, b11);
            push_quad(p, n, i, b01, t01, t00, b00);
        }
        PrismShape::RampPosX => {
            push_quad(p, n, i, b00, b01, t11, t10);
            push_quad(p, n, i, b00, b10, b11, b01);
            push_quad(p, n, i, b10, t10, t11, b11);
            push_tri(p, n, i, b00, t10, b10);
            push_tri(p, n, i, b01, b11, t11);
        }
        PrismShape::RampNegX => {
            push_quad(p, n, i, t00, t01, b11, b10);
            push_quad(p, n, i, b00, b10, b11, b01);
            push_quad(p, n, i, b00, t00, t01, b01);
            push_tri(p, n, i, b00, b10, t00);
            push_tri(p, n, i, b01, t01, b11);
        }
        PrismShape::WallDiag => {
            push_tri(p, n, i, t00, t11, t10);
            push_tri(p, n, i, b00, b10, b11);
            push_quad(p, n, i, b00, t00, t10, b10);
            push_quad(p, n, i, b10, t10, t11, b11);
            push_quad(p, n, i, b11, t11, t00, b00);
        }
    }
}

fn player_movement(
    fn spawn_touch_button(parent: &mut ChildBuilder, action: TouchAction, label: &str, left: f32, bottom: f32, width: f32) {
    parent
        .spawn((
            Button,
            action,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                bottom: Val::Px(bottom),
                width: Val::Px(width),
                height: Val::Px(64.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.25)),
        ))
        .with_children(|btn| {
            btn.spawn((
                Text::new(label),
                TextFont { font_size: 22.0, ..default() },
                TextColor(Color::WHITE),
            ));
        });
}

fn setup_touch_ui(mut commands: Commands) {
    commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        })
        .with_children(|root| {
            spawn_touch_button(root, TouchAction::Forward, "^", 92.0, 156.0, 64.0);
            spawn_touch_button(root, TouchAction::Backward, "v", 92.0, 20.0, 64.0);
            spawn_touch_button(root, TouchAction::Left, "<", 20.0, 88.0, 64.0);
            spawn_touch_button(root, TouchAction::Right, ">", 164.0, 88.0, 64.0);

            root.spawn((
                Button,
                TouchAction::Jump,
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(24.0),
                    bottom: Val::Px(50.0),
                    width: Val::Px(110.0),
                    height: Val::Px(74.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.2, 0.85, 0.6, 0.4)),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Text::new("PULAR"),
                    TextFont { font_size: 20.0, ..default() },
                    TextColor(Color::WHITE),
                ));
            });
        });
}

fn player_movement(
    keys: Res<ButtonInput<KeyCode>>,
    mut btn_query: Query<(&Interaction, &TouchAction, &mut BackgroundColor), With<Button>>,
    mut query: Query<&mut LinearVelocity, With<Player>>,
) {
    let Ok(mut vel) = query.get_single_mut() else {
        return;
    };

    let mut dir = Vec3::ZERO;
    let mut jump_pressed = keys.just_pressed(KeyCode::Space);

    if keys.pressed(KeyCode::KeyW) { dir.z -= 1.0; }
    if keys.pressed(KeyCode::KeyS) { dir.z += 1.0; }
    if keys.pressed(KeyCode::KeyA) { dir.x -= 1.0; }
    if keys.pressed(KeyCode::KeyD) { dir.x += 1.0; }

    for (interaction, action, mut bg_color) in &mut btn_query {
        match *interaction {
            Interaction::Pressed => {
                *bg_color = BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.55));
                match action {
                    TouchAction::Forward => dir.z -= 1.0,
                    TouchAction::Backward => dir.z += 1.0,
                    TouchAction::Left => dir.x -= 1.0,
                    TouchAction::Right => dir.x += 1.0,
                    TouchAction::Jump => jump_pressed = true,
                }
            }
            _ => {
                *bg_color = match action {
                    TouchAction::Jump => BackgroundColor(Color::srgba(0.2, 0.85, 0.6, 0.4)),
                    _ => BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.25)),
                };
            }
        }
    }

    let speed = 5.0;
    let move_vec = dir.normalize_or_zero() * speed;
    vel.x = move_vec.x;
    vel.z = move_vec.z;

    if jump_pressed && vel.y.abs() < 0.05 {
        vel.y = 6.5;
    }
}

    }
}

