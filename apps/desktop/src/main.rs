use anynote_desktop::{
    instance::{self, Instance},
    probe::{self, Probe},
    shell,
};
use gpui_kit::component::Theme;
use std::path::PathBuf;

fn state_directory() -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(directory) = std::env::var_os("ANYNOTE_RUST_STATE_DIR") {
        return Ok(PathBuf::from(directory));
    }
    #[cfg(debug_assertions)]
    {
        let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        root.pop();
        root.pop();
        Ok(root.join(".anynote-dev"))
    }
    #[cfg(not(debug_assertions))]
    {
        directories::BaseDirs::new()
            .map(|dirs| dirs.home_dir().join("Documents").join("Anynote"))
            .ok_or_else(|| "no user home directory".into())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut probe = Probe::default();
    let mut files = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--release-check") => {
                if args.next().is_some() {
                    return Err("--release-check accepts no further arguments".into());
                }
                println!("{}", anynote_desktop::release::check()?);
                return Ok(());
            }
            Some("--check-notebook") => {
                let path = PathBuf::from(args.next().ok_or("missing notebook directory")?);
                if args.next().is_some() {
                    return Err("--check-notebook accepts one directory".into());
                }
                anynote_storage::notebook::ReadonlyNotebook::open(&path, None)?;
                println!("anynote.notebook-check.v1: passed");
                return Ok(());
            }
            Some("--board-window") => {
                let scene = if let Some(path) = args.next() {
                    use std::io::Read;
                    let mut source = String::new();
                    std::fs::File::open(path)?
                        .take(16 * 1024 * 1024 + 1)
                        .read_to_string(&mut source)?;
                    if source.len() > 16 * 1024 * 1024 {
                        return Err("board scene exceeds 16 MiB".into());
                    }
                    anynote_editor::board::Scene::parse(&source)?
                } else {
                    anynote_editor::board::Scene::parse(
                        "{\"elements\":[],\"files\":{},\"appState\":{}}",
                    )?
                };
                if args.next().is_some() {
                    return Err("--board-window accepts at most one scene path".into());
                }
                #[cfg(target_os = "linux")]
                let application = gpui_kit::platform::linux(gpui_kit::WindowingModes::X11);
                #[cfg(not(target_os = "linux"))]
                let application = gpui_kit::application();
                application
                    .with_assets(gpui_kit::assets::Assets)
                    .with_quit_mode(gpui_kit::QuitMode::LastWindowClosed)
                    .run(move |cx| {
                        use gpui_kit::AppContext;
                        gpui_kit::init(cx);
                        Theme::update(cx, |theme| theme.focus_ring = false);
                        anynote_desktop::release::register_fonts(cx).expect("bundled font");
                        anynote_desktop::board::install_actions(cx);
                        Theme::sync_system_appearance(None, cx);
                        gpui_kit::open_window(
                            gpui_kit::WindowOptions {
                                window_bounds: Some(gpui_kit::WindowBounds::Windowed(
                                    gpui_kit::Bounds::centered(
                                        None,
                                        gpui_kit::size(gpui_kit::px(1100.), gpui_kit::px(760.)),
                                        cx,
                                    ),
                                )),
                                titlebar: Some(gpui_kit::TitlebarOptions {
                                    title: Some(
                                        anynote_core::tr!("main.anynote_whiteboard_scratchpad")
                                            .into(),
                                    ),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            cx,
                            move |window, cx| {
                                cx.new(|cx| {
                                    anynote_desktop::board::BoardView::new(scene, window, cx)
                                })
                            },
                        )
                        .expect("open board window");
                        cx.activate(true);
                    });
                return Ok(());
            }
            Some("--backend") => {
                if args.next().is_some() {
                    return Err("--backend accepts no further arguments".into());
                }
                anynote_desktop::backend::run(&state_directory()?)?;
                return Ok(());
            }
            Some("--probe-child") => {
                println!("anynote.native.child.v1");
                return Ok(());
            }
            Some("--platform-probe") => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&probe::process_report()?)?
                );
                return Ok(());
            }
            Some("--probe-window") => {
                probe = Probe::create(&PathBuf::from(
                    args.next()
                        .ok_or("--probe-window requires an output path")?,
                ))?;
            }
            Some("--") => {
                for path in args.by_ref() {
                    files.push(anynote_desktop::file_open::capture_path(
                        std::path::Path::new(&path),
                    )?);
                }
            }
            _ if !arg.to_string_lossy().starts_with('-') => {
                files.push(anynote_desktop::file_open::capture_path(
                    std::path::Path::new(&arg),
                )?);
            }
            _ => return Err(format!("unknown argument: {}", arg.to_string_lossy()).into()),
        }
    }
    let directory = state_directory()?;
    let Instance::Primary(_instance, activations) =
        instance::acquire_with_files(&directory, &files)?
    else {
        return Ok(());
    };
    let backend =
        anynote_desktop::backend_client::BackendClient::launch(std::env::current_exe()?, directory)
            .recv_blocking()??;
    let reopen_probe = probe.clone();
    #[cfg(target_os = "linux")]
    let application = gpui_kit::platform::linux(gpui_kit::WindowingModes::X11);
    #[cfg(not(target_os = "linux"))]
    let application = gpui_kit::application();
    let application = application
        .with_assets(anynote_desktop::assets::AppAssets)
        .with_quit_mode(gpui_kit::QuitMode::Explicit);
    application.on_reopen(move |cx| {
        if let Err(error) = shell::open_or_activate(cx, reopen_probe.clone()) {
            eprintln!("reopen window: {error}");
        }
    });
    let (open_sender, open_requests) = async_channel::unbounded();
    application.on_open_urls(move |urls| {
        let files = urls
            .iter()
            .filter_map(|url| anynote_desktop::file_open::capture_url(url))
            .collect::<Vec<_>>();
        if !files.is_empty() {
            let _ = open_sender.try_send(files);
        }
    });
    application.run(move |cx| {
        gpui_kit::init(cx);
        Theme::update(cx, |theme| theme.focus_ring = false);
        anynote_desktop::release::register_fonts(cx).expect("bundled font");
        anynote_desktop::backend_session::BackendSession::install(backend, cx);
        cx.set_app_identity("app.anynote.desktop", "Anynote");
        Theme::sync_system_appearance(None, cx);
        shell::install_actions(cx);
        cx.on_window_closed(|cx, _| {
            if !cfg!(target_os = "macos") && cx.windows().is_empty() {
                anynote_desktop::backend_session::request_quit(cx);
            }
        })
        .detach();
        if let Err(error) = shell::open_or_activate(cx, probe.clone()) {
            eprintln!("open window: {error}");
            cx.quit();
            return;
        }
        anynote_desktop::workspace::import_files(files, cx);
        cx.spawn(async move |cx| {
            while let Ok(files) = open_requests.recv().await {
                cx.update(|cx| {
                    if let Err(error) = anynote_desktop::file_open::open(files, cx) {
                        eprintln!("open capture: {error}");
                    }
                });
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(files) = activations.recv().await {
                let probe = probe.clone();
                cx.update(|cx| {
                    if let Err(error) = shell::open_or_activate(cx, probe) {
                        eprintln!("activate window: {error}");
                    }
                    anynote_desktop::workspace::import_files(files, cx);
                });
            }
        })
        .detach();
    });
    Ok(())
}
