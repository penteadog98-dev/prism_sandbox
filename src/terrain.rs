//! Geração procedural do terreno (determinística por seed).
//!
//! Duas camadas separadas:
//!
//! 1. DADOS (`TerrainData`): mapa esparso de células inteiras, em termos de
//!    geometria A/B (`TerrainCell`). Não depende do mundo nem de renderização
//!    e é totalmente determinístico (mesma seed => mesmo terreno).
//! 2. REPRESENTAÇÃO (`apply_to_world`): converte os dados para `VoxelWorld`
//!    (`WorldCell`/`PrismShape`). Só converte equivalências EXATAS de vértices.
//!    Cells sem equivalente legado nunca são aproximadas nem descartadas em
//!    silêncio: são devolvidas com a posição e guardadas em `UnmappedTerrainCells`.
//!
//! Orientações: o gerador usa só geometrias com representação exata no mundo
//! atual (rampas ±X). As demais rotações A/B existem apenas na camada de dados
//! (`TerrainCell::half`, `TerrainData::place_half`, forma canônica, sem duplicar
//! geometrias); o mundo ainda não as representa, então `apply_to_world` as
//! devolve como não mapeadas.
//!
//! Divisão dos Blocks: chão, corpo dos platôs e tetos usam a divisão de chão/teto
//! (`Block`); paredes e pilares usam a divisão de parede (`WallBlock`), com
//! triângulos laterais. O mundo atual só tem `FullCube`, que é o Block sem
//! informação de divisão: o volume e a colisão são exatos, mas a triangulação
//! visual das faces fica a cargo de quem desenha (ver limitações).
//!
//! Convenção: 1 célula de grade = 1 Block = 16 unidades = 1 metro; y = 0 é o
//! primeiro nível do chão (superfície base em y = 1).

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use crate::prism::cell_geometry::{canonical_orientation, Axis, CellKind, Rotation};
use crate::prism::{cell_for_legacy_shape, legacy_shape_for_cell, PrismShape};
use crate::{VoxelWorld, WorldCell};

/// Seed usada quando nenhum `TerrainSeed` foi inserido como recurso.
pub const DEFAULT_SEED: u64 = 0x5052_4953_4D00_0001;

/// Meia-largura do chão em células (chão = (2*R+1) x (2*R+1) células).
const GROUND_RADIUS: i32 = 32;
const MIN_RADIUS: i32 = 16;
/// Altura da planície em Blocks (blocos y = 0..BASE_HEIGHT).
const BASE_HEIGHT: i32 = 1;
/// Zona livre ao redor da origem (spawn): nada é gerado aqui.
const SPAWN_CLEAR: i32 = 4;

pub const MIN_WALL_HEIGHT: i32 = 1;
pub const MAX_WALL_HEIGHT: i32 = 4;

const PLATEAUS: u32 = 8;
const BUMPS: u32 = 12;
const WALLS: u32 = 16;
const ARCHES: u32 = 6;

/// Posição de célula (x, y, z), inteira.
pub type CellPos = (i32, i32, i32);

/// Recurso opcional para escolher a seed do terreno.
#[derive(Resource, Clone, Copy, Debug)]
pub struct TerrainSeed(pub u64);

/// Cells do terreno sem equivalente legado exato, com a posição de cada uma.
/// Não são desenhadas nem colidem no mundo atual.
#[derive(Resource, Clone, Default, Debug)]
pub struct UnmappedTerrainCells(pub Vec<(CellPos, TerrainCell)>);

/// Conteúdo de uma posição: Block inteiro (duas Cells A+B) ou uma Cell.
///
/// Um Block é sempre o mesmo volume; o que muda é a divisão em A/B:
/// - `Block`: divisão de chão/teto (triângulos para cima e para baixo);
/// - `WallBlock`: divisão de parede (triângulos laterais, normais no eixo dado).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TerrainCell {
    Block,
    WallBlock { axis: Axis },
    Half { kind: CellKind, rotation: Rotation },
}

impl TerrainCell {
    /// Cell com orientação explícita (opt-in), normalizada para a forma
    /// canônica da sua geometria.
    #[allow(dead_code)]
    pub fn half(kind: CellKind, rotation: Rotation) -> Self {
        let (kind, rotation) = canonical_orientation(kind, rotation);
        TerrainCell::Half { kind, rotation }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct TerrainStats {
    pub plateaus: u32,
    pub ramps: u32,
    pub walls: u32,
    /// Segmentos de parede por altura (índice 1..=4).
    pub wall_height_counts: [u32; 5],
    pub arches: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TerrainData {
    pub seed: u64,
    pub radius: i32,
    pub cells: BTreeMap<CellPos, TerrainCell>,
    pub stats: TerrainStats,
}

/// splitmix64: pequeno, portátil e determinístico (sem dependências).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Inteiro em [lo, hi] (inclusive).
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i32
    }

    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

fn in_spawn(x: i32, z: i32) -> bool {
    x.abs() <= SPAWN_CLEAR && z.abs() <= SPAWN_CLEAR
}

fn half_from_legacy(shape: PrismShape) -> TerrainCell {
    let (kind, rotation) =
        cell_for_legacy_shape(shape).expect("formato triangular tem equivalente A/B");
    TerrainCell::Half { kind, rotation }
}

/// Todas as posições estão livres (nem ocupadas nem reservadas)?
fn all_free(
    cells: &BTreeMap<CellPos, TerrainCell>,
    reserved: &BTreeSet<CellPos>,
    positions: &[CellPos],
) -> bool {
    positions
        .iter()
        .all(|p| !cells.contains_key(p) && !reserved.contains(p))
}

impl TerrainData {
    pub fn generate(seed: u64, radius: i32) -> Self {
        let radius = radius.max(MIN_RADIUS);
        let mut rng = Rng(seed);
        let mut cells: BTreeMap<CellPos, TerrainCell> = BTreeMap::new();
        let mut stats = TerrainStats::default();
        // Volumes livres sob tetos: nenhuma outra estrutura pode entrar neles.
        let mut reserved: BTreeSet<CellPos> = BTreeSet::new();

        let ramp_pos = half_from_legacy(PrismShape::RampPosX);
        let ramp_neg = half_from_legacy(PrismShape::RampNegX);

        let side = (2 * radius + 1) as usize;
        let idx = move |x: i32, z: i32| ((x + radius) as usize) * side + (z + radius) as usize;
        let mut height = vec![BASE_HEIGHT; side * side];

        // 1) Mapa de alturas: planície + platôs (+1) + pequenas elevações (+1).
        for i in 0..(PLATEAUS + BUMPS) {
            let (w, d) = if i < PLATEAUS {
                (rng.range(4, 9), rng.range(4, 9))
            } else {
                (rng.range(1, 2), rng.range(1, 2))
            };
            let x0 = rng.range(-radius + 2, radius - 2 - w);
            let z0 = rng.range(-radius + 2, radius - 2 - d);
            for x in x0..x0 + w {
                for z in z0..z0 + d {
                    if !in_spawn(x, z) {
                        height[idx(x, z)] = BASE_HEIGHT + 1;
                    }
                }
            }
            if i < PLATEAUS {
                stats.plateaus += 1;
            }
        }

        // 2) Colunas de Blocks cheios do chão até a altura de cada coluna.
        for x in -radius..=radius {
            for z in -radius..=radius {
                for y in 0..height[idx(x, z)] {
                    cells.insert((x, y, z), TerrainCell::Block);
                }
            }
        }

        // 3) Rampas: degrau de +1 em X vira rampa (A/B de parede) em ~2/3 dos
        //    casos; no resto fica um degrau (mini-parede de 1 Block).
        //    A rampa fica sobre a coluna baixa e termina na altura da coluna alta.
        //    As faces triangulares são as laterais (normais ±Z); a superfície
        //    caminhável é a hipotenusa (normal com y > 0, voltada para a coluna baixa).
        for x in -radius..=radius {
            for z in -radius..=radius {
                if in_spawn(x, z) {
                    continue;
                }
                let h = height[idx(x, z)];
                let east = (x < radius).then(|| height[idx(x + 1, z)]);
                let west = (x > -radius).then(|| height[idx(x - 1, z)]);
                let ramp = if east == Some(h + 1) {
                    Some(ramp_pos)
                } else if west == Some(h + 1) {
                    Some(ramp_neg)
                } else {
                    None
                };
                if let Some(cell) = ramp {
                    if rng.chance(2, 3) {
                        cells.insert((x, h, z), cell);
                        stats.ramps += 1;
                    }
                }
            }
        }

        // Integridade (tetos e paredes): o volume inteiro da estrutura é calculado
        // antes e conferido contra células ocupadas e volumes reservados. Qualquer
        // conflito rejeita a estrutura inteira; nunca se insere nada parcialmente.

        // 4) Tetos: pórticos de 4 pilares (3-4 Blocks) com laje de Blocks. O volume
        //    inteiro sob a laje (passagem) é reservado.
        for _ in 0..ARCHES {
            let w = rng.range(4, 6);
            let d = rng.range(3, 4);
            let hp = rng.range(3, 4);
            let x0 = rng.range(-radius + 2, radius - 2 - w);
            let z0 = rng.range(-radius + 2, radius - 2 - d);

            let touches_spawn = x0 <= SPAWN_CLEAR
                && x0 + w - 1 >= -SPAWN_CLEAR
                && z0 <= SPAWN_CLEAR
                && z0 + d - 1 >= -SPAWN_CLEAR;
            if touches_spawn {
                continue;
            }

            let mut base = 0;
            for x in x0..x0 + w {
                for z in z0..z0 + d {
                    base = base.max(height[idx(x, z)]);
                }
            }
            let lintel_y = base + hp;

            let mut volume: Vec<CellPos> = Vec::new();
            let mut solid: Vec<(CellPos, TerrainCell)> = Vec::new();
            for x in x0..x0 + w {
                for z in z0..z0 + d {
                    let corner = (x == x0 || x == x0 + w - 1) && (z == z0 || z == z0 + d - 1);
                    for y in height[idx(x, z)]..=lintel_y {
                        volume.push((x, y, z));
                        // Laje = teto (divisão de chão/teto); pilar = parede.
                        if y == lintel_y {
                            solid.push(((x, y, z), TerrainCell::Block));
                        } else if corner {
                            solid.push(((x, y, z), TerrainCell::WallBlock { axis: Axis::X }));
                        }
                    }
                }
            }
            if !all_free(&cells, &reserved, &volume) {
                continue;
            }
            for (pos, cell) in solid {
                cells.insert(pos, cell);
            }
            reserved.extend(volume);
            stats.arches += 1;
        }

        // 5) Paredes de 1 a 4 Blocks de altura (alturas em rodízio 1,2,3,4).
        //    Sem fechamento superior: não há Cell de topo com orientação provada
        //    e representável no mundo atual (ver limitações).
        for i in 0..WALLS {
            let wh = MIN_WALL_HEIGHT + (i as i32 % MAX_WALL_HEIGHT);
            let horizontal = rng.chance(1, 2);
            let len = rng.range(3, 8);
            let long0 = rng.range(-radius + 2, radius - 2 - len);
            let short0 = rng.range(-radius + 2, radius - 2);

            let mut volume: Vec<CellPos> = Vec::new();
            let mut in_spawn_zone = false;
            for k in 0..len {
                let (x, z) = if horizontal {
                    (long0 + k, short0)
                } else {
                    (short0, long0 + k)
                };
                if in_spawn(x, z) {
                    in_spawn_zone = true;
                    break;
                }
                let h = height[idx(x, z)];
                for y in h..h + wh {
                    volume.push((x, y, z));
                }
            }
            if in_spawn_zone || !all_free(&cells, &reserved, &volume) {
                continue;
            }
            // Parede ao longo de X mostra faces largas em ±Z (triângulos em Z);
            // ao longo de Z, faces largas em ±X (triângulos em X).
            let axis = if horizontal { Axis::Z } else { Axis::X };
            for pos in volume {
                cells.insert(pos, TerrainCell::WallBlock { axis });
            }
            stats.walls += 1;
            stats.wall_height_counts[wh as usize] += 1;
        }

        Self {
            seed,
            radius,
            cells,
            stats,
        }
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Option<&TerrainCell> {
        self.cells.get(&(x, y, z))
    }

    /// Coloca uma Cell com rotação explícita, somente nos dados. O mundo atual só
    /// representa as orientações mapeadas em `legacy_shape_for_cell`; as demais
    /// saem de `apply_to_world` como não mapeadas.
    #[allow(dead_code)]
    pub fn place_half(&mut self, x: i32, y: i32, z: i32, kind: CellKind, rotation: Rotation) {
        self.cells.insert((x, y, z), TerrainCell::half(kind, rotation));
    }
}

/// Camada de representação: copia os dados do terreno para o `VoxelWorld`.
/// Devolve, com a posição, as Cells sem equivalente legado exato; elas não são
/// colocadas no mundo (nem aproximadas) e a lista preserva sua identificação.
pub fn apply_to_world(data: &TerrainData, world: &mut VoxelWorld) -> Vec<(CellPos, TerrainCell)> {
    let mut unmapped = Vec::new();
    for (&pos, &cell) in &data.cells {
        let shape = match cell {
            // Volume exato do Block; a divisão A/B não existe no formato legado.
            TerrainCell::Block | TerrainCell::WallBlock { .. } => Some(PrismShape::FullCube),
            TerrainCell::Half { kind, rotation } => legacy_shape_for_cell(kind, rotation),
        };
        match shape {
            Some(shape) => {
                world
                    .cells
                    .insert(IVec3::new(pos.0, pos.1, pos.2), WorldCell::new(shape));
            }
            None => unmapped.push((pos, cell)),
        }
    }
    unmapped
}

pub fn generate_terrain(
    mut commands: Commands,
    mut world: ResMut<VoxelWorld>,
    seed: Option<Res<TerrainSeed>>,
) {
    let seed = seed.map(|s| s.0).unwrap_or(DEFAULT_SEED);
    let data = TerrainData::generate(seed, GROUND_RADIUS);
    let unmapped = apply_to_world(&data, &mut *world);
    if let Some((pos, _)) = unmapped.first() {
        warn!(
            "terreno: {} Cells sem equivalente legado exato não foram colocadas no mundo (primeira em {:?}); ver UnmappedTerrainCells",
            unmapped.len(),
            pos
        );
    }
    let wall_blocks = data
        .cells
        .values()
        .filter(|c| matches!(c, TerrainCell::WallBlock { .. }))
        .count();
    if wall_blocks > 0 {
        warn!(
            "terreno: {wall_blocks} Blocks de parede entram no mundo como FullCube (volume e colisão exatos); a divisão lateral A/B depende de quem desenha"
        );
    }
    commands.insert_resource(UnmappedTerrainCells(unmapped));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prism::cell_geometry::Cell;

    fn data() -> TerrainData {
        TerrainData::generate(DEFAULT_SEED, GROUND_RADIUS)
    }

    #[test]
    fn same_seed_same_terrain_different_seed_differs() {
        assert_eq!(data(), data());
        let other = TerrainData::generate(DEFAULT_SEED ^ 0xDEAD_BEEF, GROUND_RADIUS);
        assert_ne!(data().cells, other.cells);
    }

    #[test]
    fn ground_is_complete_and_inside_bounds() {
        let d = data();
        for x in -d.radius..=d.radius {
            for z in -d.radius..=d.radius {
                assert_eq!(d.get(x, 0, z), Some(&TerrainCell::Block));
            }
        }
        for &(x, y, z) in d.cells.keys() {
            assert!(x.abs() <= d.radius && z.abs() <= d.radius);
            assert!((0..=12).contains(&y));
        }
    }

    #[test]
    fn spawn_area_is_clear() {
        let d = data();
        for x in -SPAWN_CLEAR..=SPAWN_CLEAR {
            for z in -SPAWN_CLEAR..=SPAWN_CLEAR {
                for y in BASE_HEIGHT..=12 {
                    assert!(d.get(x, y, z).is_none(), "spawn ocupado em {x},{y},{z}");
                }
            }
        }
    }

    #[test]
    fn has_ramps_walls_of_1_to_4_and_ceilings() {
        let s = data().stats;
        assert!(s.ramps > 0);
        assert!(s.arches > 0);
        assert!(s.walls > 0);
        assert_eq!(s.wall_height_counts[0], 0);
        for h in MIN_WALL_HEIGHT..=MAX_WALL_HEIGHT {
            assert!(s.wall_height_counts[h as usize] > 0, "sem parede de altura {h}");
        }
    }

    #[test]
    fn ramps_connect_support_and_destination() {
        let d = data();
        let mut checked = 0;
        for (&(x, y, z), cell) in &d.cells {
            if let TerrainCell::Half { kind, rotation } = *cell {
                let dx = match legacy_shape_for_cell(kind, rotation) {
                    Some(PrismShape::RampPosX) => 1,
                    Some(PrismShape::RampNegX) => -1,
                    _ => continue,
                };
                // Superfície caminhável: hipotenusa inclinada, voltada para cima.
                assert_eq!(Cell::new(kind, rotation).hypotenuse().normal[1], 1);
                // Apoio embaixo e Block na altura do topo da rampa, no lado alto.
                assert_eq!(d.get(x, y - 1, z), Some(&TerrainCell::Block));
                assert_eq!(d.get(x + dx, y, z), Some(&TerrainCell::Block));
                checked += 1;
            }
        }
        assert_eq!(checked as u32, d.stats.ramps);
    }

    #[test]
    fn every_half_cell_has_an_exact_legacy_shape_and_walls_use_lateral_split() {
        let d = data();
        for cell in d.cells.values() {
            match *cell {
                TerrainCell::Half { kind, rotation } => {
                    assert!(legacy_shape_for_cell(kind, rotation).is_some());
                }
                TerrainCell::WallBlock { axis } => assert_ne!(axis, Axis::Y),
                TerrainCell::Block => {}
            }
        }
        // Todo bloco de parede ou pilar é WallBlock; só chão, platôs e lajes são Block.
        assert!(d.cells.values().any(|c| matches!(c, TerrainCell::WallBlock { .. })));
    }
}
