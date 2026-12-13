//! Jogador: movimentação, física, câmera e captura do mouse.
//!
//! Estado atual (Etapa 2): código movido do main.rs sem alterar a física nem a
//! movimentação, mais a captura do mouse (tecla F) para girar a câmera no desktop.
//! Os controles de toque continuam funcionando em conjunto.

use avian3d::prelude::*;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, PrimaryWindow};
use std::f32::consts::PI;

use crate::player_ui::{button_idle_color, TouchAction};

/// Distância da câmera em relação ao jogador (antes de aplicar a rotação).
const CAMERA_OFFSET: Vec3 = Vec3::new(0.0, 9.0, 14.0);
/// Velocidade de rotação da câmera pelos botões (rad/s).
const CAMERA_TURN_SPEED: f32 = 1.8;
/// Sensibilidade do mouse capturado (rad por pixel de deslocamento horizontal).
const MOUSE_SENSITIVITY: f32 = 0.003;

#[derive(Resource, Default)]
pub struct CameraRig {
    yaw: f32,
}

#[derive(Component)]
pub struct Player;

#[derive(Component)]
pub struct WorldCamera;

// ---------------------------------------------------------------------------
// Cena: câmera, luz e jogador
// ---------------------------------------------------------------------------

pub fn setup_scene(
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
            color: crate::sky_color(),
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
// Câmera
// ---------------------------------------------------------------------------

pub fn camera_follow(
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
// Captura do mouse (desktop): a tecla F alterna entre capturar e liberar
// ---------------------------------------------------------------------------

fn mouse_captured(window: &Window) -> bool {
    window.cursor_options.grab_mode != CursorGrabMode::None
}

pub fn toggle_mouse_capture(
    keys: Res<ButtonInput<KeyCode>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    let Ok(mut window) = windows.get_single_mut() else {
        return;
    };

    if mouse_captured(&window) {
        window.cursor_options.grab_mode = CursorGrabMode::None;
        window.cursor_options.visible = true;
    } else {
        window.cursor_options.grab_mode = CursorGrabMode::Locked;
        window.cursor_options.visible = false;
    }
}

// ---------------------------------------------------------------------------
// Entrada: teclado, toque e mouse
// ---------------------------------------------------------------------------

pub fn player_input(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut rig: ResMut<CameraRig>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    windows: Query<&Window, With<PrimaryWindow>>,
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

    // Mouse: gira a câmera somente enquanto estiver capturado (tecla F).
    // Coexiste com os botões de toque e com Q/E; mouse para a direita gira a visão para a direita.
    if windows.get_single().map_or(false, mouse_captured) {
        rig.yaw -= mouse_motion.delta.x * MOUSE_SENSITIVITY;
    }

    // O movimento é relativo à direção da câmera.
    let world_dir = Quat::from_rotation_y(rig.yaw) * dir;
    let move_vec = world_dir.normalize_or_zero() * 5.0;
    vel.x = move_vec.x;
    vel.z = move_vec.z;

    if jump_pressed && vel.y.abs() < 0.1 {
        vel.y = 6.5;
    }
}
