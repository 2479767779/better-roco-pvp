use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use roco_sim::agents::{Agent, HeuristicAgent, RandomAgent, SearchAgent};
use roco_sim::data::SimDatabase;
use roco_sim::engine::{step, SimConfig};
use roco_sim::mcts::ISMctsAgent;
use roco_sim::state::{BattleState, Side, TurnEvent, TurnPhase};
use std::time::Instant;

fn make_agent(kind: &str) -> Box<dyn Agent> {
    match kind {
        "search" => Box::new(SearchAgent::default()),
        "mcts" => Box::new(ISMctsAgent::default()),
        "heuristic" => Box::new(HeuristicAgent),
        "random" => Box::new(RandomAgent),
        other => panic!("Unknown agent kind '{other}'. Use search | mcts | heuristic | random."),
    }
}

fn format_event(ev: &TurnEvent) -> String {
    match ev {
        TurnEvent::TurnStart(t) => format!("--- Turn {t} ---"),
        TurnEvent::Switch {
            side,
            pet_name,
            forced,
        } => {
            let tag = if *forced { "forced" } else { "active" };
            format!("[{}] Switch({tag}) -> {pet_name}", side.label())
        }
        TurnEvent::HazardDamage {
            side,
            pet_name,
            source,
            amount,
        } => format!("[{}] {pet_name} hit by {source} (-{amount})", side.label()),
        TurnEvent::SwiftTrigger {
            side,
            pet_name,
            skill_name,
        } => format!("[{}] {pet_name} Swift trigger -> {skill_name}", side.label()),
        TurnEvent::UseSkill {
            side,
            pet_name,
            skill_name,
            countered,
        } => {
            let c = if *countered { " [COUNTER HIT!]" } else { "" };
            format!("[{}] {pet_name} used {skill_name}{c}", side.label())
        }
        TurnEvent::GatherEnergy {
            side,
            pet_name,
            new_energy,
        } => format!("[{}] {pet_name} GatherEnergy -> ★{new_energy}", side.label()),
        TurnEvent::WishImpact {
            side,
            pet_name,
            skill_type,
            countered,
        } => {
            let c = if *countered { " [COUNTER 1.5x!]" } else { "" };
            format!("[{}] {pet_name} used WishImpact({skill_type}){c}", side.label())
        }
        TurnEvent::Damage {
            target,
            pet_name,
            amount,
            hp_after,
            source,
        } => format!(
            "[{}] {pet_name} took {amount} dmg from {source} (HP={hp_after})",
            target.label()
        ),
        TurnEvent::Interrupted { side, pet_name } => {
            format!("[{}] {pet_name} was INTERRUPTED/STUNNED!", side.label())
        }
        TurnEvent::DotTick {
            side,
            pet_name,
            kind,
            amount,
        } => format!("[{}] {pet_name} DoT {kind} (-{amount})", side.label()),
        TurnEvent::Faint {
            side,
            pet_name,
            reason,
        } => format!("[{}] {pet_name} FAINTED ({reason})", side.label()),
        TurnEvent::MatchEnd { winner } => match winner {
            Some(w) => format!("=== WINNER: {} ===", w.label()),
            None => "=== DRAW ===".to_string(),
        },
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut games: usize = 100;
    let mut mode = "meta".to_string();
    let mut p1_kind = "search".to_string();
    let mut p2_kind = "heuristic".to_string();
    let mut seed: u64 = 42;
    let mut trace = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--games" => {
                i += 1;
                games = args[i].parse().expect("invalid --games");
            }
            "--mode" => {
                i += 1;
                mode = args[i].clone();
            }
            "--p1" => {
                i += 1;
                p1_kind = args[i].clone();
            }
            "--p2" => {
                i += 1;
                p2_kind = args[i].clone();
            }
            "--seed" => {
                i += 1;
                seed = args[i].parse().expect("invalid --seed");
            }
            "--trace" => {
                trace = true;
            }
            other => panic!("Unknown argument: {other}"),
        }
        i += 1;
    }

    let db = SimDatabase::load_default().expect("Failed to load simulation database");
    let cfg = SimConfig::default();
    let mut rng = ChaCha8Rng::seed_from_u64(seed);

    let mut a1 = make_agent(&p1_kind);
    let mut a2 = make_agent(&p2_kind);

    let mut p1_wins = 0usize;
    let mut p2_wins = 0usize;
    let mut draws = 0usize;
    let mut total_turns = 0u64;
    let mut total_steps = 0u64;

    let t0 = Instant::now();
    for g in 0..games {
        let (t1, t2) = if mode == "random" {
            (db.random_valid_team(&mut rng, 6), db.random_valid_team(&mut rng, 6))
        } else if mode == "mirror" {
            (db.default_meta_team_a(), db.default_meta_team_a())
        } else if g % 2 == 0 {
            (db.default_meta_team_a(), db.default_meta_team_b())
        } else {
            (db.default_meta_team_b(), db.default_meta_team_a())
        };

        let mut state = BattleState::new(&db, &t1, &t2).expect("Failed to initialize match");
        let show_trace = trace && g == 0;
        if show_trace {
            println!(
                "Match 0: {} vs {} (mode={mode})",
                a1.name(),
                a2.name()
            );
        }

        let mut safety_iters = 0usize;
        while !matches!(state.phase, TurnPhase::Finished { .. }) {
            safety_iters += 1;
            if safety_iters > 400 {
                break;
            }
            let act1 = a1.select_action(&state, Side::P1, &db, &cfg, &mut rng);
            let act2 = a2.select_action(&state, Side::P2, &db, &cfg, &mut rng);
            let res = step(&mut state, act1, act2, &db, &cfg, &mut rng);
            total_steps += 1;
            if show_trace {
                for ev in &res.events {
                    println!("  {}", format_event(ev));
                }
            }
            if res.done {
                break;
            }
        }

        total_turns += state.turn as u64;
        match state.phase {
            TurnPhase::Finished {
                winner: Some(Side::P1),
            } => p1_wins += 1,
            TurnPhase::Finished {
                winner: Some(Side::P2),
            } => p2_wins += 1,
            _ => draws += 1,
        }
    }

    let elapsed = t0.elapsed().as_secs_f64().max(1e-6);
    let p1_wr = (p1_wins as f64 / games.max(1) as f64) * 100.0;
    let p2_wr = (p2_wins as f64 / games.max(1) as f64) * 100.0;
    let avg_turns = total_turns as f64 / games.max(1) as f64;

    println!(
        "=== Arena Summary ({games} games, mode={mode}, seed={seed}, alternating teams) ==="
    );
    println!("P1 [{}] : {p1_wins} wins ({p1_wr:.1}%)", a1.name());
    println!("P2 [{}] : {p2_wins} wins ({p2_wr:.1}%)", a2.name());
    println!("Draws   : {draws}");
    println!("Avg turns: {avg_turns:.2} | Total steps: {total_steps}");
    println!(
        "Elapsed : {elapsed:.3}s | {:.1} games/s | {:.1} steps/s",
        games as f64 / elapsed,
        total_steps as f64 / elapsed
    );
}
