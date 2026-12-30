//! "My Wave", the endless personal stream of Yandex Music, and the waves of artists.
use super::*;
use menus::Menu;

const BLUE: Color = Color::hex(0x3d3bdb);
const VIOLET: Color = Color::hex(0x7a1fa8);

/// Something that was opened from a search, as a card.
pub fn recent_card(i: &RecentItem) -> Card {
    Card {
        uri: i.uri.clone(),
        kind: i.kind,
        title: i.title.clone(),
        subtitle: i.subtitle.clone(),
        art: i.art.clone(),
        color: i.color,
        round: i.kind == EntityKind::Artist,
        track: None,
    }
}
/// A quiet line in the place of what is not there yet.
pub fn state_line(ui: &mut Ui, line: &str) {
    ui.space(10.);
    para(ui, line)
}

impl Desk {
    /// Whether "My Wave" plays or is about to.
    pub fn wave_on(&self) -> bool {
        self.audio.is_context_active(MY_WAVE_URI) && self.audio.now_playing.is_some()
    }
    /// Starts "My Wave", or pauses it and goes on with it.
    pub fn play_wave(&mut self, ctx: &mut Context) {
        self.play_route(ctx, Route::item(MY_WAVE_URI))
    }
    /// The button of the player.
    pub fn wave_button(&mut self, ui: &mut Ui, a: Rect) {
        if !self.jobs.service().has_wave() {
            return;
        }
        let label = tr("My Wave");
        let on = self.wave_on();
        let home = a.shrink(2.);
        let (r, h) = hit(ui, "wave", home, label);
        let gel = PressEffect::update(ui.ctx, &r, 1.);
        let lit = ui.ctx.animate_bool(r.id.with("lit"), on, Tuning::SMOOTH).clamp(0., 1.);
        let mid = gel.rect.center();
        ui.painter().icon(mid, 19. + h, Icon::Broadcast, MUTED.lerp(WHITE, h).lerp(accent_color(), lit));
        touch_light(&mut ui.painter(), &gel, Corner::Capsule, 0.25);
        if r.hovered {
            tooltip(ui.ctx, r.id, home, label)
        }
        if r.clicked() {
            self.play_wave(ui.ctx)
        }
    }
    /// A wide card that starts it.
    pub fn wave_card(&mut self, ui: &mut Ui) {
        if !self.jobs.service().has_wave() {
            return;
        }
        let a = row(ui, 90.);
        let (r, h) = hit(ui, "wave-card", a, tr("My Wave"));
        let was = ui.ctx.set_negative(false);
        // In the colors of the theme, dark enough for white words.
        let deep = |c: Color, by: f32| Color { a: 1., ..c.lerp(Color::BLACK, by) };
        let (from, to) = match css::active() {
            _ if css::studio() || !css::theme_has_bg() => (BLUE, VIOLET),
            t => (deep(accent_color(), 0.45), deep(accent_color().lerp(t.bg_top.unwrap_or(BLUE), 0.6), 0.3)),
        };
        ui.painter().gradient(a, 14., from.lerp(Color::WHITE, 0.08 * h), to, vec2(1., 0.4));
        let mid = vec2(a.left() + 46., a.center().y);
        ui.painter().fill(Rect::from_center_size(mid, Vec2::splat(52. + 2. * h)), Corner::Capsule, Color::white(0.18 + 0.08 * h));
        let (on, plays) = (self.wave_on(), self.wave_on() && self.audio.is_playing());
        ui.painter().icon(mid, 24., if plays { Icon::Pause } else { Icon::Play }, Color::WHITE);
        text(ui, sub(a, 90., 22., a.width() - 140., 24.), tr("My Wave"), 18., Weight::Bold, Color::WHITE);
        text(ui, sub(a, 90., 46., a.width() - 140., 20.), tr("An endless stream that learns what you like"), 13., Weight::Regular, Color::white(0.8));
        if on {
            bars(ui, vec2(a.right() - 30., a.center().y), 18., plays)
        }
        ui.ctx.set_negative(was);
        if r.clicked() {
            self.play_wave(ui.ctx)
        } else if r.secondary_clicked {
            self.popup(ui.ctx, Menu::Details(MY_WAVE_URI.into(), tr("My Wave").into(), false))
        }
        ui.space(24.)
    }
}
