use cosmic_text::{fontdb, FontSystem};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use petruterm::config::schema::FontConfig;
use petruterm::font::{TextShaper, TextShaperConfig};
use petruterm::renderer::atlas::{ColorAtlas, GlyphAtlas};
use petruterm::renderer::cell::{CellVertex, FLAG_COLOR_GLYPH};
use petruterm::renderer::upload::{account_terminal_uploads, merge_upload_ranges, UploadRange};
use rayon::prelude::*;
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};

const COLS: usize = 80;
const ROWS: usize = 24;
const ROWS_LARGE: usize = 200;
const DEFAULT_BG: [f32; 4] = [0.012, 0.012, 0.012, 1.0];
const WHITE_FG: [f32; 4] = [0.9, 0.9, 0.9, 1.0];

/// Synthetic code-like rows for the benchmark grid.
const SAMPLE_ROWS: [&str; 8] = [
    "fn main() {                                                                    ",
    "    let config = Config::load().unwrap_or_default();                           ",
    "    let event_loop = EventLoop::new()?;                                        ",
    "    event_loop.set_control_flow(ControlFlow::Poll);                            ",
    "    let mut app = App::new(config);                                            ",
    "    event_loop.run_app(&mut app)?;                                             ",
    "    Ok(())                                                                     ",
    "}                                                                              ",
];

fn create_headless_wgpu() -> (wgpu::Device, wgpu::Queue) {
    pollster::block_on(async {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .expect("headless wgpu adapter unavailable");
        adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .expect("headless wgpu device unavailable")
    })
}

fn make_shaper() -> (TextShaper, FontConfig) {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    let fallback_families = ["Menlo", "Courier New", "Courier", "Monaco"];
    let mut chosen_family: Option<String> = None;
    let mut chosen_id: Option<fontdb::ID> = None;
    let mut chosen_path: Option<std::path::PathBuf> = None;

    'outer: for candidate in &fallback_families {
        for face in db.faces() {
            if face
                .families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(candidate))
            {
                chosen_family = face.families.first().map(|(n, _)| n.clone());
                chosen_id = Some(face.id);
                chosen_path = match &face.source {
                    fontdb::Source::File(p) => Some(p.clone()),
                    fontdb::Source::SharedFile(p, _) => Some(p.clone()),
                    _ => None,
                };
                break 'outer;
            }
        }
    }

    let family = chosen_family.unwrap_or_else(|| "Menlo".to_string());
    let font_id = chosen_id.unwrap_or_else(fontdb::ID::dummy);
    let font_path = chosen_path.unwrap_or_else(|| std::path::PathBuf::from("/dev/null"));

    let font_config = FontConfig {
        family: family.clone(),
        size: 14.0,
        line_height: 1.2,
        lcd_antialiasing: false,
        features: vec![],
        font_path: None,
        ..Default::default()
    };

    let font_system = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
    let shaper = TextShaper::new(
        None,
        font_system,
        TextShaperConfig {
            actual_family: family,
            font_id,
            font_path,
            face_index: 0,
            font_config: &font_config,
            lcd_atlas: None,
        },
    );
    (shaper, font_config)
}

fn make_colors(n: usize) -> Vec<([f32; 4], [f32; 4])> {
    vec![(WHITE_FG, DEFAULT_BG); n]
}

#[inline]
fn pack_color(c: [f32; 4]) -> u32 {
    let r = (c[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (c[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (c[2].clamp(0.0, 1.0) * 255.0) as u32;
    let a = (c[3].clamp(0.0, 1.0) * 255.0) as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

#[inline]
fn colors_approx_eq(a: [f32; 4], b: [f32; 4]) -> bool {
    pack_color(a) == pack_color(b)
}

fn row_hash(text: &str, colors: &[([f32; 4], [f32; 4])]) -> u64 {
    let mut h = FxHasher::default();
    text.hash(&mut h);
    for (fg, bg) in colors {
        pack_color(*fg).hash(&mut h);
        pack_color(*bg).hash(&mut h);
    }
    h.finish()
}

/// Build vertex instances for one row (cache miss path).
/// Returns the CellVertex list and a precomputed hash for cache storage.
fn build_row_vertices(
    text: &str,
    colors: &[([f32; 4], [f32; 4])],
    font: &FontConfig,
    shaper: &mut TextShaper,
    atlas: &mut GlyphAtlas,
    color_atlas: &mut ColorAtlas,
    queue: &wgpu::Queue,
) -> (u64, Vec<CellVertex>) {
    let hash = row_hash(text, colors);
    let shaped = shaper.shape_line(text, colors, &[], font);
    let cell_height = shaper.cell_height;
    let mut verts: Vec<CellVertex> = Vec::new();

    // BG pre-pass: emit background-only vertices for cells with non-default bg.
    for (col, (_, bg)) in colors.iter().enumerate() {
        if colors_approx_eq(*bg, DEFAULT_BG) {
            continue;
        }
        verts.push(CellVertex {
            grid_pos: [col as f32, 0.0],
            atlas_uv: [0.0; 4],
            fg: [0.0; 4],
            bg: *bg,
            glyph_offset: [0.0; 2],
            glyph_size: [0.0; 2],
            flags: 0,
            _pad: 0,
        });
    }

    // Glyph pass.
    for glyph in &shaped.glyphs {
        let key = glyph.cache_key;
        let ch = glyph.ch;
        let col = glyph.col;
        let fg = glyph.fg;
        let bg = glyph.bg;

        if ch == ' ' && colors_approx_eq(bg, DEFAULT_BG) {
            continue;
        }

        let Ok(se) = shaper.rasterize_to_atlas(key, atlas, color_atlas, queue) else {
            continue;
        };

        let ox = se.bearing_x as f32;
        let oy = shaped.ascent - se.bearing_y as f32;
        let gw = se.width as f32;
        let gh = se.height as f32;
        let y0 = oy.max(0.0);
        let y1 = (oy + gh).min(cell_height);
        let flag = if se.is_color { FLAG_COLOR_GLYPH } else { 0 };

        let (atlas_uv, glyph_offset, glyph_size) = if y1 > y0 && gw > 0.0 && gh > 0.0 {
            let [u0, v0, u1, v1] = se.uv;
            let fy0 = (y0 - oy) / gh;
            let fy1 = (y1 - oy) / gh;
            (
                [u0, v0 + fy0 * (v1 - v0), u1, v0 + fy1 * (v1 - v0)],
                [ox, y0],
                [gw, y1 - y0],
            )
        } else {
            ([0.0f32; 4], [0.0f32; 2], [0.0f32; 2])
        };

        verts.push(CellVertex {
            grid_pos: [col as f32, 0.0],
            atlas_uv,
            fg,
            bg,
            glyph_offset,
            glyph_size,
            flags: flag,
            _pad: 0,
        });
    }

    (hash, verts)
}

/// Apply pane offset to a slice of cached CellVertex and append to output.
fn apply_row_offset(cached: &[CellVertex], col_offset: f32, row: f32, out: &mut Vec<CellVertex>) {
    for inst in cached {
        let mut v = *inst;
        v.grid_pos[0] += col_offset;
        v.grid_pos[1] = row;
        out.push(v);
    }
}

// ── Benchmarks ────────────────────────────────────────────────────────────────

/// Single row, row-cache miss, atlas warm (word cache warm after first iter).
/// Measures: shape_line + atlas lookup + vertex construction.
fn bench_build_row_miss(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();
    let text = SAMPLE_ROWS[0];
    let colors = make_colors(text.chars().count());

    // Prime atlas and word cache.
    build_row_vertices(
        text,
        &colors,
        &font_config,
        &mut shaper,
        &mut atlas,
        &mut color_atlas,
        &queue,
    );

    c.bench_function("build_row_miss", |b| {
        b.iter(|| {
            build_row_vertices(
                text,
                &colors,
                &font_config,
                &mut shaper,
                &mut atlas,
                &mut color_atlas,
                &queue,
            )
        });
    });
}

/// Single row, row-cache hit.
/// Measures: hash check + Vec<CellVertex> copy + offset.
fn bench_build_row_hit(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();
    let text = SAMPLE_ROWS[0];
    let colors = make_colors(text.chars().count());
    let (hash, cached) = build_row_vertices(
        text,
        &colors,
        &font_config,
        &mut shaper,
        &mut atlas,
        &mut color_atlas,
        &queue,
    );
    let expected_hash = row_hash(text, &colors);

    let mut out: Vec<CellVertex> = Vec::new();
    c.bench_function("build_row_hit", |b| {
        b.iter(|| {
            out.clear();
            if row_hash(text, &colors) == expected_hash {
                std::hint::black_box(hash); // suppress unused
                apply_row_offset(&cached, 0.0, 0.0, &mut out);
            }
            out.len()
        });
    });
}

/// Full 24×80 frame, all row-cache misses, atlas warm.
/// Represents continuous typing or scrolling — every row is re-shaped each frame.
fn bench_build_frame_miss(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();

    let rows: Vec<&str> = (0..ROWS)
        .map(|i| SAMPLE_ROWS[i % SAMPLE_ROWS.len()])
        .collect();
    let colors = make_colors(COLS);

    // Prime atlas and word cache.
    for &text in &rows {
        build_row_vertices(
            text,
            &colors,
            &font_config,
            &mut shaper,
            &mut atlas,
            &mut color_atlas,
            &queue,
        );
    }

    let mut out: Vec<CellVertex> = Vec::with_capacity(COLS * ROWS);
    c.bench_function("build_frame_miss", |b| {
        b.iter(|| {
            out.clear();
            for (row_idx, &text) in rows.iter().enumerate() {
                let (_, verts) = build_row_vertices(
                    text,
                    &colors,
                    &font_config,
                    &mut shaper,
                    &mut atlas,
                    &mut color_atlas,
                    &queue,
                );
                apply_row_offset(&verts, 0.0, row_idx as f32, &mut out);
            }
            out.len()
        });
    });
}

/// Full 24×80 frame, all row-cache hits.
/// Represents a static terminal (nothing changed) — minimal work per frame.
fn bench_build_frame_hit(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();

    let rows: Vec<&str> = (0..ROWS)
        .map(|i| SAMPLE_ROWS[i % SAMPLE_ROWS.len()])
        .collect();
    let colors = make_colors(COLS);

    // Pre-build row cache.
    let row_cache: Vec<(u64, Vec<CellVertex>)> = rows
        .iter()
        .map(|&text| {
            build_row_vertices(
                text,
                &colors,
                &font_config,
                &mut shaper,
                &mut atlas,
                &mut color_atlas,
                &queue,
            )
        })
        .collect();
    let row_hashes: Vec<u64> = rows.iter().map(|&text| row_hash(text, &colors)).collect();

    let mut out: Vec<CellVertex> = Vec::with_capacity(COLS * ROWS);
    c.bench_function("build_frame_hit", |b| {
        b.iter(|| {
            out.clear();
            for (row_idx, ((hash, cached), expected)) in
                row_cache.iter().zip(&row_hashes).enumerate()
            {
                if hash == expected {
                    apply_row_offset(cached, 0.0, row_idx as f32, &mut out);
                }
            }
            out.len()
        });
    });
}

/// Full 200-row frame, all cache hits, SERIAL emit path.
/// Baseline for rayon comparison; uses the same offset-apply logic as the
/// serial branch in build_instances (n < PARALLEL_ROW_THRESHOLD path).
fn bench_build_frame_hit_large_serial(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();

    let rows: Vec<&str> = (0..ROWS_LARGE)
        .map(|i| SAMPLE_ROWS[i % SAMPLE_ROWS.len()])
        .collect();
    let colors = make_colors(COLS);

    let row_cache: Vec<(u64, Vec<CellVertex>)> = rows
        .iter()
        .map(|&text| {
            build_row_vertices(
                text,
                &colors,
                &font_config,
                &mut shaper,
                &mut atlas,
                &mut color_atlas,
                &queue,
            )
        })
        .collect();
    let row_hashes: Vec<u64> = rows.iter().map(|&text| row_hash(text, &colors)).collect();

    let mut out: Vec<CellVertex> = Vec::with_capacity(COLS * ROWS_LARGE);
    c.bench_function("build_frame_hit_large_serial", |b| {
        b.iter(|| {
            out.clear();
            for (row_idx, ((hash, cached), expected)) in
                row_cache.iter().zip(&row_hashes).enumerate()
            {
                if hash == expected {
                    apply_row_offset(cached, 0.0, row_idx as f32, &mut out);
                }
            }
            out.len()
        });
    });
}

/// Full 200-row frame, all cache hits, PARALLEL emit path (rayon).
/// Measures the Phase 2 rayon path from build_instances: flat_map_iter over
/// RowCacheEntry slices to apply pane offsets in parallel, then serial collect.
fn bench_build_frame_hit_large_par(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();

    let rows: Vec<&str> = (0..ROWS_LARGE)
        .map(|i| SAMPLE_ROWS[i % SAMPLE_ROWS.len()])
        .collect();
    let colors = make_colors(COLS);

    // Pre-build cache entries (simulate populated RowCache).
    let row_cache: Vec<Vec<CellVertex>> = rows
        .iter()
        .map(|&text| {
            let (_, verts) = build_row_vertices(
                text,
                &colors,
                &font_config,
                &mut shaper,
                &mut atlas,
                &mut color_atlas,
                &queue,
            );
            verts
        })
        .collect();

    c.bench_function("build_frame_hit_large_par", |b| {
        b.iter(|| {
            let co = 0.0_f32;
            let out: Vec<CellVertex> = row_cache
                .par_iter()
                .enumerate()
                .flat_map_iter(|(row_idx, cached)| {
                    let ro = row_idx as f32;
                    cached.iter().map(move |inst| CellVertex {
                        grid_pos: [inst.grid_pos[0] + co, ro],
                        ..*inst
                    })
                })
                .collect();
            out.len()
        });
    });
}

/// Partial frame updates that rebuild only selected rows.
/// This is the baseline for the incremental damage path.
fn bench_build_frame_dirty_rows(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();
    let rows: Vec<&str> = (0..ROWS)
        .map(|i| SAMPLE_ROWS[i % SAMPLE_ROWS.len()])
        .collect();
    let colors = make_colors(COLS);
    let mut output = Vec::with_capacity(COLS * ROWS);
    let mut group = c.benchmark_group("build_frame_dirty_rows");

    for (label, dirty_rows) in [
        ("incremental_one_dirty_row", vec![0]),
        ("incremental_eight_contiguous_rows", (4..12).collect()),
        ("incremental_scattered_rows", vec![0, 3, 7, 11, 15, 19, 22]),
        ("incremental_full_damage", (0..ROWS).collect()),
    ] {
        group.bench_function(BenchmarkId::from_parameter(label), |b| {
            b.iter(|| {
                output.clear();
                for &row_idx in &dirty_rows {
                    let (_, vertices) = build_row_vertices(
                        rows[row_idx],
                        &colors,
                        &font_config,
                        &mut shaper,
                        &mut atlas,
                        &mut color_atlas,
                        &queue,
                    );
                    apply_row_offset(&vertices, 0.0, row_idx as f32, &mut output);
                }
                output.len()
            });
        });
    }
    group.finish();
}

fn bench_incremental_multi_pane_layout_change(c: &mut Criterion) {
    let (device, queue) = create_headless_wgpu();
    let mut atlas = GlyphAtlas::new(&device);
    let mut color_atlas = ColorAtlas::new(&device);
    let (mut shaper, font_config) = make_shaper();
    let rows: Vec<&str> = (0..ROWS)
        .map(|i| SAMPLE_ROWS[i % SAMPLE_ROWS.len()])
        .collect();
    let colors = make_colors(COLS);
    let row_cache: Vec<Vec<CellVertex>> = rows
        .iter()
        .map(|&text| {
            let (_, vertices) = build_row_vertices(
                text,
                &colors,
                &font_config,
                &mut shaper,
                &mut atlas,
                &mut color_atlas,
                &queue,
            );
            vertices
        })
        .collect();
    let mut pane_layout = [(0.0_f32, 0.0_f32), (40.0_f32, 0.0_f32)];
    let mut pane_instances: Vec<Vec<_>> = (0..2).map(|_| Vec::with_capacity(COLS * ROWS)).collect();
    for (pane, &(col_offset, row_offset)) in pane_layout.iter().enumerate() {
        for (row_idx, cached) in row_cache.iter().enumerate() {
            apply_row_offset(
                cached,
                col_offset,
                row_offset + row_idx as f32,
                &mut pane_instances[pane],
            );
        }
    }
    let mut output = Vec::with_capacity(COLS * ROWS * 2);

    c.bench_function("incremental_multi_pane_layout_change", |b| {
        b.iter(|| {
            let next_layout = if pane_layout[1] == (40.0, 0.0) {
                [(0.0, 0.0), (36.0, 1.0)]
            } else {
                [(0.0, 0.0), (40.0, 0.0)]
            };
            for pane in 0..pane_layout.len() {
                if pane_layout[pane] == next_layout[pane] {
                    continue;
                }
                pane_instances[pane].clear();
                for (row_idx, cached) in row_cache.iter().enumerate() {
                    apply_row_offset(
                        cached,
                        next_layout[pane].0,
                        next_layout[pane].1 + row_idx as f32,
                        &mut pane_instances[pane],
                    );
                }
            }
            pane_layout = next_layout;
            output.clear();
            for pane in &pane_instances {
                output.extend_from_slice(pane);
            }
            std::hint::black_box(output.len())
        });
    });
}

/// Exercise production UploadRange merging and byte accounting for legacy full
/// terminal/LCD uploads versus incremental row-range uploads.
fn bench_upload_bytes_comparison(c: &mut Criterion) {
    let full_instances = COLS * ROWS;
    let vertex_bytes = std::mem::size_of::<CellVertex>();
    let full_ranges = [UploadRange {
        start: 0,
        end: full_instances,
    }];
    let mut group = c.benchmark_group("upload_bytes_comparison");

    for lcd_enabled in [false, true] {
        let label = if lcd_enabled {
            "lcd_enabled"
        } else {
            "lcd_disabled"
        };
        for rows in [1usize, 8, ROWS] {
            group.bench_with_input(
                BenchmarkId::new(format!("{label}/baseline_full"), rows),
                &rows,
                |b, _| {
                    b.iter(|| {
                        let accounting = account_terminal_uploads(
                            full_instances,
                            full_instances,
                            &full_ranges,
                            &full_ranges,
                            vertex_bytes,
                            lcd_enabled,
                        );
                        std::hint::black_box(accounting.full_bytes)
                    });
                },
            );
            group.bench_with_input(
                BenchmarkId::new(format!("{label}/incremental_rows"), rows),
                &rows,
                |b, &rows| {
                    b.iter(|| {
                        let mut ranges: Vec<_> = (0..rows)
                            .map(|row| UploadRange {
                                start: row * COLS,
                                end: (row + 1) * COLS,
                            })
                            .collect();
                        let merged = merge_upload_ranges(&mut ranges);
                        let accounting = account_terminal_uploads(
                            full_instances,
                            full_instances,
                            &merged,
                            &merged,
                            vertex_bytes,
                            lcd_enabled,
                        );
                        std::hint::black_box(accounting.incremental_bytes)
                    });
                },
            );
        }
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_build_row_miss,
    bench_build_row_hit,
    bench_build_frame_miss,
    bench_build_frame_hit,
    bench_build_frame_hit_large_serial,
    bench_build_frame_hit_large_par,
    bench_build_frame_dirty_rows,
    bench_incremental_multi_pane_layout_change,
    bench_upload_bytes_comparison,
);
criterion_main!(benches);
