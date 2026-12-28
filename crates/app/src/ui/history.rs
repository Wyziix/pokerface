//! История раздач и пошаговый повтор.

use super::{
    kit::*,
    scene::{self, SeatInfo},
};
use crate::{
    game::{Game, HERO},
    money, signed,
    store::{AdviceRec, HandRecord},
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Sense};
use engine::{Action, SEATS};

#[derive(Default)]
pub struct HistoryView {
    pub selected: Option<u64>,
    pub step: usize,
    only_missed: bool,
    open_cards: bool,
}

pub fn deed(a: Action) -> String {
    match a {
        Action::Fold => "фолд".into(),
        Action::Check => "чек".into(),
        Action::Call => "колл".into(),
        Action::RaiseTo(x) => format!("рейз до {}", money(x)),
    }
}

impl HistoryView {
    pub fn open(&mut self, id: u64) {
        self.selected = Some(id);
        self.step = 0;
    }

    pub fn ui(&mut self, cv: &mut Cv, history: &[HandRecord]) {
        self.list(cv, history);
        let current = self.selected.and_then(|id| history.iter().find(|h| h.id == id)).or(history.last());
        match current {
            Some(h) => self.replay(cv, h),
            None => {
                cv.text(pos2(1200.0, 520.0), Align2::CENTER_CENTER, "Сыгранных раздач пока нет", 26.0, TEXT, true);
                cv.text(pos2(1200.0, 560.0), Align2::CENTER_CENTER, "Сыграйте раздачу на вкладке «Стол», она появится здесь.", 19.0, MUTED, false);
            }
        }
    }

    fn list(&mut self, cv: &mut Cv, history: &[HandRecord]) {
        let side = rect(0.0, 64.0, 560.0, 1016.0);
        cv.fill(side, 0.0, PANEL);
        let missed = history.iter().filter(|h| !h.followed()).count();
        let tabs = [(format!("Все {}", history.len()), true), (format!("Не по ИИ {missed}"), true)];
        if let Some(i) = cv.segments(rect(20.0, 82.0, 520.0, 46.0), &tabs, self.only_missed as usize, 18.0) {
            self.only_missed = i == 1;
        }
        let head = [(24.0, "Раздача", Align2::LEFT_CENTER), (366.0, "Мой итог", Align2::RIGHT_CENTER), (536.0, "Итог с ИИ", Align2::RIGHT_CENTER)];
        for (x, t, a) in head {
            cv.text(pos2(x, 152.0), a, t, 15.0, MUTED, false);
        }
        let rows: Vec<usize> = (0..history.len()).rev().filter(|&i| !self.only_missed || !history[i].followed()).collect();
        let area = cv.r(rect(0.0, 170.0, 560.0, 904.0));
        let (s, row_h) = (cv.s, 62.0 * cv.s);
        let last = history.last().map(|h| h.id);
        let mut child = cv.ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(&mut child, row_h, rows.len(), |ui, range| {
            for i in range {
                let h = &history[rows[i]];
                let (r, resp) = ui.allocate_exact_size(vec2(area.width(), row_h), Sense::click());
                if resp.clicked() {
                    self.open(h.id);
                }
                let cv = Cv { ui, s, o: r.min };
                let on = self.selected.or(last) == Some(h.id);
                if on || resp.hovered() {
                    cv.fill(rect(10.0, 2.0, 536.0, 58.0), 8.0, if on { HOVER } else { RAISED });
                }
                if let Some(c) = h.seats[HERO].cards {
                    cv.card(rect(24.0, 7.0, 34.0, 48.0), Some(c[0]), false);
                    cv.card(rect(62.0, 7.0, 34.0, 48.0), Some(c[1]), false);
                }
                cv.text(pos2(112.0, 21.0), Align2::LEFT_CENTER, &format!("№{}", h.id), 18.0, TEXT, true);
                if h.followed() {
                    cv.text(pos2(112.0, 43.0), Align2::LEFT_CENTER, h.mode.ru(), 14.0, MUTED, false);
                } else {
                    cv.circle(pos2(118.0, 43.0), 5.0, GOLD);
                    cv.text(pos2(130.0, 43.0), Align2::LEFT_CENTER, "не по ИИ", 14.0, GOLD, false);
                }
                let tone = |n: i64| if n == 0 { MUTED } else { TEXT };
                cv.text(pos2(366.0, 31.0), Align2::RIGHT_CENTER, &signed(h.my_net), 19.0, tone(h.my_net), true);
                cv.text(pos2(536.0, 31.0), Align2::RIGHT_CENTER, &signed(h.ai_net), 19.0, tone(h.ai_net), h.ai_net != h.my_net);
            }
        });
    }

    fn replay(&mut self, cv: &mut Cv, h: &HandRecord) {
        let n = h.actions.len();
        self.step = self.step.min(n);
        let state = h.replay(self.step);
        let over = state.is_over();
        cv.text(pos2(592.0, 98.0), Align2::LEFT_CENTER, &format!("Раздача №{}", h.id), 26.0, TEXT, true);
        cv.text(pos2(592.0, 128.0), Align2::LEFT_CENTER, &format!("{}, блайнды {}/{}", h.table, money(h.sb), money(h.bb)), 16.0, MUTED, false);
        cv.toggle(rect(1640.0, 84.0, 260.0, 34.0), "Открыть все карты", &mut self.open_cards);
        let seats: [SeatInfo; SEATS] = std::array::from_fn(|i| SeatInfo {
            name: Game::name(i).into(),
            cards: h.seats[i].cards.filter(|_| i == HERO || self.open_cards || (over && h.seats[i].shown)),
        });
        // Кнопок в повторе нет, поэтому пустой низ сцены обрезаем.
        let area = rect(592.0, 144.0, 1304.0, 688.0);
        let stage = cv.sub(area, vec2(scene::SIZE.x, 912.0));
        scene::draw(&stage, Some(&state), &seats, &h.stacks(), None);
        cv.fill(rect(562.0, area.max.y, 1358.0, 1080.0 - area.max.y), 0.0, BG);

        // Управление
        let y = 846.0;
        let go = |cv: &Cv, x: f32, t: &str, on: bool| cv.button(rect(x, y, 130.0, 46.0), t, 18.0, PLAIN, on);
        if go(cv, 592.0, "В начало", self.step > 0) {
            self.step = 0;
        }
        if go(cv, 732.0, "Назад", self.step > 0) {
            self.step -= 1;
        }
        if go(cv, 872.0, "Вперёд", self.step < n) {
            self.step += 1;
        }
        if go(cv, 1012.0, "В конец", self.step < n) {
            self.step = n;
        }
        cv.ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowRight) && self.step < n {
                self.step += 1;
            }
            if i.key_pressed(egui::Key::ArrowLeft) && self.step > 0 {
                self.step -= 1;
            }
        });
        let mut t = self.step as f32 / n.max(1) as f32;
        if cv.slider(rect(1180.0, y, 560.0, 46.0), "replay", &mut t) {
            self.step = (t * n as f32).round() as usize;
        }
        cv.text(pos2(1890.0, y + 23.0), Align2::RIGHT_CENTER, &format!("Ход {} из {n}", self.step), 18.0, MUTED, false);

        // Совет на текущем ходу, иначе следующая развилка
        let bar = rect(592.0, 908.0, 1304.0, 152.0);
        cv.fill(bar, 12.0, PANEL);
        match h.advice.iter().find(|a| a.index == self.step) {
            Some(a) => advice_card(cv, a),
            None => {
                let next = h.advice.iter().find(|a| !a.followed && a.index > self.step);
                let text = match (next, h.followed()) {
                    (Some(_), _) => "Дальше в раздаче есть ход, где вы не послушали ИИ.",
                    (None, true) => "Все ваши ходы в этой раздаче совпали с советом ИИ.",
                    (None, false) => "Расхождение с ИИ было раньше.",
                };
                cv.text(pos2(616.0, 952.0), Align2::LEFT_CENTER, text, 19.0, TEXT, false);
                cv.text(
                    pos2(616.0, 986.0),
                    Align2::LEFT_CENTER,
                    &format!("Ваш итог {}, с ИИ на той же колоде {}", signed(h.my_net), signed(h.ai_net)),
                    17.0,
                    MUTED,
                    false,
                );
                let jump = h.advice.iter().find(|a| !a.followed);
                if let Some(a) = jump {
                    if cv.button(rect(1610.0, 930.0, 262.0, 50.0), "К расхождению", 18.0, PLAIN, true) {
                        self.step = a.index;
                    }
                }
            }
        }
    }
}

fn advice_card(cv: &Cv, a: &AdviceRec) {
    let col = |x: f32, k: &str, v: &str, c: Color32| {
        cv.text(pos2(x, 938.0), Align2::LEFT_CENTER, k, 15.0, MUTED, false);
        cv.text_fit(pos2(x, 970.0), Align2::LEFT_CENTER, v, 25.0, c, true, 290.0);
    };
    col(616.0, "ИИ советовал", &a.label, TEXT);
    let mine = deed(a.taken).to_uppercase();
    col(930.0, if a.followed { "Вы сделали так же" } else { "Вы не послушали" }, &mine, if a.followed { TEXT } else { GOLD });
    col(1250.0, "Шанс на победу", &format!("{:.0}%", a.win * 100.0), TEXT);
    let ev = |x: f32| signed((x / 100.0).round() as i64 * 100);
    col(1430.0, "EV совета", &ev(a.ev_advice), TEXT);
    if let (Some(t), false) = (a.ev_taken, a.followed) {
        col(1650.0, "EV вашего хода", &ev(t), TEXT);
    }
    cv.text_fit(pos2(616.0, 1026.0), Align2::LEFT_CENTER, &a.reason, 18.0, MUTED, false, 1250.0);
}
