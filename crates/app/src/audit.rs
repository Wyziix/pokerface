//! «Если бы я всегда слушал ИИ»: та же колода и те же боты, но все мои решения принимает ИИ.
//! Колода есть у движка, мозг внутри пересчёта по-прежнему видит только `PlayerView`.

use crate::game::{ai_seed, bot_seed, HERO};
use ai::{bot_decide, Brain, BrainConfig, Dossier, STYLES};
use engine::{Chips, Hand, HandConfig, Rng};
use std::sync::mpsc::{channel, Receiver, Sender};

pub struct Job {
    pub id: u64,
    pub cfg: HandConfig,
    pub seed: u64,
    /// Досье на начало раздачи.
    pub dossier: Box<Dossier>,
}

pub fn replay_with_ai(job: &Job, brain: &mut Brain) -> Chips {
    let mut dossier = (*job.dossier).clone();
    let mut hand = Hand::new(&job.cfg, &mut Rng::new(job.seed));
    let mut seen = 0;
    loop {
        hand.events()[seen..].iter().for_each(|e| dossier.observe(e));
        seen = hand.events().len();
        let Some(seat) = hand.to_act() else { break };
        let view = hand.view(seat);
        let index = hand.actions().len();
        let action = if seat == HERO {
            brain.advise(&view, &dossier, ai_seed(job.seed, index)).action
        } else {
            bot_decide(&STYLES[seat - 1], &view, &dossier, &mut Rng::new(bot_seed(job.seed, index)))
        };
        hand.apply(action).expect("ход из пересчёта недопустим");
    }
    hand.result().unwrap().net[HERO]
}

pub fn spawn(cfg: BrainConfig, wake: impl Fn() + Send + 'static) -> (Sender<Job>, Receiver<(u64, Chips)>) {
    let (tx, jobs) = channel::<Job>();
    let (out, rx) = channel();
    std::thread::Builder::new()
        .name("audit".into())
        .spawn(move || {
            let mut brain = Brain::new(cfg);
            for job in jobs {
                let net = replay_with_ai(&job, &mut brain);
                if out.send((job.id, net)).is_err() {
                    return;
                }
                wake();
            }
        })
        .expect("не удалось запустить поток пересчёта");
    (tx, rx)
}
