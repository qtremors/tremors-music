// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Audiophile 64-bit DSP engine:
//! - 10-band Graphic EQ + arbitrary Parametric EQ (with AutoEQ / Equalizer APO `.txt` import)
//! - BS2B / Meier headphone crossfeed
//! - Preamp, stereo balance, optional soft-knee peak limiter, clipped sample counter
//! - True zero-touch bit-perfect bypass when disabled

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub const FREQUENCIES: [f32; 10] = [
    31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqMode {
    #[default]
    Graphic,
    Parametric,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterType {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

impl FilterType {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Peak => "PK",
            Self::LowShelf => "LS",
            Self::HighShelf => "HS",
            Self::LowPass => "LP",
            Self::HighPass => "HP",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParametricBand {
    pub enabled: bool,
    pub filter_type: FilterType,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl Default for ParametricBand {
    fn default() -> Self {
        Self {
            enabled: true,
            filter_type: FilterType::Peak,
            freq_hz: 1000.,
            gain_db: 0.,
            q: 1.41,
        }
    }
}

impl ParametricBand {
    pub fn sanitized(mut self) -> Self {
        self.freq_hz = finite(self.freq_hz, 1000.).clamp(10., 24_000.);
        self.gain_db = finite(self.gain_db, 0.).clamp(-24., 24.);
        self.q = finite(self.q, 1.41).clamp(0.1, 20.);
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrossfeedMode {
    #[default]
    Off,
    Subtle,
    ChuMoy,
    JanMeier,
}

impl CrossfeedMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Subtle, Self::ChuMoy, Self::JanMeier];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Subtle => "Subtle (700 Hz · 6 dB)",
            Self::ChuMoy => "Chu Moy (700 Hz · 4.5 dB)",
            Self::JanMeier => "Jan Meier (650 Hz · 9.5 dB)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Subtle => "Subtle",
            Self::ChuMoy => "Chu Moy",
            Self::JanMeier => "Jan Meier",
        }
    }

    /// Returns `(cutoff_hz, feed_db)` matching standard BS2B profiles.
    fn params(self) -> Option<(f64, f64)> {
        match self {
            Self::Off => None,
            Self::Subtle => Some((700.0, 6.0)),
            Self::ChuMoy => Some((700.0, 4.5)),
            Self::JanMeier => Some((650.0, 9.5)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub enabled: bool,
    pub mode: EqMode,
    pub bands: [f32; 10],
    pub parametric: Vec<ParametricBand>,
    pub parametric_profile: String,
    pub preamp_db: f32,
    pub balance: f32,
    pub crossfeed: CrossfeedMode,
    pub soft_limiter: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: EqMode::Graphic,
            bands: [0.; 10],
            parametric: default_parametric_bands(),
            parametric_profile: String::new(),
            preamp_db: 0.,
            balance: 0.,
            crossfeed: CrossfeedMode::Off,
            soft_limiter: true,
        }
    }
}

pub fn default_parametric_bands() -> Vec<ParametricBand> {
    vec![
        ParametricBand {
            enabled: true,
            filter_type: FilterType::LowShelf,
            freq_hz: 105.,
            gain_db: 0.,
            q: 0.71,
        },
        ParametricBand {
            enabled: true,
            filter_type: FilterType::Peak,
            freq_hz: 250.,
            gain_db: 0.,
            q: 1.4,
        },
        ParametricBand {
            enabled: true,
            filter_type: FilterType::Peak,
            freq_hz: 1000.,
            gain_db: 0.,
            q: 1.4,
        },
        ParametricBand {
            enabled: true,
            filter_type: FilterType::Peak,
            freq_hz: 3000.,
            gain_db: 0.,
            q: 2.0,
        },
        ParametricBand {
            enabled: true,
            filter_type: FilterType::HighShelf,
            freq_hz: 10_000.,
            gain_db: 0.,
            q: 0.71,
        },
    ]
}

impl Effects {
    pub fn sanitized(mut self) -> Self {
        for gain in &mut self.bands {
            *gain = finite(*gain, 0.).clamp(-12., 12.);
        }
        self.parametric = self
            .parametric
            .into_iter()
            .take(32)
            .map(ParametricBand::sanitized)
            .collect();
        self.preamp_db = finite(self.preamp_db, 0.).clamp(-24., 12.);
        self.balance = finite(self.balance, 0.).clamp(-1., 1.);
        self
    }

    /// True when no DSP alters samples at all (allows zero-touch bit-perfect passthrough).
    pub fn is_bit_perfect_bypass(&self) -> bool {
        let eq_active = self.enabled
            && match self.mode {
                EqMode::Graphic => self.bands.iter().any(|g| g.abs() >= 0.001),
                EqMode::Parametric => self.parametric.iter().any(|b| {
                    b.enabled
                        && (b.gain_db.abs() >= 0.001
                            || matches!(b.filter_type, FilterType::LowPass | FilterType::HighPass))
                }),
            };
        !eq_active
            && self.preamp_db.abs() < 0.001
            && self.balance.abs() < 0.001
            && self.crossfeed == CrossfeedMode::Off
    }

    /// Human-readable active DSP stage labels for the Signal Path inspector.
    pub fn active_stages(&self) -> Vec<String> {
        let mut stages = Vec::new();
        if self.enabled {
            match self.mode {
                EqMode::Graphic => {
                    let active = self.bands.iter().filter(|g| g.abs() >= 0.05).count();
                    if active > 0 {
                        stages.push(format!("10-Band Graphic EQ ({active} active, 64-bit)"));
                    }
                }
                EqMode::Parametric => {
                    let active = self.parametric.iter().filter(|b| b.enabled).count();
                    if active > 0 {
                        let name = if self.parametric_profile.is_empty() {
                            format!("Parametric EQ ({active} filters, 64-bit)")
                        } else {
                            format!(
                                "PEQ: {} ({active} filters, 64-bit)",
                                self.parametric_profile
                            )
                        };
                        stages.push(name);
                    }
                }
            }
        }
        if self.preamp_db.abs() >= 0.05 {
            stages.push(format!("Preamp {:+.1} dB", self.preamp_db));
        }
        if self.balance.abs() >= 0.01 {
            let pct = (self.balance.abs() * 100.).round() as i32;
            let side = if self.balance < 0. { "L" } else { "R" };
            stages.push(format!("Balance {pct}% {side}"));
        }
        if self.crossfeed != CrossfeedMode::Off {
            stages.push(format!("Crossfeed ({})", self.crossfeed.short_label()));
        }
        if !stages.is_empty() && self.soft_limiter {
            stages.push("Soft-Knee Limiter".into());
        }
        stages
    }

    /// Compute combined EQ magnitude response in dB at `freq_hz` (at 48 kHz reference) for UI curves.
    pub fn magnitude_db(&self, freq_hz: f64) -> f64 {
        if !self.enabled {
            return 0.0;
        }
        let rate = 48_000.0;
        let mut mag = 1.0f64;
        match self.mode {
            EqMode::Graphic => {
                for (i, &gain) in self.bands.iter().enumerate() {
                    if gain.abs() < 0.001 {
                        continue;
                    }
                    let mut b = Biquad::default();
                    b.set_filter(
                        FilterType::Peak,
                        FREQUENCIES[i] as f64,
                        gain as f64,
                        1.0,
                        rate,
                    );
                    mag *= b.magnitude_at(freq_hz, rate);
                }
            }
            EqMode::Parametric => {
                for band in &self.parametric {
                    if !band.enabled {
                        continue;
                    }
                    let mut b = Biquad::default();
                    b.set_filter(
                        band.filter_type,
                        band.freq_hz as f64,
                        band.gain_db as f64,
                        band.q as f64,
                        rate,
                    );
                    mag *= b.magnitude_at(freq_hz, rate);
                }
            }
        }
        20.0 * mag.max(1e-6).log10()
    }
}

/// Parse an AutoEQ / Equalizer APO `.txt` preset file (`Preamp:` and `Filter N:` lines).
pub fn parse_autoeq_txt(content: &str) -> Result<(f32, Vec<ParametricBand>), String> {
    let mut preamp_db = 0.0f32;
    let mut bands = Vec::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("Preamp:")
            .or_else(|| line.strip_prefix("preamp:"))
        {
            if let Some(val) = rest
                .split_whitespace()
                .next()
                .and_then(|t| {
                    t.trim_end_matches("dB")
                        .trim_end_matches("db")
                        .parse::<f32>()
                        .ok()
                })
                .filter(|v| v.is_finite())
            {
                preamp_db = val.clamp(-24., 12.);
            }
            continue;
        }
        if line.to_ascii_lowercase().starts_with("filter")
            && let Some((_, spec)) = line.split_once(':')
        {
            let tokens: Vec<&str> = spec.split_whitespace().collect();
            if tokens.len() < 4 {
                continue;
            }
            let enabled = tokens[0].eq_ignore_ascii_case("ON");
            let filter_type = match tokens[1].to_ascii_uppercase().as_str() {
                "PK" | "PEQ" | "PEAKING" => FilterType::Peak,
                "LSC" | "LS" | "LOWSHELF" => FilterType::LowShelf,
                "HSC" | "HS" | "HIGHSHELF" => FilterType::HighShelf,
                "LP" | "LPQ" | "LOWPASS" => FilterType::LowPass,
                "HP" | "HPQ" | "HIGHPASS" => FilterType::HighPass,
                _ => continue,
            };
            let mut freq_hz = None;
            let mut gain_db = 0.0f32;
            let mut q = 1.41f32;
            let mut i = 2;
            while i + 1 < tokens.len() {
                match tokens[i].to_ascii_uppercase().as_str() {
                    "FC" => {
                        freq_hz = tokens[i + 1].parse::<f32>().ok();
                        i += 2;
                    }
                    "GAIN" => {
                        if let Ok(g) = tokens[i + 1].parse::<f32>() {
                            gain_db = g;
                        }
                        i += 2;
                    }
                    "Q" => {
                        if let Ok(qv) = tokens[i + 1].parse::<f32>() {
                            q = qv;
                        }
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            if let Some(fc) = freq_hz {
                bands.push(
                    ParametricBand {
                        enabled,
                        filter_type,
                        freq_hz: fc,
                        gain_db,
                        q,
                    }
                    .sanitized(),
                );
            }
        }
    }
    if bands.is_empty() {
        return Err("No valid Equalizer APO / AutoEQ filter lines found.".into());
    }
    Ok((preamp_db, bands))
}

fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            b0: 1.,
            b1: 0.,
            b2: 0.,
            a1: 0.,
            a2: 0.,
            z1: 0.,
            z2: 0.,
        }
    }
}

impl Biquad {
    fn set_identity(&mut self) {
        self.b0 = 1.;
        self.b1 = 0.;
        self.b2 = 0.;
        self.a1 = 0.;
        self.a2 = 0.;
    }

    /// Standard Robert Bristow-Johnson Audio EQ Cookbook biquad design in `f64`.
    fn set_filter(&mut self, kind: FilterType, frequency: f64, gain_db: f64, q: f64, rate: f64) {
        if rate <= 0. || frequency <= 0. || frequency >= rate * 0.495 {
            self.set_identity();
            return;
        }
        let q = q.clamp(0.1, 20.0);
        let w = 2.0 * PI * frequency / rate;
        let cos_w = w.cos();
        let sin_w = w.sin();
        let alpha = sin_w / (2.0 * q);
        let a = 10_f64.powf(gain_db / 40.0);

        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterType::Peak => {
                if gain_db.abs() < 0.001 {
                    self.set_identity();
                    return;
                }
                (
                    1. + alpha * a,
                    -2. * cos_w,
                    1. - alpha * a,
                    1. + alpha / a,
                    -2. * cos_w,
                    1. - alpha / a,
                )
            }
            FilterType::LowShelf => {
                if gain_db.abs() < 0.001 {
                    self.set_identity();
                    return;
                }
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.) - (a - 1.) * cos_w + two_sqrt_a_alpha),
                    2. * a * ((a - 1.) - (a + 1.) * cos_w),
                    a * ((a + 1.) - (a - 1.) * cos_w - two_sqrt_a_alpha),
                    (a + 1.) + (a - 1.) * cos_w + two_sqrt_a_alpha,
                    -2. * ((a - 1.) + (a + 1.) * cos_w),
                    (a + 1.) + (a - 1.) * cos_w - two_sqrt_a_alpha,
                )
            }
            FilterType::HighShelf => {
                if gain_db.abs() < 0.001 {
                    self.set_identity();
                    return;
                }
                let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.) + (a - 1.) * cos_w + two_sqrt_a_alpha),
                    -2. * a * ((a - 1.) + (a + 1.) * cos_w),
                    a * ((a + 1.) + (a - 1.) * cos_w - two_sqrt_a_alpha),
                    (a + 1.) - (a - 1.) * cos_w + two_sqrt_a_alpha,
                    2. * ((a - 1.) - (a + 1.) * cos_w),
                    (a + 1.) - (a - 1.) * cos_w - two_sqrt_a_alpha,
                )
            }
            FilterType::LowPass => (
                (1. - cos_w) * 0.5,
                1. - cos_w,
                (1. - cos_w) * 0.5,
                1. + alpha,
                -2. * cos_w,
                1. - alpha,
            ),
            FilterType::HighPass => (
                (1. + cos_w) * 0.5,
                -(1. + cos_w),
                (1. + cos_w) * 0.5,
                1. + alpha,
                -2. * cos_w,
                1. - alpha,
            ),
        };
        if a0.abs() < 1e-12 {
            self.set_identity();
            return;
        }
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    fn sample(&mut self, input: f64) -> f64 {
        let out = self.b0 * input + self.z1;
        let z1 = self.b1 * input - self.a1 * out + self.z2;
        let z2 = self.b2 * input - self.a2 * out;
        if out.is_finite() && z1.is_finite() && z2.is_finite() {
            self.z1 = z1;
            self.z2 = z2;
            out
        } else {
            self.z1 = 0.;
            self.z2 = 0.;
            0.
        }
    }

    fn magnitude_at(&self, freq_hz: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / rate;
        let cos1 = w.cos();
        let sin1 = w.sin();
        let cos2 = (2.0 * w).cos();
        let sin2 = (2.0 * w).sin();
        let num_re = self.b0 + self.b1 * cos1 + self.b2 * cos2;
        let num_im = -self.b1 * sin1 - self.b2 * sin2;
        let den_re = 1.0 + self.a1 * cos1 + self.a2 * cos2;
        let den_im = -self.a1 * sin1 - self.a2 * sin2;
        let num = (num_re * num_re + num_im * num_im).sqrt();
        let den = (den_re * den_re + den_im * den_im).sqrt().max(1e-12);
        num / den
    }
}

/// First-order BS2B stereo headphone crossfeed filter (low-pass crosstalk + high-shelf direct).
#[derive(Clone, Default)]
struct Crossfeed {
    active: bool,
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    lo_l: f64,
    lo_r: f64,
    hi_l_in: f64,
    hi_r_in: f64,
    hi_l_out: f64,
    hi_r_out: f64,
}

impl Crossfeed {
    fn configure(&mut self, mode: CrossfeedMode, rate: u32) {
        let Some((fc, feed_db)) = mode.params() else {
            self.active = false;
            return;
        };
        let fs = (rate as f64).max(8000.0);
        // BS2B standard gain matching so overall loudness stays neutral.
        let g_lo = 10_f64.powf(-feed_db / 20.0);
        let g_hi = 1.0 - g_lo / 2.0;
        let x = (-2.0 * PI * fc / fs).exp();
        self.a0_lo = g_lo * (1.0 - x);
        self.b1_lo = x;
        let fc_hi = fc * 1.45;
        let x_hi = (-2.0 * PI * fc_hi / fs).exp();
        self.a0_hi = g_hi;
        self.a1_hi = -g_hi * x_hi * 0.65;
        self.b1_hi = x_hi * 0.65;
        self.active = true;
    }

    fn reset(&mut self) {
        self.lo_l = 0.;
        self.lo_r = 0.;
        self.hi_l_in = 0.;
        self.hi_r_in = 0.;
        self.hi_l_out = 0.;
        self.hi_r_out = 0.;
    }

    fn process_stereo(&mut self, left: f64, right: f64) -> (f64, f64) {
        if !self.active {
            return (left, right);
        }
        let cross_from_r = self.a0_lo * right + self.b1_lo * self.lo_r;
        let cross_from_l = self.a0_lo * left + self.b1_lo * self.lo_l;
        self.lo_r = cross_from_r;
        self.lo_l = cross_from_l;

        let direct_l = self.a0_hi * left + self.a1_hi * self.hi_l_in + self.b1_hi * self.hi_l_out;
        let direct_r = self.a0_hi * right + self.a1_hi * self.hi_r_in + self.b1_hi * self.hi_r_out;
        self.hi_l_in = left;
        self.hi_r_in = right;
        self.hi_l_out = direct_l;
        self.hi_r_out = direct_r;

        (direct_l + cross_from_r, direct_r + cross_from_l)
    }
}

pub struct Processor {
    filters: Vec<Vec<Biquad>>,
    crossfeed: Crossfeed,
    effects: Effects,
    channels: usize,
    rate: u32,
    preamp: f64,
    clipped_samples: u64,
}

impl Processor {
    pub fn new(channels: usize, rate: u32, effects: Effects) -> Self {
        let channels = channels.max(1);
        let mut p = Self {
            filters: vec![Vec::new(); channels],
            crossfeed: Crossfeed::default(),
            effects: Effects::default(),
            channels,
            rate,
            preamp: 1.,
            clipped_samples: 0,
        };
        p.rebuild_all(effects);
        p
    }

    pub fn clipped_samples(&self) -> u64 {
        self.clipped_samples
    }

    pub fn reset_clip_counter(&mut self) {
        self.clipped_samples = 0;
    }

    fn rebuild_all(&mut self, effects: Effects) {
        self.effects = effects.sanitized();
        self.preamp = 10_f64.powf(self.effects.preamp_db as f64 / 20.);
        self.crossfeed.configure(self.effects.crossfeed, self.rate);

        let filter_count = match self.effects.mode {
            EqMode::Graphic => 10,
            EqMode::Parametric => self.effects.parametric.len(),
        };
        for channel in &mut self.filters {
            if channel.len() != filter_count {
                channel.resize(filter_count, Biquad::default());
            }
            match self.effects.mode {
                EqMode::Graphic => {
                    for (i, filter) in channel.iter_mut().enumerate() {
                        filter.set_filter(
                            FilterType::Peak,
                            FREQUENCIES[i] as f64,
                            self.effects.bands[i] as f64,
                            1.0,
                            self.rate as f64,
                        );
                    }
                }
                EqMode::Parametric => {
                    for (band, filter) in self.effects.parametric.iter().zip(channel.iter_mut()) {
                        if band.enabled {
                            filter.set_filter(
                                band.filter_type,
                                band.freq_hz as f64,
                                band.gain_db as f64,
                                band.q as f64,
                                self.rate as f64,
                            );
                        } else {
                            filter.set_identity();
                        }
                    }
                }
            }
        }
    }

    pub fn set_format(&mut self, channels: usize, rate: u32) {
        let channels = channels.max(1);
        if self.channels == channels && self.rate == rate {
            return;
        }
        self.channels = channels;
        self.filters = vec![Vec::new(); channels];
        self.rate = rate;
        self.crossfeed.reset();
        let effects = self.effects.clone();
        self.rebuild_all(effects);
    }

    pub fn update(&mut self, effects: Effects) {
        let next = effects.sanitized();
        let enabling = !self.effects.enabled && next.enabled;
        let mode_changed = self.effects.mode != next.mode;
        let crossfeed_changed = self.effects.crossfeed != next.crossfeed;
        self.rebuild_all(next);
        if enabling || mode_changed {
            self.reset_filters();
        }
        if crossfeed_changed {
            self.crossfeed.reset();
        }
    }

    /// Clear filter delay lines without disturbing interleaved channel alignment.
    pub fn reset_filters(&mut self) {
        for channel in &mut self.filters {
            for f in channel {
                f.z1 = 0.;
                f.z2 = 0.;
            }
        }
        self.crossfeed.reset();
    }

    /// Process an interleaved audio slice in place. Zero-touch when bit-perfect bypassed.
    pub fn process_interleaved(&mut self, samples: &mut [f32], extra_gain: f32) {
        let unity_gain = (extra_gain - 1.0).abs() < 1e-6;
        if self.effects.is_bit_perfect_bypass() && unity_gain {
            return;
        }
        let channels = self.channels;
        let gain = self.preamp * extra_gain as f64;
        let eq_enabled = self.effects.enabled;
        let soft_limiter = self.effects.soft_limiter;
        let balance = self.effects.balance as f64;

        for frame in samples.chunks_exact_mut(channels) {
            let mut vals = [0.0f64; 8];
            let ch_count = channels.min(8);
            for (ch, s) in frame.iter().enumerate().take(ch_count) {
                let mut v = if s.is_finite() { *s as f64 } else { 0.0 };
                if eq_enabled {
                    for filter in &mut self.filters[ch] {
                        v = filter.sample(v);
                    }
                }
                vals[ch] = v * gain;
            }
            if ch_count >= 2 && self.crossfeed.active {
                let (l, r) = self.crossfeed.process_stereo(vals[0], vals[1]);
                vals[0] = l;
                vals[1] = r;
            }
            if ch_count >= 2 && balance.abs() > 0.001 {
                for (ch, v) in vals.iter_mut().enumerate().take(ch_count) {
                    let is_left = ch == 0 || (ch_count >= 6 && matches!(ch, 4 | 6));
                    let is_right = ch == 1 || (ch_count >= 6 && matches!(ch, 5 | 7));
                    if is_left && balance > 0. {
                        *v *= 1. - balance;
                    } else if is_right && balance < 0. {
                        *v *= 1. + balance;
                    }
                }
            }
            for (ch, dst) in frame.iter_mut().enumerate().take(ch_count) {
                let v = vals[ch];
                if !v.is_finite() {
                    *dst = 0.0;
                    continue;
                }
                if v.abs() > 1.0 {
                    self.clipped_samples = self.clipped_samples.saturating_add(1);
                }
                let out = if soft_limiter && v.abs() > 0.94 {
                    // Smooth soft-knee saturation above -0.54 dBFS prevents harsh digital clipping.
                    let sign = v.signum();
                    let over = v.abs() - 0.94;
                    sign * (0.94 + 0.06 * (over / 0.06).tanh())
                } else {
                    v.clamp(-1.0, 1.0)
                };
                *dst = out as f32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_is_bit_exact_and_balance_works() {
        let mut p = Processor::new(2, 48_000, Effects::default());
        assert!(Effects::default().is_bit_perfect_bypass());
        let mut buf = [0.25f32, -0.375];
        p.process_interleaved(&mut buf, 1.0);
        assert_eq!(buf, [0.25, -0.375]);

        p.update(Effects {
            balance: 1.0,
            ..Effects::default()
        });
        let mut bal = [0.25f32, 0.25];
        p.process_interleaved(&mut bal, 1.0);
        assert_eq!(bal[0], 0.0);
        assert!((bal[1] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn parses_autoeq_equalizer_apo_preset() {
        let text = r#"
# Sennheiser HD 650 Harman Over-Ear 2018
Preamp: -6.2 dB
Filter 1: ON LSC Fc 105 Hz Gain 5.8 dB Q 0.70
Filter 2: ON PK Fc 240 Hz Gain -1.5 dB Q 1.20
Filter 3: OFF PK Fc 1000 Hz Gain 3.0 dB Q 2.00
Filter 4: ON HSC Fc 10000 Hz Gain 2.1 dB Q 0.71
"#;
        let (preamp, bands) = parse_autoeq_txt(text).unwrap();
        assert!((preamp - (-6.2)).abs() < 1e-4);
        assert_eq!(bands.len(), 4);
        assert_eq!(bands[0].filter_type, FilterType::LowShelf);
        assert!(bands[0].enabled);
        assert!(!bands[2].enabled);
        assert_eq!(bands[3].filter_type, FilterType::HighShelf);
    }

    #[test]
    fn parametric_peak_filter_attenuates_target_frequency() {
        let mut fx = Effects {
            enabled: true,
            mode: EqMode::Parametric,
            parametric: vec![ParametricBand {
                enabled: true,
                filter_type: FilterType::Peak,
                freq_hz: 1000.,
                gain_db: -12.,
                q: 1.4,
            }],
            ..Effects::default()
        };
        let mut p = Processor::new(1, 48_000, fx.clone());
        let mut buf: Vec<f32> = (0..48_000)
            .map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 1000. / 48_000.).sin() * 0.2)
            .collect();
        let in_energy: f32 = buf[24_000..].iter().map(|s| s * s).sum();
        p.process_interleaved(&mut buf, 1.0);
        let out_energy: f32 = buf[24_000..].iter().map(|s| s * s).sum();
        assert!(out_energy < in_energy * 0.12);
        assert!(fx.magnitude_db(1000.0) < -11.0);
        fx.crossfeed = CrossfeedMode::JanMeier;
        assert!(!fx.is_bit_perfect_bypass());
    }
}
