use super::*;
use rust_glass::{headless::Headless, input::Event as E};

fn signed_out_app(host: &mut Headless) -> CielMusic {
    load_fonts(&mut host.ctx);
    fonts(&mut host.ctx, Skin::Glass);
    CielMusic {
        #[cfg(windows)]
        start_minimized: false,
        window: None,
        auth: Auth::Start("Choose where to sign in."),
        signing: false,
        link: String::new(),
        rx: mpsc::channel().1,
        task: None,
        accounts: Vec::new(),
        adding: false,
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

fn some_accounts(n: usize) -> Vec<accounts::Known> {
    (0..n).map(|n| accounts::Known { id: format!("yandex:{n}"), service: Service::Yandex, uid: n.to_string(), name: ["Mira", "Лев", "A listener with a name that is much too long for this line"].get(n).copied().unwrap_or_default().into(), active: n == 0 }).collect()
}

#[test]
#[ignore = "needs a GPU"]
fn the_first_screen_offers_services_and_accounts() {
    let mut host = Headless::new(1520, 1080, 2.).unwrap();
    host.ctx.theme.dark = true;
    host.ctx.set_accessibility(true);
    i18n::set(Language::Russian);
    let mut app = signed_out_app(&mut host);
    let shot = |h: &Headless, name: &str| {
        if let Some(dir) = std::env::var_os("IMUSIC_SETUP_SHOTS") {
            image::RgbaImage::from_raw(1520, 1080, h.pixels()).unwrap().save(PathBuf::from(dir).join(name)).unwrap();
        }
    };
    let find = |h: &Headless, label: &str| h.ctx.access_nodes().iter().find(|n| n.label == label).map(|n| n.rect.center());
    let press = |h: &mut Headless, app: &mut CielMusic, at: Vec2| {
        for e in [E::PointerMoved(at), E::PointerDown, E::PointerUp] {
            h.step(app, 0.04, &[e]);
        }
        h.settle(app, 0.8);
    };
    app.auth = Auth::Start(tr("Choose where to sign in."));
    host.step(&mut app, 0.02, &[E::Focus(true)]);
    host.settle(&mut app, 0.8);
    shot(&host, "choose-service.png");
    // What is not there yet cannot be pressed.
    for name in ["SoundCloud", "Spotify"] {
        let at = find(&host, &format!("{name}, {}", tr("Not available yet"))).expect(name);
        press(&mut host, &mut app, at);
        assert!(matches!(app.auth, Auth::Start(_)) && app.task.is_none(), "{name}");
    }
    assert!(find(&host, tr("Add account")).is_none() && find(&host, tr("Back")).is_none());

    app.accounts = some_accounts(5);
    app.auth = Auth::Start(tr("This account has to sign in again."));
    host.settle(&mut app, 0.8);
    shot(&host, "choose-account.png");
    assert!(find(&host, "Лев, Яндекс Музыка").is_some());
    let add = find(&host, tr("Add account")).unwrap();
    press(&mut host, &mut app, add);
    assert!(app.adding && find(&host, tr("Back")).is_some());
    let at = find(&host, tr("Yandex Music")).unwrap();
    if !yandex_login::WINDOW {
        press(&mut host, &mut app, at);
        assert!(matches!(app.auth, Auth::Waiting(_)));
    }
    i18n::set(Language::English);
}

#[cfg(feature = "lab")]
#[test]
#[ignore = "needs a GPU"]
fn audit_of_the_sign_in() {
    for name in ["start", "accounts", "retry", "waiting", "checking", "proxy"] {
        crate::lab::walk::audit::screen_in_all_languages(&format!("login-{name}"), || {
            let mut host = Headless::new(760, 540, 1.).unwrap();
            host.ctx.theme.dark = true;
            host.ctx.set_accessibility(true);
            let mut app = signed_out_app(&mut host);
            app.auth = match name {
                "start" | "accounts" => Auth::Start(tr("Choose where to sign in.")),
                "retry" => Auth::Start(tr("Yandex didn’t accept this sign-in. Try again.")),
                "waiting" => Auth::Waiting(tr("Finish signing in in the window that opened.")),
                _ => Auth::Checking,
            };
            if name == "accounts" {
                app.accounts = some_accounts(5)
            }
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
