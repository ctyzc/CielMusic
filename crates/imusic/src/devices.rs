//! The devices in the column on the right: those of Spotify Connect, the switch that links IMusic
//! to them, and what this computer plays the sound on.
use super::*;

/// Height of the device that plays, of the others, and of the switch below them.
const ACTIVE: f32 = 82.;
/// How round their glass is, and the mark of a line inside of it.
const ROUND: f32 = 22.;
const INSIDE: f32 = 17.;

/// Room for `n` lines on one piece of glass, with their words `x` from its edge. The version of Spotify has them on the bare panel.
fn lines(ui: &mut Ui, key: &str, n: usize, h: f32, x: f32) -> Rect {
    let g = row(ui, n as f32 * h);
    if !css::spotify() {
        card(ui, key, g, ROUND, 0.);
        for i in 1..n {
            let y = g.top() + i as f32 * h;
            ui.painter().line(vec2(g.left() + x, y), vec2(g.right() - 16., y), 1., Color::white(0.07))
        }
    }
    g
}
fn badge(ui: &mut Ui, mid: Vec2, size: f32, i: Icon, c: Color, on: f32) {
    let mut p = ui.painter();
    p.fill(Rect::from_center_size(mid, Vec2::splat(size)), Corner::Capsule, Color::white(0.10).lerp(accent_color(), on));
    p.icon(mid, size * 0.55, i, c.lerp(ink_color(), on))
}
/// The light behind a line under the pointer, and the color of one that is `on`.
fn mark(ui: &mut Ui, b: Rect, hover: f32, down: f32, on: f32) {
    ui.painter().fill(b.shrink(5. + down * 2.), INSIDE, Color::white(0.08 * hover).lerp(accent_color().fade(0.19), on))
}

impl Desk {
    pub fn devices(&mut self, ui: &mut Ui) {
        if css::apple() {
            return self.outputs_apple(ui);
        }
        let a = row(ui, ACTIVE);
        card(ui, "this-computer", a, ROUND, 0.);
        badge(ui, vec2(a.left() + 38., a.center().y), 46., Icon::Desktop, WHITE, 1.);
        text_snug(ui, sub(a, 76., 0., a.width() - 128., ACTIVE), tr("This computer"), 16.5, Weight::Bold, WHITE);
        if icon(ui, "refresh-outputs", sub(a, a.width() - 50., 22., 38., 38.), Icon::Refresh, tr("Refresh outputs"), false) {
            self.v.outputs = None;
            self.jobs.outputs()
        }
        let Some(devices) = &self.v.outputs else {
            spinner(ui, ui.available().center(), 1.);
            return;
        };
        if self.extra.output.as_ref().is_some_and(|id| !devices.iter().any(|(d, _)| d == id)) {
            para(ui, tr("Output unavailable. Choose a connected device."))
        }
        let mut change = None;
        ScrollArea::new().id("outputs").fade(6., 20.).show(ui, |ui| {
            let g = lines(ui, "outputs", devices.len() + 1, 54., 18.);
            let all = std::iter::once((None, tr("System default"))).chain(devices.iter().map(|(d, name)| (Some(d), name.as_str())));
            for (n, (id, name)) in all.enumerate() {
                let b = sub(g, 0., n as f32 * 54., g.width(), 54.);
                let on = self.extra.output.as_ref() == id;
                let (r, h) = hit(ui, id, b, name);
                let down = press(ui, &r);
                mark(ui, b, h, down, on as u8 as f32);
                text(ui, sub(b, 18., 0., b.width() - 60., 54.), name, 14., Weight::Semibold, if on { accent_color() } else { WHITE });
                if on {
                    ui.painter().icon(vec2(b.right() - 26., b.center().y), 20., Icon::Check, accent_color())
                }
                if r.hovered {
                    tooltip(ui.ctx, r.id, b, name)
                }
                if r.clicked() && !on {
                    change = Some(id.cloned());
                }
            }
        });
        if let Some(output) = change {
            self.pick_output(output)
        }
    }
    pub fn pick_output(&mut self, output: Option<String>) {
        self.extra.switch_eq_output(output);
        self.v.eq = Default::default();
        self.player.equalizer().configure(self.extra.eq_config());
        self.player.send(PlayerCommand::SetOutput(self.extra.output.clone()));
        self.save()
    }
}
