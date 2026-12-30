//! Signing in. The password is only ever typed on Yandex's own page: on Windows in a window of the
//! system's WebView2, elsewhere in the browser, from which the link of the last page is pasted.
//!
//! The window is a process of its own (`CielMusic.exe --login`), as its event loop can't share one with the
//! player. It hands the token over through its output, never through a file, a log or the command line.
use super::*;

/// How the window ended.
pub enum Outcome {
    Token(String),
    Closed,
    /// It never opened, for example because WebView2 is missing.
    Failed,
}

/// Whether there is a window to sign in with, or only the browser.
pub const WINDOW: bool = cfg!(windows);

/// Opens the window and waits until it is closed. It closes too when this is dropped.
pub async fn ask() -> Outcome {
    let Ok(program) = std::env::current_exe() else { return Outcome::Failed };
    let mut command = tokio::process::Command::new(program);
    command.arg("--login").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    let Ok(child) = command.spawn() else { return Outcome::Failed };
    let Ok(out) = child.wait_with_output().await else { return Outcome::Failed };
    outcome(out.status.success(), &out.stdout)
}

fn outcome(ok: bool, out: &[u8]) -> Outcome {
    match std::str::from_utf8(out).map(str::trim) {
        Ok(token) if ok && !token.is_empty() => Outcome::Token(token.to_owned()),
        _ if ok => Outcome::Closed,
        _ => Outcome::Failed,
    }
}

/// Where the window keeps the cookies of Yandex.
#[cfg_attr(not(windows), allow(dead_code))]
fn cookies() -> PathBuf {
    user_data::data_dir().join("webview")
}

/// Forgets who was signed in, so that the next one is asked for a password again. It waits until that is
/// done, or the page would sign in the same one.
pub fn forget() {
    // WebView2 lets go of its files a moment after its window is gone.
    for _ in 0..20 {
        match std::fs::remove_dir_all(cookies()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(250)),
            _ => return,
        }
    }
}

/// Runs the window when this process was started for it.
pub fn startup() -> Option<Result<(), String>> {
    std::env::args_os().nth(1).is_some_and(|a| a == "--login").then(|| {
        #[cfg(windows)]
        return window::run();
        #[cfg(not(windows))]
        Err("There is no sign-in window on this system.".into())
    })
}

#[cfg(windows)]
mod window {
    use super::*;
    use rust_glass::winit::{
        application::ApplicationHandler,
        dpi::LogicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
        window::{Icon as WindowIcon, WindowId},
    };
    use wry::{WebContext, WebView, WebViewBuilder};

    struct Login {
        proxy: EventLoopProxy<String>,
        context: WebContext,
        // The page goes before the window it is in.
        page: Option<WebView>,
        window: Option<Window>,
        result: Result<Option<String>, String>,
    }
    impl Login {
        fn open(&mut self, events: &ActiveEventLoop) -> Result<(), String> {
            let looks = Window::default_attributes().with_title(tr("Sign in with Yandex")).with_inner_size(LogicalSize::new(520., 720.));
            let window = events.create_window(looks).map_err(|e| e.to_string())?;
            let picture = icons::chosen().picture(64);
            window.set_window_icon(WindowIcon::from_rgba(picture.rgba, picture.width, picture.height).ok());
            // The address with the token is the end of the way: it is taken, and that page never loads.
            let going = self.proxy.clone();
            let there = self.proxy.clone();
            let page = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(login::LOGIN_URL)
                .with_navigation_handler(move |url| match login::token_from_url(&url) {
                    Some(token) => {
                        let _ = going.send_event(token);
                        false
                    }
                    None => url.starts_with("https://") || url == "about:blank",
                })
                .with_on_page_load_handler(move |_, url| {
                    if let Some(token) = login::token_from_url(&url) {
                        let _ = there.send_event(token);
                    }
                })
                .build(&window)
                .map_err(|e| e.to_string())?;
            self.page = Some(page);
            self.window = Some(window);
            Ok(())
        }
    }
    impl ApplicationHandler<String> for Login {
        fn resumed(&mut self, events: &ActiveEventLoop) {
            if self.window.is_none() {
                if let Err(e) = self.open(events) {
                    self.result = Err(e);
                    events.exit()
                }
            }
        }
        fn user_event(&mut self, events: &ActiveEventLoop, token: String) {
            self.result = Ok(Some(token));
            events.exit()
        }
        fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
            if event == WindowEvent::CloseRequested {
                events.exit()
            }
        }
    }

    pub fn run() -> Result<(), String> {
        let events = EventLoop::<String>::with_user_event().build().map_err(|e| e.to_string())?;
        events.set_control_flow(ControlFlow::Wait);
        let mut app = Login { proxy: events.create_proxy(), context: WebContext::new(Some(cookies())), page: None, window: None, result: Ok(None) };
        let ran = events.run_app(&mut app).map_err(|e| e.to_string());
        let token = app.result.clone().and_then(|t| ran.map(|()| t));
        drop(app);
        if let Some(token) = token? {
            use std::io::Write;
            std::io::stdout().write_all(token.as_bytes()).map_err(|e| e.to_string())?
        }
        Ok(())
    }
}

#[test]
fn the_end_of_the_window_tells_what_to_do_next() {
    assert!(matches!(outcome(true, b"y0_token\r\n"), Outcome::Token(t) if t == "y0_token"));
    assert!(matches!(outcome(true, b""), Outcome::Closed));
    assert!(matches!(outcome(false, b""), Outcome::Failed));
    assert!(matches!(outcome(false, b"half"), Outcome::Failed), "a crash is no sign-in");
}
