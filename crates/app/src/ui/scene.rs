//! Рисует стол по состоянию раздачи. Один и тот же код для игры и для повтора.

use super::kit::*;
use crate::{game::HERO, money, signed};
use eframe::egui::{pos2, vec2, Align2, Color32, Pos2, Vec2};
use engine::{category, evaluate, Action, Card, Chips, Hand, SEATS};

/// Виртуальный размер сцены.
pub const SIZE: Vec2 = vec2(1520.0, 816.0);

const PANELS: [Pos2; SEATS] = [
    pos2(760.0, 764.0),
    pos2(196.0, 594.0),
    pos2(196.0, 278.0),
    pos2(760.0, 142.0),
    pos2(1324.0, 278.0),
    pos2(1324.0, 594.0),
];
const BETS: [Pos2; SEATS] = [
    pos2(715.0, 516.0),
    pos2(372.0, 508.0),
    pos2(372.0, 262.0),
    pos2(715.0, 222.0),
    pos2(1080.0, 262.0),
    pos2(1080.0, 508.0),
];
const BUTTONS: [Pos2; SEATS] = [
    pos2(620.0, 700.0),
    pos2(334.0, 560.0),
    pos2(334.0, 326.0),
    pos2(900.0, 142.0),
    pos2(1186.0, 326.0),
    pos2(1186.0, 560.0),
];

pub struct SeatInfo {
    pub name: String,
    /// Карты, которые можно показать. None — рубашка.
    pub cards: Option<[Card; 2]>,
}

/// Короткая подпись хода.
pub fn say(a: &engine::ActionRec) -> String {
    match a.action {
        Action::Fold => "Фолд".into(),
        Action::Check => "Чек".into(),
        _ if a.all_in => format!("Ва-банк {}", money(a.paid)),
        Action::Call => format!("Колл {}", money(a.paid)),
        Action::RaiseTo(x) if a.to_call == 0 && a.street != engine::Street::Preflop => format!("Бет {}", money(x)),
        Action::RaiseTo(x) => format!("Рейз до {}", money(x)),
    }
}

/// Кто выиграл и с чем.
pub fn outcome(h: &Hand, names: &dyn Fn(usize) -> String) -> Option<String> {
    let r = h.result()?;
    let mut won = [0 as Chips; SEATS];
    r.pots.iter().flat_map(|p| &p.winners).for_each(|&(s, a)| won[s] += a);
    let holes = h.holes_after_end()?;
    let parts: Vec<String> = (0..SEATS)
        .filter(|&s| won[s] > 0)
        .map(|s| {
            let verb = if s == HERO { "забираете" } else { "забирает" };
            let mut t = format!("{} {verb} {}", names(s), money(won[s]));
            if r.showdown {
                let mut c = h.board().to_vec();
                c.extend(holes[s].unwrap());
                t += &format!(" ({})", category(evaluate(&c)).ru());
            }
            t
        })
        .collect();
    Some(parts.join(", "))
}

pub fn draw(cv: &Cv, h: Option<&Hand>, seats: &[SeatInfo; SEATS], stacks: &[Chips; SEATS], bb: Chips) {
    // Стол: борт и сукно
    let felt = rect(120.0, 150.0, 1280.0, 556.0);
    cv.fill(felt.expand(22.0).translate(vec2(0.0, 8.0)), 300.0, Color32::from_black_alpha(90));
    cv.fill(felt.expand(22.0), 300.0, Color32::from_rgb(34, 28, 24));
    cv.fill(felt.expand(15.0), 292.0, Color32::from_rgb(52, 42, 34));
    for i in 0..14 {
        let t = i as f32 / 13.0;
        let r = felt.shrink2(vec2(20.0, 14.0) * i as f32);
        cv.fill(r, 278.0 - 14.0 * i as f32, Color32::from_rgb(19, 74, 48).lerp_to_gamma(FELT, t));
    }
    cv.stroke(felt.shrink(34.0), 244.0, 1.5, Color32::from_white_alpha(16));

    // Борд
    let board = h.map_or(&[][..], |h| h.board());
    let (cw, ch, gap) = (110.0, 154.0, 12.0);
    let x0 = 760.0 - (cw * 5.0 + gap * 4.0) / 2.0;
    for i in 0..5 {
        let r = rect(x0 + i as f32 * (cw + gap), 306.0, cw, ch);
        match board.get(i) {
            Some(&c) => cv.card(r, Some(c), false),
            None => cv.stroke(r, 10.0, 1.5, Color32::from_white_alpha(18)),
        }
    }
    let view = h.map(|h| h.seats());
    if let Some(h) = h {
        let pot = h.pot();
        let text = if h.is_over() { String::new() } else { format!("Банк {}", money(pot)) };
        cv.text(pos2(760.0, 280.0), Align2::CENTER_CENTER, &text, 26.0, TEXT, true);
        if let Some(t) = outcome(h, &|s| seats[s].name.clone()) {
            let w = 720.0;
            cv.fill(rect(760.0 - w / 2.0, 474.0, w, 44.0), 22.0, Color32::from_black_alpha(130));
            cv.text_fit(pos2(760.0, 496.0), Align2::CENTER_CENTER, &t, 22.0, GOLD, true, w - 40.0);
        }
    }

    for s in 0..SEATS {
        let sv = view.map(|v| v[s]).unwrap_or_default();
        let p = PANELS[s];
        let folded = sv.folded;
        let active = h.is_some_and(|h| h.to_act() == Some(s));
        let net = h.and_then(|h| h.result()).map(|r| r.net[s]);

        // Карты
        if sv.dealt && (!folded || s == HERO || seats[s].cards.is_some()) {
            let (w, hh) = if s == HERO { (124.0, 174.0) } else { (72.0, 101.0) };
            let top = if s == HERO { p.y - 38.0 - hh + 8.0 } else { p.y - 38.0 - hh + 12.0 };
            for k in 0..2 {
                let x = p.x - w - 4.0 + k as f32 * (w + 8.0);
                cv.card(rect(x, top, w, hh), seats[s].cards.map(|c| c[k]), folded);
            }
        }

        // Табличка
        let r = rect(p.x - 122.0, p.y - 38.0, 244.0, 76.0);
        let won = net.is_some_and(|n| n > 0);
        cv.fill(r, 12.0, if folded { Color32::from_rgb(17, 22, 20) } else { PANEL });
        cv.stroke(r, 12.0, if active || won { 3.0 } else { 1.0 }, if active || won { GOLD } else { LINE });
        let tone = if folded { MUTED.lerp_to_gamma(PANEL, 0.35) } else { TEXT };
        cv.text(pos2(r.min.x + 16.0, r.min.y + 22.0), Align2::LEFT_CENTER, &seats[s].name, 19.0, if folded { tone } else { MUTED }, false);
        let stack = view.map_or(stacks[s], |_| sv.stack);
        cv.text(pos2(r.min.x + 16.0, r.min.y + 51.0), Align2::LEFT_CENTER, &money(stack), 25.0, tone, true);
        let note = if let Some(n) = net {
            (signed(n), if n > 0 { GOLD } else { MUTED })
        } else if active {
            (if s == HERO { "ваш ход" } else { "ходит" }.into(), GOLD)
        } else {
            let last = h.and_then(|h| h.actions().iter().rev().find(|a| a.seat == s && (a.street == h.street || a.action == Action::Fold || a.all_in)));
            (last.map(say).unwrap_or_default(), MUTED)
        };
        cv.text_fit(pos2(r.max.x - 14.0, r.min.y + 22.0), Align2::RIGHT_CENTER, &note.0, 17.0, note.1, true, 140.0);

        if sv.bet > 0 && net.is_none() {
            cv.chips(BETS[s], sv.bet, bb);
        }
        if h.is_some_and(|h| h.button() == s) {
            cv.circle(BUTTONS[s], 17.0, Color32::from_rgb(240, 238, 228));
            cv.text(BUTTONS[s], Align2::CENTER_CENTER, "D", 19.0, Color32::from_rgb(30, 30, 30), true);
        }
    }
}
