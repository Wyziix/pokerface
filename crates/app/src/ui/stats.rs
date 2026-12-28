//! Итоги: мой результат против «всегда слушал ИИ», график, досье, самые дорогие отклонения.

use super::kit::*;
use crate::{
    game::{Game, START},
    money, signed,
};
use eframe::egui::{pos2, vec2, Align2, Pos2, Sense, Stroke};
use engine::Chips;

#[derive(Default)]
pub struct StatsView {
    message: Option<String>,
    confirm_reset: bool,
}

pub enum Go {
    Replay(u64),
}

/// Круглый шаг сетки: 1, 2 или 5 на степень десяти.
fn nice_step(span: f64) -> f64 {
    let raw = span / 4.0;
    let mag = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|k| k * mag).find(|s| *s >= raw).unwrap_or(raw)
}

fn short(v: f64) -> String {
    let a = v.abs();
    let sign = if v < 0.0 { "−" } else { "" };
    let trim = |x: f64| format!("{x:.1}").trim_end_matches(".0").replace('.', ",");
    if a >= 1e6 {
        format!("{sign}{} млн", trim(a / 1e6))
    } else if a >= 1e3 {
        format!("{sign}{} тыс", trim(a / 1e3))
    } else {
        format!("{sign}{a:.0}")
    }
}

impl StatsView {
    pub fn ui(&mut self, cv: &mut Cv, g: &mut Game) -> Option<Go> {
        let h = &g.history;
        let mine: Chips = h.iter().map(|r| r.my_net).sum();
        let ai: Chips = h.iter().map(|r| r.ai_net).sum();
        let moves: usize = h.iter().map(|r| r.advice.len()).sum();
        let followed: usize = h.iter().flat_map(|r| &r.advice).filter(|a| a.followed).count();
        let bb100 = h.iter().map(|r| r.my_net as f64 / r.bb as f64).sum::<f64>() / h.len().max(1) as f64 * 100.0;
        let tiles = [
            ("Мой результат", signed(mine)),
            ("Если бы всегда слушал ИИ", signed(ai)),
            ("Разница в пользу ИИ", signed(ai - mine)),
            ("Послушал советов", if moves > 0 { format!("{:.0}%", followed as f64 / moves as f64 * 100.0) } else { "0%".into() }),
            ("Раздач, мой винрейт", format!("{}, {bb100:+.0} bb/100", money(h.len() as i64)).replace('-', "−")),
        ];
        for (i, (k, v)) in tiles.iter().enumerate() {
            let r = rect(24.0 + i as f32 * 376.0, 84.0, 360.0, 98.0);
            cv.fill(r, 12.0, PANEL);
            cv.text(r.min + vec2(20.0, 28.0), Align2::LEFT_CENTER, k, 16.0, MUTED, false);
            cv.text_fit(r.min + vec2(20.0, 65.0), Align2::LEFT_CENTER, v, 30.0, TEXT, true, 320.0);
        }
        self.chart(cv, g);
        self.dossiers(cv, g);
        let go = self.mistakes(cv, g);
        self.actions(cv, g);
        go
    }

    fn chart(&self, cv: &Cv, g: &Game) {
        let card = rect(24.0, 198.0, 1240.0, 506.0);
        cv.fill(card, 12.0, PANEL);
        cv.text(pos2(48.0, 230.0), Align2::LEFT_CENTER, "Стек по раздачам", 20.0, TEXT, true);
        cv.text(pos2(48.0, 256.0), Align2::LEFT_CENTER, "300 000 на старте плюс сумма выигрышей, без учёта новых стеков", 15.0, MUTED, false);
        for (x, c, t) in [(820.0, SERIES_ME, "Мой стек"), (960.0, SERIES_AI, "Если бы всегда слушал ИИ")] {
            cv.line(pos2(x, 230.0), pos2(x + 24.0, 230.0), 3.0, c);
            cv.text(pos2(x + 32.0, 230.0), Align2::LEFT_CENTER, t, 16.0, TEXT, false);
        }
        let plot = rect(130.0, 284.0, 1104.0, 374.0);
        let h = &g.history;
        if h.is_empty() {
            cv.text(plot.center(), Align2::CENTER_CENTER, "График появится после первой раздачи", 19.0, MUTED, false);
            return;
        }
        let mut a = vec![START as f64];
        let mut b = vec![START as f64];
        for r in h {
            a.push(a.last().unwrap() + r.my_net as f64);
            b.push(b.last().unwrap() + r.ai_net as f64);
        }
        let n = a.len() - 1;
        let lo = a.iter().chain(&b).copied().fold(f64::INFINITY, f64::min);
        let hi = a.iter().chain(&b).copied().fold(f64::NEG_INFINITY, f64::max);
        let step = nice_step((hi - lo).max(20_000.0));
        let (lo, hi) = ((lo / step).floor() * step, ((hi / step).ceil() * step).max((lo / step).floor() * step + step));
        let at = |i: usize, v: f64| {
            pos2(
                plot.min.x + plot.width() * i as f32 / n as f32,
                plot.max.y - plot.height() * ((v - lo) / (hi - lo)) as f32,
            )
        };
        let mut v = lo;
        while v <= hi + step * 0.01 {
            let y = at(0, v).y;
            cv.line(pos2(plot.min.x, y), pos2(plot.max.x, y), 1.0, LINE);
            cv.text(pos2(plot.min.x - 12.0, y), Align2::RIGHT_CENTER, &short(v), 14.0, MUTED, false);
            v += step;
        }
        let ticks = n.min(5);
        for k in 0..=ticks {
            let i = n * k / ticks;
            cv.text(pos2(at(i, lo).x, plot.max.y + 20.0), Align2::CENTER_CENTER, &money(i as i64), 14.0, MUTED, false);
        }
        cv.text(pos2(plot.max.x, plot.max.y + 36.0), Align2::RIGHT_CENTER, "раздача", 14.0, MUTED, false);
        // Больше точек, чем пикселей, не нужно.
        let stride = n.div_ceil(1100);
        for (s, c) in [(&b, SERIES_AI), (&a, SERIES_ME)] {
            let pts: Vec<Pos2> =
                (0..=n).filter(|i| i % stride == 0 || *i == n).map(|i| cv.p(at(i, s[i]))).collect();
            cv.ui.painter().line(pts, Stroke::new(2.0 * cv.s.max(0.6), c));
            cv.circle(at(n, s[n]), 6.0, PANEL);
            cv.circle(at(n, s[n]), 4.0, c);
        }
        // Наведение: перекрестие и значения
        let resp = cv.hit(plot, "chart", Sense::hover());
        if let Some(p) = resp.hover_pos() {
            let x = (p.x - cv.o.x) / cv.s;
            let i = (((x - plot.min.x) / plot.width()) * n as f32).round().clamp(0.0, n as f32) as usize;
            let px = at(i, lo).x;
            cv.line(pos2(px, plot.min.y), pos2(px, plot.max.y), 1.0, MUTED);
            for (s, c) in [(&b, SERIES_AI), (&a, SERIES_ME)] {
                cv.circle(at(i, s[i]), 7.0, PANEL);
                cv.circle(at(i, s[i]), 5.0, c);
            }
            let left = if px > plot.max.x - 300.0 { px - 292.0 } else { px + 12.0 };
            let tip = rect(left, plot.min.y + 8.0, 280.0, 92.0);
            cv.fill(tip, 8.0, HOVER);
            cv.text(tip.min + vec2(14.0, 18.0), Align2::LEFT_CENTER, &format!("После раздачи {}", money(i as i64)), 14.0, MUTED, false);
            for (k, (s, c, t)) in [(&a, SERIES_ME, "Мой стек"), (&b, SERIES_AI, "С ИИ")].into_iter().enumerate() {
                let y = tip.min.y + 44.0 + k as f32 * 26.0;
                cv.line(pos2(tip.min.x + 14.0, y), pos2(tip.min.x + 30.0, y), 3.0, c);
                cv.text(pos2(tip.min.x + 38.0, y), Align2::LEFT_CENTER, t, 15.0, TEXT, false);
                cv.text(pos2(tip.max.x - 14.0, y), Align2::RIGHT_CENTER, &money(s[i] as i64), 16.0, TEXT, true);
            }
        }
    }

    fn dossiers(&self, cv: &Cv, g: &Game) {
        let card = rect(1280.0, 198.0, 616.0, 506.0);
        cv.fill(card, 12.0, PANEL);
        cv.text(pos2(1304.0, 230.0), Align2::LEFT_CENTER, "Досье на соперников", 20.0, TEXT, true);
        cv.text(pos2(1304.0, 256.0), Align2::LEFT_CENTER, "Стиль выведен из статистики, ИИ не знает настроек ботов", 15.0, MUTED, false);
        let cols = [1500.0, 1580.0, 1660.0, 1760.0, 1872.0];
        for (x, t) in cols.iter().zip(["VPIP", "PFR", "Агр.", "Фолды", "Раздач"]) {
            cv.text(pos2(*x, 292.0), Align2::RIGHT_CENTER, t, 14.0, MUTED, false);
        }
        for s in 1..engine::SEATS {
            let st = &g.dossier().seats[s];
            let y = 336.0 + (s - 1) as f32 * 74.0;
            cv.line(pos2(1304.0, y - 34.0), pos2(1872.0, y - 34.0), 1.0, LINE);
            cv.text(pos2(1304.0, y - 9.0), Align2::LEFT_CENTER, Game::name(s), 19.0, TEXT, true);
            cv.text(pos2(1304.0, y + 15.0), Align2::LEFT_CENTER, st.label(), 14.0, if st.reliable() { GOLD } else { MUTED }, false);
            let p = |x: Option<f32>| x.map_or("нет".into(), |v| format!("{:.0}%", v * 100.0));
            let vals = [
                p(st.vpip.raw()),
                p(st.pfr.raw()),
                st.aggression().map_or("нет".into(), |a| format!("{a:.1}").replace('.', ",")),
                p(st.fold_rate()),
                money(st.hands as i64),
            ];
            for (x, v) in cols.iter().zip(&vals) {
                cv.text(pos2(*x, y), Align2::RIGHT_CENTER, v, 18.0, if st.reliable() { TEXT } else { MUTED }, true);
            }
        }
    }

    fn mistakes(&self, cv: &Cv, g: &Game) -> Option<Go> {
        let card = rect(24.0, 720.0, 1240.0, 336.0);
        cv.fill(card, 12.0, PANEL);
        cv.text(pos2(48.0, 752.0), Align2::LEFT_CENTER, "Самые дорогие отклонения от совета", 20.0, TEXT, true);
        let mut worst: Vec<_> = g
            .history
            .iter()
            .flat_map(|h| h.advice.iter().filter(|a| !a.followed).map(move |a| (h, a)))
            .filter_map(|(h, a)| Some((h, a, a.ev_advice - a.ev_taken?)))
            .filter(|x| x.2 > 0.0)
            .collect();
        worst.sort_by(|a, b| b.2.total_cmp(&a.2));
        if worst.is_empty() {
            cv.text(pos2(48.0, 800.0), Align2::LEFT_CENTER, "Пока нет ни одного хода, где вы потеряли EV, не послушав ИИ.", 17.0, MUTED, false);
            return None;
        }
        cv.text(pos2(1080.0, 752.0), Align2::RIGHT_CENTER, "потеря EV", 14.0, MUTED, false);
        let mut go = None;
        for (i, (h, a, loss)) in worst.iter().take(5).enumerate() {
            let y = 798.0 + i as f32 * 52.0;
            cv.text(pos2(48.0, y), Align2::LEFT_CENTER, &format!("№{}", h.id), 18.0, TEXT, true);
            let line = format!("{}: совет {}, вы сделали {}", h.actions[a.index].street.ru(), super::history::deed(a.advice), super::history::deed(a.taken));
            cv.text_fit(pos2(150.0, y), Align2::LEFT_CENTER, &line, 17.0, TEXT, false, 760.0);
            cv.text(pos2(1080.0, y), Align2::RIGHT_CENTER, &money((*loss / 100.0).round() as i64 * 100), 18.0, TEXT, true);
            if cv.button(rect(1110.0, y - 20.0, 130.0, 40.0), &format!("Повтор №{}", h.id), 16.0, PLAIN, true) {
                go = Some(Go::Replay(h.id));
            }
        }
        go
    }

    fn actions(&mut self, cv: &Cv, g: &mut Game) {
        let card = rect(1280.0, 720.0, 616.0, 336.0);
        cv.fill(card, 12.0, PANEL);
        cv.text(pos2(1304.0, 752.0), Align2::LEFT_CENTER, "Данные", 20.0, TEXT, true);
        if cv.button(rect(1304.0, 780.0, 270.0, 52.0), "Экспорт в hands.json", 18.0, Paint { fill: GREEN, text: TEXT }, !g.history.is_empty()) {
            self.message = Some(match g.export() {
                Ok(p) => format!("Сохранено {} раздач: {}", g.history.len(), p.display()),
                Err(e) => format!("Не удалось сохранить: {e}"),
            });
        }
        let label = if self.confirm_reset { "Точно начать заново?" } else { "Начать заново" };
        let paint = if self.confirm_reset { Paint { fill: RED, text: TEXT } } else { PLAIN };
        if cv.button(rect(1590.0, 780.0, 282.0, 52.0), label, 18.0, paint, true) {
            if self.confirm_reset {
                g.reset();
                self.message = Some("Новая игра: 300 000 фишек, досье и история пустые.".into());
            }
            self.confirm_reset = !self.confirm_reset;
        }
        let text = self.message.clone().unwrap_or_else(|| {
            "«Начать заново» возвращает 300 000 и очищает досье и историю. Старые файлы остаются в папке pokerface_data.".into()
        });
        cv.wrap(pos2(1304.0, 852.0), &text, 16.0, MUTED, 568.0);
        cv.text(pos2(1304.0, 1030.0), Align2::LEFT_CENTER, &format!("Новых стеков по 300 000: {}", g.rebuys), 16.0, MUTED, false);
    }
}
