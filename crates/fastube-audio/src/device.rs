// Output device management on cpal 0.18 (WASAPI default host on Windows).
//
// 0.18 facts (verified against compiler + vendored source 2026-12-13): streams do NOT
// auto-start - call `.play()`; StreamConfig is passed BY VALUE; the data callback takes
// `&mut [f32]`; WASAPI shared mode opens with AUTOCONVERTPCM + SRC_DEFAULT_QUALITY, so the
// stream may use any sane rate regardless of the device mix rate.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};

pub fn host() -> cpal::platform::Host {
    cpal::platform::default_host()
}

pub struct DeviceInfo {
    pub name: String,
    pub is_default: bool,
}

/// Lists output devices, default first.
pub fn output_devices() -> Result<Vec<DeviceInfo>, String> {
    let host = host();
    let default_name = host.default_output_device().as_ref().map(|d| d.to_string());
    let mut out = Vec::new();
    for dev in host
        .output_devices()
        .map_err(|e| format!("enumerate outputs: {e}"))?
    {
        let name = dev.to_string();
        let is_default = default_name.as_deref() == Some(name.as_str());
        out.push(DeviceInfo { name, is_default });
    }
    out.sort_by_key(|d| !d.is_default);
    Ok(out)
}

pub fn default_device() -> Result<cpal::Device, String> {
    host()
        .default_output_device()
        .ok_or_else(|| "no default output device".into())
}

/// Opens and starts an output stream at the given fixed rate/channels (WASAPI converts as
/// needed). cpal 0.18 requires the explicit play call.
pub fn open_stream(
    device: &cpal::Device,
    rate: u32,
    channels: u16,
    data: impl FnMut(&mut [f32], &cpal::OutputCallbackInfo) + Send + 'static,
) -> Result<Stream, String> {
    let config = StreamConfig {
        channels,
        sample_rate: rate,
        buffer_size: cpal::BufferSize::Default,
    };
    let err = move |err| eprintln!("audio stream error: {err}");
    let stream = device
        .build_output_stream(config, data, err, None)
        .map_err(|e| format!("open stream: {e}"))?;
    stream.play().map_err(|e| format!("start stream: {e}"))?;
    Ok(stream)
}

pub fn default_output_format(device: &cpal::Device) -> Result<(u32, u16, SampleFormat), String> {
    let cfg = device
        .default_output_config()
        .map_err(|e| format!("default config: {e}"))?;
    Ok((cfg.sample_rate(), cfg.channels(), cfg.sample_format()))
}
