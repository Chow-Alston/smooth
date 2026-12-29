use super::*;

const FADE: Duration = Duration::from_millis(120);

/// The glass that islands share.
pub(super) struct Capsule {
    pub who: Vec<Island>,
    pub rect: Rect,
    pub glass: Glass,
    pub carrier: Carrier,
}

impl Overlay {
    /// Where an island leaves from and comes back to: as a part of its capsule, if it is in one.
    pub(super) fn united(&self, i: Island, own: Rect) -> Rect {
        self.capsules.iter().find(|c| c.who.contains(&i)).map_or(own, |c| c.rect)
    }
    pub(super) fn merge(&mut self, st: &State, tempo: Tempo, mut want: Vec<(Vec<Island>, Rect)>, edge: (f32, f32), jump: bool) -> Result<()> {
        let resting = |i: Island| self.bar.iter().find(|b| b.0 == i && self.loose != Some(i) && matches!(b.1.what, What::Island(_))).map(|b| &b.1);
        // Who is left alone gets its own glass back once the shared one has shrunk to it.
        for c in self.capsules.iter().filter(|c| !want.iter().any(|w| shares(&w.0, &c.who))).collect::<Vec<_>>() {
            if let Some((i, s)) = c.who.iter().find_map(|i| Some((*i, resting(*i)?))) {
                want.push((vec![i], s.rect));
            }
        }
        let now = Instant::now();
        let mut old = std::mem::take(&mut self.capsules);
        for (who, r) in want {
            let shape = Shape { rect: solid(r, self.scale), radius: views::radius(&What::Island(who[0]), r.h) * self.scale };
            let spring = if jump { None } else { tempo.of(&What::Island(who[0])).retreat() };
            let c = match old.iter().position(|c| shares(&c.who, &who)) {
                Some(k) => Capsule { who, rect: r, ..old.remove(k) },
                None => {
                    let glass = Glass::new(&self.gfx, (self.m.w as f32, self.m.h as f32))?;
                    glass.style(&self.style, &st.pal)?;
                    glass.set_anchor(edge.0, edge.1)?;
                    // It spreads from those that lie there already.
                    let flat = |s: &&Surface| s.glass.shape(now).rect.h <= shape.rect.h + 1.0;
                    let from = who.iter().filter_map(|i| resting(*i)).filter(flat).map(|s| s.glass.shape(now).rect).reduce(|a, b| {
                        let x = a.x.min(b.x);
                        rect(x, a.y, a.right().max(b.right()) - x, a.h)
                    });
                    glass.move_to(Shape { rect: from.unwrap_or(shape.rect), ..shape }, None)?;
                    let carrier = Carrier::new(&self.gfx, &glass)?;
                    self.bars.Children()?.InsertAtBottom(&carrier.visual)?;
                    glass.show()?;
                    if !self.side.shows(who[0]) {
                        carrier.stow()?;
                    }
                    Capsule { who, rect: r, glass, carrier }
                }
            };
            c.glass.glide_to(shape, spring)?;
            self.capsules.push(c);
        }
        for c in old {
            self.bars.Children()?.Remove(&c.carrier.visual)?;
        }
        for (i, s) in &self.bar {
            if let Some(c) = self.carriers.iter().find(|c| c.0 == *i) {
                c.1.around(self.capsules.iter().find(|c| c.who.contains(i)).map_or(&s.glass, |c| &c.glass))?;
            }
        }
        Ok(())
    }
    /// Whether this island lies on the glass of a capsule.
    pub(super) fn joins(&self, i: Island) -> bool {
        self.loose != Some(i) && self.capsules.iter().any(|c| c.who.contains(&i)) && self.bar.iter().any(|b| b.0 == i && matches!(b.1.what, What::Island(_)))
    }
    /// Those that have reached their place give up their own glass. Returns when to look again.
    pub(super) fn rest(&mut self, now: Instant) -> Option<Instant> {
        let (bar, loose, bars) = (&self.bar, self.loose, &self.bars);
        let band = self.band.as_ref().is_some_and(Glass::visible);
        let mut next: Option<Instant> = None;
        self.capsules.retain(|c| {
            let settled = c.glass.settled(now);
            let mut wait = |left: Duration| {
                let t = now + left.max(Duration::from_millis(16));
                next = Some(next.map_or(t, |n| n.min(t)));
            };
            if !settled {
                wait(c.glass.left(now));
            }
            let mine = || bar.iter().filter(|b| c.who.contains(&b.0) && loose != Some(b.0)).map(|b| &b.1);
            if settled && c.who.len() == 1 {
                let _ = mine().try_for_each(|s| s.glass.bare(band, Duration::ZERO));
                let _ = bars.Children().and_then(|k| k.Remove(&c.carrier.visual));
                return false;
            }
            for s in mine() {
                if s.glass.settled(now) {
                    let _ = s.glass.bare(true, FADE);
                } else {
                    wait(s.glass.left(now));
                }
            }
            true
        });
        next
    }
}

fn shares(a: &[Island], b: &[Island]) -> bool {
    a.iter().any(|i| b.contains(i))
}
