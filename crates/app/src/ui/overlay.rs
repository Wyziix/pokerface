//! Оверлей: отдельное окно поверх всех. Знает только то, что пришло по каналу от подсказчика.

use super::kit::*;
use crate::{
    action_label,
    advisor::{Focus, OverlayMsg},
    game::Game,
};
use ai::Advice;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Sense, ViewportBuilder, ViewportCommand, ViewportId};
use engine::{Action, Legal};
use std::sync::mpsc::Receiver;

pub const W: f32 = 384.0;
pub const H: f32 = 540.0;

pub fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("pokerface-overlay")
}

pub fn builder(at: Option<Pos2>) -> ViewportBuilder {
    let b = ViewportBuilder::default()
        .with_title("Подсказка ИИ")
        .with_inner_size([W, H])
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false);
    match at {
        Some(p) => b.with_position(p),
        None => b,
    }
}

enum State {
    Wait,
    Thinking,
    Advice(Box<Advice>, Legal),
}

pub struct Overlay {
    rx: Receiver<OverlayMsg>,
    state: State,
    focus: Option<Focus>,
    /// Непрозрачность фона 0.35..1.
    pub opacity: f32,
    /// Пользователь закрыл окно.
    pub closed: bool,
}

impl Overlay {
    pub fn new(rx: Receiver<OverlayMsg>) -> Self {
        Overlay { rx, state: State::Wait, focus: None, opacity: 0.86, closed: false }
    }

    pub fn receive(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                OverlayMsg::Thinking => self.state = State::Thinking,
                OverlayMsg::Advice { advice, legal, focus } => {
                    self.state = State::Advice(advice, legal);
                    self.focus = focus.or(self.focus.take());
                }
                OverlayMsg::Wait { focus } => {
                    self.state = State::Wait;
                    self.focus = focus.or(self.focus.take());
                }
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.receive();
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            self.closed = true;
        }
        let area = Rect::from_min_size(ui.max_rect().min, vec2(W, H));
        let drag = ui.interact(area, ui.scope_id().with("drag"), Sense::drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let cv = Cv::fit(ui, area, vec2(W, H));
        let a = (self.opacity * 255.0) as u8;
        let full = rect(0.0, 0.0, W, H);
        cv.fill(full, 16.0, Color32::from_rgba_unmultiplied(13, 17, 15, a));
        cv.stroke(full, 16.0, 1.0, Color32::from_white_alpha(38));
        cv.text(pos2(20.0, 26.0), Align2::LEFT_CENTER, "Подсказка ИИ", 15.0, MUTED, false);
        let x = rect(W - 42.0, 10.0, 32.0, 32.0);
        let close = cv.hit(x, "close", Sense::click());
        let c = if close.hovered() { TEXT } else { MUTED };
        let m = x.center();
        cv.line(m + vec2(-6.0, -6.0), m + vec2(6.0, 6.0), 2.0, c);
        cv.line(m + vec2(-6.0, 6.0), m + vec2(6.0, -6.0), 2.0, c);
        if close.clicked() {
            self.closed = true;
        }

        // Главное: одно действие
        let hero = rect(16.0, 48.0, W - 32.0, 92.0);
        let (label, fill, ink) = match &self.state {
            State::Wait => ("ЖДИ ХОДА".to_string(), Color32::from_rgba_unmultiplied(31, 39, 35, a), MUTED),
            State::Thinking => ("СЧИТАЮ".to_string(), Color32::from_rgba_unmultiplied(31, 39, 35, a), MUTED),
            State::Advice(adv, l) => {
                let fill = match adv.action {
                    Action::Fold => RED,
                    Action::Check => Color32::from_rgb(66, 80, 73),
                    Action::Call => BLUE,
                    Action::RaiseTo(x) if x == l.max_raise_to => GOLD,
                    Action::RaiseTo(_) => GREEN,
                };
                (action_label(adv.action, l), fill, if fill == GOLD { BG } else { TEXT })
            }
        };
        cv.fill(hero, 12.0, fill);
        cv.text_fit(hero.center(), Align2::CENTER_CENTER, &label, 44.0, ink, true, hero.width() - 28.0);

        if let State::Advice(adv, _) = &self.state {
            cv.wrap(pos2(20.0, 152.0), &adv.reason, 16.0, TEXT, W - 40.0);
            let dash = || "нет ставки".to_string();
            let rows = [
                ("Шанс на победу", percent(adv.win)),
                ("Шансы банка", adv.pot_odds.map_or_else(dash, |o| format!("нужно {}", percent(o)))),
                ("EV", crate::signed((adv.ev / 100.0).round() as i64 * 100)),
                ("Вероятность блефа", adv.bluff_prob.map_or_else(dash, percent)),
            ];
            for (i, (k, v)) in rows.iter().enumerate() {
                let y = 214.0 + i as f32 * 27.0;
                cv.text(pos2(20.0, y), Align2::LEFT_CENTER, k, 16.0, MUTED, false);
                cv.text(pos2(W - 20.0, y), Align2::RIGHT_CENTER, v, 17.0, TEXT, true);
            }
        } else {
            cv.wrap(pos2(20.0, 152.0), "Решение появится, когда очередь дойдёт до вас.", 16.0, MUTED, W - 40.0);
        }

        cv.line(pos2(20.0, 322.0), pos2(W - 20.0, 322.0), 1.0, Color32::from_white_alpha(30));
        match &self.focus {
            Some(f) => dossier(&cv, f),
            None => {
                cv.text(pos2(20.0, 348.0), Align2::LEFT_CENTER, "Досье появится после первых ходов", 16.0, MUTED, false);
            }
        }
    }
}

fn percent(x: f32) -> String {
    format!("{:.0}%", x * 100.0)
}

fn dossier(cv: &Cv, f: &Focus) {
    let s = &f.stats;
    let ok = s.reliable();
    cv.text(pos2(20.0, 350.0), Align2::LEFT_CENTER, Game::name(f.seat), 22.0, TEXT, true);
    cv.text(pos2(W - 20.0, 350.0), Align2::RIGHT_CENTER, s.label(), 16.0, if ok { GOLD } else { MUTED }, true);
    let p = |x: Option<f32>| x.map_or("нет данных".into(), percent);
    let rows = [
        ("Играет рук (VPIP)", p(s.vpip.raw())),
        ("Повышает (PFR)", p(s.pfr.raw())),
        ("Агрессия", s.aggression().map_or("нет данных".into(), |a| format!("{a:.1}").replace('.', ","))),
        ("Сбрасывает на ставку", p(s.fold_rate())),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = 384.0 + i as f32 * 27.0;
        cv.text(pos2(20.0, y), Align2::LEFT_CENTER, k, 16.0, MUTED, false);
        cv.text(pos2(W - 20.0, y), Align2::RIGHT_CENTER, v, 17.0, if ok { TEXT } else { MUTED }, true);
    }
    let note = if ok {
        format!("По {} раздачам", s.hands)
    } else {
        format!("Раздач: {} из {}, пока беру среднего игрока", s.hands, ai::dossier::MIN_HANDS)
    };
    cv.text_fit(pos2(20.0, 504.0), Align2::LEFT_CENTER, &note, 14.0, MUTED, false, W - 40.0);
}
