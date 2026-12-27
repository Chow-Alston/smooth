use super::*;
use crate::phone::Do;
use smooth_platform::phone::Phone;

pub(super) fn phones(l: &mut List) {
    let st = l.ui.st;
    let on = st.cfg.phone.on;
    l.toggle(tr("Connect a phone"), tr("With the free app KDE Connect on an Android phone in the same network"), on, |c| c.phone.on ^= true);
    if !on {
        return;
    }
    if st.phone.failed {
        return l.note(tr("The connection could not start. Switch it off and on again."));
    }
    let (own, near): (Vec<_>, Vec<_>) = st.phone.all.iter().partition(|p| p.paired);
    for p in own {
        paired(l, p);
    }
    l.section(tr("Nearby"));
    if near.is_empty() {
        l.row(tr("Looking for phones…"), tr("Open KDE Connect on the phone"), 0.0);
    }
    for p in near {
        stranger(l, p);
    }
    l.note(tr("If Windows asks, allow Smooth on private networks, or it will not find the phone."));
    l.note(tr("KDE Connect on the phone asks for what it needs: notifications, and for calls also the phone and the call list. Sound always stays on the phone."));
}

fn paired(l: &mut List, p: &Phone) {
    let act = |f: fn(String) -> Do| Act::Phone(f(p.id.clone()));
    l.section(&p.name);
    l.button(if p.here { tr("Connected") } else { tr("Not connected") }, "", tr("Forget"), act(Do::Forget));
    if p.here {
        l.button(tr("Send a file"), tr("Files from the phone go to Downloads"), tr("Choose"), act(Do::File));
        l.button(tr("Send what was copied"), tr("Text only, ready to paste on the phone"), tr("Send"), act(Do::Clip));
        l.button(tr("Find the phone"), tr("It rings until you stop it on the phone"), tr("Ring"), act(Do::Ring));
    }
}

fn stranger(l: &mut List, p: &Phone) {
    let act = |f: fn(String) -> Do| Act::Phone(f(p.id.clone()));
    let Some(key) = &p.key else { return l.button(&p.name, "", tr("Pair"), act(Do::Pair)) };
    let sub = tr("The phone must show the same key: {}").replace("{}", key);
    if !p.wanted {
        return l.button(&p.name, &sub, tr("Cancel"), act(Do::Refuse));
    }
    let buttons = [(tr("Pair"), Kind::Primary, Do::Accept as fn(String) -> Do), (tr("Decline"), Kind::Normal, Do::Refuse)];
    let widths = buttons.map(|b| l.ui.p.measure(b.0, 13.0, 600) + 32.0);
    let Some(mut q) = l.row(&p.name, &sub, widths.iter().sum::<f32>() + 8.0) else { return };
    for ((label, kind, f), w) in buttons.into_iter().zip(widths) {
        l.ui.button(q.cut_right(w).center(w, 32.0), None, label, kind, act(f)).detail = p.name.clone();
        q.cut_right(8.0);
    }
}
