//! Холст с виртуальными координатами 1920x1080 и рисование карт, фишек, кнопок.

use eframe::egui::{
    self, epaint::EllipseShape, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Response,
    Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use engine::Card;

pub const BG: Color32 = Color32::from_rgb(13, 17, 15);
pub const PANEL: Color32 = Color32::from_rgb(20, 26, 23);
pub const RAISED: Color32 = Color32::from_rgb(31, 39, 35);
pub const HOVER: Color32 = Color32::from_rgb(43, 53, 48);
pub const LINE: Color32 = Color32::from_rgb(44, 54, 49);
pub const TEXT: Color32 = Color32::from_rgb(237, 240, 236);
pub const MUTED: Color32 = Color32::from_rgb(158, 170, 162);
pub const GOLD: Color32 = Color32::from_rgb(232, 188, 88);
pub const RED: Color32 = Color32::from_rgb(178, 62, 56);
pub const GREEN: Color32 = Color32::from_rgb(38, 128, 84);
pub const BLUE: Color32 = Color32::from_rgb(38, 96, 158);
pub const FELT: Color32 = Color32::from_rgb(30, 108, 70);
/// Серии графика (проверены на различимость на тёмном фоне).
pub const SERIES_ME: Color32 = Color32::from_rgb(0x33, 0x8c, 0xed);
pub const SERIES_AI: Color32 = Color32::from_rgb(0xe7, 0x66, 0x24);

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("inter", &include_bytes!("../../assets/Inter-Medium.otf")[..]),
        ("inter-bold", &include_bytes!("../../assets/Inter-Bold.otf")[..]),
    ] {
        f.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
    }
    let fallback = f.families[&FontFamily::Proportional].clone();
    let with = |first: &str| std::iter::once(first.to_string()).chain(fallback.clone()).collect::<Vec<_>>();
    f.families.insert(FontFamily::Proportional, with("inter"));
    f.families.insert(FontFamily::Name("bold".into()), with("inter-bold"));
    ctx.set_fonts(f);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.extreme_bg_color = PANEL;
    ctx.set_visuals(v);
}

pub fn font(size: f32, bold: bool) -> FontId {
    FontId::new(size, if bold { FontFamily::Name("bold".into()) } else { FontFamily::Proportional })
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[derive(Clone, Copy)]
pub struct Paint {
    pub fill: Color32,
    pub text: Color32,
}

pub const PLAIN: Paint = Paint { fill: RAISED, text: TEXT };

/// Область рисования с масштабом: все координаты виртуальные.
pub struct Cv<'a> {
    pub ui: &'a mut Ui,
    pub s: f32,
    pub o: Pos2,
}

impl<'a> Cv<'a> {
    /// Вписывает виртуальный прямоугольник `size` в `area` с сохранением пропорций.
    pub fn fit(ui: &'a mut Ui, area: Rect, size: Vec2) -> Cv<'a> {
        let s = (area.width() / size.x).min(area.height() / size.y);
        let o = area.center() - size * s * 0.5;
        Cv { ui, s, o }
    }

    pub fn sub(&mut self, area: Rect, size: Vec2) -> Cv<'_> {
        let area = self.r(area);
        Cv::fit(self.ui, area, size)
    }

    pub fn p(&self, p: Pos2) -> Pos2 {
        self.o + p.to_vec2() * self.s
    }
    pub fn r(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.p(r.min), self.p(r.max))
    }

    pub fn fill(&self, r: Rect, radius: f32, c: Color32) {
        self.ui.painter().rect_filled(self.r(r), CornerRadius::same((radius * self.s).min(250.0) as u8), c);
    }
    pub fn stroke(&self, r: Rect, radius: f32, w: f32, c: Color32) {
        let rad = CornerRadius::same((radius * self.s).min(250.0) as u8);
        self.ui.painter().rect_stroke(self.r(r), rad, Stroke::new(w * self.s, c), StrokeKind::Inside);
    }
    pub fn circle(&self, c: Pos2, r: f32, color: Color32) {
        self.ui.painter().circle_filled(self.p(c), r * self.s, color);
    }
    pub fn ring(&self, c: Pos2, r: f32, w: f32, color: Color32) {
        self.ui.painter().circle_stroke(self.p(c), r * self.s, Stroke::new(w * self.s, color));
    }
    pub fn ellipse(&self, c: Pos2, r: Vec2, color: Color32) {
        self.ui.painter().add(EllipseShape::filled(self.p(c), r * self.s, color));
    }
    pub fn line(&self, a: Pos2, b: Pos2, w: f32, c: Color32) {
        self.ui.painter().line_segment([self.p(a), self.p(b)], Stroke::new(w * self.s, c));
    }
    fn poly(&self, pts: &[Pos2], c: Color32) {
        self.ui.painter().add(Shape::convex_polygon(pts.iter().map(|&p| self.p(p)).collect(), c, Stroke::NONE));
    }

    /// Текст в одну строку. Возвращает занятую ширину в виртуальных единицах.
    pub fn text(&self, p: Pos2, a: Align2, t: &str, size: f32, c: Color32, bold: bool) -> f32 {
        self.ui.painter().text(self.p(p), a, t, font(size * self.s, bold), c).width() / self.s
    }

    /// Уменьшает кегль, пока строка не влезет в `max`.
    pub fn text_fit(&self, p: Pos2, a: Align2, t: &str, size: f32, c: Color32, bold: bool, max: f32) {
        let g = self.ui.painter().layout_no_wrap(t.into(), font(size * self.s, bold), c);
        let k = (max * self.s / g.size().x).min(1.0);
        self.text(p, a, t, size * k, c, bold);
    }

    /// Текст с переносом. Возвращает высоту.
    pub fn wrap(&self, p: Pos2, t: &str, size: f32, c: Color32, width: f32) -> f32 {
        let g = self.ui.painter().layout(t.into(), font(size * self.s, false), c, width * self.s);
        let h = g.size().y / self.s;
        self.ui.painter().galley(self.p(p), g, c);
        h
    }

    pub fn hit(&self, r: Rect, id: impl std::hash::Hash + std::fmt::Debug, sense: Sense) -> Response {
        self.ui.interact(self.r(r), self.ui.scope_id().with(id), sense)
    }

    pub fn button(&self, r: Rect, label: &str, size: f32, paint: Paint, enabled: bool) -> bool {
        let resp = self.hit(r, ("btn", label, r.min.x as i32, r.min.y as i32), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
        let mut fill = paint.fill;
        let mut text = paint.text;
        if !enabled {
            fill = PANEL;
            text = LINE.lerp_to_gamma(MUTED, 0.5);
        } else if resp.is_pointer_button_down_on() {
            fill = fill.lerp_to_gamma(Color32::BLACK, 0.2);
        } else if resp.hovered() || resp.has_focus() {
            fill = fill.lerp_to_gamma(Color32::WHITE, 0.12);
        }
        self.fill(r, 8.0, fill);
        if resp.has_focus() {
            self.stroke(r, 8.0, 2.0, GOLD);
        }
        self.text_fit(r.center(), Align2::CENTER_CENTER, label, size, text, true, r.width() - 16.0);
        enabled && resp.clicked()
    }

    /// Переключатель из нескольких вариантов. Возвращает номер нажатого.
    pub fn segments(&self, r: Rect, items: &[(String, bool)], active: usize, size: f32) -> Option<usize> {
        self.fill(r, 8.0, PANEL);
        self.stroke(r, 8.0, 1.0, LINE);
        let w = r.width() / items.len() as f32;
        let mut out = None;
        for (i, (label, enabled)) in items.iter().enumerate() {
            let cell = rect(r.min.x + w * i as f32, r.min.y, w, r.height()).shrink(3.0);
            let resp = self.hit(cell, ("seg", label, r.min.x as i32, r.min.y as i32), Sense::click());
            let c = if i == active {
                self.fill(cell, 6.0, HOVER);
                TEXT
            } else if !enabled {
                LINE.lerp_to_gamma(MUTED, 0.55)
            } else if resp.hovered() {
                self.fill(cell, 6.0, RAISED);
                TEXT
            } else {
                MUTED
            };
            self.text_fit(cell.center(), Align2::CENTER_CENTER, label, size, c, i == active, w - 14.0);
            if *enabled && resp.clicked() {
                out = Some(i);
            }
        }
        out
    }

    /// Ползунок 0..1.
    pub fn slider(&self, r: Rect, id: &str, value: &mut f32) -> bool {
        let resp = self.hit(r.expand2(vec2(10.0, 0.0)), id, Sense::click_and_drag());
        let y = r.center().y;
        if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
            *value = (((p.x - self.o.x) / self.s - r.min.x) / r.width()).clamp(0.0, 1.0);
        }
        let x = r.min.x + r.width() * value.clamp(0.0, 1.0);
        self.line(pos2(r.min.x, y), pos2(r.max.x, y), 6.0, HOVER);
        self.line(pos2(r.min.x, y), pos2(x, y), 6.0, GOLD);
        self.circle(pos2(x, y), if resp.hovered() || resp.dragged() { 13.0 } else { 11.0 }, TEXT);
        resp.dragged() || resp.clicked()
    }

    pub fn toggle(&self, r: Rect, label: &str, on: &mut bool) -> bool {
        let resp = self.hit(r, ("tgl", label), Sense::click());
        if resp.clicked() {
            *on = !*on;
        }
        let y = r.center().y;
        let track = rect(r.min.x, y - 11.0, 40.0, 22.0);
        self.fill(track, 11.0, if *on { GREEN } else { HOVER });
        self.circle(pos2(if *on { track.max.x - 11.0 } else { track.min.x + 11.0 }, y), 8.0, TEXT);
        let c = if resp.hovered() { TEXT } else { MUTED };
        self.text(pos2(track.max.x + 10.0, y), Align2::LEFT_CENTER, label, 17.0, c, false);
        resp.clicked()
    }

    /// Масть, собранная из простых фигур. `r` — половина высоты.
    pub fn suit(&self, c: Pos2, r: f32, suit: u8, color: Color32) {
        let q = |x: f32, y: f32| c + vec2(x, y) * r;
        match suit {
            1 => self.poly(&[q(0.0, -1.0), q(0.74, 0.0), q(0.0, 1.0), q(-0.74, 0.0)], color),
            2 => {
                self.circle(q(-0.43, -0.38), r * 0.47, color);
                self.circle(q(0.43, -0.38), r * 0.47, color);
                self.poly(&[q(-0.84, -0.14), q(0.0, -0.45), q(0.84, -0.14), q(0.0, 0.95)], color);
            }
            3 => {
                self.circle(q(-0.43, 0.24), r * 0.45, color);
                self.circle(q(0.43, 0.24), r * 0.45, color);
                self.poly(&[q(0.0, -1.0), q(0.82, 0.03), q(0.0, 0.42), q(-0.82, 0.03)], color);
                self.poly(&[q(0.0, 0.2), q(0.3, 0.98), q(-0.3, 0.98)], color);
            }
            _ => {
                self.circle(q(0.0, -0.48), r * 0.45, color);
                self.circle(q(-0.47, 0.2), r * 0.45, color);
                self.circle(q(0.47, 0.2), r * 0.45, color);
                self.circle(q(0.0, -0.02), r * 0.25, color);
                self.poly(&[q(0.0, 0.0), q(0.3, 0.98), q(-0.3, 0.98)], color);
            }
        }
    }

    pub fn card(&self, r: Rect, card: Option<Card>, dim: bool) {
        let w = r.width();
        self.fill(r.translate(vec2(0.0, w * 0.03)), w * 0.09, Color32::from_black_alpha(70));
        let Some(c) = card else {
            // Рубашка
            self.fill(r, w * 0.09, Color32::from_rgb(226, 228, 224));
            let inner = r.shrink(w * 0.06);
            self.fill(inner, w * 0.06, Color32::from_rgb(38, 62, 96));
            self.stroke(inner.shrink(w * 0.07), w * 0.04, w * 0.02, Color32::from_rgb(98, 128, 170));
            self.suit(inner.center(), w * 0.16, 3, Color32::from_rgb(98, 128, 170));
            return;
        };
        let red = c.suit() == 1 || c.suit() == 2;
        let mut face = Color32::from_rgb(250, 250, 247);
        let mut ink = if red { Color32::from_rgb(200, 32, 38) } else { Color32::from_rgb(22, 25, 27) };
        if dim {
            face = face.lerp_to_gamma(Color32::from_rgb(40, 60, 50), 0.45);
            ink = ink.lerp_to_gamma(Color32::from_rgb(40, 60, 50), 0.3);
        }
        self.fill(r, w * 0.09, face);
        let rank = if c.rank_char() == 'T' { "10".to_string() } else { c.rank_char().to_string() };
        let at = pos2(r.min.x + w * 0.27, r.min.y + w * 0.30);
        self.text_fit(at, Align2::CENTER_CENTER, &rank, w * 0.46, ink, true, w * 0.42);
        self.suit(pos2(at.x, at.y + w * 0.36), w * 0.115, c.suit(), ink);
        self.suit(pos2(r.max.x - w * 0.35, r.max.y - w * 0.37), w * 0.27, c.suit(), ink);
    }

    /// Стопка фишек и сумма справа.
    pub fn chips(&self, p: Pos2, amount: i64, bb: i64) {
        let tone = match amount / bb.max(1) {
            0..=3 => Color32::from_rgb(196, 200, 196),
            4..=19 => Color32::from_rgb(196, 58, 52),
            20..=74 => Color32::from_rgb(52, 104, 184),
            _ => Color32::from_rgb(34, 36, 38),
        };
        for k in 0..3 {
            let c = p - vec2(0.0, k as f32 * 5.0);
            self.ellipse(c + vec2(0.0, 2.5), vec2(17.0, 11.0), tone.lerp_to_gamma(Color32::BLACK, 0.45));
            self.ellipse(c, vec2(17.0, 11.0), tone);
        }
        self.ellipse(p - vec2(0.0, 10.0), vec2(10.0, 6.0), tone.lerp_to_gamma(Color32::WHITE, 0.35));
        self.text(p + vec2(25.0, -4.0), Align2::LEFT_CENTER, &crate::money(amount), 21.0, TEXT, true);
    }
}
