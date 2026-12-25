const HEAD: [u8; 10] = [0x43, 0x42, 1, 0, 0x0a, 2, 1, 0, 0x2a, 6];
const BODY: [u8; 3] = [0x2a, 0x2b, 0x0e];
const INNER: [u8; 4] = [0x43, 0x42, 1, 0];
const ON: [u8; 2] = [0x10, 0];
const REST: [u8; 2] = [0xd0, 0x0a];

struct Parts<'a> {
    time: u64,
    on: bool,
    rest: &'a [u8],
    tail: &'a [u8],
}

fn number(b: &[u8]) -> Option<(u64, &[u8])> {
    let n = b.iter().take(9).position(|x| x & 0x80 == 0)?;
    let v = b[..=n].iter().rev().fold(0, |v, x| v << 7 | u64::from(x & 0x7f));
    Some((v, &b[n + 1..]))
}
fn put_number(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn parts(data: &[u8]) -> Option<Parts<'_>> {
    let (time, b) = number(data.strip_prefix(&HEAD)?)?;
    let (len, b) = number(b.strip_prefix(&BODY)?)?;
    let (inner, tail) = b.split_at_checked(len as usize)?;
    let inner = inner.strip_prefix(&INNER)?;
    let (on, rest) = inner.strip_prefix(&ON).map_or((false, inner), |r| (true, r));
    rest.starts_with(&REST).then_some(Parts { time, on, rest, tail })
}

pub fn is_on(data: &[u8]) -> Option<bool> {
    parts(data).map(|p| p.on)
}

pub fn switched(data: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let p = parts(data)?;
    let mut out = HEAD.to_vec();
    put_number(&mut out, now.max(p.time + 1));
    out.extend(BODY);
    let state: &[u8] = if on { &ON } else { &[] };
    put_number(&mut out, (INNER.len() + state.len() + p.rest.len()) as u64);
    for part in [&INNER, state, p.rest, p.tail] {
        out.extend(part);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const OFF: [u8; 41] = [
        0x43, 0x42, 0x01, 0x00, 0x0a, 0x02, 0x01, 0x00, 0x2a, 0x06, 0xac, 0xcc, 0xbe, 0xd6, 0x06, 0x2a, 0x2b, 0x0e, 0x13, 0x43, 0x42, 0x01, 0x00, 0xd0, 0x0a, 0x02, 0xc6, 0x14, 0xcc, 0x82, 0xf6, 0x9f,
        0xfa, 0xf2, 0xd2, 0xee, 0x01, 0x00, 0x00, 0x00, 0x00,
    ];
    #[test]
    fn on_and_off_again() {
        assert_eq!(is_on(&OFF), Some(false));
        let time = parts(&OFF).unwrap().time;
        let on = switched(&OFF, true, time + 5).unwrap();
        assert_eq!((is_on(&on), on.len(), on[18]), (Some(true), 43, 0x15));
        assert_eq!(on[23..27], [0x10, 0, 0xd0, 0x0a]);
        assert_eq!(parts(&on).unwrap().time, time + 5);
        assert_eq!(switched(&on, true, time + 5).map(|d| d.len()), Some(43));
        let mut off = switched(&on, false, time + 9).unwrap();
        assert_eq!(parts(&off).unwrap().time, time + 9);
        off[10..15].copy_from_slice(&OFF[10..15]);
        assert_eq!(off, OFF);
    }
    #[test]
    fn always_newer() {
        let time = parts(&OFF).unwrap().time;
        assert_eq!(parts(&switched(&OFF, true, 0).unwrap()).unwrap().time, time + 1);
    }
    #[test]
    fn unknown_data_is_left_alone() {
        assert_eq!(is_on(&[]), None);
        assert_eq!(is_on(&OFF[..20]), None);
        assert_eq!(is_on(&OFF[..30]), None);
        let mut other = OFF;
        other[23] = 0x20;
        assert_eq!((is_on(&other), switched(&other, true, 1)), (None, None));
    }
}
