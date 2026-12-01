use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const MIN_TEXT_CONTRAST: f64 = 4.5;
pub const MIN_EDGE_CONTRAST: f64 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const BLACK: Rgb = Rgb([0, 0, 0]);
    pub const WHITE: Rgb = Rgb([255, 255, 255]);

    pub const fn hex(value: u32) -> Rgb {
        Rgb([(value >> 16) as u8, (value >> 8) as u8, value as u8])
    }

    pub fn parse(text: &str) -> Option<Rgb> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok().map(Rgb::hex)
    }

    pub fn text(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    pub fn luminance(self) -> f64 {
        let channel = |value: u8| {
            let c = f64::from(value) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let [r, g, b] = self.0;
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Rgb, D::Error> {
        let text = String::deserialize(from)?;
        Rgb::parse(&text).ok_or_else(|| serde::de::Error::custom("not a #rrggbb colour"))
    }
}

pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (a.luminance(), b.luminance());
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Lch {
    l: f64,
    c: f64,
    h: f64,
}

fn to_linear(value: u8) -> f64 {
    let c = f64::from(value) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(value: f64) -> u8 {
    let c = value.clamp(0.0, 1.0);
    let encoded = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0).round().clamp(0.0, 255.0) as u8
}

fn lch_of(colour: Rgb) -> Lch {
    let [r, g, b] = colour.0.map(to_linear);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let lightness = 0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s;
    let a = 1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s;
    let bb = 0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s;
    Lch {
        l: lightness,
        c: a.hypot(bb),
        h: bb.atan2(a).to_degrees().rem_euclid(360.0),
    }
}

fn linear_of(colour: Lch) -> [f64; 3] {
    let (sin, cos) = colour.h.to_radians().sin_cos();
    let (a, b) = (colour.c * cos, colour.c * sin);
    let l = (colour.l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (colour.l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (colour.l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
    ]
}

fn in_gamut(channels: [f64; 3]) -> bool {
    channels.iter().all(|c| (-1e-7..=1.0 + 1e-7).contains(c))
}

fn rgb_of(colour: Lch) -> Rgb {
    if colour.l >= 1.0 {
        return Rgb::WHITE;
    }
    if colour.l <= 0.0 {
        return Rgb::BLACK;
    }
    let mut channels = linear_of(colour);
    if !in_gamut(channels) {
        let (mut low, mut high) = (0.0, colour.c);
        for _ in 0..18 {
            let mid = (low + high) / 2.0;
            if in_gamut(linear_of(Lch { c: mid, ..colour })) {
                low = mid;
            } else {
                high = mid;
            }
        }
        channels = linear_of(Lch { c: low, ..colour });
    }
    Rgb(channels.map(from_linear))
}

fn shifted(colour: Rgb, by: f64) -> Rgb {
    let lch = lch_of(colour);
    rgb_of(Lch {
        l: (lch.l + by).clamp(0.0, 1.0),
        ..lch
    })
}

fn first_along(from: f64, to: f64, c: f64, h: f64, good: impl Fn(Rgb) -> bool) -> Rgb {
    const STEPS: u32 = 200;
    for step in 0..=STEPS {
        let l = from + (to - from) * f64::from(step) / f64::from(STEPS);
        let colour = rgb_of(Lch { l, c, h });
        if good(colour) {
            return colour;
        }
    }
    rgb_of(Lch { l: to, c, h })
}

pub fn adjust_ink(bg: Rgb, ink: Rgb) -> Rgb {
    if contrast(ink, bg) >= MIN_TEXT_CONTRAST {
        return ink;
    }
    let lch = lch_of(ink);
    let reaches = |l: f64| contrast(rgb_of(Lch { l, ..lch }), bg) >= MIN_TEXT_CONTRAST;
    let nearest_towards = |end: f64| {
        const STEPS: u32 = 1000;
        let at = |step: u32| lch.l + (end - lch.l) * f64::from(step) / f64::from(STEPS);
        let first = (1..=STEPS).find(|&step| reaches(at(step)))?;
        let (mut near, mut far) = (at(first - 1), at(first));
        for _ in 0..30 {
            let mid = (near + far) / 2.0;
            if reaches(mid) {
                far = mid;
            } else {
                near = mid;
            }
        }
        Some(far)
    };
    let lightness = match (nearest_towards(1.0), nearest_towards(0.0)) {
        (Some(up), Some(down)) if up - lch.l <= lch.l - down => up,
        (Some(_), Some(down)) => down,
        (Some(up), None) => up,
        (None, Some(down)) => down,
        (None, None) => unreachable!("black or white always reaches 4.5:1"),
    };
    rgb_of(Lch {
        l: lightness,
        ..lch
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shade {
    pub rgb: Rgb,
    pub alpha: u8,
}

impl Shade {
    pub fn css(self) -> String {
        let [r, g, b] = self.rgb.0;
        format!("rgba({r},{g},{b},.{:02})", self.alpha)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Palette {
    pub bg: Rgb,
    pub panel: Rgb,
    pub raise: Rgb,
    pub line: Rgb,
    pub ink: Rgb,
    pub read: Rgb,
    pub muted: Rgb,
    pub faint: Rgb,
    pub accent: Rgb,
    pub on: Rgb,
    pub tint: Rgb,
    pub mark: Rgb,
    pub warn: Rgb,
    pub edge: Rgb,
    pub on_edge: Rgb,
    pub pop: Rgb,
    pub chip: Rgb,
    pub shadow: Shade,
    pub scrim: Shade,
}

impl Palette {
    pub fn vars(&self) -> [(&'static str, String); 19] {
        [
            ("bg", self.bg.text()),
            ("panel", self.panel.text()),
            ("raise", self.raise.text()),
            ("line", self.line.text()),
            ("ink", self.ink.text()),
            ("read", self.read.text()),
            ("muted", self.muted.text()),
            ("faint", self.faint.text()),
            ("accent", self.accent.text()),
            ("on", self.on.text()),
            ("tint", self.tint.text()),
            ("mark", self.mark.text()),
            ("warn", self.warn.text()),
            ("edge", self.edge.text()),
            ("on-edge", self.on_edge.text()),
            ("pop", self.pop.text()),
            ("chip", self.chip.text()),
            ("shadow", self.shadow.css()),
            ("scrim", self.scrim.css()),
        ]
    }

    pub fn style(&self) -> String {
        self.vars()
            .iter()
            .map(|(name, value)| format!("--{name}:{value}"))
            .collect::<Vec<_>>()
            .join(";")
    }
}

impl Serialize for Palette {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let vars = self.vars();
        let mut map = to.serialize_map(Some(vars.len()))?;
        for (name, value) in &vars {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

const ACCENT_HUE: f64 = 165.0;
const WARN_HUE: f64 = 62.0;
const MARK_HUE: f64 = 95.0;

fn worst(colour: Rgb, surfaces: &[Rgb]) -> f64 {
    surfaces
        .iter()
        .map(|&s| contrast(colour, s))
        .fold(f64::INFINITY, f64::min)
}

pub fn derive(bg: Rgb, picked: Rgb) -> Palette {
    let ink = adjust_ink(bg, picked);
    let lighter = ink.luminance() >= bg.luminance();
    let (pole, pole_l, toward) = if lighter {
        (Rgb::WHITE, 1.0, 1.0)
    } else {
        (Rgb::BLACK, 0.0, -1.0)
    };
    let base = lch_of(bg);
    let dark = bg.luminance() < 0.18;
    let surface_ok = |s: Rgb| worst(s, &[ink, pole]) >= MIN_TEXT_CONTRAST;
    let surface = |by: f64| {
        [by, -by, by / 2.0, -by / 2.0, by / 4.0, -by / 4.0]
            .into_iter()
            .map(|step| shifted(bg, step))
            .find(|&s| surface_ok(s))
            .unwrap_or(bg)
    };
    let panel = surface(if dark { 0.025 } else { 0.02 });
    let raise = surface(0.05 * toward);
    let pop = surface(if dark { 0.045 } else { 0.03 });
    let chip = surface(if dark { 0.09 } else { 0.03 });
    let line = shifted(bg, 0.1 * toward);
    let tint = [0.06, 0.03, 0.0, -0.03]
        .into_iter()
        .map(|step| {
            rgb_of(Lch {
                l: (base.l + step * toward).clamp(0.0, 1.0),
                c: 0.045,
                h: ACCENT_HUE,
            })
        })
        .find(|&s| surface_ok(s))
        .unwrap_or(bg);
    let surfaces = [bg, panel, raise, pop, chip];
    let reach = worst(pole, &surfaces);
    let along = |c: f64, h: f64, on: &[Rgb], aim: f64| {
        first_along(base.l, pole_l, c, h, |colour| worst(colour, on) >= aim)
    };
    let ink_lch = lch_of(ink);
    let quiet = ink_lch.c.min(0.03);
    let muted_aim = (worst(ink, &surfaces) * 0.5).clamp(4.8, 7.0).min(reach);
    let muted = along(quiet, ink_lch.h, &surfaces, muted_aim);
    let faint = along(quiet, ink_lch.h, &surfaces, reach.min(4.6));
    let accent = along(
        0.13,
        ACCENT_HUE,
        &[bg, panel, raise, pop, chip, tint],
        MIN_TEXT_CONTRAST,
    );
    let on = [
        rgb_of(Lch {
            l: if lighter { 0.2 } else { 1.0 },
            c: 0.03,
            h: ACCENT_HUE,
        }),
        Rgb::WHITE,
        Rgb::BLACK,
    ]
    .into_iter()
    .find(|&colour| contrast(colour, accent) >= MIN_TEXT_CONTRAST)
    .unwrap_or(Rgb::WHITE);
    let warn = along(0.14, WARN_HUE, &surfaces, MIN_TEXT_CONTRAST);
    let edge_aim = MIN_EDGE_CONTRAST + 0.1;
    let edge = along(quiet, ink_lch.h, &[panel, bg], edge_aim);
    let on_edge = along(0.1, ACCENT_HUE, &[panel, bg], edge_aim);
    let read_floor = contrast(picked, bg).min(MIN_TEXT_CONTRAST);
    let mark = first_along(
        (base.l + 0.14 * toward).clamp(0.0, 1.0),
        1.0 - pole_l,
        0.11,
        MARK_HUE,
        |colour| {
            contrast(ink, colour) >= MIN_TEXT_CONTRAST && contrast(picked, colour) >= read_floor
        },
    );
    let (shade, shadow, scrim) = if dark {
        (Rgb::BLACK, 50, 72)
    } else {
        (Rgb::hex(0x14161B), 18, 52)
    };
    Palette {
        bg,
        panel,
        raise,
        line,
        ink,
        read: picked,
        muted,
        faint,
        accent,
        on,
        tint,
        mark,
        warn,
        edge,
        on_edge,
        pop,
        chip,
        shadow: Shade {
            rgb: shade,
            alpha: shadow,
        },
        scrim: Shade {
            rgb: shade,
            alpha: scrim,
        },
    }
}

pub fn replaces_book_colours(bg: Rgb) -> bool {
    contrast(Rgb::BLACK, bg) < MIN_TEXT_CONTRAST
}

pub const PAIRS: &[(&str, &str, f64)] = &[
    ("ink", "bg", MIN_TEXT_CONTRAST),
    ("ink", "panel", MIN_TEXT_CONTRAST),
    ("ink", "raise", MIN_TEXT_CONTRAST),
    ("ink", "pop", MIN_TEXT_CONTRAST),
    ("ink", "chip", MIN_TEXT_CONTRAST),
    ("muted", "bg", MIN_TEXT_CONTRAST),
    ("muted", "panel", MIN_TEXT_CONTRAST),
    ("muted", "raise", MIN_TEXT_CONTRAST),
    ("muted", "pop", MIN_TEXT_CONTRAST),
    ("faint", "bg", MIN_TEXT_CONTRAST),
    ("faint", "panel", MIN_TEXT_CONTRAST),
    ("faint", "raise", MIN_TEXT_CONTRAST),
    ("accent", "bg", MIN_TEXT_CONTRAST),
    ("accent", "panel", MIN_TEXT_CONTRAST),
    ("accent", "tint", MIN_TEXT_CONTRAST),
    ("accent", "raise", MIN_EDGE_CONTRAST),
    ("on", "accent", MIN_TEXT_CONTRAST),
    ("on-edge", "panel", MIN_EDGE_CONTRAST),
    ("edge", "panel", MIN_EDGE_CONTRAST),
    ("ink", "mark", MIN_TEXT_CONTRAST),
    ("warn", "bg", MIN_TEXT_CONTRAST),
    ("warn", "panel", MIN_TEXT_CONTRAST),
];

#[cfg(test)]
mod tests {
    use super::*;

    struct Seq(u64);

    impl Seq {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn colour(&mut self) -> Rgb {
            Rgb::hex((self.next() & 0xFF_FFFF) as u32)
        }
    }

    fn named(palette: &Palette, name: &str) -> Rgb {
        let vars = palette.vars();
        let value = &vars.iter().find(|(key, _)| *key == name).unwrap().1;
        Rgb::parse(value).unwrap()
    }

    const CASES: usize = 6000;

    fn pairs() -> Vec<(Rgb, Rgb)> {
        let mut seq = Seq(0x9E37_79B9_7F4A_7C15);
        let mut pairs: Vec<(Rgb, Rgb)> = (0..CASES).map(|_| (seq.colour(), seq.colour())).collect();
        let edges = [
            Rgb::BLACK,
            Rgb::WHITE,
            Rgb::hex(0x767676),
            Rgb::hex(0x777777),
            Rgb::hex(0x757575),
            Rgb::hex(0x6E6A60),
            Rgb::hex(0x8A8478),
            Rgb::hex(0xFF0000),
            Rgb::hex(0x0000FF),
            Rgb::hex(0x00FF00),
            Rgb::hex(0xFFFF00),
            Rgb::hex(0x14161B),
            Rgb::hex(0xF4F5F3),
        ];
        for &bg in &edges {
            for &ink in &edges {
                pairs.push((bg, ink));
            }
            for _ in 0..40 {
                pairs.push((bg, seq.colour()));
                pairs.push((seq.colour(), bg));
            }
        }
        pairs
    }

    #[test]
    fn every_chrome_pair_meets_the_table_for_any_picked_pair() {
        let mut failures = Vec::new();
        let cases = pairs();
        for &(bg, picked) in &cases {
            let palette = derive(bg, picked);
            for &(fore, back, min) in PAIRS {
                let ratio = contrast(named(&palette, fore), named(&palette, back));
                if ratio < min {
                    failures.push(format!(
                        "{} on {}: {fore}/{back} {ratio:.2} < {min}",
                        picked.text(),
                        bg.text()
                    ));
                }
            }
        }
        assert!(cases.len() > 6000, "{}", cases.len());
        assert!(
            failures.is_empty(),
            "{} of {} cases: {:?}",
            failures.len(),
            cases.len(),
            &failures[..failures.len().min(12)]
        );
    }

    #[test]
    fn the_picked_colours_are_kept_and_a_readable_ink_is_the_chrome_ink() {
        for (bg, picked) in pairs() {
            let palette = derive(bg, picked);
            assert_eq!((palette.bg, palette.read), (bg, picked));
            if contrast(picked, bg) >= MIN_TEXT_CONTRAST {
                assert_eq!(palette.ink, picked, "{} on {}", picked.text(), bg.text());
                assert!(contrast(picked, palette.mark) >= MIN_TEXT_CONTRAST);
            } else {
                assert_eq!(palette.ink, adjust_ink(bg, picked));
            }
        }
    }

    fn distance_to_first_reaching(bg: Rgb, ink: Rgb) -> f64 {
        let lch = lch_of(ink);
        (0..=4000)
            .map(|step| f64::from(step) / 4000.0)
            .find_map(|d| {
                [lch.l + d, lch.l - d]
                    .into_iter()
                    .filter(|l| (0.0..=1.0).contains(l))
                    .map(|l| rgb_of(Lch { l, ..lch }))
                    .find(|&colour| contrast(colour, bg) >= MIN_TEXT_CONTRAST)
                    .map(|colour| (lch_of(colour).l - lch.l).abs())
            })
            .unwrap()
    }

    #[test]
    fn adjusting_reaches_the_minimum_at_the_nearest_lightness_and_keeps_the_hue() {
        let mut adjusted = 0;
        for (bg, ink) in pairs() {
            let fixed = adjust_ink(bg, ink);
            assert!(
                contrast(fixed, bg) >= MIN_TEXT_CONTRAST,
                "{} on {}",
                ink.text(),
                bg.text()
            );
            if contrast(ink, bg) >= MIN_TEXT_CONTRAST {
                assert_eq!(fixed, ink);
                continue;
            }
            adjusted += 1;
            let (from, to) = (lch_of(ink), lch_of(fixed));
            let moved = (to.l - from.l).abs();
            let nearest = distance_to_first_reaching(bg, ink);
            assert!(
                moved <= nearest + 0.004,
                "{} on {}: moved {moved:.4}, nearest {nearest:.4}",
                ink.text(),
                bg.text()
            );
            if from.c > 0.04 && to.c > 0.04 {
                let turn = (to.h - from.h + 540.0).rem_euclid(360.0) - 180.0;
                assert!(
                    turn.abs() < (0.006 / to.c).atan().to_degrees(),
                    "{} on {}: hue {:.1} to {:.1}",
                    ink.text(),
                    bg.text(),
                    from.h,
                    to.h
                );
            }
        }
        assert!(adjusted > 1000, "{adjusted}");
    }

    #[test]
    fn book_colours_are_replaced_only_where_black_text_is_hard_to_read() {
        for (bg, replaced) in [
            (0x14161B, true),
            (0x1B2430, true),
            (0x6E6A60, true),
            (0x707070, true),
            (0x767676, false),
            (0xF4ECD8, false),
            (0xF4F5F3, false),
            (0xFAF6EE, false),
            (0xFFFFFF, false),
        ] {
            assert_eq!(replaces_book_colours(Rgb::hex(bg)), replaced, "{bg:06x}");
        }
    }

    #[test]
    fn contrast_follows_the_wcag_formula() {
        assert!((contrast(Rgb::BLACK, Rgb::WHITE) - 21.0).abs() < 1e-9);
        assert!((contrast(Rgb::hex(0x767676), Rgb::WHITE) - 4.54).abs() < 0.01);
        assert!((contrast(Rgb::hex(0x777777), Rgb::WHITE) - 4.48).abs() < 0.01);
        assert_eq!(contrast(Rgb::hex(0x123456), Rgb::hex(0x123456)), 1.0);
    }

    #[test]
    fn colours_read_only_as_six_hex_digits() {
        assert_eq!(Rgb::parse("#1b2430"), Some(Rgb::hex(0x1B2430)));
        assert_eq!(Rgb::parse("#1B2430"), Some(Rgb::hex(0x1B2430)));
        for bad in [
            "1b2430", "#1b243", "#1b24300", "#1b243g", "", "#", "red", "#+1b243",
        ] {
            assert_eq!(Rgb::parse(bad), None, "{bad}");
        }
        assert_eq!(Rgb::hex(0x0A0B0C).text(), "#0a0b0c");
    }

    #[test]
    fn the_style_names_every_variable_once() {
        let style = derive(Rgb::hex(0xF3EAD7), Rgb::hex(0x3A3127)).style();
        for name in [
            "bg", "panel", "raise", "line", "ink", "read", "muted", "faint", "accent", "on",
            "tint", "mark", "warn", "edge", "on-edge", "pop", "chip", "shadow", "scrim",
        ] {
            assert_eq!(
                style.matches(&format!("--{name}:")).count(),
                1,
                "{name}: {style}"
            );
        }
        assert!(!style.contains(['"', '<', '>']));
    }
}
