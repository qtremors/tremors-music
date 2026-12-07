// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Stateful audio processing, independent of the UI and output device.
use serde::{Deserialize, Serialize};
pub const FREQUENCIES: [f32; 10] = [
    31., 62., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    pub enabled: bool,
    pub bands: [f32; 10],
    pub preamp_db: f32,
    pub balance: f32,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: false,
            bands: [0.; 10],
            preamp_db: 0.,
            balance: 0.,
        }
    }
}
impl Effects {
    pub fn sanitized(mut self) -> Self {
        for gain in &mut self.bands {
            *gain = finite(*gain, 0.).clamp(-12., 12.);
        }
        self.preamp_db = finite(self.preamp_db, 0.).clamp(-24., 12.);
        self.balance = finite(self.balance, 0.).clamp(-1., 1.);
        self
    }
}
fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}
impl Biquad {
    fn set_peak(&mut self, frequency: f32, gain: f32, rate: f32) {
        let rate = rate as f64;
        let frequency = frequency as f64;
        if rate <= 0. || frequency >= rate * 0.49 || gain.abs() < 0.001 {
            self.b0 = 1.;
            self.b1 = 0.;
            self.b2 = 0.;
            self.a1 = 0.;
            self.a2 = 0.;
            return;
        }
        let a = 10_f64.powf(gain as f64 / 40.);
        let w = 2. * std::f64::consts::PI * frequency / rate;
        let alpha = w.sin() / 2.;
        let cos_w = w.cos();
        let a0 = 1. + alpha / a;
        self.b0 = (1. + alpha * a) / a0;
        self.b1 = -2. * cos_w / a0;
        self.b2 = (1. - alpha * a) / a0;
        self.a1 = -2. * cos_w / a0;
        self.a2 = (1. - alpha / a) / a0;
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
}
pub(super) struct Processor {
    filters: Vec<[Biquad; 10]>,
    effects: Effects,
    channel: usize,
    rate: u32,
    preamp: f32,
}
impl Processor {
    pub fn new(channels: usize, rate: u32, effects: Effects) -> Self {
        let channels = channels.max(1);
        let mut p = Self {
            filters: vec![[Biquad::default(); 10]; channels],
            effects: Effects::default(),
            channel: 0,
            rate,
            preamp: 1.,
        };
        p.rebuild_all(effects);
        p
    }
    fn rebuild_all(&mut self, effects: Effects) {
        self.effects = effects.sanitized();
        self.preamp = 10_f32.powf(self.effects.preamp_db / 20.);
        for channel in &mut self.filters {
            for (i, filter) in channel.iter_mut().enumerate() {
                filter.set_peak(FREQUENCIES[i], self.effects.bands[i], self.rate as f32);
            }
        }
    }
    pub fn set_format(&mut self, channels: usize, rate: u32) {
        let channels = channels.max(1);
        if self.filters.len() == channels && self.rate == rate {
            return;
        }
        self.filters = vec![[Biquad::default(); 10]; channels];
        self.rate = rate;
        self.channel %= channels;
        let effects = self.effects.clone();
        self.rebuild_all(effects);
    }
    pub fn update(&mut self, effects: Effects) {
        let next = effects.sanitized();
        let prev_bands = self.effects.bands;
        let enabling = !self.effects.enabled && next.enabled;
        self.effects = next;
        self.preamp = 10_f32.powf(self.effects.preamp_db / 20.);
        for channel in &mut self.filters {
            for (i, filter) in channel.iter_mut().enumerate() {
                if enabling {
                    filter.z1 = 0.;
                    filter.z2 = 0.;
                }
                if (prev_bands[i] - self.effects.bands[i]).abs() > f32::EPSILON || enabling {
                    filter.set_peak(FREQUENCIES[i], self.effects.bands[i], self.rate as f32);
                }
            }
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
    }
    pub fn sample(&mut self, input: f32) -> f32 {
        let channels = self.filters.len();
        let channel = self.channel;
        self.channel = (self.channel + 1) % channels;
        let mut value = if input.is_finite() { input as f64 } else { 0. };
        if self.effects.enabled {
            for filter in &mut self.filters[channel] {
                value = filter.sample(value);
            }
        }
        let mut out = (value as f32) * self.preamp;
        if channels >= 2 {
            // Stereo L/R (0, 1) and surround side/rear L/R (4/6, 5/7); leave Center/LFE (2, 3) centered.
            let is_left = channel == 0 || (channels >= 6 && matches!(channel, 4 | 6));
            let is_right = channel == 1 || (channels >= 6 && matches!(channel, 5 | 7));
            if is_left && self.effects.balance > 0. {
                out *= 1. - self.effects.balance;
            } else if is_right && self.effects.balance < 0. {
                out *= 1. + self.effects.balance;
            }
        }
        if out.is_finite() {
            out.clamp(-1., 1.)
        } else {
            0.
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bypass_balance_and_invalid_values_are_safe() {
        let mut p = Processor::new(2, 48000, Effects::default());
        assert_eq!(p.sample(0.25), 0.25);
        assert_eq!(p.sample(-0.25), -0.25);
        p.update(Effects {
            balance: 1.,
            ..Effects::default()
        });
        assert_eq!(p.sample(0.25), 0.);
        assert_eq!(p.sample(0.25), 0.25);
        p.update(Effects {
            preamp_db: f32::NAN,
            balance: f32::INFINITY,
            ..Effects::default()
        });
        assert_eq!(p.sample(0.25), 0.25);
    }
    #[test]
    fn peak_filter_changes_frequency_energy_without_unstable_output() {
        let mut effects = Effects {
            enabled: true,
            ..Effects::default()
        };
        effects.bands[5] = -12.;
        let mut p = Processor::new(1, 48000, effects);
        let mut input = 0.;
        let mut output = 0.;
        for i in 0..48000 {
            let sample = (i as f32 * 2. * std::f32::consts::PI * 1000. / 48000.).sin() * 0.2;
            let filtered = p.sample(sample);
            if i > 24000 {
                input += sample * sample;
                output += filtered * filtered;
            }
            assert!(filtered.is_finite());
        }
        assert!(output < input * 0.15);
    }
    #[test]
    fn non_finite_input_does_not_latch_biquad_state() {
        let mut effects = Effects {
            enabled: true,
            ..Effects::default()
        };
        effects.bands[4] = 6.;
        let mut p = Processor::new(1, 48000, effects);
        assert_eq!(p.sample(f32::NAN), 0.);
        assert_eq!(p.sample(f32::INFINITY), 0.);
        let mut energy = 0.;
        for _ in 0..512 {
            let out = p.sample(0.25);
            assert!(out.is_finite());
            energy += out.abs();
        }
        assert!(
            energy > 50.,
            "channel remained silenced after NaN: {energy}"
        );
    }
    #[test]
    fn balance_change_preserves_biquad_state_and_high_rate_dc_gain() {
        let mut effects = Effects {
            enabled: true,
            ..Effects::default()
        };
        effects.bands[0] = 12.;
        let mut p = Processor::new(2, 192000, effects.clone());
        let mut last = 0.;
        for _ in 0..40_000 {
            last = p.sample(0.25);
            let _ = p.sample(0.25);
        }
        assert!(
            (last - 0.25).abs() < 0.01,
            "192 kHz DC gain drifted: {last}"
        );
        // Updating balance should not zero filter delay state and cause a click.
        effects.balance = -0.1;
        p.update(effects);
        let after = p.sample(0.25);
        assert!(
            (after - last).abs() < 0.01,
            "unexpected discontinuity after balance update: {last} -> {after}"
        );
    }
    #[test]
    fn reset_filters_preserves_interleaved_channel_phase() {
        let mut p = Processor::new(
            2,
            44100,
            Effects {
                balance: 1.,
                ..Effects::default()
            },
        );
        // Consume Left (channel 0 -> attenuated to 0.0); next sample is Right (channel 1).
        assert_eq!(p.sample(0.5), 0.);
        p.reset_filters();
        assert_eq!(p.sample(0.5), 0.5);
    }
}
