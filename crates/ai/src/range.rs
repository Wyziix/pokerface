//! Диапазон соперника: вес каждой из 1326 комбинаций, уточняемый каждым его ходом.

use crate::{
    combos::{BoardStrength, BUCKETS, COMBOS, N},
    dossier::{bet_ratio, size_bucket, Read},
};
use engine::{Action, ActionRec, Street};

pub type Weights = Box<[f32; N]>;

/// Плавная ступенька: 0 ниже порога, 1 выше.
#[inline]
pub fn step(x: f32, threshold: f32, half_width: f32) -> f32 {
    ((x - threshold + half_width) / (2.0 * half_width)).clamp(0.0, 1.0)
}

/// Насколько шире играют в позиции. 0 — первый ход, 1 — баттон.
fn position_factor(late: f32) -> f32 {
    0.8 + 0.45 * late
}

/// Вероятность хода `a` при силе руки `s`: на это умножается вес комбинации.
struct ActionModel {
    /// Верх диапазона, играющий агрессивно.
    raise_from: f32,
    raise_floor: f32,
    /// Граница фолда.
    call_from: f32,
}

fn model(a: &ActionRec, r: &Read, late: f32) -> ActionModel {
    if a.street == Street::Preflop {
        let raise = match a.raises_before {
            0 => r.pfr * position_factor(late),
            1 => r.threebet,
            _ => r.threebet * 0.45,
        };
        let play = match a.raises_before {
            0 => r.vpip * position_factor(late),
            1 => 1.0 - r.fold_pre[0],
            _ => (1.0 - r.fold_pre[1]) * 0.45,
        };
        ActionModel { raise_from: 1.0 - raise, raise_floor: raise * 0.12, call_from: 1.0 - play.min(0.95) }
    } else if a.to_call == 0 {
        ActionModel { raise_from: 1.0 - r.bet * (1.0 - r.bluff), raise_floor: r.bet * r.bluff, call_from: 0.0 }
    } else {
        let f = r.fold_post[size_bucket(bet_ratio(a.to_call, a.pot_before))];
        ActionModel {
            raise_from: 1.0 - r.raise_post * (1.0 - r.bluff),
            raise_floor: r.raise_post * r.bluff,
            call_from: f,
        }
    }
}

/// Место каждой комбинации внутри диапазона: 0 — худшая из тех, что у игрока могут быть, 1 — лучшая.
/// Частоты в досье относятся к текущему диапазону игрока, а не ко всем рукам вообще.
pub fn quantiles(w: &Weights, strength: &BoardStrength) -> Weights {
    let mut hist = [0.0f32; BUCKETS];
    for (&b, &x) in strength.bucket.iter().zip(w.iter()) {
        hist[b as usize % BUCKETS] += x;
    }
    let total: f32 = hist.iter().sum::<f32>().max(1e-9);
    let mut acc = 0.0;
    for h in &mut hist {
        let x = *h;
        *h = (acc + x * 0.5) / total;
        acc += x;
    }
    let mut q: Weights = Box::new([0.0; N]);
    for (q, &b) in q.iter_mut().zip(strength.bucket.iter()) {
        *q = hist[b as usize % BUCKETS];
    }
    q
}

/// Уточняет диапазон по одному ходу. `late` — позиция 0..1.
pub fn update(w: &mut Weights, a: &ActionRec, r: &Read, strength: &BoardStrength, late: f32) {
    let m = model(a, r, late);
    let soft = if a.street == Street::Preflop { 0.07 } else { 0.12 };
    if a.action == Action::Fold {
        return;
    }
    // Свою ставку игрок делает по силе руки на борде, а ответ на чужую — ещё и смотря,
    // что могло бы быть у него вместо неё. Доля 0.5 подобрана симуляцией.
    let mixed;
    let s: &[f32; N] = if a.street == Street::Preflop {
        mixed = quantiles(w, strength);
        &mixed
    } else if a.to_call == 0 {
        &strength.eff
    } else {
        let mut q = quantiles(w, strength);
        for (q, e) in q.iter_mut().zip(strength.eff.iter()) {
            *q = 0.5 * *q + 0.5 * e;
        }
        mixed = q;
        &mixed
    };
    match a.action {
        Action::Fold => {}
        Action::RaiseTo(_) => {
            for i in 0..N {
                w[i] *= 0.01 + m.raise_floor + (0.92 - m.raise_floor).max(0.0) * step(s[i], m.raise_from, soft);
            }
        }
        Action::Check => {
            for i in 0..N {
                w[i] *= 1.0 - m.raise_floor.min(0.6) - (0.85 - m.raise_floor).max(0.0) * step(s[i], m.raise_from, soft);
            }
        }
        Action::Call => {
            for i in 0..N {
                w[i] *= 0.03 + 0.97 * step(s[i], m.call_from, soft) * (1.0 - 0.7 * step(s[i], m.raise_from, soft));
            }
        }
    }
}

pub fn full(dead: u64) -> Weights {
    let co = &*COMBOS;
    let mut w: Weights = Box::new([1.0; N]);
    for i in 0..N {
        if co.mask[i] & dead != 0 {
            w[i] = 0.0;
        }
    }
    w
}
