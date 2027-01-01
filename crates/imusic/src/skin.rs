//! Putting on a version of the interface.
use super::*;

impl Desk {
    #[cfg(all(test, feature = "lab"))]
    pub fn set_skin(&mut self, ctx: &mut Context, skin: Skin) {
        self.use_theme_named(ctx, themes::official(skin))
    }
    pub fn show_skin(&mut self, ctx: &mut Context, skin: Skin) {
        self.extra.skin = Some(skin);
        css::set_skin(skin);
        css::set_colors(self.extra.palette().copied().unwrap_or_default());
        fonts(ctx, skin);
        self.look = Look::of(skin);
        self.look.apply(ctx);
        if studio::Place::of(&self.route).is_some() {
            // Only that version has these pages.
            self.switch(Route::home())
        }
        // Only one of the two keeps blurred covers.
        self.art.clear(ctx);
        ctx.close_popups();
        // The page this was chosen on would vanish under them.
        if self.v.pane == Pane::Lyrics {
            self.v.pane = Pane::None
        }
        ctx.request_repaint()
    }
}
