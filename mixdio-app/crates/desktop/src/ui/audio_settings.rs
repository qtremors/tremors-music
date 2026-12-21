// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Studio DSP & Equalizer controls:
//! - 24-point visual frequency response curve (31 Hz -> 16 kHz)
//! - 10-band Graphic EQ + presets
//! - Parametric EQ (PEQ) with filter type/freq/gain/Q editing + AutoEQ / Equalizer APO `.txt` import
//! - BS2B / Meier headphone crossfeed, Soft-Knee Limiter, Preamp, Balance, and Speed

use super::*;
use mixdio_core::playback::effects::{
    CrossfeedMode, Effects, EqMode, FREQUENCIES, FilterType, ParametricBand,
};

const CURVE_FREQS: [f64; 24] = [
    25., 31.5, 40., 50., 63., 80., 100., 125., 160., 200., 250., 315., 400., 500., 630., 800.,
    1000., 1600., 2500., 4000., 6300., 8000., 12500., 16000.,
];

pub(super) struct Controls {
    bands: Vec<Entity<SliderState>>,
    preamp: Entity<SliderState>,
    balance: Entity<SliderState>,
    speed: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl Controls {
    pub fn new(window: &mut Window, cx: &mut Context<MusicApp>) -> Self {
        let bands: Vec<_> = (0..10)
            .map(|_| {
                cx.new(|_| {
                    SliderState::new()
                        .min(-12.)
                        .max(12.)
                        .step(0.5)
                        .default_value(0.)
                })
            })
            .collect();
        let preamp = cx.new(|_| {
            SliderState::new()
                .min(-24.)
                .max(12.)
                .step(0.5)
                .default_value(0.)
        });
        let balance = cx.new(|_| {
            SliderState::new()
                .min(-100.)
                .max(100.)
                .step(5.)
                .default_value(0.)
        });
        let speed = cx.new(|_| {
            SliderState::new()
                .min(0.5)
                .max(2.)
                .step(0.05)
                .default_value(1.)
        });
        let mut subscriptions = Vec::new();
        for (index, input) in bands.iter().chain([&preamp, &balance, &speed]).enumerate() {
            subscriptions.push(
                cx.subscribe_in(input, window, move |this, _, event, _, cx| match event {
                    SliderEvent::Change(SliderValue::Single(value)) => {
                        match index {
                            0..10 => this.preferences.audio_effects.bands[index] = *value,
                            10 => this.preferences.audio_effects.preamp_db = *value,
                            11 => this.preferences.audio_effects.balance = *value / 100.,
                            12 => this.preferences.playback_speed = *value,
                            _ => unreachable!(),
                        }
                        this.send_audio(AudioCommand::Effects(
                            this.preferences.audio_effects.clone(),
                        ));
                        this.send_audio(AudioCommand::Speed(this.preferences.playback_speed));
                        cx.notify();
                    }
                    SliderEvent::Release(_) => this.persist_modes(),
                    _ => {}
                }),
            );
        }
        Self {
            bands,
            preamp,
            balance,
            speed,
            _subscriptions: subscriptions,
        }
    }
}

fn cycle_filter_type(kind: FilterType) -> FilterType {
    match kind {
        FilterType::Peak => FilterType::LowShelf,
        FilterType::LowShelf => FilterType::HighShelf,
        FilterType::HighShelf => FilterType::LowPass,
        FilterType::LowPass => FilterType::HighPass,
        FilterType::HighPass => FilterType::Peak,
    }
}

impl MusicApp {
    pub(in crate::ui) fn initialize_sound(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preferences.audio_effects = self.preferences.audio_effects.clone().sanitized();
        if !self.preferences.playback_speed.is_finite() {
            self.preferences.playback_speed = 1.;
        }
        self.preferences.playback_speed = self.preferences.playback_speed.clamp(0.5, 2.);
        for (i, band) in self.sound.bands.iter().enumerate() {
            band.update(cx, |slider, cx| {
                slider.set_value(self.preferences.audio_effects.bands[i], window, cx)
            });
        }
        for (input, value) in [
            (&self.sound.preamp, self.preferences.audio_effects.preamp_db),
            (
                &self.sound.balance,
                self.preferences.audio_effects.balance * 100.,
            ),
            (&self.sound.speed, self.preferences.playback_speed),
        ] {
            input.update(cx, |slider, cx| slider.set_value(value, window, cx));
        }
        self.send_audio(AudioCommand::Effects(
            self.preferences.audio_effects.clone(),
        ));
        self.send_audio(AudioCommand::Speed(self.preferences.playback_speed));
    }

    fn render_eq_curve(&self, cx: &App) -> AnyElement {
        let palette = self.studio_palette();
        let fx = &self.preferences.audio_effects;
        let max_h = 84.0f32;
        let mid_y = max_h * 0.5;
        let mut bars = div()
            .h(px(max_h))
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.));
        for &freq in &CURVE_FREQS {
            let db = fx.magnitude_db(freq).clamp(-12.0, 12.0) as f32;
            let bar_h = ((db.abs() / 12.0) * (mid_y - 4.0)).max(2.0);
            let active = fx.enabled && db.abs() >= 0.1;
            let color = if !active {
                cx.theme().border
            } else if db > 0.0 {
                cx.theme().primary
            } else {
                palette.gold
            };
            bars = bars.child(
                div()
                    .flex_1()
                    .h_full()
                    .relative()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .h(px(bar_h))
                            .rounded_sm()
                            .bg(color)
                            .when(db > 0.1, |d| d.mb(px(bar_h)))
                            .when(db < -0.1, |d| d.mt(px(bar_h))),
                    ),
            );
        }
        div()
            .w_full()
            .p_4()
            .rounded_xl()
            .bg(cx.theme().background)
            .border_1()
            .border_color(palette.hairline)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("FREQUENCY RESPONSE · 64-BIT BIQUAD")
                    .child(if fx.is_bit_perfect_bypass() {
                        "Bit-Perfect Bypass"
                    } else if fx.enabled {
                        match fx.mode {
                            EqMode::Graphic => "Graphic EQ Active",
                            EqMode::Parametric => "Parametric EQ Active",
                        }
                    } else {
                        "EQ Off"
                    }),
            )
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(mid_y))
                            .h(px(1.))
                            .bg(palette.hairline),
                    )
                    .child(bars),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("25 Hz")
                    .child("100 Hz")
                    .child("400 Hz")
                    .child("1 kHz")
                    .child("4 kHz")
                    .child("16 kHz"),
            )
            .into_any_element()
    }

    pub(in crate::ui) fn render_sound_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = self.studio_palette();
        let fx = &self.preferences.audio_effects;

        // Top EQ Header + Segmented Pill Mode Toggle + AutoEQ Import.
        let eq_header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                Switch::new("equalizer-enabled")
                    .label("Enable 64-bit Equalizer")
                    .checked(fx.enabled)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.preferences.audio_effects.enabled = *checked;
                        this.send_audio(AudioCommand::Effects(
                            this.preferences.audio_effects.clone(),
                        ));
                        this.persist_modes();
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .p(px(3.))
                            .rounded_full()
                            .bg(palette.pill)
                            .flex()
                            .items_center()
                            .gap_1()
                            .child({
                                let active = fx.mode == EqMode::Graphic;
                                Button::new("eq-mode-graphic")
                                    .small()
                                    .rounded_full()
                                    .label("10-Band Graphic")
                                    .selected(active)
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.preferences.audio_effects.mode = EqMode::Graphic;
                                        this.send_audio(AudioCommand::Effects(
                                            this.preferences.audio_effects.clone(),
                                        ));
                                        this.persist_modes();
                                        cx.notify();
                                    }))
                            })
                            .child({
                                let active = fx.mode == EqMode::Parametric;
                                Button::new("eq-mode-parametric")
                                    .small()
                                    .rounded_full()
                                    .label("Parametric (PEQ)")
                                    .selected(active)
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.ghost())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.preferences.audio_effects.mode = EqMode::Parametric;
                                        this.send_audio(AudioCommand::Effects(
                                            this.preferences.audio_effects.clone(),
                                        ));
                                        this.persist_modes();
                                        cx.notify();
                                    }))
                            }),
                    )
                    .child(
                        Button::new("import-autoeq")
                            .small()
                            .rounded_full()
                            .icon(Icon::new(IconName::Download).size_3())
                            .label("Import AutoEQ .txt")
                            .disabled(self.picking_file)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pick_file(file_tasks::FileTask::ImportAutoEq);
                                cx.notify();
                            })),
                    ),
            );

        // Mode-specific EQ editor body.
        let eq_body = match fx.mode {
            EqMode::Graphic => {
                let mut presets = div().flex().flex_wrap().items_center().gap_2();
                for (index, (name, gains, preamp)) in [
                    ("Flat", [0.; 10], 0.),
                    ("Bass", [6., 5., 3., 1., 0., 0., 0., 0., 0., 0.], -6.),
                    ("Vocal", [-2., -2., -1., 0., 2., 3., 3., 1., 0., -1.], -3.),
                    ("Bright", [0., 0., 0., 0., 0., 1., 2., 3., 4., 4.], -4.),
                    (
                        "Harman",
                        [3.5, 2.5, 1.0, -0.5, 0., 0.5, 1.5, 2.5, 1.0, 0.],
                        -3.5,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let active = fx.enabled
                        && fx
                            .bands
                            .iter()
                            .zip(gains)
                            .all(|(a, b)| (a - b).abs() < 0.05)
                        && (fx.preamp_db - preamp).abs() < 0.05;
                    presets = presets.child(
                        Button::new(("eq-preset", index))
                            .small()
                            .rounded_full()
                            .px_3()
                            .label(name)
                            .selected(active)
                            .when(active, |b| b.primary())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.preferences.audio_effects.enabled = true;
                                this.preferences.audio_effects.mode = EqMode::Graphic;
                                this.preferences.audio_effects.bands = gains;
                                this.preferences.audio_effects.preamp_db = preamp;
                                this.initialize_sound(window, cx);
                                this.persist_modes();
                                cx.notify();
                            })),
                    );
                }

                // 10-channel vertical studio mixing console faders.
                let mut console = div()
                    .w_full()
                    .px_3()
                    .py_4()
                    .rounded_xl()
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .items_stretch()
                    .justify_between()
                    .gap_1();
                for (i, frequency) in FREQUENCIES.iter().enumerate() {
                    let db = fx.bands[i];
                    let db_color = if !fx.enabled || db.abs() < 0.05 {
                        cx.theme().muted_foreground
                    } else if db > 0.0 {
                        cx.theme().primary
                    } else {
                        palette.gold
                    };
                    let freq_label = if *frequency >= 1000. {
                        format!("{}k", (*frequency / 1000.) as i32)
                    } else {
                        format!("{}", *frequency as i32)
                    };
                    console = console.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(db_color)
                                    .child(format!("{db:+.1}")),
                            )
                            .child(
                                div()
                                    .h(px(140.))
                                    .w(px(28.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Slider::new(&self.sound.bands[i])
                                            .vertical()
                                            .h(px(136.))
                                            .disabled(!fx.enabled),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(freq_label),
                            ),
                    );
                }

                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(presets)
                    .child(console)
                    .into_any_element()
            }
            EqMode::Parametric => {
                let mut peq_list = div().flex().flex_col().gap_2();
                if !fx.parametric_profile.is_empty() {
                    peq_list = peq_list.child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_xl()
                            .bg(palette.pill)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .child(format!(
                                "Loaded AutoEQ Profile: {} ({} filters)",
                                fx.parametric_profile,
                                fx.parametric.len()
                            )),
                    );
                }
                for (idx, band) in fx.parametric.iter().enumerate() {
                    let enabled = band.enabled;
                    let ftype = band.filter_type;
                    let freq = band.freq_hz;
                    let gain = band.gain_db;
                    let q = band.q;
                    peq_list = peq_list.child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_xl()
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(palette.hairline)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Checkbox::new(("peq-on", idx)).checked(enabled).on_click(
                                cx.listener(move |this, checked: &bool, _, cx| {
                                    if let Some(b) =
                                        this.preferences.audio_effects.parametric.get_mut(idx)
                                    {
                                        b.enabled = *checked;
                                        this.send_audio(AudioCommand::Effects(
                                            this.preferences.audio_effects.clone(),
                                        ));
                                        this.persist_modes();
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(
                                Button::new(("peq-type", idx))
                                    .small()
                                    .rounded_full()
                                    .label(ftype.short_label())
                                    .tooltip("Cycle filter type: PK / LS / HS / LP / HP")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(b) =
                                            this.preferences.audio_effects.parametric.get_mut(idx)
                                        {
                                            b.filter_type = cycle_filter_type(b.filter_type);
                                            this.send_audio(AudioCommand::Effects(
                                                this.preferences.audio_effects.clone(),
                                            ));
                                            this.persist_modes();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(74.))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(if freq >= 1000. {
                                        format!("{:.2} kHz", freq / 1000.)
                                    } else {
                                        format!("{freq:.0} Hz")
                                    }),
                            )
                            .child(
                                Button::new(("peq-f-down", idx))
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .label("−Hz")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(b) =
                                            this.preferences.audio_effects.parametric.get_mut(idx)
                                        {
                                            b.freq_hz = (b.freq_hz * 0.88).clamp(20., 20_000.);
                                            this.send_audio(AudioCommand::Effects(
                                                this.preferences.audio_effects.clone(),
                                            ));
                                            this.persist_modes();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new(("peq-f-up", idx))
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .label("+Hz")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(b) =
                                            this.preferences.audio_effects.parametric.get_mut(idx)
                                        {
                                            b.freq_hz = (b.freq_hz * 1.14).clamp(20., 20_000.);
                                            this.send_audio(AudioCommand::Effects(
                                                this.preferences.audio_effects.clone(),
                                            ));
                                            this.persist_modes();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new(("peq-g-down", idx))
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .label("−")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(b) =
                                            this.preferences.audio_effects.parametric.get_mut(idx)
                                        {
                                            b.gain_db = (b.gain_db - 0.5).clamp(-24., 24.);
                                            this.send_audio(AudioCommand::Effects(
                                                this.preferences.audio_effects.clone(),
                                            ));
                                            this.persist_modes();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(58.))
                                    .text_center()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("{gain:+.1} dB")),
                            )
                            .child(
                                Button::new(("peq-g-up", idx))
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .label("+")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(b) =
                                            this.preferences.audio_effects.parametric.get_mut(idx)
                                        {
                                            b.gain_db = (b.gain_db + 0.5).clamp(-24., 24.);
                                            this.send_audio(AudioCommand::Effects(
                                                this.preferences.audio_effects.clone(),
                                            ));
                                            this.persist_modes();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(52.))
                                    .text_right()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("Q {q:.2}")),
                            )
                            .child(
                                Button::new(("peq-del", idx))
                                    .ghost()
                                    .small()
                                    .rounded_full()
                                    .icon(Icon::new(IconName::X).size_3())
                                    .tooltip("Remove band")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.preferences.audio_effects.parametric.len() > 1 {
                                            this.preferences.audio_effects.parametric.remove(idx);
                                            this.send_audio(AudioCommand::Effects(
                                                this.preferences.audio_effects.clone(),
                                            ));
                                            this.persist_modes();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    );
                }
                peq_list = peq_list.child(
                    div().flex().gap_2().pt_1().child(
                        Button::new("peq-add-band")
                            .small()
                            .rounded_full()
                            .icon(Icon::new(IconName::Plus).size_3())
                            .label("Add filter band")
                            .disabled(fx.parametric.len() >= 24)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.preferences
                                    .audio_effects
                                    .parametric
                                    .push(ParametricBand::default());
                                this.send_audio(AudioCommand::Effects(
                                    this.preferences.audio_effects.clone(),
                                ));
                                this.persist_modes();
                                cx.notify();
                            })),
                    ),
                );
                peq_list.into_any_element()
            }
        };

        // Crossfeed selector (BS2B / Meier headphone imaging).
        let mut crossfeed_row = div().flex().flex_wrap().gap_2();
        for (i, mode) in CrossfeedMode::ALL.into_iter().enumerate() {
            let active = fx.crossfeed == mode;
            crossfeed_row = crossfeed_row.child(
                Button::new(("crossfeed-mode", i))
                    .small()
                    .rounded_full()
                    .label(mode.label())
                    .selected(active)
                    .when(active, |b| b.primary())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preferences.audio_effects.crossfeed = mode;
                        this.send_audio(AudioCommand::Effects(
                            this.preferences.audio_effects.clone(),
                        ));
                        this.persist_modes();
                        cx.notify();
                    })),
            );
        }

        let balance_label = if fx.balance.abs() < 0.02 {
            "Center".into()
        } else if fx.balance < 0. {
            format!("{:.0}% L", -fx.balance * 100.)
        } else {
            format!("{:.0}% R", fx.balance * 100.)
        };

        let mut sliders = div().flex().flex_col().gap_3();
        for (label, input, value) in [
            (
                "Preamp",
                &self.sound.preamp,
                format!("{:+.1} dB", fx.preamp_db),
            ),
            ("Balance", &self.sound.balance, balance_label),
            (
                "Playback speed",
                &self.sound.speed,
                format!("{:.2}×", self.preferences.playback_speed),
            ),
        ] {
            sliders = sliders.child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .w(px(110.))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(label),
                    )
                    .child(div().flex_1().child(Slider::new(input).horizontal()))
                    .child(
                        div()
                            .w(px(68.))
                            .text_right()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child(value),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .p_6()
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(eq_header)
                    .child(self.render_eq_curve(cx))
                    .child(eq_body),
            )
            .child(
                div()
                    .p_6()
                    .rounded_2xl()
                    .bg(palette.card)
                    .border_1()
                    .border_color(palette.hairline)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child("Headphone Crossfeed & Dynamics"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("BS2B acoustic crossfeed blends low frequencies naturally across stereo channels to reduce headphone listening fatigue."),
                    )
                    .child(crossfeed_row)
                    .child(
                        Switch::new("soft-limiter-toggle")
                            .label("Soft-knee peak limiter (prevents digital clipping when boosting EQ)")
                            .checked(fx.soft_limiter)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.preferences.audio_effects.soft_limiter = *checked;
                                this.send_audio(AudioCommand::Effects(
                                    this.preferences.audio_effects.clone(),
                                ));
                                this.persist_modes();
                                cx.notify();
                            })),
                    )
                    .child(div().h(px(1.)).bg(palette.hairline))
                    .child(sliders)
                    .child(
                        div().flex().justify_end().child(
                            Button::new("reset-sound")
                                .ghost()
                                .small()
                                .rounded_full()
                                .label("Reset all DSP to bit-perfect bypass")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.preferences.audio_effects = Effects::default();
                                    this.preferences.playback_speed = 1.;
                                    this.initialize_sound(window, cx);
                                    this.persist_modes();
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }
}
