//! Рисует стол по состоянию раздачи. Один и тот же код для игры и для повтора.

use super::kit::*;
use crate::{game::HERO, money, signed};
use eframe::egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Vec2};
use engine::{category, evaluate, Action, Card, Chips, Hand, SEATS};

/// Виртуальный размер сцены.
pub const SIZE: Vec2 = vec2(1520.0, 1016.0);

/// Левый верхний угол таблички. Места идут по часовой стрелке, моё слева вверху.
const PANELS: [Pos2; SEATS] = [
    pos2(92.0, 232.0),
    pos2(1164.0, 232.0),
    pos2(1164.0, 590.0),
    pos2(862.0, 744.0),
    pos2(456.0, 744.0),
    pos2(92.0, 590.0),
];
const PANEL_SIZE: Vec2 = vec2(264.0, 76.0);
/// Центры плашек со ставками.
const BETS: [Pos2; SEATS] = [
    pos2(224.0, 332.0),
    pos2(1296.0, 332.0),
    pos2(1296.0, 520.0),
    pos2(994.0, 674.0),
    pos2(588.0, 674.0),
    pos2(224.0, 520.0),
];
const MID: f32 = 760.0;
/// Нижний край сукна.
const FELT_BOTTOM: f32 = 829.0;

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

/// Подпись хода на табличке.
fn deed(a: &engine::ActionRec) -> &'static str {
    match a.action {
        Action::Fold => "Сбросил карты",
        _ if a.all_in => "Ва-банк",
        Action::Check => "Пропустил ход",
        Action::Call => "Уравнял ставку",
        Action::RaiseTo(_) if a.to_call == 0 && a.street != engine::Street::Preflop => "Сделал ставку",
        Action::RaiseTo(_) => "Повысил ставку",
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

/// Плавный переход 0..1.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Верхний край сукна: у крупье стол вырезан.
fn felt_top(x: f32) -> f32 {
    146.0 + 116.0 * smooth((400.0 - (x - MID).abs()) / 250.0)
}

/// Середина кожаного валика со стороны крупье.
fn rail_top(x: f32) -> f32 {
    34.0 + 104.0 * smooth((560.0 - (x - MID).abs()) / 400.0)
}

/// Лента через всю ширину сцены между двумя кривыми.
fn band(cv: &Cv, a: impl Fn(f32) -> f32, b: impl Fn(f32) -> f32, top: Color32, bottom: Color32) {
    let pts: Vec<_> = (0..=76).map(|i| i as f32 * 20.0).map(|x| (pos2(x, a(x)), pos2(x, b(x)))).collect();
    cv.ribbon(&pts, top, bottom);
}

/// Закруглённый угол белой линии.
fn arc(pts: &mut Vec<Pos2>, c: Pos2, r: f32, from: f32) {
    pts.extend((0..=8).map(|i| {
        let a = (from + i as f32 * 11.25).to_radians();
        c + vec2(a.cos(), a.sin()) * r
    }));
}

const LEATHER: Color32 = Color32::from_rgb(92, 64, 46);
const LEATHER_DARK: Color32 = Color32::from_rgb(38, 26, 19);
const WOOD: Color32 = Color32::from_rgb(84, 56, 39);
const WOOD_DARK: Color32 = Color32::from_rgb(56, 36, 25);
const EDGE: Color32 = Color32::from_rgb(196, 152, 44);
const CHALK: Color32 = Color32::from_rgb(222, 226, 196);
const FLOOR: Color32 = Color32::from_rgb(20, 20, 21);

fn table(cv: &Cv) {
    cv.fill(Rect::from_min_size(pos2(0.0, 0.0), SIZE), 0.0, FLOOR);
    // Сукно с узором
    let (lit, dim) = (Color32::from_rgb(52, 142, 40), Color32::from_rgb(34, 108, 30));
    band(cv, |_| 140.0, |_| 480.0, dim, lit);
    band(cv, |_| 480.0, |_| FELT_BOTTOM, lit, dim);
    let line = Color32::from_rgba_unmultiplied(150, 200, 96, 26);
    let motif = Color32::from_rgba_unmultiplied(12, 72, 20, 64);
    let (step, top, h) = (76.0, 140.0, FELT_BOTTOM - 140.0);
    for i in -10..21 {
        let x = i as f32 * step;
        for (a, b) in [(x, x + h), (x + h, x)] {
            // Обрезаем диагональ по краям сцены.
            let cut = |px: f32| px.clamp(0.0, SIZE.x);
            let (ca, cb) = (cut(a), cut(b));
            let y = |px: f32| top + (px - a) / (b - a) * h;
            if (ca - cb).abs() > 1.0 {
                cv.line(pos2(ca, y(ca)), pos2(cb, y(cb)), 5.0, line);
            }
        }
    }
    for row in 0..18 {
        for col in 0..21 {
            let x = col as f32 * step + if row % 2 == 0 { 0.0 } else { step / 2.0 };
            let y = top + row as f32 * step / 2.0;
            if x < SIZE.x - 14.0 && x > 14.0 && y > 160.0 && y < FELT_BOTTOM - 14.0 {
                cv.suit(pos2(x, y), 15.0, ((row / 2 + col) % 4) as u8, motif);
            }
        }
    }
    // Тень к боковым краям
    let (dark, none) = (Color32::from_black_alpha(120), Color32::TRANSPARENT);
    cv.ribbon(&[(pos2(0.0, 140.0), pos2(210.0, 140.0)), (pos2(0.0, FELT_BOTTOM), pos2(210.0, FELT_BOTTOM))], dark, none);
    cv.ribbon(&[(pos2(1520.0, 140.0), pos2(1310.0, 140.0)), (pos2(1520.0, FELT_BOTTOM), pos2(1310.0, FELT_BOTTOM))], dark, none);

    // Белая линия
    let mut l = vec![];
    arc(&mut l, pos2(178.0, 688.0), 44.0, 90.0);
    arc(&mut l, pos2(178.0, 292.0), 44.0, 180.0);
    l.extend((0..=24).map(|i| 430.0 + i as f32 * 27.5).map(|x| pos2(x, 248.0 + 56.0 * smooth((330.0 - (x - MID).abs()) / 180.0))));
    arc(&mut l, pos2(1342.0, 292.0), 44.0, 270.0);
    arc(&mut l, pos2(1342.0, 688.0), 44.0, 0.0);
    cv.path(&l, true, 3.5, CHALK);

    // Разметка
    for side in [-1.0f32, 1.0] {
        let at = |d: f32| pos2(MID + side * d, 780.0);
        let diamond = |c: Pos2, r: f32| [c - vec2(0.0, r), c + vec2(r * 1.25, 0.0), c + vec2(0.0, r), c - vec2(r * 1.25, 0.0)];
        let c = at(560.0);
        cv.stroke(Rect::from_center_size(c, vec2(62.0, 48.0)), 6.0, 2.5, EDGE);
        cv.path(&diamond(c, 21.0), true, 2.0, EDGE);
        cv.text(c, Align2::CENTER_CENTER, "PLAY", 12.0, EDGE, true);
        cv.path(&diamond(at(494.0), 22.0), true, 2.5, EDGE);
        cv.text(at(494.0), Align2::CENTER_CENTER, "ANTE", 11.0, EDGE, true);
        let c = at(436.0);
        cv.ring(c, 24.0, 2.5, CHALK);
        cv.text(c - vec2(0.0, 6.0), Align2::CENTER_CENTER, "PAIR", 11.0, CHALK, true);
        cv.text(c + vec2(0.0, 6.0), Align2::CENTER_CENTER, "PLUS", 11.0, CHALK, true);
    }

    // Дерево и кожа со стороны крупье
    band(cv, |_| 0.0, rail_top, FLOOR, FLOOR);
    band(cv, rail_top, felt_top, WOOD_DARK, WOOD);
    for k in 1..7 {
        let t = k as f32 / 7.0;
        let pts: Vec<Pos2> = (0..=76)
            .map(|i| i as f32 * 20.0)
            .map(|x| pos2(x, rail_top(x) * (1.0 - t) + felt_top(x) * t + 2.0 * (x * 0.011 + k as f32 * 1.7).sin()))
            .collect();
        cv.path(&pts, false, 1.5, Color32::from_rgba_unmultiplied(30, 16, 10, 90));
    }
    let edge: Vec<Pos2> = (0..=152).map(|i| i as f32 * 10.0).map(|x| pos2(x, felt_top(x))).collect();
    cv.path(&edge, false, 4.0, EDGE);
    dealer(cv);

    // Нижний борт
    band(cv, |_| FELT_BOTTOM, |_| 922.0, WOOD, WOOD_DARK);
    for k in 1..6 {
        let pts: Vec<Pos2> =
            (0..=76).map(|i| i as f32 * 20.0).map(|x| pos2(x, FELT_BOTTOM + k as f32 * 15.0 + 2.0 * (x * 0.009 + k as f32 * 2.1).sin())).collect();
        cv.path(&pts, false, 1.5, Color32::from_rgba_unmultiplied(30, 16, 10, 90));
    }
    cv.line(pos2(0.0, FELT_BOTTOM), pos2(SIZE.x, FELT_BOTTOM), 4.0, EDGE);
    band(cv, |_| 922.0, |_| 946.0, LEATHER_DARK, LEATHER);
    band(cv, |_| 946.0, |_| 978.0, LEATHER, LEATHER_DARK);
}

/// Крупье, валик перед ним и лоток с фишками.
fn dealer(cv: &Cv) {
    let suit = Color32::from_rgb(11, 11, 13);
    let vest = Color32::from_rgb(24, 24, 28);
    let shirt = Color32::from_rgb(226, 228, 232);
    cv.poly(&[pos2(628.0, 0.0), pos2(892.0, 0.0), pos2(878.0, 140.0), pos2(642.0, 140.0)], suit);
    cv.poly(&[pos2(712.0, 0.0), pos2(808.0, 0.0), pos2(778.0, 140.0), pos2(742.0, 140.0)], vest);
    cv.poly(&[pos2(726.0, 0.0), pos2(752.0, 0.0), pos2(748.0, 26.0)], shirt);
    cv.poly(&[pos2(794.0, 0.0), pos2(768.0, 0.0), pos2(772.0, 26.0)], shirt);
    // Валик
    band(cv, |x| rail_top(x) - 26.0, rail_top, LEATHER_DARK, LEATHER);
    band(cv, rail_top, |x| rail_top(x) + 26.0, LEATHER, LEATHER_DARK);
    // Лоток
    cv.fill(rect(604.0, 164.0, 312.0, 142.0), 6.0, Color32::from_rgb(64, 52, 42));
    cv.fill(rect(608.0, 164.0, 304.0, 138.0), 6.0, Color32::from_rgb(104, 88, 74));
    cv.fill(rect(640.0, 176.0, 240.0, 96.0), 4.0, Color32::from_rgb(72, 58, 48));
    cv.fill(rect(647.0, 183.0, 226.0, 82.0), 2.0, Color32::from_rgb(26, 20, 18));
    let (b, r, y, g) = (
        Color32::from_rgb(46, 140, 190),
        Color32::from_rgb(196, 40, 52),
        Color32::from_rgb(226, 188, 40),
        Color32::from_rgb(58, 164, 74),
    );
    for (i, (tone, n)) in [(b, 9), (r, 5), (r, 5), (y, 12), (g, 12), (g, 11), (b, 0), (y, 10), (b, 12)].into_iter().enumerate() {
        let x = 650.0 + i as f32 * 24.7;
        cv.fill(rect(x, 185.0, 22.0, 78.0), 2.0, Color32::from_rgb(48, 38, 33));
        for k in 0..n {
            let y = 186.0 + k as f32 * 5.0;
            cv.fill(rect(x + 1.0, y, 20.0, 4.6), 2.0, tone);
            cv.fill(rect(x + if k % 2 == 0 { 4.0 } else { 11.0 }, y, 6.0, 4.6), 0.0, Color32::from_rgb(236, 238, 236));
        }
    }
    // Руки
    let (skin, shade) = (Color32::from_rgb(222, 160, 122), Color32::from_rgb(172, 112, 80));
    for m in [-1.0f32, 1.0] {
        let q = |x: f32, y: f32| pos2(MID + m * x, y);
        let limb = |a: Pos2, b: Pos2, w: f32, c: Color32| {
            cv.line(a, b, w, c);
            cv.circle(a, w / 2.0, c);
            cv.circle(b, w / 2.0, c);
        };
        for (k, (x, y)) in [(196.0, 214.0), (184.0, 226.0), (171.0, 228.0), (158.0, 218.0)].into_iter().enumerate() {
            let from = q(190.0 - k as f32 * 9.0, 172.0);
            limb(from, q(x, y), 13.0, shade);
            limb(from, q(x, y - 1.0), 10.5, skin);
        }
        limb(q(160.0, 160.0), q(143.0, 196.0), 13.0, shade);
        limb(q(160.0, 160.0), q(143.0, 195.0), 10.5, skin);
        cv.ellipse(q(176.0, 160.0), vec2(25.0, 30.0), skin);
        let sleeve = [q(134.0, 0.0), q(206.0, 0.0), q(204.0, 136.0), q(150.0, 136.0)];
        cv.poly(&sleeve, suit);
        cv.poly(&[q(150.0, 136.0), q(204.0, 136.0), q(203.0, 142.0), q(151.0, 142.0)], shirt);
    }
}

fn avatar(cv: &Cv, r: Rect, tone: Color32) {
    let c = r.center();
    cv.ellipse(c - vec2(0.0, 9.0), vec2(14.0, 18.0), tone);
    cv.fill(Rect::from_center_size(c + vec2(0.0, 11.0), vec2(14.0, 14.0)), 3.0, tone);
    let base = pos2(c.x, r.max.y - 5.0);
    let pts: Vec<Pos2> = (0..=16)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
            base + vec2(a.cos() * 27.0, a.sin() * 16.0)
        })
        .collect();
    cv.poly(&pts, tone);
}

/// `clock` — сколько секунд думает тот, чей сейчас ход.
pub fn draw(cv: &Cv, h: Option<&Hand>, seats: &[SeatInfo; SEATS], stacks: &[Chips; SEATS], clock: Option<f32>) {
    table(cv);

    // Борд: ещё не открытые карты лежат рубашкой вверх
    let board = h.map_or(&[][..], |h| h.board());
    let (cw, ch, gap) = (106.0, 140.0, 7.0);
    let x0 = MID - (cw * 5.0 + gap * 4.0) / 2.0;
    for i in 0..5 {
        cv.card(rect(x0 + i as f32 * (cw + gap), 322.0, cw, ch), board.get(i).copied(), false);
    }
    let view = h.map(|h| h.seats());
    if let Some(h) = h {
        if !h.is_over() {
            cv.pill(pos2(MID, 494.0), &format!("Банк {}", money(h.pot())));
        }
        if let Some(t) = outcome(h, &|s| seats[s].name.clone()) {
            let w = 700.0;
            cv.fill(rect(MID - w / 2.0, 476.0, w, 44.0), 6.0, Color32::from_rgba_unmultiplied(16, 24, 18, 225));
            cv.text_fit(pos2(MID, 498.0), Align2::CENTER_CENTER, &t, 21.0, GOLD, true, w - 36.0);
        }
    }

    for s in 0..SEATS {
        let sv = view.map(|v| v[s]).unwrap_or_default();
        let r = Rect::from_min_size(PANELS[s], PANEL_SIZE);
        let folded = sv.folded;
        let active = h.is_some_and(|h| h.to_act() == Some(s));
        let net = h.and_then(|h| h.result()).map(|r| r.net[s]);
        let won = net.is_some_and(|n| n > 0);

        // Карты: рубашки наполовину уходят под табличку, открытые видны целиком
        if sv.dealt && (!folded || s == HERO || seats[s].cards.is_some()) {
            let (w, hh) = if s == HERO { (104.0, 137.0) } else { (86.0, 114.0) };
            let seen = if seats[s].cards.is_some() { hh + 3.0 } else { 47.0 };
            for k in 0..2 {
                let x = r.center().x - w - 2.0 + k as f32 * (w + 4.0);
                cv.card(rect(x, r.min.y - seen, w, hh), seats[s].cards.map(|c| c[k]), folded);
            }
        }

        // Табличка
        cv.fill(r.translate(vec2(0.0, 4.0)), 5.0, Color32::from_black_alpha(80));
        cv.fill(r, 5.0, Color32::from_rgb(14, 15, 17));
        if won {
            cv.stroke(r, 5.0, 2.5, GOLD);
        }
        let face = rect(r.min.x + 9.0, r.min.y + 7.0, 62.0, 62.0);
        if active {
            cv.stroke(face, 5.0, 4.0, Color32::from_rgb(44, 208, 60));
            if let Some(t) = clock {
                let t = if t < 100.0 { format!("{t:.1}").replace('.', ",") } else { format!("{t:.0}") };
                cv.text_fit(face.center(), Align2::CENTER_CENTER, &t, 19.0, TEXT, true, 48.0);
            } else {
                avatar(cv, face.shrink(4.0), Color32::from_rgb(166, 176, 188));
            }
        } else {
            avatar(cv, face, if folded { Color32::from_rgb(74, 80, 88) } else { Color32::from_rgb(166, 176, 188) });
        }
        let x = r.min.x + 82.0;
        let tone = if folded { Color32::from_rgb(122, 128, 134) } else { TEXT };
        let last = h.and_then(|h| {
            h.actions().iter().rev().find(|a| a.seat == s && (a.street == h.street || a.action == Action::Fold || a.all_in))
        });
        let note = match (net, last) {
            (Some(n), _) if n != 0 => Some((signed(n), if won { GOLD } else { MUTED })),
            (_, Some(a)) if !active => Some((deed(a).into(), if folded { tone } else { Color32::from_rgb(240, 196, 60) })),
            _ => None,
        };
        let small = |t: &str| cv.text(pos2(r.max.x - 12.0, r.max.y - 25.0), Align2::RIGHT_CENTER, t, 14.0, MUTED, false);
        let button = h.is_some_and(|h| h.button() == s);
        let labeled = note.is_some();
        if let Some((t, c)) = note {
            // Подпись хода стоит на месте номера, сам номер уезжает вниз вправо.
            cv.text_fit(pos2(x, r.min.y + 25.0), Align2::LEFT_CENTER, &t, 18.0, c, true, if button { 136.0 } else { 172.0 });
            small(&seats[s].name);
        } else {
            cv.text(pos2(x, r.min.y + 25.0), Align2::LEFT_CENTER, &seats[s].name, 18.0, tone, true);
        }
        cv.coin(pos2(x + 9.0, r.max.y - 25.0), 9.0);
        cv.text_fit(pos2(x + 24.0, r.max.y - 25.0), Align2::LEFT_CENTER, &money(view.map_or(stacks[s], |_| sv.stack)), 19.0, tone, true, if labeled { 90.0 } else { 146.0 });
        if button {
            let d = rect(r.max.x - 36.0, r.min.y + 12.0, 25.0, 25.0);
            cv.fill(d, 4.0, Color32::from_rgb(196, 32, 40));
            cv.text(d.center(), Align2::CENTER_CENTER, "D", 16.0, TEXT, true);
        }
        if sv.bet > 0 && net.is_none() {
            cv.pill(BETS[s], &money(sv.bet));
        }
    }
}
