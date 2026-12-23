// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2025-2026 Tremors and contributors

//! Event-driven WASAPI Exclusive output at the source's own sample rate.

use anyhow::{Context, Result, anyhow, bail};
use std::sync::atomic::{AtomicBool, Ordering};
use wasapi::{
    AudioClient, AudioRenderClient, Device, DeviceEnumerator, Direction, Handle, SampleType,
    StreamMode, WasapiError, WaveFormat, calculate_period_100ns, initialize_mta,
};

/// `AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED`: the client then reports the size it would accept.
const NOT_ALIGNED: u32 = 0x8889_0019;
/// Buffer alignment in bytes that many devices require.
const ALIGNMENT: u32 = 128;
/// Milliseconds to wait for the device before checking whether to stop.
const WAIT: u32 = 200;
/// Waits in a row without a request from the device before it counts as gone.
const MISSED_WAITS: u32 = 15;

/// How samples are stored for the device.
#[derive(Clone, Copy)]
enum Store {
    /// Also carries 24-bit audio, which sits in the upper bits.
    I32,
    I16,
}

impl Store {
    fn bytes(self) -> usize {
        match self {
            Self::I32 => 4,
            Self::I16 => 2,
        }
    }

    fn write(self, samples: &[f32], bytes: &mut Vec<u8>) {
        bytes.clear();
        match self {
            Self::I32 => bytes.extend(samples.iter().flat_map(|sample| {
                ((sample.clamp(-1., 1.) as f64 * i32::MAX as f64) as i32).to_le_bytes()
            })),
            Self::I16 => bytes.extend(samples.iter().flat_map(|sample| {
                ((sample.clamp(-1., 1.) * i16::MAX as f32) as i16).to_le_bytes()
            })),
        }
    }
}

/// An open stream. It must stay on the thread that opened it.
pub(super) struct ExclusiveStream {
    pub device_name: String,
    pub bit_depth: u8,
    client: AudioClient,
    render: AudioRenderClient,
    event: Handle,
    store: Store,
    /// Samples across all channels in one device buffer.
    samples: usize,
}

fn failed(step: &'static str) -> impl Fn(WasapiError) -> anyhow::Error {
    move |error| anyhow!("WASAPI {step}: {error}")
}

fn find_device(wanted: Option<&str>) -> Result<Device> {
    let enumerator = DeviceEnumerator::new().map_err(failed("setup"))?;
    if let Some(wanted) = wanted
        && let Ok(devices) = enumerator.get_device_collection(Direction::Render)
        && let Some(device) = (&devices)
            .into_iter()
            .flatten()
            .find(|device| device.get_friendlyname().is_ok_and(|name| name == wanted))
    {
        return Ok(device);
    }
    enumerator
        .get_default_device(Direction::Render)
        .map_err(failed("default device"))
}

/// Start `client` with a buffer size the device accepts.
fn initialize(
    device: &Device,
    mut client: AudioClient,
    format: &WaveFormat,
) -> Result<AudioClient> {
    let (default_period, _) = client.get_device_period().map_err(failed("period"))?;
    let period_hns = client
        .calculate_aligned_period_near(default_period, Some(ALIGNMENT), format)
        .map_err(failed("period"))?;
    let mode = StreamMode::EventsExclusive { period_hns };
    match client.initialize_client(format, Direction::Render, mode, None) {
        Ok(()) => return Ok(client),
        Err(WasapiError::Windows(error)) if error.code().0 as u32 == NOT_ALIGNED => {}
        Err(error) => bail!("WASAPI exclusive start: {error}"),
    }
    let frames = client.get_buffer_size().map_err(failed("buffer size"))?;
    let period_hns = calculate_period_100ns(frames.into(), format.get_samplespersec().into());
    // A client that failed to initialize cannot be used again.
    let mut client = device.get_iaudioclient().map_err(failed("client"))?;
    let mode = StreamMode::EventsExclusive { period_hns };
    client
        .initialize_client(format, Direction::Render, mode, None)
        .map_err(failed("exclusive start"))?;
    Ok(client)
}

impl ExclusiveStream {
    /// Open and start the named device, or the default one, playing silence until `run`.
    pub fn open(wanted: Option<&str>, rate: u32, channels: u16) -> Result<Self> {
        let _ = initialize_mta();
        let device = find_device(wanted)?;
        let device_name = device
            .get_friendlyname()
            .unwrap_or_else(|_| "WASAPI Output".into());
        let client = device.get_iaudioclient().map_err(failed("client"))?;
        // Prefer the most precise format the device takes at the source's own rate.
        let (format, store, bit_depth) = [
            (32, 32, Store::I32),
            (24, 32, Store::I32),
            (16, 16, Store::I16),
        ]
        .into_iter()
        .find_map(|(valid_bits, store_bits, store)| {
            let format = WaveFormat::new(
                store_bits,
                valid_bits,
                SampleType::Int,
                rate as usize,
                channels as usize,
                None,
            );
            // The accepted format can differ, for example in its channel mask.
            let format = client.is_supported_exclusive_with_quirks(&format).ok()?;
            Some((format, store, valid_bits as u8))
        })
        .context("The device refused WASAPI Exclusive at the native rate")?;
        let client = initialize(&device, client, &format)?;
        let event = client.set_get_eventhandle().map_err(failed("event"))?;
        let render = client.get_audiorenderclient().map_err(failed("renderer"))?;
        let frames = client.get_buffer_size().map_err(failed("buffer size"))?;
        let samples = frames as usize * channels as usize;
        // Start from silence rather than whatever the buffer held.
        render
            .write_to_device(&vec![0; samples * store.bytes()], None)
            .map_err(failed("first write"))?;
        client.start_stream().map_err(failed("start"))?;
        Ok(Self {
            device_name,
            bit_depth,
            client,
            render,
            event,
            store,
            samples,
        })
    }

    /// Feed the device from `pull` until told to stop, or until it stops asking for audio.
    pub fn run(self, stop: &AtomicBool, pull: impl Fn(&mut [f32])) -> Result<()> {
        let mut samples = vec![0.; self.samples];
        let mut bytes = Vec::with_capacity(self.samples * self.store.bytes());
        let mut missed = 0;
        let result = loop {
            let requested = self.event.wait_for_event(WAIT).is_ok();
            if stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            if !requested {
                missed += 1;
                if missed >= MISSED_WAITS {
                    break Err(anyhow!("The device stopped responding"));
                }
                continue;
            }
            missed = 0;
            pull(&mut samples);
            self.store.write(&samples, &mut bytes);
            if let Err(error) = self.render.write_to_device(&bytes, None) {
                break Err(anyhow!("WASAPI exclusive write: {error}"));
            }
        };
        let _ = self.client.stop_stream();
        result
    }
}
