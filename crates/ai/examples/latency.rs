//! Сколько ждать подсказку за столом: cargo run --release -p ai --example latency
use ai::{bot_decide, Brain, BrainConfig, Dossier, STYLES};
use engine::*;

fn main() {
    let mut brain = Brain::new(BrainConfig::table());
    let dossier = Dossier::default();
    let mut rng = Rng::new(5);
    let mut ms = vec![];
    for n in 0..250 {
        let mut h = Hand::new(&HandConfig { stacks: [300_000; SEATS], button: n % SEATS, sb: 1000, bb: 2000 }, &mut rng);
        while let Some(seat) = h.to_act() {
            let v = h.view(seat);
            let act = if seat == 0 {
                let a = brain.advise(&v, &dossier, rng.next_u64());
                ms.push(a.elapsed.as_secs_f64() * 1000.0);
                a.action
            } else {
                bot_decide(&STYLES[seat - 1], &v, &dossier, &mut rng)
            };
            h.apply(act).unwrap();
        }
    }
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    println!("ответов {}, среднее {:.1} мс, половина до {:.1}, 95% до {:.1}, худший {:.1}",
        ms.len(), ms.iter().sum::<f64>() / ms.len() as f64, at(0.5), at(0.95), at(1.0));
}
