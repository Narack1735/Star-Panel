//! The microphone on Windows, through the system's own sound (WASAPI, by way of cpal): the chosen
//! input, or the default one, turned into the 16 kHz mono 16-bit sound the speech engine takes. On
//! Linux the voice page records with pw-record instead (src/voice_ui.rs), which ties itself to the
//! device and so keeps out sound that other programs mix into their virtual microphones.

use std::io::{self, Read};
use std::sync::mpsc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// The open microphone. Dropping it closes the microphone; its sound then ends.
pub struct Mic {
    _stream: cpal::Stream,
}

/// The inputs there are: (name, name), as the voice page lists them.
pub fn list() -> Vec<(String, String)> {
    let host = cpal::default_host();
    let names = host.input_devices().map(|d| d.filter_map(|d| d.name().ok()).collect::<Vec<_>>()).unwrap_or_default();
    names.into_iter().map(|n| (n.clone(), n)).collect()
}

/// Open the input called `name` (empty: the default one).
pub fn open(name: &str) -> io::Result<(Mic, Box<dyn Read + Send>)> {
    let host = cpal::default_host();
    let device = if name.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices().map_err(io::Error::other)?.find(|d| d.name().is_ok_and(|n| n == name)).or_else(|| host.default_input_device())
    }
    .ok_or_else(|| io::Error::other("there's no microphone"))?;
    let config = device.default_input_config().map_err(io::Error::other)?;
    let (rate, channels) = (config.sample_rate().0, config.channels() as usize);
    let (send, got) = mpsc::channel::<Vec<u8>>();
    let err = |e| eprintln!("microphone: {e}");
    let mut down = crate::voice::Downsample::new(rate, channels);
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(&config.into(), move |d: &[f32], _: &_| { let _ = send.send(down.take(d.iter().copied())); }, err, None),
        cpal::SampleFormat::I16 => device.build_input_stream(&config.into(), move |d: &[i16], _: &_| { let _ = send.send(down.take(d.iter().map(|s| *s as f32 / 32768.0))); }, err, None),
        cpal::SampleFormat::U16 => device.build_input_stream(&config.into(), move |d: &[u16], _: &_| { let _ = send.send(down.take(d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0))); }, err, None),
        cpal::SampleFormat::I32 => device.build_input_stream(&config.into(), move |d: &[i32], _: &_| { let _ = send.send(down.take(d.iter().map(|s| *s as f32 / 2_147_483_648.0))); }, err, None),
        f => return Err(io::Error::other(format!("the microphone sends {f:?} sound"))),
    }
    .map_err(io::Error::other)?;
    stream.play().map_err(io::Error::other)?;
    Ok((Mic { _stream: stream }, Box::new(Sound { got, left: Vec::new(), at: 0 })))
}

/// The sound as a stream of bytes: blocks until there's more, ends when the microphone is closed.
struct Sound {
    got: mpsc::Receiver<Vec<u8>>,
    left: Vec<u8>,
    at: usize,
}

impl Read for Sound {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at >= self.left.len() {
            match self.got.recv() {
                Ok(b) => (self.left, self.at) = (b, 0),
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.left.len() - self.at);
        buf[..n].copy_from_slice(&self.left[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
