use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrismShape {
    FullCube, // Dois prismas 45-45-90 unidos
    RampPosX, // Rampa subindo para +X
    RampNegX, // Rampa subindo para -X
    WallDiag, // Parede vertical cortada a 45° no plano XZ
}

/// Gera a hitbox Convex Hull leve (6 vértices) para cada formato de prisma
pub fn build_prism_collider(shape: PrismShape) -> Collider {
    let verts = match shape {
        PrismShape::FullCube => vec![
            Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 1.0), Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 1.0), Vec3::new(0.0, 1.0, 1.0),
        ],
        PrismShape::RampPosX => vec![
            Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 1.0), Vec3::new(1.0, 1.0, 1.0),
        ],
        PrismShape::RampNegX => vec![
            Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 1.0), Vec3::new(0.0, 1.0, 1.0),
        ],
        PrismShape::WallDiag => vec![
            Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 1.0),
        ],
    };

    Collider::convex_hull(verts).expect("Falha ao gerar Convex Hull do prisma")
}
