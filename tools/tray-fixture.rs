//! Compile next to symlinks to Transcrust's state, tray and trayicon modules.
//! Only synthetic state and command channels. No audio, models or input capture.
#[allow(dead_code)]
mod state;
mod tray;
mod trayicon;
use state::AppState::*;
use tokio::sync::{mpsc, watch};
fn main() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let (s, r) = watch::channel(Idle);
            let (a, ar) = watch::channel(0);
            let (e, mut er) = mpsc::unbounded_channel();
            let (c, mut cr) = mpsc::unbounded_channel();
            tokio::spawn(tray::run_tray(
                r,
                "test".into(),
                vec!["Primary".into(), "Secondary".into()],
                ar,
                e,
                c,
            ));
            std::thread::spawn(move || {
                for line in std::io::stdin().lines() {
                    s.send(match line.unwrap().as_str() {
                        "record" => Recording,
                        "process" => Transcribing,
                        "correct" => Reviewing,
                        "inject" => Injecting,
                        "complete" => Complete,
                        "error" => Error,
                        _ => Idle,
                    })
                    .unwrap();
                }
            });
            loop {
                tokio::select! {
                Some(i)=er.recv()=>{println!("engine {i}");a.send(i).unwrap();},
                Some(())=cr.recv()=>println!("correct"),
                }
            }
        });
}
