//! Пять ботов с разными стилями. Каждый читает общее досье стола и подстраивается под соперников,
//! но с разным весом: у коллера внимание слабое, у агрессивного и блефера сильное.

use crate::{
    combos::preflop_strength,
    dossier::{Dossier, Read},
    brain::lateness,
};
use engine::{cards::mask, eval::evaluate_mask, Action, Card, Chips, PlayerView, Rng, Street, SEATS};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub name: &'static str,
    pub kind: &'static str,
    /// Доля рук, с которыми входит в банк и повышает.
    pub vpip: f32,
    pub pfr: f32,
    pub threebet: f32,
    /// Как часто ставит сильную руку.
    pub value: f32,
    /// Как часто ставит с пустой рукой.
    pub bluff: f32,
    /// Сдвиг порога колла: больше — платит чаще.
    pub loose: f32,
    /// Размер ставки, доля банка.
    pub size: (f32, f32),
    /// Насколько доверяет досье.
    pub memory: f32,
    /// Доля полностью случайных ходов.
    pub chaos: f32,
}

pub const STYLES: [Style; 5] = [
    Style { name: "#131807", kind: "осторожный", vpip: 0.17, pfr: 0.12, threebet: 0.04, value: 0.80, bluff: 0.08, loose: -0.06, size: (0.45, 0.70), memory: 0.7, chaos: 0.0 },
    Style { name: "#29280", kind: "агрессивный", vpip: 0.34, pfr: 0.27, threebet: 0.12, value: 0.88, bluff: 0.30, loose: 0.02, size: (0.60, 1.00), memory: 1.0, chaos: 0.0 },
    Style { name: "#152979", kind: "коллер", vpip: 0.48, pfr: 0.06, threebet: 0.02, value: 0.45, bluff: 0.05, loose: 0.13, size: (0.35, 0.60), memory: 0.3, chaos: 0.0 },
    Style { name: "#153198", kind: "блефер", vpip: 0.36, pfr: 0.24, threebet: 0.11, value: 0.75, bluff: 0.55, loose: 0.0, size: (0.65, 1.10), memory: 1.0, chaos: 0.0 },
    Style { name: "#143228", kind: "случайный", vpip: 0.35, pfr: 0.15, threebet: 0.07, value: 0.60, bluff: 0.25, loose: 0.03, size: (0.30, 1.20), memory: 0.5, chaos: 0.45 },
];

/// Эквити против случайных рук, быстрая грубая оценка.
fn rough_equity(hole: [Card; 2], board: &[Card], n: u32, rng: &mut Rng) -> f32 {
    let h = mask(&hole);
    let b = mask(board);
    let mut won = 0;
    for _ in 0..n {
        let mut used = h | b;
        let mut draw = |rng: &mut Rng| loop {
            let c = Card(rng.below(52) as u8).bit();
            if c & used == 0 {
                used |= c;
                return c;
            }
        };
        let v = draw(rng) | draw(rng);
        let mut full = b;
        for _ in board.len()..5 {
            full |= draw(rng);
        }
        let (x, y) = (evaluate_mask(h | full), evaluate_mask(v | full));
        won += if x > y { 2 } else if x == y { 1 } else { 0 };
    }
    won as f32 / (2 * n) as f32
}

fn raise_to(view: &PlayerView, target: f32) -> Action {
    let l = view.legal;
    let me = view.seats[view.seat];
    let unit = (view.sb / 2).max(1);
    let mut to = (target as Chips + unit / 2) / unit * unit;
    if to >= me.bet + me.stack * 6 / 10 {
        to = l.max_raise_to;
    }
    Action::RaiseTo(to.clamp(l.min_raise_to, l.max_raise_to))
}

fn passive(view: &PlayerView, call: bool) -> Action {
    if view.legal.can_check {
        Action::Check
    } else if call {
        Action::Call
    } else {
        Action::Fold
    }
}

/// Насколько черта соперника отличается от средней, с учётом внимания бота и размера выборки.
fn lean(style: &Style, r: &Read, value: f32, average: f32) -> f32 {
    (value - average) * style.memory * r.confidence
}

pub fn bot_decide(style: &Style, view: &PlayerView, dossier: &Dossier, rng: &mut Rng) -> Action {
    let l = view.legal;
    if rng.f32() < style.chaos {
        return chaos(style, view, rng);
    }
    let raises = view.actions.iter().filter(|a| a.street == view.street && a.is_raise()).count();
    let aggressor = view.actions.iter().rev().find(|a| a.is_raise() && a.seat != view.seat);
    let bb = view.bb as f32;
    if view.street == Street::Preflop {
        let p = preflop_strength(view.hole) + rng.range(-0.04, 0.04);
        let pos = 0.8 + 0.45 * lateness(view, view.seat);
        if raises == 0 {
            if l.can_raise && p > 1.0 - style.pfr * pos {
                let limpers = view.actions.iter().filter(|a| a.action == Action::Call).count() as f32;
                return raise_to(view, (rng.range(2.2, 3.2) + limpers) * bb);
            }
            return passive(view, p > 1.0 - style.vpip * pos);
        }
        // Против рейза: чем уже диапазон рейзера по досье, тем строже отбор.
        let r = aggressor.map_or(dossier.seats[view.seat].read(), |a| dossier.seats[a.seat].read());
        let adj = 1.0 + 2.0 * lean(style, &r, r.pfr, 0.18).clamp(-0.25, 0.25);
        let deep = 0.45f32.powi(raises as i32 - 1);
        let three = style.threebet * adj * deep;
        let price = l.call as f32 / (view.pot + l.call) as f32; // 0.2..0.5
        // Чем дороже колл в блайндах, тем уже диапазон.
        let cost = (1.0 + l.call as f32 / (20.0 * bb)).powf(-0.8);
        let cont = style.vpip * 0.80 * adj * deep.sqrt() * (1.35 - price) * cost;
        let light = style.bluff * 0.06 * deep;
        if l.can_raise && (p > 1.0 - three || rng.f32() < light) {
            return raise_to(view, view.current_bet as f32 * rng.range(2.6, 3.4));
        }
        return passive(view, p > 1.0 - cont.min(0.9) || (p > 0.97 && l.call < view.bb * 40) || p > 0.985);
    }

    let live = (0..SEATS).filter(|&s| s != view.seat && view.seats[s].live()).count() as f32;
    let e = rough_equity(view.hole, &view.board, 60, rng) - 0.03 * (live - 1.0);
    let pot = view.pot as f32;
    if l.can_check {
        // Сколько в среднем сбрасывают соперники: блефер и агрессор этим пользуются.
        let folds = (0..SEATS)
            .filter(|&s| s != view.seat && view.seats[s].live())
            .map(|s| {
                let r = dossier.seats[s].read();
                lean(style, &r, r.fold_post[1], 0.43)
            })
            .sum::<f32>()
            / live;
        let value = e > 0.62 + 0.02 * live;
        let bluff = style.bluff * (1.0 + 2.0 * folds).clamp(0.3, 1.7) / live.sqrt();
        let bet = if value { rng.f32() < style.value } else { e < 0.45 && rng.f32() < bluff };
        if bet && l.can_raise {
            return raise_to(view, view.current_bet as f32 + pot * rng.range(style.size.0, style.size.1));
        }
        return Action::Check;
    }
    let price = l.call as f32 / (view.pot + l.call) as f32;
    let r = aggressor.map_or(dossier.seats[view.seat].read(), |a| dossier.seats[a.seat].read());
    // Крупная сумма требует сильной руки, даже если шансы банка неплохие.
    let need = 0.36 + 0.62 * price + 0.05 * (raises as f32 - 1.0)
        + 0.055 * (1.0 + l.call as f32 / (8.0 * bb)).log2()
        - style.loose
        - 0.35 * lean(style, &r, r.bluff, 0.28)
        - 0.20 * lean(style, &r, r.bet, 0.42);
    if l.can_raise && raises < 4 {
        let strong = e > 0.84 + 0.03 * raises as f32 && rng.f32() < style.value * 0.7;
        let f = lean(style, &r, r.fold_post[1], 0.43);
        let bluff = e < need && raises < 2 && rng.f32() < style.bluff * 0.14 * (1.0 + 2.0 * f);
        if strong || bluff {
            let to = view.current_bet as f32 + (pot + l.call as f32) * rng.range(style.size.0, style.size.1);
            return raise_to(view, to);
        }
    }
    passive(view, e > need)
}

/// Случайный ход: веса заданы так, чтобы бот не выкидывал стек каждую раздачу.
fn chaos(style: &Style, view: &PlayerView, rng: &mut Rng) -> Action {
    let l = view.legal;
    let x = rng.f32();
    if l.can_raise && x < 0.18 {
        if rng.f32() < 0.01 {
            return Action::RaiseTo(l.max_raise_to);
        }
        let base = view.current_bet.max(view.bb) as f32;
        let to = if view.street == Street::Preflop {
            base * rng.range(2.0, 4.0)
        } else {
            view.current_bet as f32 + view.pot as f32 * rng.range(style.size.0, style.size.1)
        };
        return raise_to(view, to);
    }
    // Дорогой колл случайно не делает почти никогда.
    let price = l.call as f32 / view.pot.max(1) as f32;
    let cost = 1.0 + l.call as f32 / (10.0 * view.bb as f32);
    passive(view, x < 0.18 + 0.45 * (1.2 - price).clamp(0.05, 1.0) / cost)
}
