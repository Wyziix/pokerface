//! Считает таблицу силы 169 стартовых рук: `cargo run --release -p ai --example gen_preflop`.
//! Сила = 0.4 * эквити против случайной руки + 0.6 * эквити против топ-30%, переведённая в перцентиль.
use engine::{eval::evaluate_mask, Card, Rng};

fn class(a: Card, b: Card) -> usize {
    let (hi, lo) = if a.rank() >= b.rank() { (a, b) } else { (b, a) };
    if hi.suit() == lo.suit() { hi.rank() as usize * 13 + lo.rank() as usize } else { lo.rank() as usize * 13 + hi.rank() as usize }
}

fn main() {
    let mut combos = vec![vec![]; 169];
    for a in 0..52u8 {
        for b in 0..a {
            combos[class(Card(a), Card(b))].push((Card(a), Card(b)));
        }
    }
    let pass = |weight: &dyn Fn(usize) -> bool, seed: u64| -> Vec<f64> {
        let villains: Vec<(Card, Card)> = (0..169).filter(|&c| weight(c)).flat_map(|c| combos[c].clone()).collect();
        let mut out = vec![0.0; 169];
        std::thread::scope(|s| {
            for (t, chunk) in out.chunks_mut(43).enumerate() {
                let (villains, combos) = (&villains, &combos);
                s.spawn(move || {
                    let mut rng = Rng::new(seed + t as u64);
                    for (k, o) in chunk.iter_mut().enumerate() {
                        let (a, b) = combos[t * 43 + k][0];
                        let hero = a.bit() | b.bit();
                        let (mut won, mut n) = (0.0, 0);
                        while n < 400_000 {
                            let v = villains[rng.below(villains.len() as u32) as usize];
                            let vm = v.0.bit() | v.1.bit();
                            if vm & hero != 0 { continue; }
                            let mut board = 0u64;
                            while board.count_ones() < 5 {
                                let c = Card(rng.below(52) as u8).bit();
                                if c & (hero | vm) == 0 { board |= c; }
                            }
                            let (h, w) = (evaluate_mask(hero | board), evaluate_mask(vm | board));
                            won += if h > w { 1.0 } else if h == w { 0.5 } else { 0.0 };
                            n += 1;
                        }
                        *o = won / n as f64;
                    }
                });
            }
        });
        out
    };
    let vs_random = pass(&|_| true, 1);
    let ranked = |v: &[f64]| { let mut i: Vec<usize> = (0..169).collect(); i.sort_by(|&a, &b| v[b].total_cmp(&v[a])); i };
    let mut top = [false; 169];
    let mut n = 0;
    for c in ranked(&vs_random) {
        if n as f64 / 1326.0 >= 0.30 { break; }
        top[c] = true;
        n += combos[c].len();
    }
    let vs_top = pass(&|c| top[c], 100);
    let mix: Vec<f64> = (0..169).map(|i| 0.4 * vs_random[i] + 0.6 * vs_top[i]).collect();
    let mut pct = [0.0f64; 169];
    let mut above = 0.0;
    for c in ranked(&mix) {
        let w = combos[c].len() as f64 / 1326.0;
        pct[c] = 1.0 - above - w / 2.0;
        above += w;
    }
    println!("//! Сгенерировано примером gen_preflop. Индекс: старший*13+младший для одномастных,");
    println!("//! младший*13+старший для разномастных и пар. Значение: перцентиль силы, 1 = лучшая рука.");
    println!("pub static PREFLOP: [f32; 169] = [");
    for r in 0..13 {
        println!("    {}", (0..13).map(|c| format!("{:.4},", pct[r * 13 + c])).collect::<Vec<_>>().join(" "));
    }
    println!("];");
}
