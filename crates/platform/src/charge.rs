use crate::Post;
use smooth_core::charge::Charge;
use std::sync::mpsc::{channel, Sender};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Nothing,
    Warnings,
    OnScreen,
}

pub enum Cmd {
    Need(Need),
}

pub fn start(post: Post<Vec<Charge>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("charge", move || {
        for _ in rx {
            post(vec![]);
        }
    });
    tx
}
