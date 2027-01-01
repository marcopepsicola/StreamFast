use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockHost, MockJellyfinServer, RecordedRequest, TmdbKeys, EPISODE_WITHOUT_IMAGE, MOVIE_IMAGES_404,
    MOVIE_NO_LOGO, MOVIE_WITH_THUMB, SERIES_NO_LOGO, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY,
};
use crate::posters::ImageKind;
use crate::tmdb::{TmdbKeyState, MISSING_NOTICE};
use crate::tmdb_search::{TmdbClient, TmdbHosts};
use crate::types::{CatalogItem, CatalogRef, Episode, EpisodeOf, Manifest, Season};

use super::*;

pub(super) fn fake_hosts(server: &MockJellyfinServer) -> TmdbHosts {
    let origin = server.images_origin().to_string();
    TmdbHosts {
        api: origin.clone(),
        images: origin,
    }
}

pub(super) fn present_key_state() -> TmdbKeyState {
    let body = serde_json::json!({
        "success": true,
        "data": {"userData": {
            "tmdbApiKey": MOCK_TMDB_API_KEY,
            "tmdbAccessToken": MOCK_TMDB_ACCESS_TOKEN,
        }}
    })
    .to_string();
    let state = crate::tmdb::from_user_answer(body.as_bytes());
    assert!(
        matches!(state, TmdbKeyState::Present(_)),
        "fixture must be Present"
    );
    state
}

pub(super) fn tmdb_client_for(server: &MockJellyfinServer, state: &TmdbKeyState) -> Arc<TmdbClient> {
    let TmdbKeyState::Present(key) = state else {
        panic!("fixture must be Present");
    };
    Arc::new(TmdbClient::new(fake_hosts(server), key.clone()))
}

pub(super) fn fallback_home_app(
    server: &MockJellyfinServer,
    catalogs: Vec<(&str, &str)>,
    rows: Vec<(&str, Vec<CatalogItem>)>,
) -> StreamFastApp {
    let mut app = make_home_app(catalogs, rows);
    app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
    app.tmdb_hosts = Some(fake_hosts(server));
    app.tmdb_key = present_key_state();
    app.tmdb_client = Some(tmdb_client_for(server, &app.tmdb_key));
    app
}

fn jellyfin_app(server: &MockJellyfinServer) -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    let cfg = server.default_config();
    app.base_url = cfg.base_url;
    app.uuid = cfg.uuid;
    app.password = cfg.password;
    app.active_profile_id = cfg.active_profile_id;
    app.profile_picked = true;
    app
}

pub(super) fn login_tmdb_app(server: &MockJellyfinServer, ctx: &egui::Context) -> StreamFastApp {
    let mut app = jellyfin_app(server);
    app.tmdb_hosts = Some(fake_hosts(server));
    app.connect(ctx);
    wait_login_ready(&mut app, ctx);
    app
}

pub(super) fn wait_login_ready(app: &mut StreamFastApp, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(ctx);
        if app.manifest.is_some()
            && !app.is_loading()
            && !app.profiles.is_empty()
            && (!app.resume_items.is_empty() || app.resume_error.is_some())
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "login did not finish: manifest={} loading={} profiles={} resume={}",
            app.manifest.is_some(),
            app.is_loading(),
            app.profiles.len(),
            app.resume_items.len()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn wait_key_state(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    mut ready: impl FnMut(&TmdbKeyState) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(ctx);
        if ready(&app.tmdb_key) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "tmdb key state did not arrive: {:?}",
            app.tmdb_key
        );
        thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn clear_home(app: &mut StreamFastApp) {
    app.catalog_queue.clear();
    app.catalog_rows.clear();
    app.page_titles = PageTitles::default();
    if let Some(m) = app.manifest.as_mut() {
        m.catalogs.clear();
    }
    app.resume_items.clear();
    app.resume_error = None;
    app.items_by_id.clear();
    app.selected_item_id = None;
    app.selected_episode_id = None;
    app.show_detail_modal = false;
    app.start_screen = None;
    app.images.clear();
}

pub(super) fn set_home_item(app: &mut StreamFastApp, item: CatalogItem) {
    clear_home(app);
    let items = vec![item.clone()];
    app.page_titles.add(&items);
    app.items_by_id.insert(item.id.clone(), item.clone());
    app.catalog_rows.insert("c0".into(), items);
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        catalogs: vec![CatalogRef {
            media_type: "movie".into(),
            id: "c0".into(),
            name: "Film".into(),
        }],
        search_catalogs: Vec::new(),
    });
    app.manifest_loading = false;
    app.nav = NavFilter::Home;
    app.view = View::Browse;
    app.show_detail_modal = false;
    app.selected_item_id = None;
}

pub(super) fn open_sheet(app: &mut StreamFastApp, item: &CatalogItem) {
    app.items_by_id.insert(item.id.clone(), item.clone());
    app.selected_item_id = Some(item.id.clone());
    app.show_detail_modal = true;
}

pub(super) fn run_draw_frame(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) -> egui::FullOutput {
    run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx))
}

#[derive(Clone, Debug)]
struct PaintedMesh {
    name: String,
    size: [usize; 2],
}

fn mesh_name(ctx: &egui::Context, id: egui::TextureId) -> String {
    ctx.tex_manager()
        .read()
        .meta(id)
        .map(|m| m.name.clone())
        .unwrap_or_default()
}

fn mesh_size(ctx: &egui::Context, id: egui::TextureId) -> [usize; 2] {
    ctx.tex_manager()
        .read()
        .meta(id)
        .map(|m| m.size)
        .unwrap_or([0, 0])
}

fn painted_meshes(out: &egui::FullOutput, ctx: &egui::Context) -> Vec<PaintedMesh> {
    fn walk(shape: &egui::epaint::Shape, ctx: &egui::Context, out: &mut Vec<PaintedMesh>) {
        match shape {
            egui::epaint::Shape::Mesh(m) => out.push(PaintedMesh {
                name: mesh_name(ctx, m.texture_id),
                size: mesh_size(ctx, m.texture_id),
            }),
            egui::epaint::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default() =>
            {
                out.push(PaintedMesh {
                    name: mesh_name(ctx, r.fill_texture_id),
                    size: mesh_size(ctx, r.fill_texture_id),
                })
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, ctx, out);
                }
            }
            _ => {}
        }
    }
    let mut meshes = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, ctx, &mut meshes);
    }
    meshes
}

fn mesh_named(out: &egui::FullOutput, ctx: &egui::Context, name: &str) -> Option<PaintedMesh> {
    painted_meshes(out, ctx)
        .into_iter()
        .find(|m| m.name == name)
}

fn pump_until_painted(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    names: &[&str],
) -> egui::FullOutput {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let out = run_draw_frame(app, ctx, size);
        let meshes = painted_meshes(&out, ctx);
        if names.iter().all(|name| meshes.iter().any(|m| m.name == *name)) {
            return out;
        }
        assert!(
            Instant::now() < deadline,
            "pictures {names:?} were not painted; painted: {:?}; wanted: {:?}; in_flight: {}; failed logos: {:?}",
            meshes.iter().map(|m| &m.name).collect::<Vec<_>>(),
            app.images.wanted(),
            app.images.in_flight(),
            app.images
                .wanted()
                .iter()
                .map(|j| (j.key.clone(), app.images.has_failed(j.key.kind, &j.key.id)))
                .collect::<Vec<_>>(),
        );
        thread::sleep(Duration::from_millis(10));
    }
}

pub(super) fn request_path(target: &str) -> &str {
    target.split('?').next().unwrap_or("")
}

pub(super) fn api_requests(server: &MockJellyfinServer) -> Vec<RecordedRequest> {
    server
        .requests()
        .into_iter()
        .filter(|r| request_path(&r.target).starts_with("/3/"))
        .collect()
}

fn api_image_requests(server: &MockJellyfinServer) -> Vec<RecordedRequest> {
    server
        .requests()
        .into_iter()
        .filter(|r| request_path(&r.target).starts_with("/t/p/"))
        .collect()
}

fn series_ids_requests(server: &MockJellyfinServer) -> Vec<RecordedRequest> {
    server
        .requests()
        .into_iter()
        .filter(|r| r.target.contains("Fields=ProviderIds"))
        .collect()
}

fn image_targets(server: &MockJellyfinServer) -> Vec<String> {
    api_image_requests(server)
        .into_iter()
        .map(|r| r.target)
        .collect()
}

fn sorted_image_targets(server: &MockJellyfinServer) -> Vec<String> {
    let mut targets = image_targets(server);
    targets.sort();
    targets
}

fn wanted_urls_for(app: &StreamFastApp, kind: ImageKind, id: &str) -> Vec<String> {
    app.images
        .wanted()
        .iter()
        .find(|job| job.key.kind == kind && job.key.id == id)
        .map(|job| job.urls.clone())
        .unwrap_or_default()
}

fn expected_still_file(id: &str) -> String {
    let mut h: u64 = 0x517c_c1b7_2722_0a95;
    for &b in id.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    format!("still_{:02}.png", (h % 4) as usize)
}

#[test]
fn test_1_banner_sheet_and_resume_pictures_come_from_tmdb() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1000.0, 760.0);
    let origin = server.images_origin().to_string();
    let tmdb_logo = format!("{origin}/t/p/w500/logo_00.png");
    let tmdb_backdrop = format!("{origin}/t/p/w1280/backdrop_04.png");

    // Banner: film with three TMDB logos and a backdrop on TMDB, none on the item.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let hero = CatalogItem {
            id: MOVIE_NO_LOGO.into(),
            media_type: "movie".into(),
            name: "Il Viaggio verso Selvaluna".into(),
            tmdb_id: Some("500004".into()),
            imdb_id: Some("tt70000004".into()),
            ..Default::default()
        };
        let mut app = fallback_home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![hero.clone()])],
        );
        let logo_name = format!("logo_{}", hero.id);
        let bd_name = format!("bd_{}", hero.id);
        let out = pump_until_painted(&mut app, &ctx, size, &[&logo_name, &bd_name]);
        assert_eq!(
            mesh_named(&out, &ctx, &logo_name).unwrap().size,
            [360, 50],
            "logo texture size"
        );
        assert_eq!(
            mesh_named(&out, &ctx, &bd_name).unwrap().size,
            [960, 540],
            "backdrop texture size"
        );
        let apis = api_requests(&server);
        assert_eq!(apis.len(), 1, "one images request: {apis:?}");
        assert_eq!(
            apis[0].target,
            "/3/movie/500004/images?include_image_language=it,en,null"
        );
        let images = sorted_image_targets(&server);
        assert_eq!(
            images,
            vec![
                "/t/p/w1280/backdrop_04.png".to_string(),
                "/t/p/w500/logo_00.png".to_string()
            ]
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Logo, &hero.id),
            vec![tmdb_logo.clone()]
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Backdrop, &hero.id),
            vec![tmdb_backdrop.clone()]
        );
    }

    // Sheet: wide picture and logo from TMDB.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let item = CatalogItem {
            id: MOVIE_NO_LOGO.into(),
            media_type: "movie".into(),
            name: "Il Viaggio verso Selvaluna".into(),
            tmdb_id: Some("500004".into()),
            imdb_id: Some("tt70000004".into()),
            ..Default::default()
        };
        let mut app = fallback_home_app(&server, vec![], vec![]);
        open_sheet(&mut app, &item);
        let logo_name = format!("logo_{}", item.id);
        let bd_name = format!("bd_{}", item.id);
        let out = pump_until_painted(&mut app, &ctx, size, &[&logo_name, &bd_name]);
        assert_eq!(mesh_named(&out, &ctx, &logo_name).unwrap().size, [360, 50]);
        assert_eq!(mesh_named(&out, &ctx, &bd_name).unwrap().size, [960, 540]);
        assert!(mesh_named(&out, &ctx, &format!("poster_{}", item.id)).is_none());
        let apis = api_requests(&server);
        assert_eq!(apis.len(), 1);
        assert_eq!(
            apis[0].target,
            "/3/movie/500004/images?include_image_language=it,en,null"
        );
        assert_eq!(
            sorted_image_targets(&server),
            vec![
                "/t/p/w1280/backdrop_04.png".to_string(),
                "/t/p/w500/logo_00.png".to_string()
            ]
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Logo, &item.id),
            vec![tmdb_logo.clone()]
        );
    }

    // Continua a guardare: the wide picture comes from TMDB.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let item = CatalogItem {
            id: "resume_title".into(),
            media_type: "movie".into(),
            name: "Titolo in Continua".into(),
            tmdb_id: Some("500004".into()),
            ..Default::default()
        };
        let mut app = fallback_home_app(&server, vec![], vec![]);
        app.resume_items = vec![item.clone()];
        let land_name = format!("land_{}", item.id);
        let out = pump_until_painted(&mut app, &ctx, size, &[&land_name]);
        assert_eq!(mesh_named(&out, &ctx, &land_name).unwrap().size, [640, 360]);
        let apis = api_requests(&server);
        assert_eq!(apis.len(), 1);
        assert_eq!(
            apis[0].target,
            "/3/movie/500004/images?include_image_language=it,en,null"
        );
        assert_eq!(
            sorted_image_targets(&server),
            vec!["/t/p/w1280/backdrop_04.png".to_string()]
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Landscape, &item.id),
            vec![tmdb_backdrop.clone()]
        );
    }
}

#[test]
fn test_1_episode_still_and_series_ids_requested_once() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1000.0, 760.0);
    let origin = server.images_origin().to_string();
    let still_file = expected_still_file(EPISODE_WITHOUT_IMAGE);
    let still_url = format!("{origin}/t/p/w300/{still_file}");

    // Episode row in the sheet: the still comes from TMDB, the series ids asked once.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let base = server.base_url().to_string();
        let series = CatalogItem {
            id: SERIES_NO_LOGO.into(),
            media_type: "series".into(),
            name: "I Segreti di Villa Rosaspina".into(),
            ..Default::default()
        };
        let mut app = fallback_home_app(&server, vec![], vec![]);
        app.items_by_id.insert(series.id.clone(), series.clone());
        app.selected_item_id = Some(series.id.clone());
        app.show_detail_modal = true;
        app.seasons = vec![Season {
            id: "sea1".into(),
            number: 1,
            name: "Stagione 1".into(),
        }];
        app.selected_season_idx = 0;
        app.selected_season_id = Some("sea1".into());
        app.episodes = vec![Episode {
            id: EPISODE_WITHOUT_IMAGE.into(),
            season_number: 1,
            episode_number: 3,
            name: "La Porta Chiusa".into(),
            description: None,
            runtime_minutes: Some(50),
            image_url: Some(format!(
                "{base}/Items/{EPISODE_WITHOUT_IMAGE}/Images/Primary?maxWidth=360&quality=75"
            )),
            premiere_date: None,
        }];
        let ep_name = format!("ep_{EPISODE_WITHOUT_IMAGE}");
        let out = pump_until_painted(&mut app, &ctx, size, &[&ep_name]);
        assert_eq!(mesh_named(&out, &ctx, &ep_name).unwrap().size, [360, 203]);
        let ids = series_ids_requests(&server);
        assert_eq!(ids.len(), 1, "series ids requested once: {ids:?}");
        let ids_target = &ids[0].target;
        assert!(
            ids_target.starts_with("/jellyfin/Users/")
                && ids_target.ends_with(&format!("/Items/{SERIES_NO_LOGO}?Fields=ProviderIds")),
            "unexpected series ids request: {ids_target}"
        );
        let apis = api_requests(&server);
        assert_eq!(apis.len(), 1, "only the still question: {apis:?}");
        assert_eq!(
            apis[0].target,
            "/3/tv/500025/season/1/episode/3/images?include_image_language=it,en,null"
        );
        let images = sorted_image_targets(&server);
        assert_eq!(images, vec![format!("/t/p/w300/{still_file}")]);
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Episode, EPISODE_WITHOUT_IMAGE),
            vec![still_url.clone()]
        );
    }

    // Resume card of an episode: series ids known from the item in memory, no instance request.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let series = CatalogItem {
            id: SERIES_NO_LOGO.into(),
            media_type: "series".into(),
            name: "I Segreti di Villa Rosaspina".into(),
            tmdb_id: Some("500025".into()),
            ..Default::default()
        };
        let item = CatalogItem {
            id: "resume_ep".into(),
            media_type: "movie".into(),
            name: "I Segreti di Villa Rosaspina · S1E3".into(),
            episode_of: Some(EpisodeOf {
                series_id: SERIES_NO_LOGO.into(),
                season: Some(1),
                number: Some(3),
            }),
            ..Default::default()
        };
        let mut app = fallback_home_app(&server, vec![], vec![]);
        app.items_by_id.insert(series.id.clone(), series);
        app.resume_items = vec![item.clone()];
        let land_name = format!("land_{}", item.id);
        let out = pump_until_painted(&mut app, &ctx, size, &[&land_name]);
        assert_eq!(mesh_named(&out, &ctx, &land_name).unwrap().size, [360, 203]);
        assert!(series_ids_requests(&server).is_empty());
        let apis = api_requests(&server);
        assert_eq!(apis.len(), 1);
        assert_eq!(
            apis[0].target,
            "/3/tv/500025/season/1/episode/3/images?include_image_language=it,en,null"
        );
        assert_eq!(
            sorted_image_targets(&server),
            vec![format!("/t/p/w300/{still_file}")]
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Landscape, &item.id),
            vec![still_url.clone()]
        );
    }

    // Episode with no SeriesId and no known ids asks nothing and resolves to nothing.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let item = CatalogItem {
            id: "episode_no_series".into(),
            media_type: "movie".into(),
            name: "Episodio Sconosciuto".into(),
            episode_of: Some(EpisodeOf {
                series_id: String::new(),
                season: Some(1),
                number: Some(3),
            }),
            ..Default::default()
        };
        let mut app = fallback_home_app(&server, vec![], vec![]);
        app.resume_items = vec![item.clone()];
        for _ in 0..8 {
            let _ = run_draw_frame(&mut app, &ctx, size);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(api_requests(&server).is_empty());
        assert!(series_ids_requests(&server).is_empty());
        assert!(app.images.cannot_come(ImageKind::Landscape, &item.id, &[]));
    }
}

#[test]
fn test_2_instance_picture_ok_no_tmdb_request_and_404_asks_tmdb() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1000.0, 760.0);
    let base = server.base_url().to_string();

    // Instance backdrop and logo load fine: never ask TMDB.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let hero = CatalogItem {
            id: "instance_ok".into(),
            media_type: "movie".into(),
            name: "Con Immagini Istantanee".into(),
            backdrop: Some(format!(
                "{base}/Items/{}/Images/Backdrop/0?maxWidth=960&quality=85",
                "a1000000000000000000000000000001"
            )),
            logo: Some(format!(
                "{base}/Items/{}/Images/Logo?maxWidth=500&quality=90",
                "a1000000000000000000000000000001"
            )),
            tmdb_id: Some("500000".into()),
            ..Default::default()
        };
        let mut app = fallback_home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![hero.clone()])],
        );
        let logo_name = format!("logo_{}", hero.id);
        let bd_name = format!("bd_{}", hero.id);
        let _ = pump_until_painted(&mut app, &ctx, size, &[&logo_name, &bd_name]);
        assert!(
            api_requests(&server).is_empty(),
            "TMDB asked with an instance picture: {:?}",
            api_requests(&server)
                .iter()
                .map(|r| &r.target)
                .collect::<Vec<_>>()
        );
    }

    // Instance addresses that answer 404: TMDB is asked and its pictures come.
    {
        server.clear_requests();
        let ctx = egui::Context::default();
        let origin = server.images_origin().to_string();
        let hero = CatalogItem {
            id: MOVIE_IMAGES_404.into(),
            media_type: "movie".into(),
            name: "Il Ponte di Cristalsera".into(),
            backdrop: Some(format!(
                "{base}/Items/{MOVIE_IMAGES_404}/Images/Backdrop/0?maxWidth=960&quality=85"
            )),
            logo: Some(format!(
                "{base}/Items/{MOVIE_IMAGES_404}/Images/Logo?maxWidth=500&quality=90"
            )),
            tmdb_id: Some("500008".into()),
            imdb_id: Some("tt70000008".into()),
            ..Default::default()
        };
        let mut app = fallback_home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![hero.clone()])],
        );
        let logo_name = format!("logo_{}", hero.id);
        let bd_name = format!("bd_{}", hero.id);
        let out = pump_until_painted(&mut app, &ctx, size, &[&logo_name, &bd_name]);
        assert_eq!(mesh_named(&out, &ctx, &logo_name).unwrap().size, [360, 50]);
        assert_eq!(mesh_named(&out, &ctx, &bd_name).unwrap().size, [960, 540]);
        let apis = api_requests(&server);
        let apis_tmdb = {
            let mut list: Vec<&str> = apis
                .iter()
                .map(|r| request_path(&r.target))
                .filter(|p| p.starts_with("/3/movie/"))
                .collect();
            list.sort();
            list.dedup();
            list
        };
        assert!(
            apis_tmdb.iter().any(|p| *p == "/3/movie/500008/images"),
            "TMDB was not asked after 404: {:?}",
            apis_tmdb
        );
        let tmdb_logo = format!("{origin}/t/p/w500/logo_00.png");
        let tmdb_backdrop = format!("{origin}/t/p/w1280/backdrop_02.png");
        let images = image_targets(&server);
        assert!(
            images.contains(&"/t/p/w500/logo_00.png".to_string()),
            "TMDB logo not fetched: {images:?}"
        );
        assert!(
            images.contains(&"/t/p/w1280/backdrop_02.png".to_string()),
            "TMDB backdrop not fetched: {images:?}"
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Backdrop, &hero.id),
            vec![tmdb_backdrop]
        );
        assert_eq!(
            wanted_urls_for(&app, ImageKind::Logo, &hero.id),
            vec![tmdb_logo]
        );
    }
}

#[test]
fn test_3_no_search_without_key_without_hosts_or_before_key_read() {
    let size = Vec2::new(1000.0, 760.0);

    // Keys None on the instance: no /3/ and no series-ids request; poster fallback as before.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_keys(TmdbKeys::None);
        let ctx = egui::Context::default();
        let base = server.base_url().to_string();
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| *s == TmdbKeyState::Missing);
        clear_home(&mut app);
        server.clear_requests();
        let series = CatalogItem {
            id: SERIES_NO_LOGO.into(),
            media_type: "series".into(),
            name: "I Segreti di Villa Rosaspina".into(),
            poster: Some(format!(
                "{base}/Items/{SERIES_NO_LOGO}/Images/Primary?maxWidth=500&quality=78"
            )),
            ..Default::default()
        };
        app.items_by_id.insert(series.id.clone(), series.clone());
        app.selected_item_id = Some(series.id.clone());
        app.show_detail_modal = true;
        app.seasons = vec![Season {
            id: "sea1".into(),
            number: 1,
            name: "Stagione 1".into(),
        }];
        app.selected_season_id = Some("sea1".into());
        app.episodes = vec![Episode {
            id: EPISODE_WITHOUT_IMAGE.into(),
            season_number: 1,
            episode_number: 3,
            name: "La Porta Chiusa".into(),
            description: None,
            runtime_minutes: None,
            image_url: None,
            premiere_date: None,
        }];
        let poster_name = format!("poster_{}", series.id);
        let _out = pump_until_painted(&mut app, &ctx, size, &[&poster_name]);
        for _ in 0..10 {
            let _ = run_draw_frame(&mut app, &ctx, size);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(api_requests(&server).is_empty());
        assert!(series_ids_requests(&server).is_empty());
    }

    // Hosts None even with a key present: no search at all.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_keys(TmdbKeys::Both);
        let ctx = egui::Context::default();
        let base = server.base_url().to_string();
        let mut app = jellyfin_app(&server);
        app.connect(&ctx);
        wait_login_ready(&mut app, &ctx);
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
        assert!(app.tmdb_client.is_none(), "client built without hosts");
        clear_home(&mut app);
        server.clear_requests();
        let item = CatalogItem {
            id: "no_hosts_title".into(),
            media_type: "movie".into(),
            name: "Senza Host".into(),
            poster: Some(format!(
                "{base}/Items/{MOVIE_NO_LOGO}/Images/Primary?maxWidth=500&quality=78"
            )),
            tmdb_id: Some("500004".into()),
            imdb_id: Some("tt70000004".into()),
            ..Default::default()
        };
        app.items_by_id.insert(item.id.clone(), item.clone());
        app.selected_item_id = Some(item.id.clone());
        app.show_detail_modal = true;
        let poster_name = format!("poster_{}", item.id);
        let _ = pump_until_painted(&mut app, &ctx, size, &[&poster_name]);
        for _ in 0..10 {
            let _ = run_draw_frame(&mut app, &ctx, size);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(api_requests(&server).is_empty());
        assert!(series_ids_requests(&server).is_empty());
    }

    // Key not read yet (NotRead, no client): no requests, pictures as before.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let ctx = egui::Context::default();
        let base = server.base_url().to_string();
        let series = CatalogItem {
            id: SERIES_NO_LOGO.into(),
            media_type: "series".into(),
            name: "I Segreti di Villa Rosaspina".into(),
            poster: Some(format!(
                "{base}/Items/{SERIES_NO_LOGO}/Images/Primary?maxWidth=500&quality=78"
            )),
            ..Default::default()
        };
        let mut app = make_home_app(vec![], vec![]);
        app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
        app.tmdb_hosts = Some(fake_hosts(&server));
        app.tmdb_key = TmdbKeyState::NotRead;
        app.tmdb_client = None;
        app.items_by_id.insert(series.id.clone(), series.clone());
        app.selected_item_id = Some(series.id.clone());
        app.show_detail_modal = true;
        app.seasons = vec![Season {
            id: "sea1".into(),
            number: 1,
            name: "Stagione 1".into(),
        }];
        app.selected_season_id = Some("sea1".into());
        app.episodes = vec![Episode {
            id: EPISODE_WITHOUT_IMAGE.into(),
            season_number: 1,
            episode_number: 3,
            name: "La Porta Chiusa".into(),
            description: None,
            runtime_minutes: None,
            image_url: None,
            premiere_date: None,
        }];
        server.clear_requests();
        let poster_name = format!("poster_{}", series.id);
        let _ = pump_until_painted(&mut app, &ctx, size, &[&poster_name]);
        for _ in 0..10 {
            let _ = run_draw_frame(&mut app, &ctx, size);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(api_requests(&server).is_empty());
        assert!(series_ids_requests(&server).is_empty());
    }
}

#[test]
fn test_4_scrolled_home_asks_tmdb_only_for_banner_and_resume_titles() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 900.0);

    let hero = CatalogItem {
        id: MOVIE_NO_LOGO.into(),
        media_type: "movie".into(),
        name: "Eroe Senza Immagini".into(),
        tmdb_id: Some("500004".into()),
        ..Default::default()
    };
    let resume = CatalogItem {
        id: "resume_title".into(),
        media_type: "movie".into(),
        name: "Titolo in Continua".into(),
        tmdb_id: Some("500005".into()),
        ..Default::default()
    };
    let today_text = crate::tmdb_titles::today();
    let this_year = today_text[..4].to_string();
    let base = server.base_url().to_string();
    let row_poster = format!(
        "{base}/Items/{MOVIE_NO_LOGO}/Images/Primary?maxWidth=500&quality=78"
    );
    let mut row_items = Vec::new();
    row_items.push(hero.clone());
    for j in 0..19 {
        row_items.push(CatalogItem {
            id: format!("row0_{j:02}"),
            media_type: "movie".into(),
            name: format!("Riga Zero {j}"),
            tmdb_id: Some(format!("6000{j:02}")),
            release_info: Some(this_year.clone()),
            poster: Some(row_poster.clone()),
            ..Default::default()
        });
    }
    let mut row1 = Vec::new();
    for j in 0..20 {
        row1.push(CatalogItem {
            id: format!("row1_{j:02}"),
            media_type: "movie".into(),
            name: format!("Riga Uno {j}"),
            tmdb_id: Some(format!("6100{j:02}")),
            release_info: Some(this_year.clone()),
            poster: Some(row_poster.clone()),
            ..Default::default()
        });
    }
    let mut row2 = Vec::new();
    for j in 0..20 {
        row2.push(CatalogItem {
            id: format!("row2_{j:02}"),
            media_type: "movie".into(),
            name: format!("Riga Due {j}"),
            tmdb_id: Some(format!("6200{j:02}")),
            release_info: Some(this_year.clone()),
            poster: Some(row_poster.clone()),
            ..Default::default()
        });
    }
    let mut app = fallback_home_app(
        &server,
        vec![("c0", "Film 1"), ("c1", "Film 2"), ("c2", "Film 3")],
        vec![("c0", row_items), ("c1", row1), ("c2", row2)],
    );
    app.resume_items = vec![resume.clone()];

    let _ = run_draw_frame(&mut app, &ctx, size);
    for _ in 0..3 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(10));
    }
    let _ = run_frame(
        &ctx,
        size,
        vec![
            egui::Event::PointerMoved(Pos2::new(500.0, 450.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100000.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
        |ctx| app.draw_frame(ctx),
    );
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let scroll_started = Instant::now();
    let mut in_view_posters: Vec<String> = Vec::new();
    while scroll_started.elapsed() < Duration::from_millis(1500) {
        let out = run_draw_frame(&mut app, &ctx, size);
        let ids = super::image_timing::in_view_texture_ids(&out, screen);
        for id in ids {
            let name = super::image_timing::texture_name(&ctx, id);
            if let Some(item_id) = name.strip_prefix("poster_") {
                if !in_view_posters.iter().any(|seen| seen == item_id) {
                    in_view_posters.push(item_id.to_string());
                }
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    let apis = api_requests(&server);
    let mut paths: Vec<String> = apis
        .iter()
        .map(|r| request_path(&r.target).to_string())
        .filter(|path| path.ends_with("/images"))
        .collect();
    paths.sort();
    paths.dedup();
    assert_eq!(
        paths,
        vec![
            "/3/movie/500004/images".to_string(),
            "/3/movie/500005/images".to_string(),
        ],
        "TMDB asked for catalog row titles"
    );
    for path in &paths {
        assert_eq!(
            apis.iter()
                .filter(|r| request_path(&r.target) == path.as_str())
                .count(),
            1,
            "asked more than once: {path}"
        );
    }
    let mut all_items: Vec<CatalogItem> = app
        .catalog_rows
        .values()
        .flat_map(|items| items.iter().cloned())
        .collect();
    all_items.extend(app.resume_items.iter().cloned());
    let mut facts = Vec::new();
    let mut trends: Vec<String> = Vec::new();
    for request in &apis {
        let path = request_path(&request.target).to_string();
        if path.ends_with("/images") {
            continue;
        }
        if super::label_facts::is_trending_path(&path) {
            assert!(
                !trends.contains(&path),
                "the trending ranking was asked more than once: {path}"
            );
            trends.push(path);
            continue;
        }
        assert!(
            super::label_facts::is_facts_path(&path),
            "unexpected TMDB path: {path}"
        );
        facts.push(path.clone());
        let key = path.rsplit('/').next().unwrap_or("");
        let owner = all_items
            .iter()
            .find(|item| {
                item.tmdb_id.as_deref() == Some(key) || item.imdb_id.as_deref() == Some(key)
            })
            .unwrap_or_else(|| panic!("facts request without a title: {path}"));
        assert!(
            in_view_posters.iter().any(|id| id == &owner.id),
            "facts asked for {}, whose poster was not in view: {in_view_posters:?}",
            owner.name
        );
    }
    trends.sort();
    assert_eq!(
        trends,
        vec![
            "/3/trending/movie/week".to_string(),
            "/3/trending/tv/week".to_string()
        ],
        "the trending pair is one request each for the posters in view"
    );
    assert!(!facts.is_empty(), "no facts request for the posters in view");
    assert!(
        !app.images
            .wanted()
            .iter()
            .any(|job| job.key.id == hero.id
                && matches!(job.key.kind, ImageKind::Backdrop | ImageKind::Logo)),
        "banner still wanted after scrolling away: {:?}",
        app.images.wanted()
    );
    assert!(apis.iter().all(|r| r.host == MockHost::Images));
}

#[test]
fn test_5_each_title_images_asked_once_per_session() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::Both);
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 760.0);
    let found = CatalogItem {
        id: "found_title".into(),
        media_type: "movie".into(),
        name: "Titolo Trovato".into(),
        tmdb_id: Some("500004".into()),
        ..Default::default()
    };
    let nothing = CatalogItem {
        id: "nothing_title".into(),
        media_type: "movie".into(),
        name: "Titolo Vuoto".into(),
        tmdb_id: Some("500007".into()),
        ..Default::default()
    };
    let mut app = login_tmdb_app(&server, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));

    let count_path = |server: &MockJellyfinServer, path: &str| {
        api_requests(server)
            .iter()
            .filter(|r| request_path(&r.target) == path)
            .count()
    };

    // Found title: one images question, then closed, reopened and many frames.
    set_home_item(&mut app, found.clone());
    app.show_detail_modal = true;
    app.selected_item_id = Some(found.id.clone());
    let found_path = "/3/movie/500004/images";
    let _ = pump_until_painted(
        &mut app,
        &ctx,
        size,
        &[&format!("bd_{}", found.id), &format!("logo_{}", found.id)],
    );
    assert_eq!(count_path(&server, found_path), 1);
    app.show_detail_modal = false;
    app.selected_item_id = None;
    for _ in 0..10 {
        let _ = run_draw_frame(&mut app, &ctx, size);
    }
    app.show_detail_modal = true;
    app.selected_item_id = Some(found.id.clone());
    for _ in 0..20 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(count_path(&server, found_path), 1);

    // Nothing title: one images question, then closed, reopened and many frames.
    set_home_item(&mut app, nothing.clone());
    app.show_detail_modal = true;
    app.selected_item_id = Some(nothing.id.clone());
    let nothing_path = "/3/movie/500007/images";
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, size);
        if app.images.cannot_come(ImageKind::Logo, &nothing.id, &[])
            && app.images.cannot_come(ImageKind::Backdrop, &nothing.id, &[])
        {
            break;
        }
        assert!(Instant::now() < deadline, "nothing title not answered");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count_path(&server, nothing_path), 1);
    app.show_detail_modal = false;
    app.selected_item_id = None;
    for _ in 0..20 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(5));
    }
    app.show_detail_modal = true;
    app.selected_item_id = Some(nothing.id.clone());
    for _ in 0..20 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(count_path(&server, nothing_path), 1);

    // A second connect keeps the answers of the session.
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    set_home_item(&mut app, found.clone());
    app.show_detail_modal = true;
    app.selected_item_id = Some(found.id.clone());
    let out = pump_until_painted(
        &mut app,
        &ctx,
        size,
        &[&format!("bd_{}", found.id), &format!("logo_{}", found.id)],
    );
    assert!(mesh_named(&out, &ctx, &format!("bd_{}", found.id)).is_some());
    assert_eq!(count_path(&server, found_path), 1);
    set_home_item(&mut app, nothing.clone());
    app.show_detail_modal = true;
    app.selected_item_id = Some(nothing.id.clone());
    for _ in 0..20 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(count_path(&server, nothing_path), 1);
}

#[test]
fn test_6_rate_limit_pause_keeps_ui_still_and_pictures_come_when_over() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_limited(true);
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 760.0);
    let mut app = login_tmdb_app(&server, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    clear_home(&mut app);
    let base = server.base_url().to_string();
    let item = CatalogItem {
        id: MOVIE_NO_LOGO.into(),
        media_type: "movie".into(),
        name: "Il Viaggio verso Selvaluna".into(),
        poster: Some(format!(
            "{base}/Items/{MOVIE_NO_LOGO}/Images/Primary?maxWidth=500&quality=78"
        )),
        tmdb_id: Some("500004".into()),
        imdb_id: Some("tt70000004".into()),
        ..Default::default()
    };
    open_sheet(&mut app, &item);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, size);
        if app.tmdb_searches.paused_for(Instant::now()).is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "429 pause was not set");
        thread::sleep(Duration::from_millis(10));
    }
    let during = api_requests(&server).len();
    assert_eq!(
        during,
        1,
        "requests before the pause: {:?}",
        api_requests(&server)
            .iter()
            .map(|r| &r.target)
            .collect::<Vec<_>>()
    );
    let mut last_out = run_draw_frame(&mut app, &ctx, size);
    for _ in 0..30 {
        last_out = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        api_requests(&server).len(),
        1,
        "more /3/ requests during the pause"
    );
    assert!(app.notice.is_none());
    assert!(app.info_notice.is_none());
    assert!(app.error_text.is_none());
    let texts = painted_texts(&last_out);
    assert!(
        texts.iter().any(|t| t == &item.name),
        "title not written during the pause: {texts:?}"
    );
    assert!(
        mesh_named(&last_out, &ctx, &format!("poster_{}", item.id)).is_some(),
        "poster not shown during the pause"
    );

    server.set_tmdb_limited(false);
    app.tmdb_searches.clear_pause();
    let bd_name = format!("bd_{}", item.id);
    let logo_name = format!("logo_{}", item.id);
    let out = pump_until_painted(&mut app, &ctx, size, &[&bd_name, &logo_name]);
    assert_eq!(mesh_named(&out, &ctx, &bd_name).unwrap().size, [960, 540]);
    assert_eq!(mesh_named(&out, &ctx, &logo_name).unwrap().size, [360, 50]);
    let images = image_targets(&server);
    assert!(images.contains(&"/t/p/w500/logo_00.png".to_string()));
    assert!(images.contains(&"/t/p/w1280/backdrop_04.png".to_string()));
    assert!(app.notice.is_none());
    assert!(app.info_notice.is_none());
    assert!(app.error_text.is_none());
}

#[test]
fn test_7_rejected_key_shows_state_text_and_stops_requests() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_rejects(true);
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 760.0);
    let mut app = login_tmdb_app(&server, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    clear_home(&mut app);
    let item = CatalogItem {
        id: "rejected_title".into(),
        media_type: "movie".into(),
        name: "Titolo Rifiutato".into(),
        tmdb_id: Some("500004".into()),
        ..Default::default()
    };
    open_sheet(&mut app, &item);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, size);
        if app.tmdb_key == TmdbKeyState::Rejected {
            break;
        }
        assert!(Instant::now() < deadline, "key was not rejected");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(app.tmdb_client.is_none(), "client kept after rejection");
    let requests = api_requests(&server).len();
    assert!(requests >= 1, "no /3/ request was made");
    let mut last_out = run_draw_frame(&mut app, &ctx, size);
    for _ in 0..30 {
        last_out = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        api_requests(&server).len(),
        requests,
        "requests continued after rejection"
    );
    assert!(app.notice.is_none());
    assert!(app.info_notice.is_none());
    assert!(!app.tmdb_notice_shown);
    assert!(app.error_text.is_none());
    assert!(!painted_texts(&last_out)
        .iter()
        .any(|t| t == MISSING_NOTICE));

    app.show_detail_modal = false;
    app.show_settings_modal = true;
    app.settings_tab = 7;
    let out = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    let expected = "Chiave TMDB: trovata nella tua istanza, ma TMDB l'ha rifiutata. Controllala nella configurazione della tua istanza.";
    assert_eq!(crate::tmdb::state_text(&app.tmdb_key), expected);
    assert!(
        painted_texts(&out).iter().any(|t| t == expected),
        "rejected state text not painted"
    );
    assert!(!painted_texts(&out).iter().any(|t| t == MISSING_NOTICE));
}

/// Waits for pictures and saves in progress: each writes a temporary file that disappears while
/// the folder is read.
pub(super) fn wait_saves_end(app: &mut StreamFastApp, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.images.in_flight() > 0 || app.catalogs_saver.is_some() || app.titles_saver.is_some()
    {
        app.process_messages(ctx);
        assert!(Instant::now() < deadline, "a save never ended");
        thread::sleep(Duration::from_millis(5));
    }
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).expect("read temp dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
}

fn assert_no_secret(label: &str, text: &str) {
    assert!(
        !text.contains(MOCK_TMDB_API_KEY),
        "{label} leaks the TMDB API key"
    );
    assert!(
        !text.contains(MOCK_TMDB_ACCESS_TOKEN),
        "{label} leaks the TMDB access token"
    );
}

fn assert_no_secret_everywhere(
    label: &str,
    dir: &Path,
    app: &StreamFastApp,
    out: &egui::FullOutput,
) {
    for path in files_under(dir) {
        let bytes = std::fs::read(&path).expect("read temp file");
        let text = String::from_utf8_lossy(&bytes);
        assert_no_secret(&format!("{label}: file {}", path.display()), &text);
    }
    let messages = [
        app.error_text.clone().unwrap_or_default(),
        app.status_text.clone(),
        app.notice.as_ref().map(|n| n.0.clone()).unwrap_or_default(),
        app.info_notice
            .as_ref()
            .map(|n| n.0.clone())
            .unwrap_or_default(),
        app.resume_error.clone().unwrap_or_default(),
        format!("{:?}", app.tmdb_key),
        format!("{:?}", app.tmdb_client),
        format!("{:?}", app.current_config()),
    ];
    for message in &messages {
        assert_no_secret(label, message);
    }
    for (id, error) in &app.catalog_errors {
        assert_no_secret(label, id);
        assert_no_secret(label, error);
    }
    for text in painted_texts(out) {
        assert_no_secret(label, &text);
    }
}

#[test]
fn test_8_api_key_never_leaks_and_tmdb_pictures_are_cached() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::ApiKey);
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 760.0);
    let dir = image_cache_test_dir("tmdb_fallback_leak");
    let mut app = jellyfin_app(&server);
    app.tmdb_hosts = Some(fake_hosts(&server));
    app.catalogs_dir = Some(dir.clone());
    let cache = inject_image_cache(&mut app, &dir);
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    let account = crate::saved_home::account_key(&app.base_url, &app.uuid);
    let deadline = Instant::now() + Duration::from_secs(20);
    while crate::saved_home::load_catalogs_in(&dir, &account).is_none() {
        app.process_messages(&ctx);
        assert!(
            Instant::now() < deadline,
            "saved home was not written in the temp folder"
        );
        thread::sleep(Duration::from_millis(10));
    }
    clear_home(&mut app);

    // Success, with only the api_key (so it is in the address).
    let item = CatalogItem {
        id: "leak_success".into(),
        media_type: "movie".into(),
        name: "Successo".into(),
        tmdb_id: Some("500004".into()),
        ..Default::default()
    };
    open_sheet(&mut app, &item);
    let out = pump_until_painted(
        &mut app,
        &ctx,
        size,
        &[&format!("bd_{}", item.id), &format!("logo_{}", item.id)],
    );
    let apis = api_requests(&server);
    assert!(
        apis.iter().any(|r| r.target.contains("api_key=")),
        "api key not in the address: {:?}",
        apis.iter().map(|r| &r.target).collect::<Vec<_>>()
    );
    let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let logo_cache_url = format!("{}/t/p/w500/logo_00.png", server.images_origin());
    let backdrop_cache_url =
        format!("{}/t/p/w1280/backdrop_04.png", server.images_origin());
    let cached_logo = cache.load(&logo_cache_url).expect("TMDB logo not in cache folder");
    let cached_backdrop = cache
        .load(&backdrop_cache_url)
        .expect("TMDB backdrop not in cache folder");
    assert!(cached_logo.starts_with(&png), "cached logo is not a PNG");
    assert!(cached_backdrop.starts_with(&png), "cached backdrop is not a PNG");
    wait_saves_end(&mut app, &ctx);
    let cfg_path = dir.join("config.json");
    crate::config::save_config_at(&cfg_path, &app.current_config()).expect("save temp config");
    assert!(files_under(&dir).iter().any(|p| p.file_name().and_then(|n| n.to_str()) == Some("config.json")));
    assert_no_secret_everywhere("success", &dir, &app, &out);

    // 401 in turn.
    server.set_tmdb_rejects(true);
    let item2 = CatalogItem {
        id: "leak_401".into(),
        media_type: "movie".into(),
        name: "Rifiuto".into(),
        tmdb_id: Some("500005".into()),
        ..Default::default()
    };
    open_sheet(&mut app, &item2);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, size);
        if app.tmdb_key == TmdbKeyState::Rejected {
            break;
        }
        assert!(Instant::now() < deadline, "401 did not reject the key");
        thread::sleep(Duration::from_millis(10));
    }
    let out_401 = run_draw_frame(&mut app, &ctx, size);
    wait_saves_end(&mut app, &ctx);
    assert_no_secret_everywhere("401", &dir, &app, &out_401);

    // 429 in turn after a new connect reads the key again.
    server.set_tmdb_rejects(false);
    server.set_tmdb_limited(true);
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    clear_home(&mut app);
    let item3 = CatalogItem {
        id: "leak_429".into(),
        media_type: "movie".into(),
        name: "Troppe Richieste".into(),
        tmdb_id: Some("500006".into()),
        ..Default::default()
    };
    open_sheet(&mut app, &item3);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, size);
        if app.tmdb_searches.paused_for(Instant::now()).is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "429 pause was not set");
        thread::sleep(Duration::from_millis(10));
    }
    let out_429 = run_draw_frame(&mut app, &ctx, size);
    wait_saves_end(&mut app, &ctx);
    assert_no_secret_everywhere("429", &dir, &app, &out_429);
    assert!(cache.load(&logo_cache_url).is_some());
    assert!(cache.load(&backdrop_cache_url).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_9_tmdb_requests_have_no_instance_auth_or_image_key() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 760.0);
    let base = server.base_url().to_string();
    let mut app = login_tmdb_app(&server, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    clear_home(&mut app);
    let item = CatalogItem {
        id: MOVIE_NO_LOGO.into(),
        media_type: "movie".into(),
        name: "Il Viaggio verso Selvaluna".into(),
        tmdb_id: Some("500004".into()),
        imdb_id: Some("tt70000004".into()),
        ..Default::default()
    };
    open_sheet(&mut app, &item);
    let inst = CatalogItem {
        id: "inst_pic".into(),
        media_type: "movie".into(),
        name: "Istantanea".into(),
        landscape: vec![format!(
            "{base}/Items/{MOVIE_WITH_THUMB}/Images/Thumb?maxWidth=560&quality=85"
        )],
        ..Default::default()
    };
    app.resume_items = vec![inst];
    let _ = pump_until_painted(
        &mut app,
        &ctx,
        size,
        &[
            &format!("bd_{}", item.id),
            &format!("logo_{}", item.id),
            "land_inst_pic",
        ],
    );
    let requests = server.requests();
    let mut checked_api = 0usize;
    let mut checked_images = 0usize;
    let mut checked_instance_redirect = false;
    for r in &requests {
        let path = request_path(&r.target);
        let is_api = path.starts_with("/3/");
        let is_image = path.starts_with("/t/p/");
        if !is_api && !is_image {
            continue;
        }
        assert!(
            r.header("X-Emby-Token").is_none(),
            "{path} carries X-Emby-Token"
        );
        assert!(
            r.header("X-Emby-Authorization").is_none(),
            "{path} carries X-Emby-Authorization"
        );
        if let Some(auth) = r.header("Authorization") {
            assert!(
                !auth.to_ascii_lowercase().contains("mediabrowser"),
                "{path} carries a MediaBrowser Authorization: {auth}"
            );
        }
        if is_api {
            checked_api += 1;
            let auth = r.header("Authorization").unwrap_or("");
            assert!(
                auth.starts_with("Bearer ") || r.target.contains("api_key="),
                "{path} not authorized as TMDB: {auth:?}"
            );
        }
        if is_image {
            checked_images += 1;
            assert!(
                r.header("Authorization").is_none(),
                "{path} carries an Authorization header"
            );
            assert!(
                !r.target.contains("api_key="),
                "{path} carries an api_key"
            );
            if r.target.starts_with("/t/p/w560/thumb_01.png") {
                checked_instance_redirect = true;
            }
        }
    }
    assert!(checked_api > 0, "no /3/ request was recorded");
    assert!(checked_images > 0, "no /t/p/ request was recorded");
    assert!(
        checked_instance_redirect,
        "instance picture redirect never reached /t/p/: {:?}",
        requests.iter().map(|r| &r.target).collect::<Vec<_>>()
    );
    let targets: Vec<&str> = requests.iter().map(|r| r.target.as_str()).collect();
    assert!(targets
        .iter()
        .any(|t| t.starts_with("/t/p/w500/logo_00.png")));
    assert!(targets
        .iter()
        .any(|t| t.starts_with("/t/p/w1280/backdrop_04.png")));
}

#[test]
fn test_10_missing_notice_with_missing_key_and_never_with_present_key() {
    let size = Vec2::new(1000.0, 760.0);

    // Missing key: the T7 notice still comes.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_keys(TmdbKeys::None);
        let ctx = egui::Context::default();
        let base = server.base_url().to_string();
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| *s == TmdbKeyState::Missing);
        let item = CatalogItem {
            id: "notice_missing".into(),
            media_type: "movie".into(),
            name: "Senza Logo".into(),
            backdrop: Some(format!(
                "{base}/Items/{MOVIE_NO_LOGO}/Images/Backdrop/0?maxWidth=960&quality=85"
            )),
            logo: None,
            tmdb_id: Some("500004".into()),
            ..Default::default()
        };
        set_home_item(&mut app, item);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, size);
            if app.info_notice.is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "missing notice did not come");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(app.images.had_gap(), "gap was not noted");
        let (text, until) = app.info_notice.clone().expect("neutral notice");
        assert_eq!(text, MISSING_NOTICE);
        assert!(until > Instant::now());
        assert!(app.tmdb_notice_shown);
        let _ = run_draw_frame(&mut app, &ctx, size);
        let out = run_draw_frame(&mut app, &ctx, size);
        assert!(painted_texts(&out).iter().any(|t| t == MISSING_NOTICE));
    }

    // Present key with a title whose TMDB images are missing too: the gap is
    // recorded, but the missing-key notice never appears.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_keys(TmdbKeys::Both);
        let ctx = egui::Context::default();
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
        let item = CatalogItem {
            id: "notice_present".into(),
            media_type: "movie".into(),
            name: "Titolo Vuoto".into(),
            tmdb_id: Some("500007".into()),
            ..Default::default()
        };
        set_home_item(&mut app, item.clone());
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, size);
            if app.images.cannot_come(ImageKind::Logo, &item.id, &[])
                && app
                    .images
                    .cannot_come(ImageKind::Backdrop, &item.id, &[])
            {
                break;
            }
            assert!(Instant::now() < deadline, "TMDB nothing answer did not come");
            thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..10 {
            let out = run_draw_frame(&mut app, &ctx, size);
            assert!(app.images.had_gap(), "gap should be there");
            assert!(app.info_notice.is_none(), "notice shown with Present key");
            assert!(!app.tmdb_notice_shown);
            assert!(!painted_texts(&out)
                .iter()
                .any(|t| t == MISSING_NOTICE));
            thread::sleep(Duration::from_millis(5));
        }
    }
}
