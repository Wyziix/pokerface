//! Экран стола: сцена, ход раздачи, мои кнопки.

use super::{
    kit::*,
    scene::{self, SeatInfo},
};
use crate::{
    game::{Game, Speed, HERO},
    money,
    store::Mode,
};
use eframe::egui::{self, pos2, Align2, Color32, Rect};
use std::time::{Duration, Instant};
use engine::{Action, Chips, PublicEvent, Street, SEATS};

#[derive(Default)]
pub struct TableView {
    /// Положение ползунка рейза 0..1 и ход, для которого оно задано.
    raise: f32,
    raise_for: Option<(u64, usize)>,
    /// Ход, выбранный заранее, и раздача, к которой он относится.
    pre: Option<(Pre, u64)>,
    result: Option<String>,
    /// Чей ход идёт и когда начался: для часов на табличке.
    turn: Option<((u64, usize), Instant)>,
}

/// Кнопки, которые можно нажать до своего хода. Срабатывают один раз.
#[derive(Clone, Copy, PartialEq)]
enum Pre {
    Check,
    CallAny,
    CheckFold,
    Fold,
}

impl Pre {
    const ALL: [(Pre, &'static str); 4] =
        [(Pre::Check, "ЧЕК"), (Pre::CallAny, "КОЛЛ ЛЮБОЙ"), (Pre::CheckFold, "ЧЕК / ФОЛД"), (Pre::Fold, "ФОЛД")];

    /// Что делать, когда ход дошёл. None: условие не выполнено, решает игрок.
    fn action(self, can_check: bool) -> Option<Action> {
        match self {
            Pre::Check => can_check.then_some(Action::Check),
            Pre::CallAny => Some(if can_check { Action::Check } else { Action::Call }),
            // Бесплатно карты не сбрасываем.
            Pre::CheckFold | Pre::Fold => Some(if can_check { Action::Check } else { Action::Fold }),
        }
    }
}

/// Место белых кнопок: два ряда по две.
fn cell(i: usize) -> Rect {
    rect(998.0 + (i % 2) as f32 * 256.0, 934.0 + (i / 2) as f32 * 62.0, 250.0, 56.0)
}

/// Округляет рейз до половины малого блайнда, не выходя за границы.
fn snap(x: f64, sb: Chips, lo: Chips, hi: Chips) -> Chips {
    let unit = (sb / 2).max(1);
    let v = (x / unit as f64).round() as Chips * unit;
    v.clamp(lo, hi)
}

impl TableView {
    pub fn ui(&mut self, cv: &mut Cv, g: &mut Game, overlay_on: bool, opacity: &mut f32) {
        let over = g.hand.as_ref().is_none_or(|h| h.is_over());
        let holes = g.hand.as_ref().and_then(|h| h.holes_after_end());
        let shown: [bool; SEATS] = std::array::from_fn(|i| {
            g.hand.as_ref().is_some_and(|h| {
                h.events().iter().any(|e| matches!(e, PublicEvent::Shown { seat, .. } if *seat == i))
            })
        });
        let mine = g.hand.as_ref().map(|h| h.view(HERO).hole);
        let seats: [SeatInfo; SEATS] = std::array::from_fn(|i| SeatInfo {
            name: Game::name(i).into(),
            cards: if i == HERO { mine } else { holes.and_then(|h| h[i]).filter(|_| shown[i]) },
        });
        {
            let key = g.hand.as_ref().filter(|h| !h.is_over()).map(|h| (g.hands, h.actions().len()));
            if key != self.turn.map(|t| t.0) {
                self.turn = key.map(|k| (k, Instant::now()));
            }
            let clock = self.turn.map(|t| t.1.elapsed().as_secs_f32());
            if clock.is_some() {
                cv.ui.ctx().request_repaint_after(Duration::from_millis(100));
            }
            let stage = cv.sub(rect(0.0, 64.0, 1520.0, 1016.0), scene::SIZE);
            scene::draw(&stage, g.hand.as_ref(), &seats, &g.stacks, clock);
        }
        if let Some(t) = g.hand.as_ref().and_then(|h| scene::outcome(h, &|s| Game::name(s).into())) {
            self.result = Some(format!("[№{}] {t}", g.hands));
        }
        self.log(cv, g, overlay_on, opacity);
        self.bar(cv, g, over);
    }

    fn log(&mut self, cv: &mut Cv, g: &mut Game, overlay_on: bool, opacity: &mut f32) {
        let side = rect(1520.0, 64.0, 400.0, 1016.0);
        cv.fill(side, 0.0, PANEL);
        cv.text(pos2(1540.0, 92.0), Align2::LEFT_CENTER, "Темп игры", 15.0, MUTED, false);
        let items = Speed::ALL.map(|s| (s.ru().to_string(), true));
        if let Some(i) = cv.segments(rect(1540.0, 108.0, 360.0, 42.0), &items, g.speed as usize, 17.0) {
            g.speed = Speed::ALL[i];
        }
        cv.toggle(rect(1540.0, 162.0, 360.0, 32.0), "Сдавать автоматически", &mut g.auto_deal);
        let mut y = 212.0;
        if overlay_on {
            cv.text(pos2(1540.0, 220.0), Align2::LEFT_CENTER, "Фон подсказки", 15.0, MUTED, false);
            let mut t = (*opacity - 0.35) / 0.65;
            if cv.slider(rect(1674.0, 206.0, 214.0, 28.0), "opacity", &mut t) {
                *opacity = 0.35 + t * 0.65;
            }
            y = 250.0;
        }
        cv.line(pos2(1540.0, y), pos2(1900.0, y), 1.0, LINE);
        cv.text(pos2(1540.0, y + 26.0), Align2::LEFT_CENTER, "Ход раздачи", 19.0, TEXT, true);
        let Some(h) = &g.hand else { return };
        let mut lines: Vec<(Option<usize>, String)> = vec![];
        for e in h.events() {
            match e {
                PublicEvent::HandStart { .. } => lines.push((None, "Префлоп".into())),
                PublicEvent::Board { street, .. } => {
                    let t = street.ru();
                    let mut c = t.chars();
                    let cap: String = c.next().into_iter().flat_map(char::to_uppercase).chain(c).collect();
                    lines.push((None, cap));
                }
                PublicEvent::Action(a) => lines.push((Some(a.seat), scene::say(a))),
                _ => {}
            }
        }
        // Ниже середины панели по умолчанию стоит оверлей.
        let bottom = if overlay_on { 500.0 } else { 1060.0 };
        let fits = ((bottom - y - 50.0) / 27.0) as usize;
        for (i, (seat, t)) in lines.iter().skip(lines.len().saturating_sub(fits)).enumerate() {
            let ly = y + 60.0 + i as f32 * 27.0;
            match seat {
                None => {
                    cv.text(pos2(1540.0, ly), Align2::LEFT_CENTER, t, 15.0, GOLD, true);
                }
                Some(s) => {
                    cv.text(pos2(1540.0, ly), Align2::LEFT_CENTER, Game::name(*s), 17.0, if *s == HERO { TEXT } else { MUTED }, *s == HERO);
                    cv.text(pos2(1900.0, ly), Align2::RIGHT_CENTER, t, 17.0, TEXT, false);
                }
            }
        }
    }

    /// Белая строка слева внизу: чем кончилась последняя раздача.
    fn last_result(&self, cv: &Cv, g: &Game) {
        let r = rect(24.0, 996.0, 520.0, 56.0);
        let white = Color32::from_rgb(232, 236, 240);
        if let Some(n) = &g.notice {
            cv.fill(rect(24.0, 934.0, 520.0, 56.0), 5.0, white);
            cv.text_fit(pos2(42.0, 962.0), Align2::LEFT_CENTER, n, 17.0, Color32::from_rgb(168, 40, 40), true, 484.0);
        }
        let Some(t) = &self.result else { return };
        cv.fill(r, 5.0, white);
        cv.text_fit(pos2(42.0, 1024.0), Align2::LEFT_CENTER, t, 17.0, Color32::from_rgb(70, 76, 82), false, 484.0);
    }

    fn bar(&mut self, cv: &mut Cv, g: &mut Game, over: bool) {
        self.last_result(cv, g);
        if over {
            self.pre = None;
            let label = if g.hand.is_none() { "РАЗДАТЬ КАРТЫ" } else { "СЛЕДУЮЩАЯ РАЗДАЧА" };
            let go = cv.radio(cell(0).union(cell(1)), label, 21.0, false, true);
            let key = cv.ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
            if go || key {
                g.deal();
            }
            return;
        }
        if g.mode == Mode::Auto {
            self.pre = None;
            let r = cell(2).union(cell(3));
            cv.fill(r, 5.0, Color32::from_rgba_unmultiplied(14, 15, 17, 225));
            cv.text(r.center(), Align2::CENTER_CENTER, "ИИ играет за вас", 20.0, TEXT, true);
            return;
        }
        let h = g.hand.as_ref().unwrap();
        if !g.my_turn() {
            let me = h.seats()[HERO];
            if me.folded || me.stack == 0 {
                return;
            }
            for (i, (p, label)) in Pre::ALL.into_iter().enumerate() {
                let on = self.pre == Some((p, g.hands));
                if cv.radio(cell(i), label, 19.0, on, true) {
                    self.pre = (!on).then_some((p, g.hands));
                }
            }
            return;
        }
        let l = h.legal(HERO);
        if let Some((p, hand)) = self.pre.take() {
            if let Some(a) = p.action(l.can_check).filter(|_| hand == g.hands) {
                g.act(a);
                return;
            }
        }
        let me = h.seats()[HERO];
        let (sb, bb, pot, bet) = (g.def().sb, g.def().bb, h.pot(), h.view(HERO).current_bet);
        let key = (g.hands, h.actions().len());
        let preflop = h.street == Street::Preflop;
        let span = (l.max_raise_to - l.min_raise_to).max(1) as f64;
        // Ползунок квадратичный: мелкие размеры выбирать удобнее.
        let to_pos = |x: Chips| (((x - l.min_raise_to) as f64 / span).clamp(0.0, 1.0)).sqrt() as f32;
        let presets: Vec<(&str, Chips)> = if preflop {
            let base = bet.max(bb) as f64;
            [("Мин", 0.0), ("2,5x", 2.5), ("3x", 3.0), ("4x", 4.0)].iter().map(|&(n, k)| (n, snap(base * k, sb, l.min_raise_to, l.max_raise_to))).collect()
        } else {
            let after = (pot + l.call) as f64;
            [("Мин", 0.0), ("½ банка", 0.5), ("¾ банка", 0.75), ("Банк", 1.0)]
                .iter()
                .map(|&(n, k)| (n, snap(bet as f64 + after * k, sb, l.min_raise_to, l.max_raise_to)))
                .collect()
        };
        if self.raise_for != Some(key) {
            self.raise_for = Some(key);
            self.raise = to_pos(presets[1].1);
        }
        let mut act = None;
        if l.can_raise && l.max_raise_to > l.min_raise_to {
            cv.fill(rect(560.0, 934.0, 426.0, 118.0), 5.0, Color32::from_rgba_unmultiplied(14, 15, 17, 225));
            for (i, (n, v)) in presets.iter().enumerate() {
                if cv.button(rect(570.0 + i as f32 * 102.5, 944.0, 98.0, 42.0), n, 16.0, PLAIN, true) {
                    self.raise = to_pos(*v);
                }
            }
            cv.slider(rect(588.0, 992.0, 370.0, 34.0), "raise", &mut self.raise);
            cv.text(pos2(773.0, 1038.0), Align2::CENTER_CENTER, "F фолд, C чек или колл, R рейз", 14.0, MUTED, false);
        }
        let t = self.raise as f64;
        let to = if t >= 0.999 { l.max_raise_to } else { snap(l.min_raise_to as f64 + t * t * span, sb, l.min_raise_to, l.max_raise_to) };
        let all_in_call = l.call > 0 && l.call == me.stack;
        let (label, quiet) = if l.can_check {
            ("ЧЕК".to_string(), Action::Check)
        } else if all_in_call {
            (format!("КОЛЛ ВА-БАНК {}", money(l.call)), Action::Call)
        } else {
            (format!("КОЛЛ {}", money(l.call)), Action::Call)
        };
        if cv.radio(cell(0), &label, 19.0, false, true) {
            act = Some(quiet);
        }
        let word = if bet == 0 { "БЕТ" } else { "РЕЙЗ ДО" };
        let label = if l.can_raise { format!("{word} {}", money(to)) } else { "РЕЙЗ".into() };
        if cv.radio(cell(1), &label, 19.0, false, l.can_raise) {
            act = Some(Action::RaiseTo(to));
        }
        if cv.radio(cell(3), "ФОЛД", 19.0, false, !l.can_check) {
            act = Some(Action::Fold);
        }
        if cv.radio(cell(2), "ВА-БАНК", 19.0, false, l.can_raise) {
            act = Some(Action::RaiseTo(l.max_raise_to));
        }
        // До моего хода на этом месте были другие кнопки: клик, который метил в них, не считаем.
        if self.turn.is_none_or(|t| t.1.elapsed() < Duration::from_millis(400)) {
            act = None;
        }
        // Физические клавиши, чтобы работало и в русской раскладке.
        let pressed = |k: egui::Key| {
            cv.ui.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { key, physical_key, pressed: true, repeat: false, .. }
                        if physical_key.unwrap_or(*key) == k)
                })
            })
        };
        if pressed(egui::Key::F) && !l.can_check {
            act = Some(Action::Fold);
        } else if pressed(egui::Key::C) {
            act = Some(quiet);
        } else if pressed(egui::Key::R) && l.can_raise {
            act = Some(Action::RaiseTo(to));
        }
        if let Some(a) = act {
            g.act(a);
        }
    }
}
