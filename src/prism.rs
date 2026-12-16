use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrismShape {
    FullCube, // Dois prismas 45-45-90 unidos
    RampPosX, // Rampa subindo para +X
    RampNegX, // Rampa subindo para -X
    WallDiag, // Parede vertical cortada a 45° no plano XZ
}

/// Gera a hitbox Convex Hull leve (6 vértices; 8 no cubo) para cada formato.
/// Os vértices vêm da mesma definição inteira A/B usada pela ponte legada
/// (`shape_points`), em unidades de 1/16 de metro: colisão e geometria das
/// Cells não têm tabelas separadas.
pub fn build_prism_collider(shape: PrismShape) -> Collider {
    hull_from_points(&shape_points(shape)).expect("Falha ao gerar Convex Hull do prisma")
}

// ===========================================================================
// GEOMETRIA A/B DAS CELLS (Etapa 1 da especificação: validação matemática)
// ===========================================================================
//
// `PrismShape` (acima) continua sendo o formato aceito pelo mundo atual. Ao
// fim do arquivo, uma ponte liga cada formato a sua Cell A/B por igualdade
// exata de vértices, e `build_prism_collider` usa essa mesma tabela.
//
// O módulo abaixo é matemática pura: não depende de Bevy nem de Avian3D e usa
// somente inteiros. Os testes são determinísticos, sem janela, sem
// GPU, sem arquivos, sem relógio e sem aleatoriedade, então podem rodar no CI:
//
//     cargo test cell_geometry
//
// Observação para o futuro passo de CI: no Linux o Bevy costuma exigir pacotes
// de desenvolvimento do sistema (por exemplo libasound2-dev e libudev-dev).

/// Geometria exata das duas Cells triangulares (A e B) de um Block.
///
/// Definição (unidades internas inteiras, 16 unidades = 1 metro):
///
/// - Block local = [0,16]^3, volume 4096, centro (8,8,8).
/// - Plano diagonal (convenção): f(x,y,z) = x - z = 0.
/// - A = { p no Block : x - z >= 0 }.
/// - B = { p no Block : x - z <= 0 }.
/// - A união B = Block; A interseção B = retângulo da diagonal (volume 0).
///
/// Cada Cell é um prisma triangular de 6 vértices e 5 faces (2 triangulares,
/// 2 "quadradas" e 1 de hipotenusa), volume 2048.
///
/// As normais são vetores inteiros exatos e NÃO normalizados: as 4 faces
/// alinhadas aos eixos têm módulo 1 e a hipotenusa tem módulo raiz de 2.
#[allow(dead_code)]
pub mod cell_geometry {
    /// Lado do Block em unidades internas.
    pub const BLOCK_UNITS: i32 = 16;
    /// Unidades internas por metro (1 Block = 1 metro).
    pub const UNITS_PER_METER: i32 = 16;
    /// Volume do Block em unidades internas cúbicas.
    pub const BLOCK_VOLUME: i64 = (BLOCK_UNITS as i64) * (BLOCK_UNITS as i64) * (BLOCK_UNITS as i64);

    const S: i32 = BLOCK_UNITS;
    const CENTER: i32 = BLOCK_UNITS / 2;

    /// Ponto em unidades internas, no sistema local do Block.
    pub type Point = [i32; 3];
    /// Vetor inteiro (direção de normal, não normalizado).
    pub type Vector = [i32; 3];

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Axis {
        X,
        Y,
        Z,
    }

    /// As duas Cells complementares do jogo padrão.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum CellKind {
        A,
        B,
    }

    /// Triangular, "quadrada" (as duas faces de cateto, 16 x 16) ou hipotenusa
    /// (retângulo 16 x 16*raiz(2)).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum FaceKind {
        Triangle,
        Square,
        Hypotenuse,
    }

    /// Posicionamento segundo a seção 3.1 da especificação.
    ///
    /// - `Floor`: faces triangulares apontam para cima ou para baixo (chão e
    ///   teto: o prisma tem a altura inteira do Block, então a geometria não
    ///   distingue um do outro).
    /// - `Wall`: faces triangulares ficam nas direções laterais.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Placement {
        Floor,
        Wall,
    }

    // -----------------------------------------------------------------------
    // Álgebra inteira exata
    // -----------------------------------------------------------------------

    type V64 = [i64; 3];

    fn v64(v: [i32; 3]) -> V64 {
        [v[0] as i64, v[1] as i64, v[2] as i64]
    }

    fn sub(a: V64, b: V64) -> V64 {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn dot(a: V64, b: V64) -> i64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn cross(a: V64, b: V64) -> V64 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    /// Função do plano diagonal: zero sobre a diagonal, positiva no lado de A,
    /// negativa no lado de B.
    pub const fn diagonal_plane(p: Point) -> i32 {
        p[0] - p[2]
    }

    /// Converte unidades internas em metros. Exato para múltiplos de 1/16.
    pub fn units_to_meters(units: i32) -> f32 {
        units as f32 / UNITS_PER_METER as f32
    }

    /// `p` está no Block fechado [0,16]^3? `p` está em unidades de 1/`scale`.
    pub fn block_contains_scaled(p: [i64; 3], scale: i64) -> bool {
        let max = BLOCK_UNITS as i64 * scale;
        p.iter().all(|&c| c >= 0 && c <= max)
    }

    /// `p` está no interior aberto do Block?
    pub fn block_strictly_contains_scaled(p: [i64; 3], scale: i64) -> bool {
        let max = BLOCK_UNITS as i64 * scale;
        p.iter().all(|&c| c > 0 && c < max)
    }

    // -----------------------------------------------------------------------
    // Rotações próprias do cubo (24), exatas
    // -----------------------------------------------------------------------

    /// Matriz de permutação com sinal e determinante +1, aplicada em torno do
    /// centro do Block. Rotações próprias preservam o sentido dos vértices das
    /// faces, então as normais continuam apontando para fora.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Rotation {
        m: [[i32; 3]; 3],
    }

    impl Rotation {
        pub const IDENTITY: Rotation = Rotation {
            m: [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
        };

        /// 180 graus em torno do eixo Y (x -> -x, z -> -z).
        pub const Y_180: Rotation = Rotation {
            m: [[-1, 0, 0], [0, 1, 0], [0, 0, -1]],
        };

        pub fn matrix(&self) -> [[i32; 3]; 3] {
            self.m
        }

        pub fn determinant(&self) -> i32 {
            let m = self.m;
            m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
        }

        pub fn apply_vector(&self, v: Vector) -> Vector {
            let m = self.m;
            [
                m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
                m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
                m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
            ]
        }

        /// Gira um ponto em torno do centro do Block (8,8,8).
        pub fn apply_point(&self, p: Point) -> Point {
            let r = self.apply_vector([p[0] - CENTER, p[1] - CENTER, p[2] - CENTER]);
            [r[0] + CENTER, r[1] + CENTER, r[2] + CENTER]
        }

        /// As 24 rotações próprias do cubo, em ordem determinística.
        pub fn all() -> [Rotation; 24] {
            const PERMS: [[usize; 3]; 6] = [
                [0, 1, 2],
                [0, 2, 1],
                [1, 0, 2],
                [1, 2, 0],
                [2, 0, 1],
                [2, 1, 0],
            ];
            let mut out = [Rotation::IDENTITY; 24];
            let mut n = 0;
            for perm in PERMS {
                for signs in 0..8u32 {
                    let mut m = [[0i32; 3]; 3];
                    for row in 0..3 {
                        m[row][perm[row]] = if (signs >> row) & 1 == 1 { -1 } else { 1 };
                    }
                    let r = Rotation { m };
                    if r.determinant() == 1 {
                        out[n] = r;
                        n += 1;
                    }
                }
            }
            assert_eq!(n, 24, "o grupo de rotações próprias do cubo tem 24 elementos");
            out
        }
    }

    // -----------------------------------------------------------------------
    // Faces e Cells
    // -----------------------------------------------------------------------

    /// Face plana convexa de 3 ou 4 vértices, em sentido anti-horário visto de
    /// fora, com a normal exterior declarada (vetor inteiro não normalizado).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Face {
        pub kind: FaceKind,
        pub normal: Vector,
        verts: [Point; 4],
        len: u8,
    }

    impl Face {
        pub fn vertices(&self) -> &[Point] {
            &self.verts[..self.len as usize]
        }

        /// Duas vezes o vetor de área, calculado só com os vértices (soma de
        /// v_i x v_(i+1)). Deve ser paralelo e de mesmo sentido que `normal`.
        pub fn twice_area_vector(&self) -> [i64; 3] {
            let v = self.vertices();
            let mut sum = [0i64; 3];
            for i in 0..v.len() {
                let c = cross(v64(v[i]), v64(v[(i + 1) % v.len()]));
                for k in 0..3 {
                    sum[k] += c[k];
                }
            }
            sum
        }
    }

    const fn tri(normal: Vector, a: Point, b: Point, c: Point) -> Face {
        Face {
            kind: FaceKind::Triangle,
            normal,
            verts: [a, b, c, [0, 0, 0]],
            len: 3,
        }
    }

    const fn quad(kind: FaceKind, normal: Vector, a: Point, b: Point, c: Point, d: Point) -> Face {
        Face {
            kind,
            normal,
            verts: [a, b, c, d],
            len: 4,
        }
    }

    /// Faces da Cell na forma canônica (sem rotação).
    fn canonical_faces(kind: CellKind) -> [Face; 5] {
        match kind {
            // A = { x - z >= 0 }: vértices (0,0,0) (S,0,0) (S,0,S) e y = S.
            CellKind::A => [
                tri([0, -1, 0], [0, 0, 0], [S, 0, 0], [S, 0, S]),
                tri([0, 1, 0], [0, S, 0], [S, S, S], [S, S, 0]),
                quad(
                    FaceKind::Square,
                    [0, 0, -1],
                    [0, 0, 0],
                    [0, S, 0],
                    [S, S, 0],
                    [S, 0, 0],
                ),
                quad(
                    FaceKind::Square,
                    [1, 0, 0],
                    [S, 0, 0],
                    [S, S, 0],
                    [S, S, S],
                    [S, 0, S],
                ),
                quad(
                    FaceKind::Hypotenuse,
                    [-1, 0, 1],
                    [0, 0, 0],
                    [S, 0, S],
                    [S, S, S],
                    [0, S, 0],
                ),
            ],
            // B = { x - z <= 0 }: vértices (0,0,0) (S,0,S) (0,0,S) e y = S.
            CellKind::B => [
                tri([0, -1, 0], [0, 0, 0], [S, 0, S], [0, 0, S]),
                tri([0, 1, 0], [0, S, 0], [0, S, S], [S, S, S]),
                quad(
                    FaceKind::Square,
                    [-1, 0, 0],
                    [0, 0, 0],
                    [0, 0, S],
                    [0, S, S],
                    [0, S, 0],
                ),
                quad(
                    FaceKind::Square,
                    [0, 0, 1],
                    [0, 0, S],
                    [S, 0, S],
                    [S, S, S],
                    [0, S, S],
                ),
                quad(
                    FaceKind::Hypotenuse,
                    [1, 0, -1],
                    [0, 0, 0],
                    [0, S, 0],
                    [S, S, S],
                    [S, 0, S],
                ),
            ],
        }
    }

    fn axis_of(v: Vector) -> Option<Axis> {
        match (v[0] != 0, v[1] != 0, v[2] != 0) {
            (true, false, false) => Some(Axis::X),
            (false, true, false) => Some(Axis::Y),
            (false, false, true) => Some(Axis::Z),
            _ => None,
        }
    }

    /// Uma Cell triangular posicionada: forma canônica (A ou B) + rotação.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Cell {
        pub kind: CellKind,
        pub rotation: Rotation,
        faces: [Face; 5],
    }

    impl Cell {
        /// Cell na orientação canônica (chão, sem rotação).
        pub fn canonical(kind: CellKind) -> Self {
            Self::new(kind, Rotation::IDENTITY)
        }

        pub fn new(kind: CellKind, rotation: Rotation) -> Self {
            let mut faces = canonical_faces(kind);
            for face in faces.iter_mut() {
                face.normal = rotation.apply_vector(face.normal);
                let len = face.len as usize;
                for v in face.verts[..len].iter_mut() {
                    *v = rotation.apply_point(*v);
                }
            }
            Self {
                kind,
                rotation,
                faces,
            }
        }

        pub fn faces(&self) -> &[Face; 5] {
            &self.faces
        }

        pub fn hypotenuse(&self) -> &Face {
            self.faces
                .iter()
                .find(|f| f.kind == FaceKind::Hypotenuse)
                .expect("toda Cell tem exatamente uma face de hipotenusa")
        }

        /// Os 6 vértices distintos, na ordem em que aparecem nas faces.
        pub fn vertices(&self) -> [Point; 6] {
            let mut out = [[0i32; 3]; 6];
            let mut n = 0;
            for face in &self.faces {
                for &v in face.vertices() {
                    if !out[..n].contains(&v) {
                        out[n] = v;
                        n += 1;
                    }
                }
            }
            debug_assert_eq!(n, 6);
            out
        }

        /// Vértices ordenados: chave de geometria (igual para Cells idênticas).
        pub fn sorted_vertices(&self) -> [Point; 6] {
            let mut v = self.vertices();
            v.sort();
            v
        }

        /// 6 vezes o volume, em unidades^3 (teorema da divergência, inteiro).
        pub fn volume_times_6(&self) -> i64 {
            let mut total = 0i64;
            for face in &self.faces {
                let v = face.vertices();
                let a = v64(v[0]);
                for i in 1..v.len() - 1 {
                    total += dot(a, cross(v64(v[i]), v64(v[i + 1])));
                }
            }
            total
        }

        /// Volume em unidades internas cúbicas.
        pub fn volume(&self) -> i64 {
            let v6 = self.volume_times_6();
            debug_assert_eq!(v6 % 6, 0);
            v6 / 6
        }

        /// Pertence à Cell fechada? `p` em unidades de 1/`scale`.
        pub fn contains_scaled(&self, p: [i64; 3], scale: i64) -> bool {
            self.faces.iter().all(|f| self.side_of(f, p, scale) <= 0)
        }

        /// Pertence ao interior aberto da Cell?
        pub fn strictly_contains_scaled(&self, p: [i64; 3], scale: i64) -> bool {
            self.faces.iter().all(|f| self.side_of(f, p, scale) < 0)
        }

        fn side_of(&self, face: &Face, p: [i64; 3], scale: i64) -> i64 {
            let v0 = v64(face.verts[0]);
            let q = sub(p, [v0[0] * scale, v0[1] * scale, v0[2] * scale]);
            dot(v64(face.normal), q)
        }

        /// Eixo das duas faces triangulares.
        pub fn triangle_axis(&self) -> Axis {
            let face = self
                .faces
                .iter()
                .find(|f| f.kind == FaceKind::Triangle)
                .expect("toda Cell tem faces triangulares");
            axis_of(face.normal).expect("a normal triangular é alinhada a um eixo")
        }

        /// Chão/teto (triângulos em Y) ou parede (triângulos laterais).
        pub fn placement(&self) -> Placement {
            if self.triangle_axis() == Axis::Y {
                Placement::Floor
            } else {
                Placement::Wall
            }
        }
    }

    // -----------------------------------------------------------------------
    // Orientações distintas (rotações são sempre opt-in)
    // -----------------------------------------------------------------------

    /// Orientações (forma, rotação) com geometria única, em ordem determinística.
    ///
    /// As 2 formas x 24 rotações dão 48 combinações, mas as simetrias das Cells
    /// A/B repetem geometrias: restam 12 (4 de chão/teto, com triângulos em Y, e
    /// 8 de parede: 4 rampas e 4 cunhas invertidas). O jogo base só usa as que
    /// precisa; qualquer outra rotação só entra por chamada explícita
    /// (`Cell::new`, `canonical_orientation`), nunca automaticamente.
    pub fn distinct_orientations() -> Vec<(CellKind, Rotation)> {
        let mut seen: Vec<[Point; 6]> = Vec::new();
        let mut out = Vec::new();
        for kind in [CellKind::A, CellKind::B] {
            for rotation in Rotation::all() {
                let key = Cell::new(kind, rotation).sorted_vertices();
                if !seen.contains(&key) {
                    seen.push(key);
                    out.push((kind, rotation));
                }
            }
        }
        out
    }

    /// Forma canônica (primeira em `distinct_orientations`) da mesma geometria.
    /// Serve para guardar uma só representação por geometria.
    pub fn canonical_orientation(kind: CellKind, rotation: Rotation) -> (CellKind, Rotation) {
        let key = Cell::new(kind, rotation).sorted_vertices();
        distinct_orientations()
            .into_iter()
            .find(|&(k, r)| Cell::new(k, r).sorted_vertices() == key)
            .expect("toda Cell coincide com uma das 12 geometrias distintas")
    }

    /// As duas Cells complementares de um Block de PAREDE: triângulos laterais
    /// (normais no eixo `axis`, X ou Z) e hipotenusa a 45 graus. Juntas formam o
    /// Block inteiro; o volume é igual ao de um Block de chão, só muda a divisão.
    /// `None` para `Axis::Y`, que é a divisão de chão/teto.
    pub fn wall_block_cells(axis: Axis) -> Option<[(CellKind, Rotation); 2]> {
        let (kind, rotation) = distinct_orientations().into_iter().find(|&(k, r)| {
            let cell = Cell::new(k, r);
            cell.placement() == Placement::Wall && cell.triangle_axis() == axis
        })?;
        let other = match kind {
            CellKind::A => CellKind::B,
            CellKind::B => CellKind::A,
        };
        Some([
            canonical_orientation(kind, rotation),
            canonical_orientation(other, rotation),
        ])
    }

    // =======================================================================
    // Testes
    // =======================================================================

    #[cfg(test)]
    mod tests {
        use super::*;

        fn a() -> Cell {
            Cell::canonical(CellKind::A)
        }

        fn b() -> Cell {
            Cell::canonical(CellKind::B)
        }

        /// Uma Cell por geometria distinta (12), sem repetições por simetria.
        fn all_cells() -> Vec<Cell> {
            distinct_orientations()
                .into_iter()
                .map(|(kind, rotation)| Cell::new(kind, rotation))
                .collect()
        }

        fn sorted_face_vertices(face: &Face) -> Vec<Point> {
            let mut v = face.vertices().to_vec();
            v.sort();
            v
        }

        /// Percorre o reticulado de pontos em unidades de 1/scale, com uma
        /// margem de `margin` unidades internas além do Block em cada lado.
        fn for_each_point(scale: i64, margin: i64, mut f: impl FnMut([i64; 3])) {
            let lo = -margin * scale;
            let hi = (BLOCK_UNITS as i64 + margin) * scale;
            for x in lo..=hi {
                for y in lo..=hi {
                    for z in lo..=hi {
                        f([x, y, z]);
                    }
                }
            }
        }

        fn is_on_diagonal(p: [i64; 3]) -> bool {
            p[0] == p[2]
        }

        // --- Dimensões e volumes -------------------------------------------

        #[test]
        fn block_dimensions_and_unit_conversion() {
            assert_eq!(BLOCK_UNITS, 16);
            assert_eq!(UNITS_PER_METER, 16);
            assert_eq!(BLOCK_VOLUME, 4096);
            assert_eq!(units_to_meters(16), 1.0);
            assert_eq!(units_to_meters(8), 0.5);
            assert_eq!(units_to_meters(1), 0.0625);
            assert_eq!(units_to_meters(-32), -2.0);
        }

        #[test]
        fn volume_of_a_and_b() {
            assert_eq!(a().volume_times_6(), 6 * 2048);
            assert_eq!(b().volume_times_6(), 6 * 2048);
            // Cálculo independente: altura x área do triângulo (cateto 16).
            let independent = 16 * (16 * 16 / 2);
            assert_eq!(a().volume(), independent);
            assert_eq!(b().volume(), independent);
            assert_eq!(a().volume() + b().volume(), BLOCK_VOLUME);
        }

        // --- Definição volumétrica e sobreposição ---------------------------

        #[test]
        fn face_data_reproduces_the_half_space_definition() {
            // A = Block com x - z >= 0; B = Block com x - z <= 0.
            // Como A e B cobrem o Block inteiro, isso também prova a ausência de lacunas.
            for scale in 1..=3i64 {
                for_each_point(scale, 1, |p| {
                    let in_block = block_contains_scaled(p, scale);
                    let f = p[0] - p[2];
                    assert_eq!(a().contains_scaled(p, scale), in_block && f >= 0, "A {:?} escala {}", p, scale);
                    assert_eq!(b().contains_scaled(p, scale), in_block && f <= 0, "B {:?} escala {}", p, scale);
                });
            }
        }

        #[test]
        fn no_volumetric_overlap() {
            let mut shared_lattice_points = 0;
            for scale in 1..=3i64 {
                for_each_point(scale, 1, |p| {
                    let in_a = a().contains_scaled(p, scale);
                    let in_b = b().contains_scaled(p, scale);

                    // Interiores abertos nunca se tocam.
                    assert!(
                        !(a().strictly_contains_scaled(p, scale) && b().strictly_contains_scaled(p, scale)),
                        "interiores sobrepostos em {:?}",
                        p
                    );

                    // Só a diagonal pertence às duas; fora dela, a exatamente uma.
                    if in_a && in_b {
                        assert!(is_on_diagonal(p), "ponto em A e B fora da diagonal: {:?}", p);
                        if scale == 1 {
                            shared_lattice_points += 1;
                        }
                    } else if block_contains_scaled(p, scale) {
                        assert!(in_a ^ in_b, "ponto do Block em nenhuma ou em ambas: {:?}", p);
                    }
                });
            }
            // Escala 1: o retângulo compartilhado tem 17 x 17 pontos inteiros.
            assert_eq!(shared_lattice_points, 17 * 17);
        }

        // --- Hipotenusa -----------------------------------------------------

        /// A hipotenusa é interna ao Block: seu plano contém o ponto central
        /// (8,8,8) e sua normal exterior aponta para a Cell complementar (a que
        /// completa o Block), nunca para fora dele. Vale para toda orientação.
        #[test]
        fn hypotenuse_is_interior_to_the_block_and_faces_the_complement() {
            let center = [CENTER as i64; 3];
            for cell in all_cells() {
                let h = cell.hypotenuse();
                let n = v64(h.normal);
                let v0 = v64(h.vertices()[0]);

                // O plano da hipotenusa passa pelo centro do Block.
                assert_eq!(dot(n, sub(center, v0)), 0, "plano fora do centro: {:?}", cell);

                // Cell complementar: mesma rotação, forma oposta. Divide a mesma
                // face, com normal oposta.
                let other = match cell.kind {
                    CellKind::A => CellKind::B,
                    CellKind::B => CellKind::A,
                };
                let comp = Cell::new(other, cell.rotation);
                let ch = comp.hypotenuse();
                assert_eq!(sorted_face_vertices(h), sorted_face_vertices(ch));
                for k in 0..3 {
                    assert_eq!(h.normal[k], -ch.normal[k]);
                }

                // A complementar fica inteira do lado para onde a normal aponta
                // (para dentro do Block); a própria Cell, do lado oposto.
                for u in comp.vertices() {
                    assert!(dot(n, sub(v64(u), v0)) >= 0, "hipotenusa voltada para fora: {:?}", cell);
                }
                for u in cell.vertices() {
                    assert!(dot(n, sub(v64(u), v0)) <= 0);
                }

                // Nunca alinhada a eixo; vertical no chão, inclinada a 45 graus na parede.
                assert_eq!(h.normal.iter().filter(|&&c| c != 0).count(), 2);
                match cell.placement() {
                    Placement::Floor => assert_eq!(h.normal[1], 0),
                    Placement::Wall => assert_eq!(h.normal[1].abs(), 1),
                }
            }
        }

        #[test]
        fn outer_faces_of_a_and_b_tile_the_six_block_faces() {
            // Para cada direção de eixo, a soma das áreas das faces externas
            // de A e B nessa direção é a área da face do Block (16 x 16).
            // Usa 2 x área para ficar em inteiros: 2 x 256 = 512.
            let dirs: [Vector; 6] = [
                [1, 0, 0],
                [-1, 0, 0],
                [0, 1, 0],
                [0, -1, 0],
                [0, 0, 1],
                [0, 0, -1],
            ];
            for dir in dirs {
                let mut twice_area = 0i64;
                for cell in [a(), b()] {
                    for face in cell.faces() {
                        if face.kind != FaceKind::Hypotenuse && face.normal == dir {
                            twice_area += dot(face.twice_area_vector(), v64(dir));
                        }
                    }
                }
                assert_eq!(twice_area, 2 * 16 * 16, "direção {:?}", dir);
            }
        }

        // --- Normais e faces ------------------------------------------------

        #[test]
        fn normals_are_consistent_and_outward() {
            for cell in all_cells() {
                let verts = cell.vertices();
                let sum = verts.iter().fold([0i64; 3], |s, v| {
                    [s[0] + v[0] as i64, s[1] + v[1] as i64, s[2] + v[2] as i64]
                });
                let mut area_sum = [0i64; 3];

                for face in cell.faces() {
                    let n = v64(face.normal);
                    let w = face.twice_area_vector();
                    let v0 = v64(face.vertices()[0]);

                    // O sentido dos vértices produz a normal declarada.
                    assert_eq!(cross(w, n), [0, 0, 0], "normal não paralela");
                    assert!(dot(w, n) > 0, "normal com sentido oposto ao dos vértices");

                    // Face plana.
                    for &v in face.vertices() {
                        assert_eq!(dot(n, sub(v64(v), v0)), 0, "face não plana");
                    }
                    // Todos os vértices da Cell estão do lado interno.
                    for &u in verts.iter() {
                        assert!(dot(n, sub(v64(u), v0)) <= 0, "normal aponta para dentro");
                    }
                    // O centróide dos vértices está estritamente do lado interno.
                    let six_v0 = [6 * v0[0], 6 * v0[1], 6 * v0[2]];
                    assert!(dot(n, sub(six_v0, sum)) > 0);

                    // Módulo: 1 para faces de eixo, raiz de 2 para a hipotenusa.
                    let len2 = dot(n, n);
                    match face.kind {
                        FaceKind::Hypotenuse => assert_eq!(len2, 2),
                        _ => assert_eq!(len2, 1),
                    }

                    for k in 0..3 {
                        area_sum[k] += w[k];
                    }
                }
                // Superfície fechada: a soma dos vetores de área é nula.
                assert_eq!(area_sum, [0, 0, 0]);
            }
        }

        #[test]
        fn face_areas_are_exact() {
            for cell in all_cells() {
                for face in cell.faces() {
                    let w = face.twice_area_vector();
                    let len2 = dot(w, w);
                    match face.kind {
                        // Triângulo: área 128, 2 x área = 256.
                        FaceKind::Triangle => assert_eq!(len2, 256 * 256),
                        // Quadrado 16 x 16: área 256, 2 x área = 512.
                        FaceKind::Square => assert_eq!(len2, 512 * 512),
                        // Retângulo 16 x 16*raiz(2): (2 x área)^2 = 512^2 x 2.
                        FaceKind::Hypotenuse => assert_eq!(len2, 512 * 512 * 2),
                    }
                }
            }
        }

        // --- Rotações e orientação (seção 3.1) ------------------------------

        #[test]
        fn there_are_24_distinct_proper_rotations() {
            let rots = Rotation::all();
            for (i, r) in rots.iter().enumerate() {
                assert_eq!(r.determinant(), 1);
                // Ortogonal: M x M^T = I.
                let m = r.matrix();
                for row in 0..3 {
                    for col in 0..3 {
                        let d: i32 = (0..3).map(|k| m[row][k] * m[col][k]).sum();
                        assert_eq!(d, if row == col { 1 } else { 0 });
                    }
                }
                for other in &rots[i + 1..] {
                    assert_ne!(r, other);
                }
            }
        }

        #[test]
        fn cell_b_is_cell_a_rotated_180_degrees_about_y() {
            let rotated = Cell::new(CellKind::A, Rotation::Y_180);
            assert_eq!(rotated.sorted_vertices(), b().sorted_vertices());
            for face in rotated.faces() {
                let found = b().faces().iter().any(|g| {
                    g.kind == face.kind
                        && g.normal == face.normal
                        && sorted_face_vertices(g) == sorted_face_vertices(face)
                });
                assert!(found, "face girada sem correspondente em B: {:?}", face);
            }
        }

        #[test]
        fn rotations_preserve_cell_validity() {
            for cell in all_cells() {
                assert_eq!(cell.volume(), 2048);
                for v in cell.vertices() {
                    assert!(block_contains_scaled([v[0] as i64, v[1] as i64, v[2] as i64], 1));
                }
                // O centro do Block pertence à diagonal de toda Cell girada.
                assert!(cell.contains_scaled([8, 8, 8], 1));
            }
        }

        #[test]
        fn triangle_faces_follow_the_floor_and_wall_rules() {
            let mut floors = 0;
            let mut walls = 0;
            for cell in all_cells() {
                for face in cell.faces().iter().filter(|f| f.kind == FaceKind::Triangle) {
                    match cell.placement() {
                        // Chão/teto: triângulos para cima ou para baixo, nunca laterais.
                        Placement::Floor => {
                            assert!(face.normal == [0, 1, 0] || face.normal == [0, -1, 0]);
                        }
                        // Parede: triângulos laterais, nunca para cima ou para baixo.
                        Placement::Wall => {
                            assert_eq!(face.normal[1], 0);
                            assert!(axis_of(face.normal).is_some());
                        }
                    }
                }
                match cell.placement() {
                    Placement::Floor => floors += 1,
                    Placement::Wall => walls += 1,
                }
            }
            // 12 geometrias distintas: 4 de chão/teto e 8 de parede
            // (4 rampas e 4 cunhas invertidas).
            assert_eq!(floors, 4);
            assert_eq!(walls, 8);
        }

        #[test]
        fn the_48_combinations_collapse_to_12_distinct_geometries() {
            let distinct = distinct_orientations();
            assert_eq!(distinct.len(), 12);
            // Toda combinação (forma, rotação) cai em uma geometria já listada.
            for kind in [CellKind::A, CellKind::B] {
                for rotation in Rotation::all() {
                    let (k, r) = canonical_orientation(kind, rotation);
                    assert!(distinct.contains(&(k, r)));
                    assert_eq!(
                        Cell::new(k, r).sorted_vertices(),
                        Cell::new(kind, rotation).sorted_vertices()
                    );
                }
            }
        }
    }
}

// ===========================================================================
// PONTE A/B <-> FORMATO LEGADO E COLISÃO
// ===========================================================================
//
// O terreno é gerado em Cells A/B (geometria exata). A representação atual do
// mundo (`WorldCell`) ainda aceita só `PrismShape`. Estas funções ligam os dois
// por igualdade EXATA de vértices (16 unidades = 1 metro): se a Cell não tem
// equivalente legado, devolvem `None` (nunca aproximam). Como os vértices são
// os mesmos, a hipotenusa da peça visual e a da colisão são a mesma face.

use self::cell_geometry::{distinct_orientations, Cell, CellKind, Point, Rotation};

/// Vértices ordenados (em unidades internas) dos formatos legados triangulares.
/// `FullCube` não é uma Cell (são duas), por isso devolve `None`.
fn legacy_shape_vertices(shape: PrismShape) -> Option<[Point; 6]> {
    let mut v = match shape {
        PrismShape::FullCube => return None,
        PrismShape::RampPosX => [
            [0, 0, 0], [16, 0, 0], [16, 16, 0], [0, 0, 16], [16, 0, 16], [16, 16, 16],
        ],
        PrismShape::RampNegX => [
            [0, 0, 0], [16, 0, 0], [0, 16, 0], [0, 0, 16], [16, 0, 16], [0, 16, 16],
        ],
        PrismShape::WallDiag => [
            [0, 0, 0], [16, 0, 0], [16, 0, 16], [0, 16, 0], [16, 16, 0], [16, 16, 16],
        ],
    };
    v.sort();
    Some(v)
}

/// Orientação canônica A/B cujos vértices coincidem exatamente com os do
/// formato legado.
pub fn cell_for_legacy_shape(shape: PrismShape) -> Option<(CellKind, Rotation)> {
    let target = legacy_shape_vertices(shape)?;
    distinct_orientations()
        .into_iter()
        .find(|&(kind, rotation)| Cell::new(kind, rotation).sorted_vertices() == target)
}

/// Formato legado equivalente a uma Cell A/B posicionada, se existir.
pub fn legacy_shape_for_cell(kind: CellKind, rotation: Rotation) -> Option<PrismShape> {
    let key = Cell::new(kind, rotation).sorted_vertices();
    [PrismShape::RampPosX, PrismShape::RampNegX, PrismShape::WallDiag]
        .into_iter()
        .find(|&shape| legacy_shape_vertices(shape) == Some(key))
}

/// Vértices de qualquer formato legado, em unidades internas: o cubo é a união
/// de A e B canônicas; os demais vêm da tabela de `legacy_shape_vertices`.
fn shape_points(shape: PrismShape) -> Vec<Point> {
    match legacy_shape_vertices(shape) {
        Some(v) => v.to_vec(),
        None => {
            let mut v = Cell::canonical(CellKind::A).vertices().to_vec();
            for p in Cell::canonical(CellKind::B).vertices() {
                if !v.contains(&p) {
                    v.push(p);
                }
            }
            v
        }
    }
}

fn hull_from_points(points: &[Point]) -> Option<Collider> {
    let verts: Vec<Vec3> = points
        .iter()
        .map(|p| {
            Vec3::new(
                cell_geometry::units_to_meters(p[0]),
                cell_geometry::units_to_meters(p[1]),
                cell_geometry::units_to_meters(p[2]),
            )
        })
        .collect();
    Collider::convex_hull(verts)
}

/// Collider convexo exato de uma Cell A/B: mesmos 6 vértices da peça visual
/// (16 unidades = 1 m), logo a mesma hipotenusa. Só existe para orientações com
/// representação visual exata no mundo atual (`legacy_shape_for_cell`); para as
/// demais devolve `None`, para que nunca haja colisão sem peça correspondente.
correspondente.
#[allow(dead_code)]
pub fn build_cell_collider(kind: CellKind, rotation: Rotation) -> Option<Collider> {
    legacy_shape_for_cell(kind, rotation)?;
    hull_from_points(&Cell::new(kind, rotation).vertices())
}

#[cfg(test)]
mod legacy_bridge_tests {
    use super::*;

    #[test]
    fn legacy_shapes_round_trip_through_ab_cells() {
        for shape in [PrismShape::RampPosX, PrismShape::RampNegX, PrismShape::WallDiag] {
            let (kind, rotation) = cell_for_legacy_shape(shape).expect("equivalente A/B");
            assert_eq!(legacy_shape_for_cell(kind, rotation), Some(shape));
        }
        assert_eq!(cell_for_legacy_shape(PrismShape::FullCube), None);
    }

    #[test]
    fn ramps_are_walkable_slopes_and_diag_is_floor_placement() {
        use super::cell_geometry::Placement;
        let cell = |s| {
            let (k, r) = cell_for_legacy_shape(s).unwrap();
            Cell::new(k, r)
        };
        assert_eq!(cell(PrismShape::RampPosX).placement(), Placement::Wall);
        assert_eq!(cell(PrismShape::RampNegX).placement(), Placement::Wall);
        assert_eq!(cell(PrismShape::WallDiag).placement(), Placement::Floor);
        // Rampa: hipotenusa é a superfície inclinada, voltada para cima.
        assert_eq!(cell(PrismShape::RampPosX).hypotenuse().normal, [-1, 1, 0]);
        assert_eq!(cell(PrismShape::RampNegX).hypotenuse().normal, [1, 1, 0]);
    }

    #[test]
    fn wall_block_cells_are_complementary_lateral_triangle_cells() {
        use super::cell_geometry::{wall_block_cells, Axis, Placement, BLOCK_VOLUME};
        assert_eq!(wall_block_cells(Axis::Y), None);
        for axis in [Axis::X, Axis::Z] {
            let [p, q] = wall_block_cells(axis).expect("par de parede");
            let (c, d) = (Cell::new(p.0, p.1), Cell::new(q.0, q.1));
            for cell in [&c, &d] {
                assert_eq!(cell.placement(), Placement::Wall);
                assert_eq!(cell.triangle_axis(), axis);
            }
            // Juntas formam o Block e dividem a hipotenusa, com normais opostas.
            assert_eq!(c.volume() + d.volume(), BLOCK_VOLUME);
            let (hc, hd) = (c.hypotenuse(), d.hypotenuse());
            let mut vc = hc.vertices().to_vec();
            let mut vd = hd.vertices().to_vec();
            vc.sort();
            vd.sort();
            assert_eq!(vc, vd);
            for k in 0..3 {
                assert_eq!(hc.normal[k], -hd.normal[k]);
            }
        }
    }
}