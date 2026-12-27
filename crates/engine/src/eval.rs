//! Оценка 5–7 карт по битовым маскам. Больше число = сильнее рука.
//! Формат: категория << 20 | до пяти рангов по 4 бита.

use crate::cards::{mask, Card};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Category {
    HighCard,
    Pair,
    TwoPair,
    Trips,
    Straight,
    Flush,
    FullHouse,
    Quads,
    StraightFlush,
}

impl Category {
    pub fn ru(self) -> &'static str {
        match self {
            Category::HighCard => "старшая карта",
            Category::Pair => "пара",
            Category::TwoPair => "две пары",
            Category::Trips => "тройка",
            Category::Straight => "стрит",
            Category::Flush => "флеш",
            Category::FullHouse => "фулл-хаус",
            Category::Quads => "каре",
            Category::StraightFlush => "стрит-флеш",
        }
    }
}

/// Старшая карта стрита + 1 (0 = стрита нет), индекс — маска из 13 рангов.
static STRAIGHT: [u8; 8192] = straight_table();
/// Пять старших рангов маски, по 4 бита.
static TOP5: [u32; 8192] = top5_table();

const fn straight_table() -> [u8; 8192] {
    let mut t = [0u8; 8192];
    let mut m = 0usize;
    while m < 8192 {
        // бит 0 — туз как единица, дальше 2..A
        let ext = (m << 1) | ((m >> 12) & 1);
        let mut hi = 13i32;
        while hi >= 4 {
            if (ext >> (hi - 4)) & 0x1f == 0x1f {
                t[m] = hi as u8; // hi = ранг старшей карты + 1
                break;
            }
            hi -= 1;
        }
        m += 1;
    }
    t
}

const fn top5_table() -> [u32; 8192] {
    let mut t = [0u32; 8192];
    let mut m = 0usize;
    while m < 8192 {
        let mut left = 5;
        let mut r = 13i32;
        let mut v = 0u32;
        while r > 0 && left > 0 {
            r -= 1;
            if (m >> r) & 1 == 1 {
                left -= 1;
                v |= (r as u32) << (left * 4);
            }
        }
        t[m] = v;
        m += 1;
    }
    t
}

#[inline]
fn hi(m: u32) -> u32 {
    31 - m.leading_zeros()
}

/// Есть ли в маске рангов стрит.
#[inline]
pub fn straight_high(ranks: u32) -> u8 {
    STRAIGHT[ranks as usize & 0x1fff]
}

const fn cat(c: Category) -> u32 {
    (c as u32) << 20
}

/// Оценка маски руки (5–7 карт).
#[inline]
pub fn evaluate_mask(h: u64) -> u32 {
    let c = (h & 0x1fff) as u32;
    let d = ((h >> 16) & 0x1fff) as u32;
    let e = ((h >> 32) & 0x1fff) as u32;
    let s = ((h >> 48) & 0x1fff) as u32;
    let any = c | d | e | s;
    let dups = h.count_ones() - any.count_ones();

    // Флеш
    let mut flush = 0u32;
    for m in [c, d, e, s] {
        if m.count_ones() >= 5 {
            let sf = STRAIGHT[m as usize];
            if sf != 0 {
                return cat(Category::StraightFlush) | ((sf as u32 - 1) << 16);
            }
            flush = cat(Category::Flush) | TOP5[m as usize];
        }
    }
    if flush != 0 && dups < 3 {
        return flush;
    }
    if dups < 3 {
        let st = STRAIGHT[any as usize];
        if st != 0 {
            return cat(Category::Straight) | ((st as u32 - 1) << 16);
        }
    }
    if dups == 0 {
        return cat(Category::HighCard) | TOP5[any as usize];
    }

    let quads = c & d & e & s;
    let odd = c ^ d ^ e ^ s; // ранги с 1 или 3 картами
    let pairs_or_quads = any & !odd;
    let trips = odd & ((c & d) | (e & s));

    if quads != 0 {
        let q = hi(quads);
        let k = hi(any & !(1 << q));
        return cat(Category::Quads) | (q << 16) | (k << 12);
    }
    let pairs = pairs_or_quads;
    if trips != 0 {
        let t = hi(trips);
        let rest = (trips & !(1 << t)) | pairs;
        if rest != 0 {
            return cat(Category::FullHouse) | (t << 16) | (hi(rest) << 12);
        }
        if flush != 0 {
            return flush;
        }
        let k = TOP5[(any & !(1 << t)) as usize] >> 12; // два кикера
        return cat(Category::Trips) | (t << 16) | (k << 8);
    }
    if flush != 0 {
        return flush;
    }
    // dups == 3 без тройки = три пары, стрит невозможен (4 ранга).
    let p1 = hi(pairs);
    let rest = pairs & !(1 << p1);
    if rest != 0 {
        let p2 = hi(rest);
        let k = hi(any & !(1 << p1) & !(1 << p2));
        return cat(Category::TwoPair) | (p1 << 16) | (p2 << 12) | (k << 8);
    }
    let k = TOP5[(any & !(1 << p1)) as usize] >> 8; // три кикера
    cat(Category::Pair) | (p1 << 16) | (k << 4)
}

pub fn evaluate(cards: &[Card]) -> u32 {
    evaluate_mask(mask(cards))
}

pub fn category(score: u32) -> Category {
    match score >> 20 {
        0 => Category::HighCard,
        1 => Category::Pair,
        2 => Category::TwoPair,
        3 => Category::Trips,
        4 => Category::Straight,
        5 => Category::Flush,
        6 => Category::FullHouse,
        7 => Category::Quads,
        _ => Category::StraightFlush,
    }
}
