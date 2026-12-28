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
use eframe::egui::{self, pos2, Align2, Color32};
use engine::{Action, Chips, PublicEvent, Street, SEATS};

#[derive(Default)]
pub struct TableView {
    /// Положение ползунка рейза 0..1 и ход, для которого оно задано.
    raise: f32,
    raise_for: Option<(u64, usize)>,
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
            let stage = cv.sub(rect(0.0, 64.0, 1520.0, 816.0), scene::SIZE);
            scene::draw(&stage, g.hand.as_ref(), &seats, &g.stacks, g.def().bb);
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

    fn bar(&mut self, cv: &mut Cv, g: &mut Game, over: bool) {
        cv.fill(rect(0.0, 880.0, 1520.0, 200.0), 0.0, Color32::from_rgb(16, 21, 18));
        cv.line(pos2(0.0, 880.0), pos2(1520.0, 880.0), 1.0, LINE);
        let center = pos2(760.0, 980.0);
        if let Some(n) = &g.notice {
            cv.text(pos2(760.0, 906.0), Align2::CENTER_CENTER, n, 17.0, GOLD, false);
        }
        if over {
            let first = g.hand.is_none();
            let label = if first { "Раздать карты" } else { "Следующая раздача" };
            let go = cv.button(rect(600.0, 940.0, 320.0, 80.0), label, 24.0, Paint { fill: GREEN, text: TEXT }, true);
            let key = cv.ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
            if go || key {
                g.deal();
            }
            return;
        }
        let h = g.hand.as_ref().unwrap();
        let to_act = h.to_act().unwrap();
        if g.mode == Mode::Auto {
            let t = if to_act == HERO { "ИИ решает за вас".into() } else { format!("Ходит {}", Game::name(to_act)) };
            cv.text(center, Align2::CENTER_CENTER, &t, 24.0, MUTED, false);
            return;
        }
        if !g.my_turn() {
            cv.text(center, Align2::CENTER_CENTER, &format!("Ходит {}", Game::name(to_act)), 24.0, MUTED, false);
            return;
        }
        let l = h.legal(HERO);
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
            for (i, (n, v)) in presets.iter().enumerate() {
                if cv.button(rect(760.0 + i as f32 * 116.0, 892.0, 108.0, 42.0), n, 17.0, PLAIN, true) {
                    self.raise = to_pos(*v);
                }
            }
            cv.slider(rect(1240.0, 892.0, 244.0, 42.0), "raise", &mut self.raise);
        }
        let t = self.raise as f64;
        let to = if t >= 0.999 { l.max_raise_to } else { snap(l.min_raise_to as f64 + t * t * span, sb, l.min_raise_to, l.max_raise_to) };
        let row = |i: f32| rect(24.0 + i * 368.0, 948.0, 352.0, 108.0);
        if cv.button(row(0.0), "Фолд", 28.0, Paint { fill: RED, text: TEXT }, !l.can_check) {
            act = Some(Action::Fold);
        }
        let all_in_call = l.call > 0 && l.call == me.stack;
        let (label, quiet) = if l.can_check {
            ("Чек".to_string(), Action::Check)
        } else if all_in_call {
            (format!("Колл ва-банк {}", money(l.call)), Action::Call)
        } else {
            (format!("Колл {}", money(l.call)), Action::Call)
        };
        if cv.button(row(1.0), &label, 28.0, Paint { fill: BLUE, text: TEXT }, true) {
            act = Some(quiet);
        }
        let word = if bet == 0 { "Бет" } else { "Рейз до" };
        let label = if l.can_raise { format!("{word} {}", money(to)) } else { "Рейз".into() };
        if cv.button(row(2.0), &label, 28.0, Paint { fill: GREEN, text: TEXT }, l.can_raise) {
            act = Some(Action::RaiseTo(to));
        }
        if cv.button(row(3.0), "Ва-банк", 28.0, Paint { fill: GOLD, text: BG }, l.can_raise) {
            act = Some(Action::RaiseTo(l.max_raise_to));
        }
        cv.text(pos2(24.0, 913.0), Align2::LEFT_CENTER, &format!("Ваш ход. В банке {}", money(pot)), 20.0, TEXT, true);
        cv.text(pos2(400.0, 913.0), Align2::LEFT_CENTER, "Клавиши: F фолд, C чек/колл, R рейз", 15.0, MUTED, false);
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
