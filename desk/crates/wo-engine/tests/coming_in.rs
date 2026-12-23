//! A record still coming in (decoded, or fetched, as the deck plays it): a deck that has
//! caught up with it waits where it is and goes on from there, so nothing of it is missed.
use std::sync::Mutex;

use wo_engine::{Channels, DeckId, Engine, Gains, Output, Source};

const R: u32 = 48_000;
const BLOCK: usize = 480;
static TURN: Mutex<()> = Mutex::new(());

/// `seconds` of a tone.
fn tone(seconds: f64) -> Vec<i16> {
    (0..(seconds * R as f64) as usize).flat_map(|i| [((i as f32 * 0.06).sin() * 12_000.0) as i16; 2]).collect()
}

/// Rendered: how loud each block of deck A was.
fn render(e: &Engine, seconds: f64) -> Vec<f32> {
    let (mut m, mut a) = (vec![0f32; BLOCK * 2], vec![0f32; BLOCK * 2]);
    (0..(seconds * R as f64 / BLOCK as f64).round() as usize)
        .map(|_| {
            let mut outs: [Option<&mut [f32]>; 4] = [Some(&mut a), None, None, None];
            e.render(&mut m, &mut outs).unwrap();
            a.iter().fold(0f32, |p, v| p.max(v.abs()))
        })
        .collect()
}

fn setup(e: &Engine, keylock: bool) -> Source {
    let src = e.new_source(Channels::Stereo, 60 * R as i64).unwrap();
    let deck = e.deck(DeckId::new(0).unwrap());
    deck.set_source(0, &src);
    deck.set_gains(0, Gains::FULL, 0.0);
    deck.set_level(1.0, 0.0);
    deck.set_keylock(keylock);
    src
}

#[test]
fn it_starts_at_its_start_once_it_comes() {
    let _t = TURN.lock().unwrap_or_else(|p| p.into_inner());
    for keylock in [false, true] {
        let e = Engine::start(Some(R), Output::Offline).unwrap();
        let mut src = setup(&e, keylock);
        let deck = e.deck(DeckId::new(0).unwrap());
        deck.play(true);
        let quiet = render(&e, 2.0);
        assert!(quiet.iter().all(|&p| p < 1e-4));
        let s = deck.read();
        assert!(s.playing && deck.waiting() && s.heard < 0.01, "waits at the start: {s:?}");
        src.append(&tone(5.0)).unwrap();
        render(&e, 1.0);
        let s = deck.read();
        assert!(s.playing && !deck.waiting());
        assert!((s.heard - 1.0).abs() < 0.12, "from its start, a second in: {}", s.heard);
    }
}

#[test]
fn it_waits_where_it_ran_dry_and_ends_only_at_the_end() {
    let _t = TURN.lock().unwrap_or_else(|p| p.into_inner());
    for keylock in [false, true] {
        let e = Engine::start(Some(R), Output::Offline).unwrap();
        let mut src = setup(&e, keylock);
        let deck = e.deck(DeckId::new(0).unwrap());
        src.append(&tone(2.0)).unwrap();
        deck.play(true);
        render(&e, 4.0);
        let held = deck.read().heard;
        assert!(deck.waiting() && deck.read().playing && held > 1.4 && held <= 2.0, "held near what is in: {held}");
        // a little more is not enough to go on; more is
        src.append(&tone(0.1)).unwrap();
        render(&e, 0.2);
        assert!(deck.waiting());
        src.append(&tone(2.0)).unwrap();
        render(&e, 0.5);
        assert!(!deck.waiting());
        assert!((deck.read().heard - held - 0.5).abs() < 0.12, "on from {held}: {}", deck.read().heard);
        // the rest: whole now, it plays out and stops at its end
        src.finish();
        render(&e, 4.0);
        let s = deck.read();
        assert!(!s.playing && !deck.waiting() && s.ended == 1, "{s:?}");
    }
}

#[test]
fn a_waiting_deck_can_be_stopped_and_moved() {
    let _t = TURN.lock().unwrap_or_else(|p| p.into_inner());
    let e = Engine::start(Some(R), Output::Offline).unwrap();
    let mut src = setup(&e, true);
    let deck = e.deck(DeckId::new(0).unwrap());
    deck.play(true);
    render(&e, 0.2);
    deck.play(false);
    src.append(&tone(6.0)).unwrap();
    render(&e, 0.5);
    assert!(!deck.read().playing && !deck.waiting() && deck.read().heard < 0.01, "stopped while it waited: it stays stopped");
    // past what is in: it waits there
    deck.play(true);
    deck.seek(8.0);
    deck.set_rate(1.05);
    render(&e, 0.5);
    assert!(deck.waiting() && (deck.read().heard - 8.0).abs() < 0.01);
    assert!(deck.read().rate == 0.0 && (deck.pace() - 1.05).abs() < 1e-6, "it stands, and is known to go on at its speed");
    deck.set_rate(1.0);
    // back within it: it plays at once
    deck.seek(3.0);
    render(&e, 0.5);
    assert!(!deck.waiting() && (deck.read().heard - 3.5).abs() < 0.12, "{}", deck.read().heard);
}
