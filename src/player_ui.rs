//! HUD e interface do jogador: botões de toque e HUD de FPS.
//!
//! Estado atual (Etapa 2): código movido do main.rs sem alteração de comportamento,
//! exceto o HUD, que deixou de mostrar "acesos" (conceito da Onda de Energia removida).

use bevy::prelude::*;

use crate::VoxelWorld;

#[derive(Component)]
pub struct HudText;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum TouchAction {
    Forward,
    Backward,
    Left,
    Right,
    Jump,
    CamLeft,
    CamRight,
}

// ---------------------------------------------------------------------------
// Controles de toque (Bevy UI)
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

pub fn button_idle_color(action: TouchAction) -> Color {
    match action {
        TouchAction::Jump => Color::srgba(0.2, 0.85, 0.6, 0.45),
        TouchAction::CamLeft | TouchAction::CamRight => Color::srgba(0.3, 0.5, 1.0, 0.40),
        _ => Color::srgba(1.0, 1.0, 1.0, 0.28),
    }
}

pub fn setup_touch_ui(mut commands: Commands) {
    commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        })
        .with_children(|root| {
            // HUD (FPS e quantidade de células)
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

// ---------------------------------------------------------------------------
// HUD
// ---------------------------------------------------------------------------

pub fn update_hud(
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
        text.0 = format!("FPS {:.0}  |  células {}", fps, world.cells.len());
    }
}
