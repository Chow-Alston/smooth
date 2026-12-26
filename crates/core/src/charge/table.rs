use super::family::{By, Family, Field, Port, Question, Test, Way};
use super::{pads, Kind};
use std::time::Duration;
use Field::{Charging, Level, Off};
use Kind::{Gamepad, Headphones};
use Scale::{Masked, Percent, Steps, Tenths, Volts};
use Test::{Bits, Is, Not};

use super::family::Scale;

const SOON: Duration = Duration::from_secs(60);
const RARELY: Duration = Duration::from_secs(5 * 60);

const HP: u16 = 0x03f0;
const SONY: u16 = 0x054c;
const LOGITECH: u16 = 0x046d;
const STEELSERIES: u16 = 0x1038;
const CORSAIR: u16 = 0x1b1c;
const JABRA: u16 = 0x0b0e;
const AUDEZE: u16 = 0x3329;
const NINTENDO: u16 = 0x057e;
const EIGHT_BIT_DO: u16 = 0x2dc8;
const DESKTOP: u16 = 0x01;
const STICK_OR_PAD: &[u16] = &[0x04, 0x05];

pub const LEFT_ALONE: &[(u16, u16)] = &[(0x0c45, 0xfdfd), (0x373b, 0x1085)];

macro_rules! starts {
    ($($at:literal: $b:literal),+) => { &[$(($at, Is(&[$b]))),+] };
}
const fn ask(ask: &'static [u8], reply: super::family::Pattern, fields: &'static [Field]) -> Question {
    Question { ask, by: By::Output, reply, refused: &[], fields }
}
const fn headset(name: &'static str, vendor: u16, products: &'static [u16], page: u16, usages: &'static [u16], interface: Option<u8>, questions: &'static [Question]) -> Family {
    Family { name, kind: Headphones, vendor, products, page, usages, interface, rest: SOON, way: Way::Ask(questions) }
}
const fn pad(name: &'static str, vendor: u16, products: &'static [u16], listen: fn(&[u8]) -> Option<super::family::Reading>) -> Family {
    Family { name, kind: Gamepad, vendor, products, page: DESKTOP, usages: STICK_OR_PAD, interface: None, rest: Duration::ZERO, way: Way::Listen(listen) }
}

macro_rules! logitech {
    ($a:literal, $b:literal, $volts:expr) => {
        &[Question {
            ask: &[0x11, 0xff, $a, $b],
            by: By::Output,
            reply: starts!(0: 0x11, 1: 0xff, 2: $a, 3: $b),
            refused: &[(0, Is(&[0x11])), (2, Is(&[0x8f, 0xff])), (3, Is(&[$a])), (4, Is(&[$b]))],
            fields: &[Level(4, Volts($volts)), Charging(6, Is(&[0x03]))],
        }]
    };
}
macro_rules! virtuoso {
    ($target:literal) => {
        &[
            ask(&[0x02, $target, 0x02, 0x0f], starts!(0: 0x01, 2: 0x02, 3: 0x00), &[Level(4, Tenths)]),
            ask(&[0x02, $target, 0x02, 0x10], starts!(0: 0x01, 2: 0x02, 3: 0x00), &[Charging(4, Is(&[0x01]))]),
        ]
    };
}
macro_rules! jabra {
    ($target:literal) => {
        &[Question {
            ask: &[0x05, $target, 0x00, JABRA_TURN, 0x46, 0x12, 0x02],
            by: By::Output,
            reply: &[(0, Is(&[0x05])), (3, Is(&[JABRA_TURN])), (4, JABRA_ANSWER), (5, Not(&[0xfe]))],
            refused: &[(0, Is(&[0x05])), (3, Is(&[JABRA_TURN])), (4, JABRA_ANSWER), (5, Is(&[0xfe]))],
            fields: &[Level(8, Percent), Charging(7, Bits { mask: 0x01, value: 0x01 })],
        }]
    };
}
const JABRA_TURN: u8 = 0x5a;
const JABRA_ANSWER: Test = Bits { mask: 0xc0, value: 0xc0 };

const HYPERX_66: &[Question] = &[
    ask(&[0x66, 0x82], starts!(0: 0x66, 1: 0x82), &[Off(2, Is(&[0x00]))]),
    ask(&[0x66, 0x89], starts!(0: 0x66, 1: 0x89), &[Off(2, Is(&[0x00])), Level(4, Percent)]),
    ask(&[0x66, 0x8a], starts!(0: 0x66, 1: 0x8a), &[Charging(2, Is(&[0x01]))]),
];
const HYPERX_III_S: &[Question] = &[
    ask(&[0x0c, 0x02, 0x03, 0x01, 0x00, 0x02], starts!(0: 0x0c, 3: 0x01, 5: 0x02), &[Off(6, Not(&[0x02]))]),
    ask(&[0x0c, 0x02, 0x03, 0x01, 0x00, 0x06], starts!(0: 0x0c, 3: 0x01, 5: 0x06), &[Off(6, Is(&[0xff])), Level(6, Percent)]),
    ask(&[0x0c, 0x02, 0x03, 0x01, 0x00, 0x48], starts!(0: 0x0c, 3: 0x01, 5: 0x48), &[Charging(6, Is(&[0x01]))]),
];
const HYPERX_II: &[Question] = &[
    ask(&[0x06, 0xff, 0xbb, 0x02], starts!(0: 0x06, 1: 0xff, 2: 0xbb, 3: 0x02), &[Off(7, Is(&[0x00])), Level(7, Percent)]),
    ask(&[0x06, 0xff, 0xbb, 0x03], starts!(0: 0x06, 1: 0xff, 2: 0xbb, 3: 0x03), &[Charging(4, Is(&[0x01]))]),
];
const HYPERX_ALPHA_2: &[Question] =
    &[ask(&[0x52, 0x01], starts!(0: 0x53, 1: 0x01), &[Off(2, Is(&[0x00]))]), ask(&[0x50, 0x02], starts!(0: 0x51, 1: 0x02), &[Level(2, Percent), Charging(3, Is(&[0x01]))])];

const ARCTIS_1: &[Question] = &[ask(&[0x06, 0x12], starts!(0: 0x06, 1: 0x12), &[Off(2, Is(&[0x01])), Level(3, Percent)])];
const ARCTIS_7: &[Question] = &[ask(&[0x06, 0x18], starts!(0: 0x06, 1: 0x18), &[Off(2, Is(&[0x00])), Level(2, Percent)])];
const ARCTIS_7_PLUS: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(1, Is(&[0x01])), Level(2, Steps(4)), Charging(3, Is(&[0x01]))])];
const NOVA_7_STEPS: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(3, Is(&[0x00])), Level(2, Steps(4)), Charging(3, Is(&[0x01, 0x02]))])];
const NOVA_7: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(3, Is(&[0x00])), Level(2, Percent), Charging(3, Is(&[0x01, 0x02]))])];
const NOVA_5: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(1, Is(&[0x02])), Level(3, Percent), Charging(4, Is(&[0x01]))])];
const NOVA_OMNI: &[Question] = &[ask(&[0x01, 0xb0], starts!(0: 0x01, 1: 0xb0), &[Off(15, Is(&[0x01])), Level(6, Percent), Charging(15, Is(&[0x02]))])];

const CORSAIR_VOID: &[Question] = &[ask(&[0xc9, 0x64], starts!(0: 0x64), &[Off(4, Is(&[0x00])), Level(2, Masked(0x7f)), Charging(4, Is(&[0x04, 0x05]))])];

const ASTRO_GEN_5: &[Question] = &[ask(&[0x02, 0x0c, 0x03, 0x00, 0x06, 0x0c], starts!(0: 0x02, 1: 0x0c, 4: 0x06), &[Level(6, Percent), Charging(8, Not(&[0x00]))])];
const ASTRO_GEN_4: &[Question] = &[
    ask(&[0x02, 0x54], starts!(0: 0x02, 1: 0x02), &[Off(3, Bits { mask: 0x02, value: 0x00 })]),
    ask(&[0x02, 0x7c], starts!(0: 0x02, 1: 0x02), &[Level(3, Masked(0x7f)), Charging(3, Bits { mask: 0x80, value: 0x80 })]),
];

const MAXWELL: &[Question] = &[ask(&[0x06, 0x07, 0x80, 0x05, 0x5a, 0x03, 0x00, 0xd6, 0x0c, 0x00], starts!(0: 0x07, 3: 0x05, 4: 0x5d, 7: 0xd6, 8: 0x0c), &[Level(11, Percent)])];

const FIFINE: &[Question] = &[ask(&[0x55, 0x65, 0x01, 0x00], &[(0, Is(&[0x55])), (1, Is(&[0x65, 0x0a]))], &[Off(1, Is(&[0x0a])), Off(3, Is(&[0x1a])), Level(2, Percent), Charging(3, Is(&[0x03]))])];
const MCHOSE: &[Question] = &[ask(&[0x55, 0x65, 0x01], starts!(0: 0x55, 1: 0x65, 3: 0x02), &[Level(2, Percent)])];
const ATK: &[Question] = &[ask(&[0x55, 0x65, 0x01], &[(0, Is(&[0x55])), (1, Is(&[0x65])), (3, Is(&[0x02, 0x03]))], &[Level(2, Percent), Charging(3, Is(&[0x03]))])];

const LENOVO: &[Question] = &[Question { ask: &[0x24, 0x01], by: By::Feature, reply: starts!(0: 0x27, 1: 0x01), refused: &[], fields: &[Off(2, Not(&[0x00])), Level(7, Percent)] }];

const G533: &[(u16, u8)] = &[(4200, 100), (3850, 50), (3790, 30), (3750, 20), (3680, 5), (3330, 0)];
const G535: &[(u16, u8)] = &[(4175, 100), (3817, 50), (3766, 30), (3730, 20), (3664, 5), (3310, 0)];
const G633: &[(u16, u8)] = &[(4100, 100), (3950, 80), (3850, 60), (3750, 40), (3650, 20), (3500, 10), (3300, 5), (3150, 0)];
const G_PRO: &[(u16, u8)] = &[(4150, 100), (3830, 50), (3780, 30), (3740, 20), (3670, 5), (3320, 0)];

pub const FAMILIES: &[Family] = &[
    Family { rest: RARELY, ..headset("HyperX Cloud Wireless", HP, &[0x05b7, 0x0c9d, 0x0fcc, 0x069f, 0x0995, 0x0795], 0xff13, &[0x01], Some(3), HYPERX_66) },
    headset("HyperX Cloud III S", HP, &[0x02cc, 0x06be], 0x01c0, &[0x01], Some(3), HYPERX_III_S),
    headset("HyperX Cloud II", HP, &[0x0696, 0x018b], 0xff90, &[0x0303], Some(0), HYPERX_II),
    headset("HyperX Cloud Alpha 2", HP, &[0x08be], 0xff13, &[0xff00], Some(2), HYPERX_ALPHA_2),
    headset("Arctis 1", STEELSERIES, &[0x12b3, 0x12b6, 0x12d7, 0x12d5], 0xff43, &[0x0202], Some(3), ARCTIS_1),
    headset("Arctis 7", STEELSERIES, &[0x1260, 0x12ad, 0x1252, 0x1280], 0xff43, &[0x0202], Some(5), ARCTIS_7),
    headset("Arctis 7+", STEELSERIES, &[0x220e, 0x2212, 0x2216, 0x2236], 0xffc0, &[0x01], Some(3), ARCTIS_7_PLUS),
    headset("Arctis Nova 7", STEELSERIES, &[0x2202, 0x2206, 0x220a, 0x223a, 0x227a, 0x22a4], 0xffc0, &[0x01], Some(3), NOVA_7_STEPS),
    headset("Arctis Nova 7", STEELSERIES, &[0x22a1, 0x227e, 0x2258, 0x229e, 0x22ad, 0x22a9, 0x22a5, 0x22a7, 0x2298], 0xffc0, &[0x01], Some(3), NOVA_7),
    headset("Arctis Nova 5", STEELSERIES, &[0x2232, 0x2253], 0xffc0, &[0x01], Some(3), NOVA_5),
    headset("Arctis Nova 3", STEELSERIES, &[0x2269, 0x226d], 0xffc0, &[0x01], Some(3), NOVA_5),
    headset("Arctis Nova Pro Omni", STEELSERIES, &[0x2290], 0xffc0, &[0x01], Some(3), NOVA_OMNI),
    headset(
        "Corsair Void",
        CORSAIR,
        &[0x1b1c, 0x1b27, 0x0a14, 0x0a16, 0x0a17, 0x0a1d, 0x0a1a, 0x1b2a, 0x1b23, 0x1b29, 0x0a55, 0x0a51, 0x0a52, 0x0a38, 0x0a4f, 0x0a2b, 0x0a75, 0x0a56],
        0xffc5,
        &[0x01],
        Some(3),
        CORSAIR_VOID,
    ),
    headset("Corsair Virtuoso", CORSAIR, &[0x0a64, 0x0a3e, 0x0a3d], 0xff42, &[0x01], Some(3), virtuoso!(0x09)),
    headset("Corsair Virtuoso XT", CORSAIR, &[0x0a62], 0xff42, &[0x01], Some(3), virtuoso!(0x08)),
    headset("Logitech G533", LOGITECH, &[0x0a66], 0xff43, &[0x0202], Some(3), logitech!(0x07, 0x01, G533)),
    headset("Logitech G535", LOGITECH, &[0x0ac4], 0x000c, &[0x01], Some(3), logitech!(0x05, 0x0d, G535)),
    headset("Logitech G Headset", LOGITECH, &[0x0a5c, 0x0a89, 0x0a5b, 0x0a87, 0x0ab5, 0x0afe, 0x0b1f], 0xff43, &[0x0202], None, logitech!(0x08, 0x0a, G633)),
    headset("Logitech G PRO", LOGITECH, &[0x0aa7, 0x0aaa, 0x0aba, 0x0afb, 0x0afc], 0xff43, &[0x0202], None, logitech!(0x06, 0x0d, G_PRO)),
    headset("Astro A50", LOGITECH, &[0x0b1c], 0xff32, &[0x74], Some(8), ASTRO_GEN_5),
    headset("Astro A50", 0x9886, &[0x002c], 0xff32, &[0x74], Some(6), ASTRO_GEN_4),
    headset("Audeze Maxwell", AUDEZE, &[0x4b19, 0x4b18, 0x4b1e], 0xff13, &[0x01], Some(0), MAXWELL),
    headset("Audeze Maxwell 2", AUDEZE, &[0x4b29, 0x4b28, 0x4ba9], 0xff13, &[0x01], Some(5), MAXWELL),
    headset("Jabra", JABRA, &[0x24c7, 0x24c8, 0x24c9, 0x24ca], 0xff00, &[0x01], Some(3), jabra!(0x04)),
    headset("Jabra Evolve2 65 Flex", JABRA, &[0x2517, 0x2518, 0x2519], 0xff00, &[0x01], Some(3), jabra!(0x08)),
    headset("Jabra", JABRA, &[0x2e50, 0x2e51, 0x2e56, 0x2e57], 0xff00, &[0x05], Some(3), jabra!(0x04)),
    headset("Jabra Evolve3 75", JABRA, &[0x2546, 0x2547, 0x2548], 0xff00, &[0x05], Some(3), jabra!(0x08)),
    headset("FIFINE HT6", 0x3142, &[0x00c3], 0xff90, &[0x01], Some(0), FIFINE),
    headset("MCHOSE X9", 0x3837, &[0x6045], 0xff90, &[0x01], Some(0), MCHOSE),
    headset("MCHOSE V9 Pro", 0x291d, &[0x385d], 0xff90, &[0x01], Some(0), MCHOSE),
    headset("ATK Neptune N9", 0x373b, &[0x12d6], 0xff90, &[0x01], Some(0), ATK),
    headset("Lenovo Wireless VoIP", 0x17ef, &[0xa07d], 0xff07, &[0x0222], Some(3), LENOVO),
    pad("DualSense", SONY, &[0x0ce6, 0x0df2], pads::dualsense),
    pad("DualShock 4", SONY, &[0x05c4, 0x09cc], pads::dualshock),
    pad("DualShock 4", SONY, &[0x0ba0], pads::dualshock_dongle),
    pad("8BitDo Ultimate", EIGHT_BIT_DO, &[0x6011, 0x6012, 0x202f, 0x2067], pads::eight_bit_do),
    pad("Switch Pro Controller", NINTENDO, &[0x2009], pads::switch),
    pad("Joy-Con", NINTENDO, &[0x2006, 0x2007], pads::switch),
];

pub fn family(port: &Port) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.owns(port))
}
pub fn known(vendor: u16, product: u16) -> bool {
    FAMILIES.iter().any(|f| f.knows(vendor, product))
}
pub fn left_alone(vendor: u16, product: u16) -> bool {
    LEFT_ALONE.contains(&(vendor, product))
}

#[cfg(test)]
mod tests {
    use super::super::family::{ask as talk, Level as Full, Reading};
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        hex.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }
    fn questions(vendor: u16, product: u16) -> &'static [Question] {
        match FAMILIES.iter().find(|f| f.knows(vendor, product)).unwrap().way {
            Way::Ask(q) => q,
            Way::Listen(_) => panic!("only listened to"),
        }
    }
    fn told(vendor: u16, product: u16, answers: &[&str]) -> Option<Full> {
        let heard: Vec<_> = answers
            .iter()
            .map(|a| {
                let mut b = bytes(a);
                b.resize(64, 0);
                b
            })
            .collect();
        talk(questions(vendor, product), |q| heard.iter().find_map(|b| q.read(b)))
    }
    fn full(percent: u8, charging: bool) -> Option<Full> {
        Some(Full { percent, charging })
    }

    #[test]
    fn a_real_cloud_iii() {
        assert_eq!(told(HP, 0x05b7, &["66 82 01", "66 89 0e bd 2b", "66 8a 00"]), full(43, false));
        assert_eq!(told(HP, 0x05b7, &["66 82 01", "66 89 10 37 55", "66 8a 01"]), full(85, true));
        assert_eq!(told(HP, 0x05b7, &["66 82 00", "66 89 00 00 00", "66 8a 00"]), None);
        assert_eq!(told(HP, 0x05b7, &["66 0d 0f 53 49"]), None);
        assert_eq!(told(HP, 0x05b7, &["66 82 01", "66 89 0e bd 2b"]), full(43, false));
    }
    #[test]
    fn headsets() {
        assert_eq!(told(HP, 0x02cc, &["0c 02 03 01 00 02 02", "0c 02 03 01 00 06 50", "0c 02 03 01 00 48 01"]), full(80, true));
        assert_eq!(told(HP, 0x0696, &["06 ff bb 02 00 0f a0 37", "06 ff bb 03 01"]), full(55, true));
        assert_eq!(told(HP, 0x08be, &["53 01 01", "51 02 40 00"]), full(64, false));
        assert_eq!(told(STEELSERIES, 0x12b3, &["06 12 03 64"]), full(100, false));
        assert_eq!(told(STEELSERIES, 0x12b3, &["06 12 01 64"]), None);
        assert_eq!(told(STEELSERIES, 0x2202, &["00 b0 00 03 03"]), full(75, false));
        assert_eq!(told(STEELSERIES, 0x22a1, &["00 b0 00 4b 01"]), full(75, true));
        assert_eq!(told(STEELSERIES, 0x2232, &["00 b0 03 00 3c 01"]), full(60, true));
        assert_eq!(told(CORSAIR, 0x0a14, &["64 00 d0 b1 01"]), full(80, false));
        assert_eq!(told(CORSAIR, 0x0a64, &["01 01 02 00 a4 01"]), full(42, false));
        assert_eq!(told(LOGITECH, 0x0b1c, &["02 0c 06 00 06 00 5a 5a 01"]), full(90, true));
        assert_eq!(told(AUDEZE, 0x4b19, &["07 00 00 05 5b 03 00 d6 0c 00", "07 00 00 05 5d 05 00 d6 0c 00 00 46"]), full(70, false));
        assert_eq!(told(JABRA, 0x24c7, &["05 00 04 5a c8 12 02 01 32"]), full(50, true));
        assert_eq!(told(JABRA, 0x24c7, &["05 00 04 5a c7 fe f3"]), None);
        assert_eq!(told(0x3142, 0x00c3, &["55 65 32 03"]), full(50, true));
        assert_eq!(told(0x3142, 0x00c3, &["55 0a 32 03"]), None);
        assert_eq!(told(0x17ef, 0xa07d, &["27 01 00 00 00 00 00 21"]), full(33, false));
    }
    #[test]
    fn an_astro_that_is_off_keeps_a_stale_level() {
        let q = questions(0x9886, 0x002c);
        let mut stale = [&[2u8, 2, 1, 0, 0][..], &[2, 2, 1, 0xd0, 0]].into_iter();
        assert_eq!(talk(q, |q| q.read(stale.next()?)), None);
        let mut on = [&[2u8, 2, 1, 2, 0][..], &[2, 2, 1, 0xd0, 0]].into_iter();
        assert_eq!(talk(q, |q| q.read(on.next()?)), full(80, true));
    }
    #[test]
    fn logitech_goes_by_voltage() {
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff 07 01 0f 0a 01"]), full(50, false));
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff 07 01 10 68 03"]), full(100, true));
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff 07 01 0c 00 01"]), None);
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff ff 07 01 05"]), None);
        assert!(questions(LOGITECH, 0x0a66)[0].read(&bytes("11 ff ff 07 01 05")).unwrap().off);
    }
    #[test]
    fn short_or_strange_answers_are_nothing() {
        for f in FAMILIES {
            match f.way {
                Way::Ask(all) => {
                    for q in all {
                        for len in 0..70 {
                            for b in [0, 0x55, 0xff] {
                                let _ = q.read(&vec![b; len]);
                            }
                            let mut echo = q.ask.to_vec();
                            echo.truncate(len);
                            let _ = q.read(&echo);
                        }
                    }
                }
                Way::Listen(read) => {
                    for len in 0..80 {
                        for id in 0..=u8::MAX {
                            let mut b = vec![0xff; len];
                            if let Some(first) = b.first_mut() {
                                *first = id;
                            }
                            assert!(read(&b).and_then(|r: Reading| r.percent).is_none_or(|p| p <= 100));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_table_is_sound() {
        let mut seen = std::collections::HashSet::new();
        for f in FAMILIES {
            for p in f.products {
                assert!(seen.insert((f.vendor, *p)), "{:04x}:{p:04x} is there twice", f.vendor);
                assert!(!left_alone(f.vendor, *p));
            }
            if let Way::Ask(all) = f.way {
                assert!(all.iter().all(|q| !q.reply.is_empty() && !q.ask.is_empty()));
                assert!(all.iter().filter(|q| q.ask[0] == 0x66).all(|q| q.ask[1] >= 0x80 && q.ask[1] != 0x83));
            }
        }
    }
    #[test]
    fn a_family_wants_the_whole_address() {
        let port = Port { vendor: HP, product: 0x05b7, page: 0xff13, usage: 1, interface: 3 };
        assert!(family(&port).is_some());
        assert!(family(&Port { usage: 2, ..port }).is_none());
        assert!(family(&Port { interface: 0, ..port }).is_none());
        assert!(family(&Port { product: 0x05b8, ..port }).is_none());
    }
    #[test]
    fn questions_are_padded_to_what_the_device_takes() {
        let q = &HYPERX_66[1];
        let b = q.packet(62).unwrap();
        assert_eq!((b.len(), &b[..3]), (62, &[0x66, 0x89, 0][..]));
        assert_eq!(q.packet(1), None);
    }
}
