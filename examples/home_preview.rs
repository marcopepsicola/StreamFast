//! Preview window for the new Home, built only from `streamfast::widgets`.
//!
//! Run `cargo run --example home_preview -- --help` for the options. Passing
//! `--screenshot <file.png>` saves the window contents and exits; without it the
//! window stays open for interactive exploration.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, Pos2, Rect, Vec2};
use streamfast::fixtures;
use streamfast::image_fit::shrink_to_fit;
use streamfast::theme;
use streamfast::title_logo::{self, prepare_logo, TitleLook};
use streamfast::types::ImageRgba;
use streamfast::widgets::{
    continue_card_missing, continue_card_texture, hero, hero_facts, hero_name, hero_overview,
    loading_card, missing_image_card, poster_card_texture, primary_button, rank_number, rank_width,
    row_edges, row_header, secondary_button, top_bar, HeroPicture, Icon, RowEdges, RowStep,
    TopBar, TopBarProfile, TopBarUpdate,
};

struct Title {
    id: &'static str,
    name: &'static str,
}

/// The twelve titles of the preview, in the order of the brief's table.
const TITLES: [Title; 12] = [
    Title { id: "15239678", name: "Dune - Parte due" },
    Title { id: "15398776", name: "Oppenheimer" },
    Title { id: "0816692", name: "Interstellar" },
    Title { id: "1856101", name: "Blade Runner 2049" },
    Title { id: "2543164", name: "Arrival" },
    Title { id: "1375666", name: "Inception" },
    Title { id: "0133093", name: "Matrix" },
    Title { id: "0468569", name: "Il cavaliere oscuro" },
    Title { id: "1160419", name: "Dune" },
    Title { id: "1190634", name: "The Boys" },
    Title { id: "3581920", name: "The Last of Us" },
    Title { id: "7366338", name: "Chernobyl" },
];

/// Extra titles that are not part of the table; their generated hue follows the table.
const BREAKING_BAD_INDEX: usize = 12;
const CASI_LONG_TITLE_INDEX: usize = 13;
const PROFILE_INDEX: usize = 0;

const HERO_INDEX: usize = 0;

const PROFILE_NAME: &str = "Marco";
const PROFILE_NAME_LONG: &str = "Marco Antonio Bartolomeo";
const CASI_LONG_TITLE: &str = "La straordinaria storia dell'uomo che piantava gli alberi";
const CASI_LONG_TITLE_SUBTITLE: &str = "S12 E24   1 h 02 min rimasti";
const CASI_LONG_BANNER: &str =
    "Il favoloso e interminabile viaggio di una famiglia qualunque attraverso l'Europa";
const CASI_MISSING_TITLE: &str = "Le avventure straordinarie di un titolo che non finisce mai";
const HERO_OVERVIEW: &str = "Paul Atreides si unisce a Chani e ai Fremen per vendicarsi di chi ha distrutto la sua famiglia, e deve scegliere tra l'amore e il destino dell'universo conosciuto.";
const CASI_OVERVIEW: &str = "Tre fratelli lasciano il paese dove sono nati e attraversano dodici confini con un camion preso in prestito, una mappa sbagliata e una promessa fatta al padre.";

const CASI_LONG_KEY: &str = "casi_long";
const GOLDEN_ANGLE: f32 = 137.508;
const GENERATED_SATURATION: f32 = 0.45;
const GRADIENT_TOP_VALUE: f32 = 0.55;
const GRADIENT_BOTTOM_VALUE: f32 = 0.12;
const CIRCLE_RADIUS_FRAC: f32 = 0.28;
const CIRCLE_CENTER_X: f32 = 0.62;
const CIRCLE_CENTER_Y: f32 = 0.36;
const CIRCLE_LIGHTEN: f32 = 0.25;

const HERO_MAX_PIXELS: (u32, u32) = (1600, 1200);
const LOGO_MAX_X: f32 = 420.0;
const LOGO_MAX_Y: f32 = 130.0;
const PROFILE_PIXELS: f32 = 64.0;

const CONTINUE_HEIGHT_FRAC: f32 = 9.0 / 16.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Home,
    Casi,
}

struct Options {
    art: Option<PathBuf>,
    size: (f32, f32),
    screenshot: Option<PathBuf>,
    scroll: f32,
    row_scroll: f32,
    hover: Option<Pos2>,
    scene: Scene,
}

fn fail(message: &str) -> ! {
    eprintln!("Errore: {message}");
    eprintln!("Usa --help per visualizzare le opzioni.");
    std::process::exit(2);
}

fn next_value(args: &[String], index: &mut usize, option: &str) -> String {
    *index += 1;
    match args.get(*index) {
        Some(value) => value.clone(),
        None => fail(&format!("manca il valore per {option}")),
    }
}

fn parse_dimension(text: &str) -> Option<f32> {
    let value: f32 = text.parse().ok()?;
    if value.is_finite() && value > 0.0 {
        Some(value)
    } else {
        None
    }
}

fn parse_amount(text: &str) -> Option<f32> {
    let value: f32 = text.parse().ok()?;
    if value.is_finite() && value >= 0.0 {
        Some(value)
    } else {
        None
    }
}

fn parse_size(text: &str) -> (f32, f32) {
    let parsed = text.split_once('x').and_then(|(w, h)| {
        Some((parse_dimension(w)?, parse_dimension(h)?))
    });
    match parsed {
        Some(size) => size,
        None => fail(&format!(
            "valore non valido per --size: '{text}' (atteso LxA con numeri positivi, es. 1240x760)"
        )),
    }
}

fn parse_hover(text: &str) -> Pos2 {
    let parsed = text.split_once(',').and_then(|(x, y)| {
        let x: f32 = x.trim().parse().ok()?;
        let y: f32 = y.trim().parse().ok()?;
        if x.is_finite() && y.is_finite() {
            Some(egui::pos2(x, y))
        } else {
            None
        }
    });
    match parsed {
        Some(pos) => pos,
        None => fail(&format!(
            "valore non valido per --hover: '{text}' (atteso x,y, es. 600,300)"
        )),
    }
}

fn print_help() {
    println!("Anteprima Home: finestra di anteprima della nuova Home costruita con i widget.");
    println!("Opzioni:");
    println!("  --art <cartella>        usa le immagini reali dalla cartella (poster_tt<id>.jpg, bg_tt<id>.jpg, hero_bg_tt<id>.jpg, hero_logo_tt<id>.png)");
    println!("  --size <L>x<A>          dimensione interna della finestra (predefinita 1240x760)");
    println!("  --screenshot <file.png> salva un PNG ed esce");
    println!("  --scroll <px>           scorrimento verticale della pagina");
    println!("  --row-scroll <px>       scorrimento orizzontale delle due file di poster");
    println!("  --hover <x>,<y>         porta il mouse in quel punto");
    println!("  --scene home|casi       scena da mostrare (predefinita home)");
    println!("  --help                  mostra questo aiuto");
}

fn parse_args() -> Options {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut options = Options {
        art: None,
        size: (1240.0, 760.0),
        screenshot: None,
        scroll: 0.0,
        row_scroll: 0.0,
        hover: None,
        scene: Scene::Home,
    };
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].as_str();
        match arg {
            "--help" => {
                print_help();
                std::process::exit(0);
            }
            "--art" => {
                let value = next_value(&args, &mut index, "--art");
                if value.is_empty() {
                    fail("valore non valido per --art: cartella vuota");
                }
                options.art = Some(PathBuf::from(value));
            }
            "--size" => {
                let value = next_value(&args, &mut index, "--size");
                options.size = parse_size(&value);
            }
            "--screenshot" => {
                let value = next_value(&args, &mut index, "--screenshot");
                if value.is_empty() {
                    fail("valore non valido per --screenshot: file vuoto");
                }
                options.screenshot = Some(PathBuf::from(value));
            }
            "--scroll" => {
                let value = next_value(&args, &mut index, "--scroll");
                match parse_amount(&value) {
                    Some(amount) => options.scroll = amount,
                    None => fail(&format!(
                        "valore non valido per --scroll: '{value}' (atteso un numero >= 0)"
                    )),
                }
            }
            "--row-scroll" => {
                let value = next_value(&args, &mut index, "--row-scroll");
                match parse_amount(&value) {
                    Some(amount) => options.row_scroll = amount,
                    None => fail(&format!(
                        "valore non valido per --row-scroll: '{value}' (atteso un numero >= 0)"
                    )),
                }
            }
            "--hover" => {
                let value = next_value(&args, &mut index, "--hover");
                options.hover = Some(parse_hover(&value));
            }
            "--scene" => {
                let value = next_value(&args, &mut index, "--scene");
                options.scene = match value.as_str() {
                    "home" => Scene::Home,
                    "casi" => Scene::Casi,
                    other => fail(&format!(
                        "valore non valido per --scene: '{other}' (attesi: home, casi)"
                    )),
                };
            }
            other => fail(&format!("opzione sconosciuta: '{other}'")),
        }
        index += 1;
    }
    options
}

fn scaled(points: f32, ppp: f32) -> u32 {
    (points * ppp).round().max(1.0) as u32
}

fn hue_for_index(index: usize) -> f32 {
    (index as f32 * GOLDEN_ANGLE) % 360.0
}

fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [u8; 3] {
    let h = (hue * 6.0).rem_euclid(6.0);
    let sector = h.floor() as i32;
    let f = h - sector as f32;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * f);
    let t = value * (1.0 - saturation * (1.0 - f));
    let (r, g, b) = match sector {
        0 => (value, t, p),
        1 => (q, value, p),
        2 => (p, value, t),
        3 => (p, q, value),
        4 => (t, p, value),
        _ => (value, p, q),
    };
    let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(r), byte(g), byte(b)]
}

fn generated_picture(width: u32, height: u32, hue_deg: f32) -> ImageRgba {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let hue = hue_deg.rem_euclid(360.0) / 360.0;
    let cx = CIRCLE_CENTER_X * w as f32;
    let cy = CIRCLE_CENTER_Y * h as f32;
    let radius = CIRCLE_RADIUS_FRAC * w as f32;
    let radius2 = radius * radius;
    let mut pixels = vec![0u8; w * h * 4];
    for y in 0..h {
        let t = if h > 1 {
            y as f32 / (h - 1) as f32
        } else {
            0.0
        };
        let base_value = GRADIENT_TOP_VALUE + (GRADIENT_BOTTOM_VALUE - GRADIENT_TOP_VALUE) * t;
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let value = if dx * dx + dy * dy <= radius2 {
                (base_value + CIRCLE_LIGHTEN).min(1.0)
            } else {
                base_value
            };
            let [r, g, b] = hsv_to_rgb(hue, GENERATED_SATURATION, value);
            let i = (y * w + x) * 4;
            pixels[i] = r;
            pixels[i + 1] = g;
            pixels[i + 2] = b;
            pixels[i + 3] = 255;
        }
    }
    ImageRgba {
        width: w as u32,
        height: h as u32,
        pixels,
    }
}

fn generated_bright_picture(width: u32, height: u32) -> ImageRgba {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let top = [250.0_f32, 250.0, 248.0];
    let bottom = [214.0_f32, 220.0, 226.0];
    let cx = CIRCLE_CENTER_X * w as f32;
    let cy = CIRCLE_CENTER_Y * h as f32;
    let radius = CIRCLE_RADIUS_FRAC * w as f32;
    let radius2 = radius * radius;
    let mut pixels = vec![0u8; w * h * 4];
    for y in 0..h {
        let t = if h > 1 {
            y as f32 / (h - 1) as f32
        } else {
            0.0
        };
        for x in 0..w {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let rgb = if dx * dx + dy * dy <= radius2 {
                [255.0_f32, 255.0, 255.0]
            } else {
                [
                    top[0] + (bottom[0] - top[0]) * t,
                    top[1] + (bottom[1] - top[1]) * t,
                    top[2] + (bottom[2] - top[2]) * t,
                ]
            };
            let i = (y * w + x) * 4;
            pixels[i] = rgb[0].round() as u8;
            pixels[i + 1] = rgb[1].round() as u8;
            pixels[i + 2] = rgb[2].round() as u8;
            pixels[i + 3] = 255;
        }
    }
    ImageRgba {
        width: w as u32,
        height: h as u32,
        pixels,
    }
}

fn decode_rgba(path: &Path) -> Result<ImageRgba, &'static str> {
    if !path.exists() {
        return Err("file mancante:");
    }
    let reader = image::ImageReader::open(path).map_err(|_| "file non leggibile:")?;
    let reader = reader
        .with_guessed_format()
        .map_err(|_| "formato non riconosciuto:")?;
    let image = reader.decode().map_err(|_| "immagine non decodificabile:")?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("immagine vuota:");
    }
    Ok(ImageRgba {
        width,
        height,
        pixels: rgba.into_raw(),
    })
}

fn upload(ctx: &egui::Context, name: &str, image: &ImageRgba) -> egui::TextureHandle {
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [image.width as usize, image.height as usize],
        &image.pixels,
    );
    ctx.load_texture(name.to_owned(), color, egui::TextureOptions::LINEAR)
}

fn cover_limits(box_w: f32, box_h: f32, ppp: f32, image: &ImageRgba) -> (u32, u32) {
    let source_aspect = image.width as f32 / image.height.max(1) as f32;
    let box_aspect = box_w / box_h;
    let scale = (source_aspect / box_aspect).max(box_aspect / source_aspect);
    (
        (box_w * ppp * scale).round().max(1.0) as u32,
        (box_h * ppp * scale).round().max(1.0) as u32,
    )
}

fn shrink_cover(image: ImageRgba, box_w: f32, box_h: f32, ppp: f32) -> ImageRgba {
    if image.width == 0 || image.height == 0 {
        return image;
    }
    let limits = cover_limits(box_w, box_h, ppp, &image);
    shrink_to_fit(image, limits)
}

fn art_texture<G, F>(
    ctx: &egui::Context,
    art_dir: Option<&Path>,
    file_name: &str,
    texture_name: &str,
    generate: G,
    fit: F,
) -> Option<egui::TextureHandle>
where
    G: FnOnce() -> ImageRgba,
    F: FnOnce(ImageRgba) -> ImageRgba,
{
    if let Some(dir) = art_dir {
        let path = dir.join(file_name);
        match decode_rgba(&path) {
            Ok(image) => Some(upload(ctx, texture_name, &fit(image))),
            Err(message) => {
                eprintln!("home_preview: {message} {}", path.display());
                None
            }
        }
    } else {
        let image = generate();
        Some(upload(ctx, texture_name, &image))
    }
}

struct Art {
    posters: HashMap<&'static str, egui::TextureHandle>,
    continues: HashMap<&'static str, egui::TextureHandle>,
    hero_bg: Option<egui::TextureHandle>,
    hero_logo: Option<egui::TextureHandle>,
    profile: egui::TextureHandle,
    casi_banner: Option<egui::TextureHandle>,
}

impl Art {
    fn load(ctx: &egui::Context, options: &Options) -> Self {
        let ppp = ctx.pixels_per_point().max(0.01);
        let art_dir = options.art.as_deref();
        let continues_height = scaled(theme::LANDSCAPE_W * CONTINUE_HEIGHT_FRAC, ppp);

        let mut posters = HashMap::new();
        let poster_indices: &[usize] = match options.scene {
            Scene::Home => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scene::Casi => &[0, 1, 2],
        };
        for &index in poster_indices {
            let title = &TITLES[index];
            let file = format!("poster_tt{}.jpg", title.id);
            let texture_name = format!("home_poster_{}", title.id);
            let texture = art_texture(
                ctx,
                art_dir,
                &file,
                &texture_name,
                || {
                    generated_picture(
                        scaled(theme::POSTER_W, ppp),
                        scaled(theme::POSTER_H, ppp),
                        hue_for_index(index),
                    )
                },
                |image| shrink_cover(image, theme::POSTER_W, theme::POSTER_H, ppp),
            );
            if let Some(texture) = texture {
                posters.insert(title.id, texture);
            }
        }

        let mut continues = HashMap::new();
        let continue_specs: Vec<(&'static str, usize)> = match options.scene {
            Scene::Home => vec![
                ("3581920", 10),
                ("0903747", BREAKING_BAD_INDEX),
                ("7366338", 11),
                ("0816692", 2),
            ],
            Scene::Casi => vec![("7366338", 11)],
        };
        for (id, index) in continue_specs {
            let file = format!("bg_tt{id}.jpg");
            let texture_name = format!("home_bg_{id}");
            let texture = art_texture(
                ctx,
                art_dir,
                &file,
                &texture_name,
                || {
                    generated_picture(
                        scaled(theme::LANDSCAPE_W, ppp),
                        continues_height,
                        hue_for_index(index),
                    )
                },
                |image| shrink_cover(image, theme::LANDSCAPE_W, theme::LANDSCAPE_W * CONTINUE_HEIGHT_FRAC, ppp),
            );
            if let Some(texture) = texture {
                continues.insert(id, texture);
            }
        }
        if options.scene == Scene::Casi {
            let image = generated_picture(
                scaled(theme::LANDSCAPE_W, ppp),
                continues_height,
                hue_for_index(CASI_LONG_TITLE_INDEX),
            );
            let texture = upload(ctx, "home_bg_casi_long", &image);
            continues.insert(CASI_LONG_KEY, texture);
        }

        let (hero_bg, hero_logo) = if options.scene == Scene::Home {
            let hero_title = &TITLES[HERO_INDEX];
            let hero_bg = art_texture(
                ctx,
                art_dir,
                &format!("hero_bg_tt{}.jpg", hero_title.id),
                "home_hero_bg",
                || generated_picture(HERO_MAX_PIXELS.0, HERO_MAX_PIXELS.1, hue_for_index(HERO_INDEX)),
                |image| shrink_to_fit(image, HERO_MAX_PIXELS),
            );
            let hero_logo = match art_dir {
                Some(dir) => {
                    let path = dir.join(format!("hero_logo_tt{}.png", hero_title.id));
                    match decode_rgba(&path) {
                        Ok(image) => match prepare_logo(image) {
                            Some(logo) => {
                                let max = (scaled(LOGO_MAX_X, ppp), scaled(LOGO_MAX_Y, ppp));
                                let shrunk = shrink_to_fit(logo, max);
                                Some(upload(ctx, "home_hero_logo", &shrunk))
                            }
                            None => {
                                eprintln!(
                                    "home_preview: logo non utilizzabile: {}",
                                    path.display()
                                );
                                None
                            }
                        },
                        Err(message) => {
                            eprintln!("home_preview: {message} {}", path.display());
                            None
                        }
                    }
                }
                None => None,
            };
            (hero_bg, hero_logo)
        } else {
            (None, None)
        };

        let profile_size = scaled(PROFILE_PIXELS, ppp);
        let profile_image = generated_picture(profile_size, profile_size, hue_for_index(PROFILE_INDEX));
        let profile = upload(ctx, "home_profile", &profile_image);

        let casi_banner = if options.scene == Scene::Casi {
            let image = generated_bright_picture(HERO_MAX_PIXELS.0, HERO_MAX_PIXELS.1);
            Some(upload(ctx, "home_casi_banner", &image))
        } else {
            None
        };

        Art {
            posters,
            continues,
            hero_bg,
            hero_logo,
            profile,
            casi_banner,
        }
    }
}

struct RowState {
    offset: f32,
    target: f32,
    animating: bool,
    pending: Option<f32>,
}

impl RowState {
    fn new(initial: f32) -> Self {
        RowState {
            offset: initial,
            target: initial,
            animating: false,
            pending: Some(initial),
        }
    }
}

fn row_state<'a>(
    rows: &'a mut HashMap<&'static str, RowState>,
    id: &'static str,
    initial: f32,
) -> &'a mut RowState {
    rows.entry(id).or_insert_with(|| RowState::new(initial))
}

fn draw_row(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut RowState,
    row_id: &'static str,
    title: &str,
    opens: bool,
    window_w: f32,
    content_w: f32,
    forced_edges: Option<RowEdges>,
    pad: f32,
    art: &Art,
    add_cards: impl FnOnce(&mut egui::Ui, &Art),
) {
    let edges = forced_edges.unwrap_or_else(|| row_edges(state.offset, content_w, window_w));
    let (_, slot) = ui.allocate_space(Vec2::new(window_w, theme::MIN_HIT));
    let header_rect = Rect::from_min_size(
        Pos2::new(slot.left() + pad, slot.top()),
        Vec2::new((window_w - 2.0 * pad).max(0.0), theme::MIN_HIT),
    );
    let header = {
        let mut header_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("preview_row_header", row_id))
                .max_rect(header_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        header_ui.spacing_mut().item_spacing = Vec2::ZERO;
        row_header(&mut header_ui, title, opens, edges)
    };

    if let Some(step) = header.step {
        let max_offset = (content_w - window_w).max(0.0);
        let target = match step {
            RowStep::Back => (state.offset - 0.8 * window_w).max(0.0),
            RowStep::Forward => (state.offset + 0.8 * window_w).min(max_offset),
        };
        let anim_id = egui::Id::new(("preview_row_anim", row_id));
        let _ = ctx.animate_value_with_time(anim_id, state.offset, 0.0);
        state.target = target;
        state.animating = true;
    }

    ui.add_space(theme::ROW_TITLE_GAP);

    let mut scroll = egui::ScrollArea::horizontal()
        .id_salt(("preview_row", row_id))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, true]);
    if state.animating {
        let anim_id = egui::Id::new(("preview_row_anim", row_id));
        let value = ctx.animate_value_with_time(anim_id, state.target, 0.2);
        if (value - state.target).abs() <= 0.01 {
            state.animating = false;
            state.offset = state.target;
        }
        scroll = scroll.horizontal_scroll_offset(value);
    } else if let Some(initial) = state.pending.take() {
        scroll = scroll.horizontal_scroll_offset(initial);
    }

    let out = scroll.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(pad);
            add_cards(ui, art);
            ui.add_space(pad);
        });
    });
    state.offset = out.state.offset.x;
}

fn draw_continue_card(
    ui: &mut egui::Ui,
    art: &Art,
    key: &str,
    title: &str,
    subtitle: &str,
    progress: Option<f32>,
) {
    match art.continues.get(key) {
        Some(texture) => {
            continue_card_texture(
                ui,
                theme::LANDSCAPE_W,
                texture,
                0.3,
                title,
                subtitle,
                progress,
            );
        }
        None => {
            continue_card_missing(ui, theme::LANDSCAPE_W, title, subtitle, progress);
        }
    }
}

fn draw_poster(ui: &mut egui::Ui, art: &Art, title: &Title, progress: Option<f32>) {
    let size = Vec2::new(theme::POSTER_W, theme::POSTER_H);
    match art.posters.get(title.id) {
        Some(texture) => {
            poster_card_texture(ui, size, texture, title.name, progress);
        }
        None => {
            missing_image_card(ui, size, title.name, None);
        }
    }
}

fn draw_home(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    art: &Art,
    rows: &mut HashMap<&'static str, RowState>,
    row_scroll: f32,
    pad: f32,
    window_w: f32,
    window_h: f32,
) {
    let hero_h = theme::hero_height(window_h);
    let hero_title = &TITLES[HERO_INDEX];
    hero(ui, hero_h, pad, art.hero_bg.as_ref().map_or(HeroPicture::None, HeroPicture::Cover), |ui| {
        let _ = ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), theme::BUTTON_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                primary_button(ui, "Riproduci", Some(Icon::Play));
                ui.add_space(10.0);
                secondary_button(ui, "Altre info", Some(Icon::Info));
            },
        );
        ui.add_space(20.0);
        let overview_rows = if hero_h >= 380.0 { 3 } else { 2 };
        hero_overview(ui, HERO_OVERVIEW, overview_rows);
        ui.add_space(10.0);
        hero_facts(ui, &["Film", "2024", "IMDb 8.4"]);
        ui.add_space(16.0);
        let name = hero_name(ui, hero_title.name, ui.available_width());
        let look = if art.hero_logo.is_some() {
            TitleLook::Logo
        } else {
            TitleLook::Name
        };
        let max_logo = Vec2::new(
            LOGO_MAX_X,
            (0.28 * hero_h).min(LOGO_MAX_Y),
        );
        title_logo::show_title(
            ui,
            name,
            &look,
            art.hero_logo.as_ref(),
            hero_title.name,
            max_logo,
        );
    });

    ui.add_space(theme::SECTION_GAP - 8.0);
    let content_w = 2.0 * pad
        + 5.0 * theme::LANDSCAPE_W
        + 4.0 * theme::CW_GAP;
    let state = row_state(rows, "home_continue", 0.0);
    draw_row(
        ui,
        ctx,
        state,
        "home_continue",
        "Continua a guardare",
        false,
        window_w,
        content_w,
        None,
        pad,
        art,
        |ui, art| {
            draw_continue_card(
                ui,
                art,
                "3581920",
                "The Last of Us",
                "S1 E4   22 min rimasti",
                Some(0.68),
            );
            ui.add_space(theme::CW_GAP);
            draw_continue_card(
                ui,
                art,
                "0903747",
                "Breaking Bad",
                "S4 E7   19 min rimasti",
                Some(0.35),
            );
            ui.add_space(theme::CW_GAP);
            draw_continue_card(
                ui,
                art,
                "7366338",
                "Chernobyl",
                "S1 E2   31 min rimasti",
                Some(0.82),
            );
            ui.add_space(theme::CW_GAP);
            draw_continue_card(
                ui,
                art,
                "0816692",
                "Interstellar",
                "Film   48 min rimasti",
                Some(0.72),
            );
            ui.add_space(theme::CW_GAP);
            continue_card_missing(
                ui,
                theme::LANDSCAPE_W,
                "Il cavaliere oscuro",
                "Film   1 h 10 min rimasti",
                Some(0.54),
            );
        },
    );

    ui.add_space(theme::SECTION_GAP);
    let content_w = 2.0 * pad
        + TITLES.len() as f32 * theme::POSTER_W
        + (TITLES.len() as f32 - 1.0) * theme::POSTER_GAP_DESKTOP;
    let state = row_state(rows, "home_film", row_scroll);
    draw_row(
        ui,
        ctx,
        state,
        "home_film",
        "Film in tendenza",
        true,
        window_w,
        content_w,
        None,
        pad,
        art,
        |ui, art| {
            for (index, title) in TITLES.iter().enumerate() {
                if index > 0 {
                    ui.add_space(theme::POSTER_GAP_DESKTOP);
                }
                let progress = if title.id == "0816692" {
                    Some(0.72)
                } else {
                    None
                };
                draw_poster(ui, art, title, progress);
            }
        },
    );

    ui.add_space(theme::SECTION_GAP);
    let mut content_w = 2.0 * pad;
    for rank in 1..=10usize {
        content_w += rank_width(rank, theme::POSTER_H) + theme::POSTER_W;
        if rank > 1 {
            content_w += theme::POSTER_GAP_DESKTOP;
        }
    }
    let state = row_state(rows, "home_top10", row_scroll);
    draw_row(
        ui,
        ctx,
        state,
        "home_top10",
        "Top 10 di oggi",
        true,
        window_w,
        content_w,
        None,
        pad,
        art,
        |ui, art| {
            let top10: Vec<&Title> = TITLES.iter().rev().take(10).collect();
            for (index, title) in top10.iter().enumerate() {
                let rank = index + 1;
                if index > 0 {
                    ui.add_space(theme::POSTER_GAP_DESKTOP);
                }
                rank_number(ui, rank, theme::POSTER_H);
                draw_poster(ui, art, title, None);
            }
        },
    );

    ui.add_space(theme::SECTION_GAP);
    let serie = [&TITLES[10], &TITLES[11], &TITLES[9]];
    let content_w = 2.0 * pad
        + serie.len() as f32 * theme::POSTER_W
        + (serie.len() as f32 - 1.0) * theme::POSTER_GAP_DESKTOP;
    let state = row_state(rows, "home_serie", 0.0);
    draw_row(
        ui,
        ctx,
        state,
        "home_serie",
        "Serie in tendenza",
        true,
        window_w,
        content_w,
        None,
        pad,
        art,
        |ui, art| {
            for (index, title) in serie.iter().enumerate() {
                if index > 0 {
                    ui.add_space(theme::POSTER_GAP_DESKTOP);
                }
                draw_poster(ui, art, title, None);
            }
        },
    );

    ui.add_space(48.0);
}

fn draw_casi(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    art: &Art,
    rows: &mut HashMap<&'static str, RowState>,
    pad: f32,
    window_w: f32,
) {
    let hero_h = theme::hero_height(760.0);
    hero(ui, hero_h, pad, art.casi_banner.as_ref().map_or(HeroPicture::None, HeroPicture::Cover), |ui| {
        let _ = ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), theme::BUTTON_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                primary_button(ui, "Riproduci", Some(Icon::Play));
                ui.add_space(10.0);
                secondary_button(ui, "Altre info", Some(Icon::Info));
            },
        );
        ui.add_space(20.0);
        let overview_rows = if hero_h >= 380.0 { 3 } else { 2 };
        hero_overview(ui, CASI_OVERVIEW, overview_rows);
        ui.add_space(10.0);
        hero_facts(ui, &["Serie", "2023"]);
        ui.add_space(16.0);
        let name = hero_name(ui, CASI_LONG_BANNER, ui.available_width());
        let max_logo = Vec2::new(LOGO_MAX_X, (0.28 * hero_h).min(LOGO_MAX_Y));
        title_logo::show_title(
            ui,
            name,
            &TitleLook::Name,
            None,
            CASI_LONG_BANNER,
            max_logo,
        );
    });

    ui.add_space(theme::SECTION_GAP - 8.0);
    let content_w = 2.0 * pad + 3.0 * theme::LANDSCAPE_W + 2.0 * theme::CW_GAP;
    let state = row_state(rows, "casi_continue", 0.0);
    draw_row(
        ui,
        ctx,
        state,
        "casi_continue",
        "Continua a guardare",
        false,
        window_w,
        content_w,
        None,
        pad,
        art,
        |ui, art| {
            match art.continues.get(CASI_LONG_KEY) {
                Some(texture) => {
                    continue_card_texture(
                        ui,
                        theme::LANDSCAPE_W,
                        texture,
                        0.3,
                        CASI_LONG_TITLE,
                        CASI_LONG_TITLE_SUBTITLE,
                        Some(0.97),
                    );
                }
                None => {
                    continue_card_missing(
                        ui,
                        theme::LANDSCAPE_W,
                        CASI_LONG_TITLE,
                        CASI_LONG_TITLE_SUBTITLE,
                        Some(0.97),
                    );
                }
            }
            ui.add_space(theme::CW_GAP);
            continue_card_missing(
                ui,
                theme::LANDSCAPE_W,
                "Breaking Bad",
                "S4 E7   19 min rimasti",
                Some(0.02),
            );
            ui.add_space(theme::CW_GAP);
            draw_continue_card(
                ui,
                art,
                "7366338",
                "Chernobyl",
                "S1 E2   31 min rimasti",
                Some(0.82),
            );
        },
    );

    ui.add_space(theme::SECTION_GAP);
    let content_w = 2.0 * pad + 4.0 * theme::POSTER_W + 3.0 * theme::POSTER_GAP_DESKTOP;
    let state = row_state(rows, "casi_novi", 0.0);
    draw_row(
        ui,
        ctx,
        state,
        "casi_novi",
        "Novità",
        true,
        window_w,
        content_w,
        None,
        pad,
        art,
        |ui, art| {
            draw_poster(ui, art, &TITLES[0], None);
            ui.add_space(theme::POSTER_GAP_DESKTOP);
            draw_poster(ui, art, &TITLES[1], None);
            ui.add_space(theme::POSTER_GAP_DESKTOP);
            missing_image_card(
                ui,
                Vec2::new(theme::POSTER_W, theme::POSTER_H),
                CASI_MISSING_TITLE,
                None,
            );
            ui.add_space(theme::POSTER_GAP_DESKTOP);
            draw_poster(ui, art, &TITLES[2], None);
        },
    );

    ui.add_space(theme::SECTION_GAP);
    let content_w = 2.0 * pad + 7.0 * theme::POSTER_W + 6.0 * theme::POSTER_GAP_DESKTOP;
    let state = row_state(rows, "casi_doc", 0.0);
    draw_row(
        ui,
        ctx,
        state,
        "casi_doc",
        "Documentari",
        true,
        window_w,
        content_w,
        Some(RowEdges {
            at_start: true,
            at_end: true,
        }),
        pad,
        art,
        |ui, _art| {
            for index in 0..7 {
                if index > 0 {
                    ui.add_space(theme::POSTER_GAP_DESKTOP);
                }
                loading_card(ui, Vec2::new(theme::POSTER_W, theme::POSTER_H));
            }
        },
    );

    ui.add_space(48.0);
}

struct PreviewApp {
    options: Options,
    art: Option<Art>,
    search: String,
    rows: HashMap<&'static str, RowState>,
    page_initialized: bool,
    start: Instant,
    frames: u64,
    screenshot_requested: bool,
    screenshot_done: bool,
    screenshot_ok: Arc<Mutex<Option<bool>>>,
}

impl PreviewApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        options: Options,
        screenshot_ok: Arc<Mutex<Option<bool>>>,
    ) -> Self {
        theme::load_fonts(&cc.egui_ctx);
        theme::apply_theme(&cc.egui_ctx);
        let search = match options.scene {
            Scene::Home => String::new(),
            Scene::Casi => "blade".to_owned(),
        };
        PreviewApp {
            options,
            art: None,
            search,
            rows: HashMap::new(),
            page_initialized: false,
            start: Instant::now(),
            frames: 0,
            screenshot_requested: false,
            screenshot_done: false,
            screenshot_ok,
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.options.screenshot.clone() {
            if !self.screenshot_done {
                let shot = ctx.input(|input| {
                    input.events.iter().find_map(|event| match event {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                });
                if let Some(image) = shot {
                    let ppp = ctx.pixels_per_point();
                    let (width, height) = (image.size[0] as u32, image.size[1] as u32);
                    let png = fixtures::encode_png_rgba(width, height, image.as_raw());
                    let mut ok = true;
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() {
                            if let Err(error) = std::fs::create_dir_all(parent) {
                                eprintln!(
                                    "home_preview: impossibile creare la cartella {}: {error}",
                                    parent.display()
                                );
                                ok = false;
                            }
                        }
                    }
                    if ok {
                        if let Err(error) = std::fs::write(&path, &png) {
                            eprintln!(
                                "home_preview: impossibile scrivere {}: {error}",
                                path.display()
                            );
                            ok = false;
                        }
                    }
                    println!("{width}x{height} pixels_per_point {ppp}");
                    let expected_width = self.options.size.0 * ppp;
                    let expected_height = self.options.size.1 * ppp;
                    if (width as f32 - expected_width).abs() > 1.0
                        || (height as f32 - expected_height).abs() > 1.0
                    {
                        eprintln!(
                            "home_preview: immagine {width}x{height}, attesa {}x{} (pixels_per_point {ppp}, tolleranza 1 px)",
                            expected_width.round(),
                            expected_height.round()
                        );
                        ok = false;
                    }
                    if let Ok(mut slot) = self.screenshot_ok.lock() {
                        *slot = Some(ok);
                    }
                    self.screenshot_done = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            if !self.screenshot_done {
                ctx.request_repaint();
                if !self.screenshot_requested
                    && self.frames >= 10
                    && self.start.elapsed() >= Duration::from_millis(1200)
                {
                    self.screenshot_requested = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                }
            }
        }
    }
}

fn is_pointer_event(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::PointerMoved(_)
            | egui::Event::MouseMoved(_)
            | egui::Event::PointerButton { .. }
            | egui::Event::PointerGone
            | egui::Event::MouseWheel { .. }
            | egui::Event::Touch { .. }
    )
}

impl eframe::App for PreviewApp {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if self.options.screenshot.is_some() {
            raw_input.events.retain(|event| !is_pointer_event(event));
        }
        if let Some(pos) = self.options.hover {
            raw_input.events.push(egui::Event::PointerMoved(pos));
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        if self.art.is_none() {
            self.art = Some(Art::load(ctx, &self.options));
        }
        self.handle_screenshot(ctx);
        if self.options.screenshot.is_some() && self.screenshot_done {
            return;
        }

        let screen = ctx.screen_rect();
        let window_w = screen.width();
        let window_h = screen.height();
        let pad = theme::page_padding(window_w);
        let scene = self.options.scene;
        let scroll = self.options.scroll;
        let row_scroll = self.options.row_scroll;
        let art = self.art.as_ref().expect("art loaded above");
        let search = &mut self.search;

        egui::TopBottomPanel::top("preview_top")
            .show_separator_line(false)
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let (active, update, loading, profile) = match scene {
                    Scene::Home => (
                        Some(0usize),
                        TopBarUpdate::Ready("1.4.0"),
                        false,
                        TopBarProfile::Picture(&art.profile, PROFILE_NAME),
                    ),
                    Scene::Casi => (
                        None,
                        TopBarUpdate::Running,
                        true,
                        TopBarProfile::Name(PROFILE_NAME_LONG),
                    ),
                };
                top_bar(
                    ui,
                    TopBar {
                        nav: &["Home", "Film", "Serie"],
                        active,
                        search: Some(search),
                        update,
                        settings: true,
                        profile,
                        loading,
                    },
                );
            });

        let page_initialized = self.page_initialized;
        let rows = &mut self.rows;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::BG))
            .show(ctx, |ui| {
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("preview_page")
                    .auto_shrink([false, false]);
                if !page_initialized {
                    area = area.vertical_scroll_offset(scroll);
                }
                area.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    match scene {
                        Scene::Home => draw_home(
                            ui, ctx, art, rows, row_scroll, pad, window_w, window_h,
                        ),
                        Scene::Casi => draw_casi(ui, ctx, art, rows, pad, window_w),
                    }
                });
            });
        self.page_initialized = true;
    }
}

fn main() {
    let options = parse_args();
    let screenshot_ok = Arc::new(Mutex::new(None));
    let shared_ok = screenshot_ok.clone();
    let is_screenshot = options.screenshot.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Anteprima Home")
        .with_inner_size([options.size.0, options.size.1]);
    if is_screenshot {
        viewport = viewport
            .with_decorations(false)
            .with_position(egui::pos2(0.0, 0.0));
    } else {
        viewport = viewport
            .with_resizable(true)
            .with_min_inner_size([900.0, 560.0]);
    }
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let result = eframe::run_native(
        "Anteprima Home",
        native_options,
        Box::new(move |cc| Ok(Box::new(PreviewApp::new(cc, options, shared_ok)))),
    );
    if let Err(error) = result {
        eprintln!("home_preview: errore finestra: {error}");
        std::process::exit(1);
    }
    let ok = screenshot_ok
        .lock()
        .ok()
        .and_then(|slot| *slot)
        .unwrap_or(true);
    if !ok {
        std::process::exit(1);
    }
}
