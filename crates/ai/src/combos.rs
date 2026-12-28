//! 1326 комбинаций двух карт и их сила на конкретном борде.

use crate::preflop::PREFLOP;
use engine::{
    eval::{evaluate_mask, straight_high},
    Card,
};
use std::sync::LazyLock;

pub const N: usize = 1326;

pub struct Combos {
    pub cards: [[Card; 2]; N],
    pub mask: [u64; N],
    /// Перцентиль силы до флопа.
    pub pre: [f32; N],
}

pub static COMBOS: LazyLock<Box<Combos>> = LazyLock::new(|| {
    let mut c = Box::new(Combos { cards: [[Card(0); 2]; N], mask: [0; N], pre: [0.0; N] });
    let mut i = 0;
    for a in 0..52u8 {
        for b in 0..a {
            let (a, b) = (Card(a), Card(b));
            c.cards[i] = [a, b];
            c.mask[i] = a.bit() | b.bit();
            c.pre[i] = preflop_strength([a, b]);
            i += 1;
        }
    }
    c
});

/// Сколько рангов превращают маску в стрит.
static STRAIGHT_OUTS: LazyLock<Box<[u8; 8192]>> = LazyLock::new(|| {
    let mut t = Box::new([0u8; 8192]);
    for m in 0..8192u32 {
        if straight_high(m) == 0 {
            t[m as usize] = (0..13).filter(|r| straight_high(m | 1 << r) != 0).count() as u8;
        }
    }
    t
});

pub fn preflop_strength(h: [Card; 2]) -> f32 {
    let (hi, lo) = if h[0].rank() >= h[1].rank() { (h[0], h[1]) } else { (h[1], h[0]) };
    let (hr, lr) = (hi.rank() as usize, lo.rank() as usize);
    PREFLOP[if hi.suit() == lo.suit() { hr * 13 + lr } else { lr * 13 + hr }]
}

/// Добавка за дро: 0 — нет, до 0.45 для сильных дро на флопе.
#[inline]
pub fn draw_bonus(hole: u64, board: u64, cards_to_come: usize) -> f32 {
    if cards_to_come == 0 {
        return 0.0;
    }
    let all = hole | board;
    let mut d = 0.0f32;
    for s in 0..4 {
        let sh = s * 16;
        if ((all >> sh) & 0x1fff).count_ones() == 4 && ((hole >> sh) & 0x1fff) != 0 {
            d = 0.35;
        }
    }
    let ranks = |m: u64| ((m | m >> 16 | m >> 32 | m >> 48) & 0x1fff) as usize;
    let outs = STRAIGHT_OUTS[ranks(all)];
    if outs > STRAIGHT_OUTS[ranks(board)] {
        d += if outs >= 2 { 0.25 } else { 0.10 };
    }
    d = d.min(0.45);
    if cards_to_come == 1 {
        d * 0.6
    } else {
        d
    }
}

/// Сила каждой комбинации на борде: перцентиль готовой руки и он же с поправкой на дро.
pub struct BoardStrength {
    pub board: u64,
    pub made: Box<[f32; N]>,
    pub eff: Box<[f32; N]>,
    /// `eff`, округлённая до одной из BUCKETS ступеней: для быстрых гистограмм.
    pub bucket: Box<[u8; N]>,
}

pub const BUCKETS: usize = 128;

fn buckets(eff: &[f32; N]) -> Box<[u8; N]> {
    Box::new(eff.map(|s| ((s * BUCKETS as f32) as usize).min(BUCKETS - 1) as u8))
}

impl BoardStrength {
    pub fn preflop() -> Self {
        let pre = Box::new(COMBOS.pre);
        BoardStrength { board: 0, made: pre.clone(), bucket: buckets(&pre), eff: pre }
    }

    pub fn new(board: u64) -> Self {
        let co = &*COMBOS;
        let to_come = 5 - board.count_ones() as usize;
        let mut keys: Vec<u64> = Vec::with_capacity(N);
        for i in 0..N {
            if co.mask[i] & board == 0 {
                keys.push((evaluate_mask(co.mask[i] | board) as u64) << 11 | i as u64);
            }
        }
        keys.sort_unstable();
        let mut made = Box::new([0.0f32; N]);
        let mut eff = Box::new([0.0f32; N]);
        let total = keys.len() as f32;
        let mut a = 0;
        while a < keys.len() {
            let mut b = a;
            while b < keys.len() && keys[b] >> 11 == keys[a] >> 11 {
                b += 1;
            }
            let p = (a + b) as f32 * 0.5 / total; // равные руки делят место
            for k in &keys[a..b] {
                let i = (k & 0x7ff) as usize;
                made[i] = p;
                eff[i] = p + (1.0 - p) * draw_bonus(co.mask[i], board, to_come);
            }
            a = b;
        }
        BoardStrength { board, made, bucket: buckets(&eff), eff }
    }
}

/// Перцентиль готовой руки против всех возможных рук на этом борде.
pub fn made_percentile(hole: [Card; 2], board: &[Card]) -> f32 {
    let co = &*COMBOS;
    let b = engine::cards::mask(board);
    let h = hole[0].bit() | hole[1].bit();
    let mine = evaluate_mask(h | b);
    let (mut below, mut total) = (0.0f32, 0.0f32);
    for &m in &co.mask {
        if m & (b | h) == 0 {
            let s = evaluate_mask(m | b);
            below += if s < mine { 1.0 } else if s == mine { 0.5 } else { 0.0 };
            total += 1.0;
        }
    }
    below / total
}
