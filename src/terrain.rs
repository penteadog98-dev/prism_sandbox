//! Geração do terreno.
//!
//! Estado atual (Etapa 2): contém somente o terreno fixo provisório que já existia
//! no main.rs, movido sem alteração de lógica. O terreno procedural por seed
//! (especificação, seção 9) ainda NÃO foi implementado.

use bevy::prelude::*;

use crate::prism::PrismShape;
use crate::{VoxelWorld, WorldCell};

/// Meia-largura do chão em células (chão = (2*R+1) x (2*R+1) células).
const GROUND_RADIUS: i32 = 32;

pub fn generate_terrain(mut world: ResMut<VoxelWorld>) {
    let world = &mut *world;

    for x in -GROUND_RADIUS..=GROUND_RADIUS {
        for z in -GROUND_RADIUS..=GROUND_RADIUS {
            // Planície (altura 0) com um platô (altura 1) entre x = -4 e x = 6,
            // com rampa de subida em x = -4 e rampa de descida em x = 6.
            let height = if (-4..=6).contains(&x) { 1 } else { 0 };

            for y in 0..height {
                world.cells.insert(
                    IVec3::new(x, y, z),
                    WorldCell::new(PrismShape::FullCube),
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
                .insert(IVec3::new(x, height, z), WorldCell::new(shape));
        }
    }
}
