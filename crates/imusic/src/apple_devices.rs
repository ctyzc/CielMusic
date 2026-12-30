//! How the devices look in the Music version: every one on a plate of its own, and the one that is picked
//! goes to the top over the others. What they do is in `devices.rs`.
use super::*;
use devices::icon_of;

/// Height of a device, and of an output.
pub const DEVICE: f32 = 58.;
const OUTPUT: f32 = 54.;

/// What a device or an output stands on. It gets as light as the one that is picked while the pointer is
/// on it.
pub fn plate(ui: &mut Ui, a: Rect, lit: f32) {
    ui.painter().fill(a, 15., Color::white(rust_glass::geometry::lerp(0.055, 0.16, lit.clamp(0., 1.))))
}
/// How a row goes to its new place when another one is picked, which comes to the top.
const MOVES: Tuning = Tuning::new(0.42, 1.);
fn moves(ui: &mut Ui, id: Id, y: f32) -> f32 {
    if ui.ctx.theme.reduce_motion { y } else { ui.ctx.animate(id.with("place"), y, MOVES) }
}
/// How much is seen of a row while the one that was picked goes over it.
fn passed(b: Rect, picked: Rect) -> f32 {
    let over = (b.bottom().min(picked.bottom()) - b.top().max(picked.top())) / b.height();
    1. - (over * 1.8).clamp(0., 1.)
}

impl Desk {
    pub fn outputs_apple(&mut self, ui: &mut Ui) {
        let a = row(ui, OUTPUT);
        surface(ui, a, 16., 0.);
        ui.painter().icon(vec2(a.left() + 25., a.center().y), 23., Icon::Devices, accent_color());
        text_snug(ui, sub(a, 47., 0., a.width() - 96., OUTPUT), tr("This computer"), 16., Weight::Bold, WHITE);
        let Some(devices) = &self.v.outputs else {
            spinner(ui, ui.available().center(), 1.);
            return;
        };
        if self.extra.output.as_ref().is_some_and(|id| !devices.iter().any(|(d, _)| d == id)) {
            para(ui, tr("Output unavailable. Choose a connected device."))
        }
        let mut change = None;
        ScrollArea::new().id("outputs").fade(6., 20.).show(ui, |ui| {
            ui.spacing = 8.;
            let mut rows: Vec<_> = std::iter::once((None, tr("System default"))).chain(devices.iter().map(|(d, name)| (Some(d), name.as_str()))).collect();
            let mut places: Vec<Rect> = rows.iter().map(|_| row(ui, OUTPUT)).collect();
            // The one that is picked is at the top, and drawn over those it passes on its way.
            rows.sort_by_key(|(id, _)| self.extra.output.as_ref() != *id);
            let top = places[0].top();
            for ((id, _), b) in rows.iter().zip(&mut places) {
                let key = ui.make_id(("output", id));
                *b = rect(b.left(), top + moves(ui, key, b.top() - top), b.width(), b.height())
            }
            rows.reverse();
            places.reverse();
            let first = places[places.len() - 1];
            let seen = ui.opacity;
            for ((id, name), b) in rows.into_iter().zip(places) {
                let on = self.extra.output.as_ref() == id;
                ui.opacity = seen * if b != first { passed(b, first) } else { 1. };
                let (r, h) = hit(ui, id, b, name);
                let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SMOOTH).clamp(0., 1.);
                plate(ui, b, h.max(t));
                text(ui, sub(b, 16., 0., b.width() - 32., OUTPUT), name, 14., Weight::Semibold, WHITE.lerp(accent_color(), t));
                if r.hovered {
                    tooltip(ui.ctx, r.id, b, name)
                }
                if r.clicked() && !on {
                    change = Some(id.cloned())
                }
            }
            ui.opacity = seen
        });
        if let Some(output) = change {
            self.pick_output(output)
        }
    }
}
