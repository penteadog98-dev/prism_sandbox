//! Instrumentação de diagnóstico (somente na branch "diagnostico").
//!
//! Este módulo SOMENTE mede. Não altera terreno, onda, colisores, física,
//! geometria nem aparência do jogo: as funções originais do jogo continuam
//! idênticas; aqui só são acrescentados "sistemas-sonda" antes e depois delas.
//!
//! Relógio: `bevy::utils::Instant` (no wasm32 é o `web_time`, baseado em
//! `performance.now()`). O Chrome arredonda esse relógio (~0,1 ms), então
//! chamadas muito curtas podem aparecer como 0,0 ms; os totais por segundo e
//! as contagens ajudam a interpretar esses casos.

use bevy::app::RunFixedMainLoopSystem;
use bevy::prelude::*;
use bevy::render::{Render, RenderApp, RenderSet};
use bevy::utils::Instant;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;

use crate::{grid_of, CellColliderEntity, Player, VoxelWorld};

/// Quadros guardados para calcular o p95.
const RING: usize = 120;
/// Quantidade de segundos registrados na tabela (a partir do main()).
const MAX_BUCKETS: usize = 20;
/// Intervalo (ms) entre atualizações do texto de diagnóstico.
const HUD_INTERVAL_MS: f32 = 500.0;

// ---------------------------------------------------------------------------
// Relógio compartilhado com o mundo de renderização (estáticos atômicos)
// ---------------------------------------------------------------------------

static EPOCH: OnceLock<Instant> = OnceLock::new();
static LAST_END_US: AtomicU64 = AtomicU64::new(0);
static RENDER_BEGIN_US: AtomicU64 = AtomicU64::new(0);
static EXTRACT_SUM_US: AtomicU32 = AtomicU32::new(0);
static EXTRACT_N: AtomicU32 = AtomicU32::new(0);
static EXTRACT_MAX_US: AtomicU32 = AtomicU32::new(0);
static RENDER_SUM_US: AtomicU32 = AtomicU32::new(0);
static RENDER_N: AtomicU32 = AtomicU32::new(0);
static RENDER_MAX_US: AtomicU32 = AtomicU32::new(0);

fn us_since_epoch(now: Instant) -> u64 {
    match EPOCH.get() {
        Some(epoch) => now.duration_since(*epoch).as_micros() as u64,
        None => 0,
    }
}

fn ms_between(later: Instant, earlier: Instant) -> f32 {
    later.duration_since(earlier).as_secs_f32() * 1000.0
}

// ---------------------------------------------------------------------------
// Estruturas de dados
// ---------------------------------------------------------------------------

/// Acumulador de uma janela (0,5 s) com máximo da janela e máximo global.
#[derive(Default, Clone, Copy)]
struct Acc {
    sum: f32,
    n: u32,
    max: f32,
    gmax: f32,
}

impl Acc {
    fn add(&mut self, v: f32) {
        self.sum += v;
        self.n += 1;
        if v > self.max {
            self.max = v;
        }
        if v > self.gmax {
            self.gmax = v;
        }
    }

    fn avg(&self) -> f32 {
        if self.n == 0 {
            0.0
        } else {
            self.sum / self.n as f32
        }
    }

    fn reset_window(&mut self) {
        self.sum = 0.0;
        self.n = 0;
        self.max = 0.0;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    Terrain,
    Mesh,
    Wave,
    Colliders,
    Colors,
}

const PROBE_COUNT: usize = 5;

#[derive(Default)]
struct ProbeStat {
    begin: Option<Instant>,
    /// Só chamadas em que houve trabalho de fato.
    work: Acc,
    total_work: u32,
    snap_wave_step: u32,
    snap_presence: Option<IVec3>,
    snap_mesh_updates: u64,
    snap_dirty: bool,
}

/// Um segundo de execução (contado a partir do main()).
#[derive(Default, Clone, Copy)]
struct Bucket {
    frames: u32,
    sum_ms: f32,
    max_ms: f32,
    wave_ms: f32,
    coll_ms: f32,
    color_ms: f32,
    rend_max_ms: f32,
    lit: usize,
}

#[derive(Resource)]
pub struct Metrics {
    start: Instant,
    last_frame_begin: Option<Instant>,
    frame_begin: Option<Instant>,
    now_ms: f32,
    hud_last_ms: f32,
    show_table: bool,
    logged: [bool; 3],

    first_frame_ms: Option<f32>,
    ready_ms: Option<f32>,
    terrain_ms: Option<f32>,
    mesh_ms: Option<f32>,
    verts: usize,
    cells: usize,

    ring: [f32; RING],
    ring_len: usize,
    ring_pos: usize,
    frames: u64,
    frame: Acc,
    cpu: Acc,

    fixed: Acc,
    fixed_begin: Option<Instant>,
    fixed_ticks_frame: u32,
    ticks_sum: u32,
    ticks_frames: u32,

    extract: Acc,
    render: Acc,
    render_samples: u64,

    probes: [ProbeStat; PROBE_COUNT],
    collider_grid_seen: Option<IVec3>,
    buckets: Vec<Bucket>,
}

impl Metrics {
    fn new() -> Self {
        let now = Instant::now();
        let _ = EPOCH.set(now);
        Self {
            start: now,
            last_frame_begin: None,
            frame_begin: None,
            now_ms: 0.0,
            hud_last_ms: 0.0,
            show_table: false,
            logged: [false; 3],
            first_frame_ms: None,
            ready_ms: None,
            terrain_ms: None,
            mesh_ms: None,
            verts: 0,
            cells: 0,
            ring: [0.0; RING],
            ring_len: 0,
            ring_pos: 0,
            frames: 0,
            frame: Acc::default(),
            cpu: Acc::default(),
            fixed: Acc::default(),
            fixed_begin: None,
            fixed_ticks_frame: 0,
            ticks_sum: 0,
            ticks_frames: 0,
            extract: Acc::default(),
            render: Acc::default(),
            render_samples: 0,
            probes: Default::default(),
            collider_grid_seen: None,
            buckets: Vec::with_capacity(MAX_BUCKETS),
        }
    }

    fn bucket_mut(&mut self) -> Option<&mut Bucket> {
        let idx = (self.now_ms / 1000.0) as usize;
        if idx >= MAX_BUCKETS {
            return None;
        }
        while self.buckets.len() <= idx {
            self.buckets.push(Bucket::default());
        }
        self.buckets.get_mut(idx)
    }

    // ----- sondas ---------------------------------------------------------

    fn probe_begin_impl(&mut self, kind: Probe, world: &VoxelWorld) {
        let p = &mut self.probes[kind as usize];
        p.snap_wave_step = world.wave_step;
        p.snap_presence = world.last_presence;
        p.snap_mesh_updates = world.mesh_color_updates;
        p.snap_dirty = world.collider_dirty;
        p.begin = Some(Instant::now());
    }

    fn probe_end_impl(&mut self, kind: Probe, world: &VoxelWorld, grid: Option<IVec3>) {
        let end = Instant::now();
        let idx = kind as usize;
        let Some(begin) = self.probes[idx].begin.take() else {
            return;
        };
        let ms = ms_between(end, begin);

        let work = {
            let p = &self.probes[idx];
            match kind {
                Probe::Terrain | Probe::Mesh => true,
                // Passo da onda executado ou Bolha de Presença recalculada.
                Probe::Wave => {
                    world.wave_step != p.snap_wave_step || world.last_presence != p.snap_presence
                }
                // Espelha a condição de saída antecipada do próprio sistema.
                Probe::Colliders => {
                    grid.is_some() && (p.snap_dirty || self.collider_grid_seen != grid)
                }
                // Atualização real da malha: o contador de `update_cell_colors` mudou.
                Probe::Colors => world.mesh_color_updates != p.snap_mesh_updates,
            }
        };

        match kind {
            Probe::Terrain => {
                self.terrain_ms = Some(ms);
                self.cells = world.cells.len();
            }
            Probe::Mesh => {
                self.mesh_ms = Some(ms);
                self.verts = world.shades.len();
            }
            _ => {
                if work {
                    let stat = &mut self.probes[idx];
                    stat.work.add(ms);
                    stat.total_work += 1;
                    if kind == Probe::Colliders {
                        self.collider_grid_seen = grid;
                    }
                    if let Some(b) = self.bucket_mut() {
                        match kind {
                            Probe::Wave => b.wave_ms += ms,
                            Probe::Colliders => b.coll_ms += ms,
                            Probe::Colors => b.color_ms += ms,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    // ----- quadro ---------------------------------------------------------

    fn on_frame_begin(&mut self) {
        let now = Instant::now();
        self.now_ms = ms_between(now, self.start);
        match self.last_frame_begin {
            Some(prev) => {
                let dt = ms_between(now, prev);
                self.record_frame(dt);
            }
            None => self.first_frame_ms = Some(self.now_ms),
        }
        self.last_frame_begin = Some(now);
        self.frame_begin = Some(now);
    }

    fn record_frame(&mut self, dt: f32) {
        self.ring[self.ring_pos] = dt;
        self.ring_pos = (self.ring_pos + 1) % RING;
        if self.ring_len < RING {
            self.ring_len += 1;
        }
        self.frame.add(dt);
        self.frames += 1;
        if let Some(b) = self.bucket_mut() {
            b.frames += 1;
            b.sum_ms += dt;
            if dt > b.max_ms {
                b.max_ms = dt;
            }
        }
    }

    fn on_frame_end(&mut self, lit: usize, has_colliders: bool) {
        let now = Instant::now();
        if let Some(begin) = self.frame_begin.take() {
            self.cpu.add(ms_between(now, begin));
        }
        LAST_END_US.store(us_since_epoch(now).max(1), Ordering::Relaxed);

        // Medidas feitas no mundo de renderização (quadro anterior).
        let en = EXTRACT_N.swap(0, Ordering::Relaxed);
        if en > 0 {
            let sum = EXTRACT_SUM_US.swap(0, Ordering::Relaxed);
            EXTRACT_MAX_US.swap(0, Ordering::Relaxed);
            self.extract.add(sum as f32 / en as f32 / 1000.0);
        }
        let rn = RENDER_N.swap(0, Ordering::Relaxed);
        if rn > 0 {
            let sum = RENDER_SUM_US.swap(0, Ordering::Relaxed);
            let mx = RENDER_MAX_US.swap(0, Ordering::Relaxed) as f32 / 1000.0;
            self.render.add(sum as f32 / rn as f32 / 1000.0);
            self.render_samples += rn as u64;
            if let Some(b) = self.bucket_mut() {
                if mx > b.rend_max_ms {
                    b.rend_max_ms = mx;
                }
            }
        }

        if self.ready_ms.is_none() && has_colliders {
            self.ready_ms = Some(ms_between(now, self.start));
        }
        if let Some(b) = self.bucket_mut() {
            b.lit = lit;
        }
    }

    // ----- apresentação ---------------------------------------------------

    fn p95(&self) -> f32 {
        let n = self.ring_len;
        if n == 0 {
            return 0.0;
        }
        let mut tmp = self.ring;
        tmp[..n].sort_by(|a, b| a.total_cmp(b));
        tmp[(n * 95 / 100).min(n - 1)]
    }

    fn reset_windows(&mut self) {
        self.frame.reset_window();
        self.cpu.reset_window();
        self.fixed.reset_window();
        self.extract.reset_window();
        self.render.reset_window();
        for p in self.probes.iter_mut() {
            p.work.reset_window();
        }
        self.ticks_sum = 0;
        self.ticks_frames = 0;
    }

    fn hud_text(&self, world: &VoxelWorld, collider_count: usize) -> String {
        fn opt(v: Option<f32>) -> String {
            match v {
                Some(x) => format!("{:.0}", x),
                None => "--".to_string(),
            }
        }
        let (extr, rend) = if self.render_samples == 0 {
            ("n/d".to_string(), "n/d".to_string())
        } else {
            (
                format!("{:.1}/{:.0}", self.extract.avg(), self.extract.max),
                format!("{:.1}/{:.0}", self.render.avg(), self.render.max),
            )
        };
        let ticks = if self.ticks_frames == 0 {
            0.0
        } else {
            self.ticks_sum as f32 / self.ticks_frames as f32
        };
        let wave = &self.probes[Probe::Wave as usize];
        let coll = &self.probes[Probe::Colliders as usize];
        let color = &self.probes[Probe::Colors as usize];
        format!(
            "1o quad {}ms | pronto {}ms | terreno {}ms | malha {}ms\n\
             v{} tri{} cel{}\n\
             quad med {:.1} p95 {:.1} max {:.0} pior {:.0}\n\
             cpu {:.1}/{:.0} extr {} rend {}\n\
             fixo {:.1}/{:.0} ({:.1}/q) onda {:.2}/{:.1} col {:.2}/{:.1} cor {:.2}/{:.1}\n\
             front {} pend {} acesos {} colisores {} | n onda {} col {} cor {}",
            opt(self.first_frame_ms),
            opt(self.ready_ms),
            opt(self.terrain_ms),
            opt(self.mesh_ms),
            self.verts,
            self.verts / 3,
            self.cells,
            self.frame.avg(),
            self.p95(),
            self.frame.max,
            self.frame.gmax,
            self.cpu.avg(),
            self.cpu.max,
            extr,
            rend,
            self.fixed.avg(),
            self.fixed.max,
            ticks,
            wave.work.avg(),
            wave.work.max,
            coll.work.avg(),
            coll.work.max,
            color.work.avg(),
            color.work.max,
            world.frontier.len(),
            world.pending.len(),
            world.lit_count,
            collider_count,
            wave.total_work,
            coll.total_work,
            color.total_work,
        )
    }

    fn table_text(&self) -> String {
        let mut s = String::with_capacity(900);
        s.push_str("s fps med max onda colid cor rend acesos\n");
        for (i, b) in self.buckets.iter().enumerate() {
            let med = if b.frames == 0 {
                0.0
            } else {
                b.sum_ms / b.frames as f32
            };
            s.push_str(&format!(
                "{:>2} {:>3} {:>3.0} {:>3.0} {:>4.0} {:>5.0} {:>3.0} {:>4.0} {:>6}\n",
                i, b.frames, med, b.max_ms, b.wave_ms, b.coll_ms, b.color_ms, b.rend_max_ms, b.lit
            ));
        }
        s.push_str("ms/quadro: med e max | onda,colid,cor = ms somados no segundo | rend = pior ms");
        s
    }
}
// ---------------------------------------------------------------------------
// Sistemas-sonda (colocados em volta das funções originais do jogo)
// ---------------------------------------------------------------------------

pub fn probe_begin(
    kind: Probe,
) -> impl FnMut(ResMut<Metrics>, Res<VoxelWorld>, Query<&Transform, With<Player>>) {
    move |mut m: ResMut<Metrics>,
          world: Res<VoxelWorld>,
          _players: Query<&Transform, With<Player>>| {
        m.probe_begin_impl(kind, &world);
    }
}

pub fn probe_end(
    kind: Probe,
) -> impl FnMut(ResMut<Metrics>, Res<VoxelWorld>, Query<&Transform, With<Player>>) {
    move |mut m: ResMut<Metrics>,
          world: Res<VoxelWorld>,
          players: Query<&Transform, With<Player>>| {
        let grid = if kind == Probe::Colliders {
            players
                .get_single()
                .ok()
                .map(|t| grid_of(t.translation))
        } else {
            None
        };
        m.probe_end_impl(kind, &world, grid);
    }
}

fn frame_begin(mut m: ResMut<Metrics>) {
    m.on_frame_begin();
}

fn frame_end(
    mut m: ResMut<Metrics>,
    world: Res<VoxelWorld>,
    colliders: Query<(), With<CellColliderEntity>>,
) {
    let has_colliders = !colliders.is_empty();
    m.on_frame_end(world.lit_count, has_colliders);
}

fn fixed_begin(mut m: ResMut<Metrics>) {
    m.fixed_begin = Some(Instant::now());
    m.fixed_ticks_frame = 0;
}

fn fixed_tick(mut m: ResMut<Metrics>) {
    m.fixed_ticks_frame += 1;
}

fn fixed_end(mut m: ResMut<Metrics>) {
    let now = Instant::now();
    if let Some(begin) = m.fixed_begin.take() {
        let ms = ms_between(now, begin);
        m.fixed.add(ms);
        let ticks = m.fixed_ticks_frame;
        m.ticks_sum += ticks;
        m.ticks_frames += 1;
    }
}

// Mundo de renderização: mede "extração" (fim do Last -> início do Render)
// e o tempo da etapa Render (preparar recursos, enviar à GPU, apresentar).
fn render_begin() {
    let now = us_since_epoch(Instant::now());
    let last = LAST_END_US.load(Ordering::Relaxed);
    if last > 0 && now >= last {
        let d = (now - last) as u32;
        EXTRACT_SUM_US.fetch_add(d, Ordering::Relaxed);
        EXTRACT_N.fetch_add(1, Ordering::Relaxed);
        EXTRACT_MAX_US.fetch_max(d, Ordering::Relaxed);
    }
    RENDER_BEGIN_US.store(now, Ordering::Relaxed);
}

fn render_end() {
    let now = us_since_epoch(Instant::now());
    let begin = RENDER_BEGIN_US.load(Ordering::Relaxed);
    if begin > 0 && now >= begin {
        let d = (now - begin) as u32;
        RENDER_SUM_US.fetch_add(d, Ordering::Relaxed);
        RENDER_N.fetch_add(1, Ordering::Relaxed);
        RENDER_MAX_US.fetch_max(d, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Interface de diagnóstico
// ---------------------------------------------------------------------------

#[derive(Component)]
struct DiagText;

#[derive(Component)]
struct DiagTable;

#[derive(Component)]
struct DiagToggle;

fn setup_diag_ui(mut commands: Commands) {
    commands.spawn((
        DiagText,
        Text::new("diag: aguardando..."),
        TextFont {
            font_size: 11.0,
            ..default()
        },
        TextColor(Color::srgb(0.95, 1.0, 0.75)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(8.0),
            top: Val::Px(30.0),
            max_width: Val::Percent(96.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
    ));

    commands.spawn((
        DiagTable,
        Text::new(""),
        TextFont {
            font_size: 12.0,
            ..default()
        },
        TextColor(Color::srgb(0.8, 0.95, 1.0)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(8.0),
            top: Val::Px(135.0),
            max_width: Val::Percent(96.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
        Visibility::Hidden,
    ));

    commands
        .spawn((
            Button,
            DiagToggle,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(8.0),
                top: Val::Px(6.0),
                width: Val::Px(70.0),
                height: Val::Px(32.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.9, 0.6, 0.1, 0.6)),
        ))
        .with_children(|button| {
            button.spawn((
                Text::new("DIAG"),
                TextFont {
                    font_size: 16.0,
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
        });
}

fn diag_toggle(
    mut m: ResMut<Metrics>,
    pressed: Query<&Interaction, (Changed<Interaction>, With<DiagToggle>)>,
    mut tables: Query<&mut Visibility, With<DiagTable>>,
) {
    for interaction in &pressed {
        if *interaction == Interaction::Pressed {
            m.show_table = !m.show_table;
            for mut visibility in &mut tables {
                *visibility = if m.show_table {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
}

fn update_diag_hud(
    mut m: ResMut<Metrics>,
    world: Res<VoxelWorld>,
    colliders: Query<(), With<CellColliderEntity>>,
    mut hud: Query<&mut Text, (With<DiagText>, Without<DiagTable>)>,
    mut table: Query<&mut Text, (With<DiagTable>, Without<DiagText>)>,
) {
    if m.now_ms - m.hud_last_ms < HUD_INTERVAL_MS {
        return;
    }
    m.hud_last_ms = m.now_ms;

    let text = m.hud_text(&world, colliders.iter().count());
    for mut t in &mut hud {
        t.0 = text.clone();
    }

    if m.show_table {
        let table_text = m.table_text();
        for mut t in &mut table {
            t.0 = table_text.clone();
        }
    }

    // Resumo no console do navegador aos 5, 10 e 20 s.
    for (i, threshold_ms) in [5000.0_f32, 10000.0, 20000.0].iter().enumerate() {
        if !m.logged[i] && m.now_ms >= *threshold_ms {
            m.logged[i] = true;
            info!("[diag t={}s]\n{}\n{}", (*threshold_ms / 1000.0) as u32, text, m.table_text());
        }
    }

    m.reset_windows();
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

pub struct DiagPlugin;

impl Plugin for DiagPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Metrics::new())
            .add_systems(First, frame_begin)
            .add_systems(Last, frame_end)
            .add_systems(
                RunFixedMainLoop,
                (
                    fixed_begin.in_set(RunFixedMainLoopSystem::BeforeFixedMainLoop),
                    fixed_end.in_set(RunFixedMainLoopSystem::AfterFixedMainLoop),
                ),
            )
            .add_systems(FixedUpdate, fixed_tick)
            .add_systems(Startup, setup_diag_ui)
            .add_systems(Update, (diag_toggle, update_diag_hud));
    }

    fn finish(&self, app: &mut App) {
        // O mundo de renderização só existe depois que o RenderPlugin é montado.
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(
                Render,
                (
                    render_begin.in_set(RenderSet::ExtractCommands),
                    render_end.in_set(RenderSet::Cleanup),
                ),
            );
        }
    }
}