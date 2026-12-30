use super::*;
use rust_glass::{headless::Headless, input::Event as E};

fn signed_out_app(host: &mut Headless) -> CielMusic {
    load_fonts(&mut host.ctx);
    fonts(&mut host.ctx, Skin::Glass);
    CielMusic {
        #[cfg(windows)]
        start_minimized: false,
        window: None,
        auth: Auth::Start("Sign in to your Yandex account to get started."),
        signing: false,
        link: String::new(),
        rx: mpsc::channel().1,
        task: None,
        desk: None,
        glow: Some(glow(&mut host.ctx)),
        logo: None,
        login_since: None,
        proxy: None,
        css: css::CssWatcher::new(css::default_css_path()),
        display: None,
        stored_zoom: 0,
        stored_reduce: false,
        stored_skin: Some(Skin::Glass),
        mini: mini::MiniWindow::default(),
    }
}

#[cfg(feature = "lab")]
#[test]
#[ignore = "needs a GPU"]
fn audit_of_the_sign_in() {
    for name in ["start", "retry", "waiting", "checking", "proxy"] {
        crate::lab::walk::audit::screen_in_all_languages(&format!("login-{name}"), || {
            let mut host = Headless::new(760, 540, 1.).unwrap();
            host.ctx.theme.dark = true;
            host.ctx.set_accessibility(true);
            let mut app = signed_out_app(&mut host);
            app.auth = match name {
                "start" => Auth::Start(tr("Sign in to your Yandex account to get started.")),
                "retry" => Auth::Start(tr("Yandex didn’t accept this sign-in. Try again.")),
                "waiting" => Auth::Waiting(tr("Finish signing in in the window that opened.")),
                _ => Auth::Checking,
            };
            if name == "proxy" {
                app.proxy = Some(proxy::Form::default())
            }
            host.step(&mut app, 0.02, &[E::Focus(true)]);
            host.settle(&mut app, 0.8);
            host
        })
    }
}

#[test]
#[ignore = "renders sign-in with a simulated pairing code on a GPU"]
fn login_screens() {
    let mut host = Headless::new(760, 540, 1.).unwrap();
    host.ctx.theme.dark = true;
    let mut app = signed_out_app(&mut host);
    let save = |h: &Headless, name: &str| {
        if let Some(dir) = std::env::var_os("IMUSIC_SETUP_SHOTS") {
            image::RgbaImage::from_raw(760, 540, h.pixels())
                .unwrap().save(PathBuf::from(dir).join(name)).unwrap();
        }
    };
    host.step(&mut app, 0.02, &[E::Focus(true)]);
    host.settle(&mut app, 0.6);
    save(&host, "login.png");
    app.auth = Auth::Waiting(tr("The sign-in window didn’t open. Use your browser."));
    host.settle(&mut app, 0.3);
    save(&host, "pairing.png");
    host.step(&mut app, 0.04, &[E::Key(Key::Escape)]);
    assert!(matches!(app.auth, Auth::Start(_)));
    for (w, h, tag) in [(760, 540, "small"), (1340, 844, "normal")] {
        for language in [Language::English, Language::Russian] {
            i18n::set(language);
            let mut host = Headless::new(w, h, 1.).unwrap();
            host.ctx.theme.dark = true;
            host.ctx.set_accessibility(true);
            app.glow = Some(glow(&mut host.ctx));
            app.logo = None;
            app.auth = Auth::Checking;
            app.login_since = None;
            let save = |host: &Headless, name: &str| {
                if let Some(dir) = std::env::var_os("IMUSIC_SETUP_SHOTS") {
                    image::RgbaImage::from_raw(w, h, host.pixels())
                        .unwrap().save(PathBuf::from(dir).join(format!("proxy-{tag}-{language:?}-{name}.png"))).unwrap();
                }
            };
            let press = |host: &mut Headless, app: &mut CielMusic, label: &str| {
                let at = host.ctx.access_nodes().iter().rev().find(|n| n.label == label).unwrap_or_else(|| panic!("no widget named {label:?}")).rect.center();
                for e in [E::PointerMoved(at), E::PointerDown, E::PointerUp] {
                    host.step(app, 0.04, &[e]);
                }
                host.settle(app, 0.8);
            };
            host.step(&mut app, 0.02, &[E::Focus(true)]);
            host.settle(&mut app, 0.6);
            save(&host, "checking");
            press(&mut host, &mut app, tr("Proxy settings"));
            save(&host, "auto");
            press(&mut host, &mut app, tr("Auto"));
            save(&host, "types");
            // The first Escape closes the menu, not the form.
            host.step(&mut app, 0.04, &[E::Key(Key::Escape)]);
            host.settle(&mut app, 0.8);
            assert!(app.proxy.is_some());
            press(&mut host, &mut app, tr("Auto"));
            press(&mut host, &mut app, "SOCKS5");
            save(&host, "empty");
            for (label, text) in [("Host", "proxy.example.com"), ("Port", "1080"), ("Username", "listener"), ("Password", "secret")] {
                assert!(host.ctx.access_nodes().iter().any(|n| n.label == tr("Apply and reconnect") && n.disabled) == matches!(label, "Host" | "Port"));
                press(&mut host, &mut app, tr(label));
                host.step(&mut app, 0.04, &[E::Text(text.into())]);
            }
            host.settle(&mut app, 0.5);
            save(&host, "filled");
            host.step(&mut app, 0.04, &[E::Key(Key::Escape)]);
            assert!(app.proxy.is_some(), "it only leaves the field");
            host.step(&mut app, 0.04, &[E::Key(Key::Escape)]);
            assert!(app.proxy.is_none() && matches!(app.auth, Auth::Checking));
        }
    }
    i18n::set(Language::English);
}
