use crate::{
    drive::Drive,
    language::Language,
    library::{Location, TrackRef},
};
use anyhow::{Context, Result};
use rodio::{Decoder, Sink, Source, mixer::Mixer};
use std::{
    fs::File,
    io::{Read, Seek},
    sync::Arc,
    time::Duration,
};

pub struct Playing {
    pub sink: Arc<Sink>,
    pub duration: Option<Duration>,
}

pub async fn load(
    track: TrackRef,
    drive: Option<Arc<Drive>>,
    mixer: Mixer,
    lang: Language,
) -> Result<Playing> {
    let hint = track.format().to_owned();
    match &track.location {
        Location::Local(path) => {
            let path = path.clone();
            tokio::task::spawn_blocking(move || {
                let file = File::open(&path).context(lang.text(
                    "Ses dosyası açılamadı.",
                    "The audio file could not be opened.",
                ))?;
                let length = file.metadata()?.len();
                decode(file, hint, length, mixer, lang)
            })
            .await?
        }
        Location::Drive { id, size } => {
            let file = drive
                .context(lang.text(
                    "Önce Google Drive’a bağlan.",
                    "Connect to Google Drive first.",
                ))?
                .open_audio(id, lang)
                .await?;
            let size = *size;
            tokio::task::spawn_blocking(move || decode(file, hint, size, mixer, lang)).await?
        }
    }
}

fn decode<R: Read + Seek + Send + Sync + 'static>(
    reader: R,
    hint: String,
    length: u64,
    mixer: Mixer,
    lang: Language,
) -> Result<Playing> {
    let source = decoder(reader, &hint, length, lang)?;
    let duration = source.total_duration();
    let sink = Arc::new(Sink::connect_new(&mixer));
    sink.pause();
    sink.append(source);
    Ok(Playing { sink, duration })
}

pub(crate) fn decoder<R: Read + Seek + Send + Sync + 'static>(
    reader: R,
    hint: &str,
    length: u64,
    lang: Language,
) -> Result<Decoder<R>> {
    Decoder::builder()
        .with_data(reader)
        .with_byte_len(length)
        .with_hint(if hint == "m4a" { "mp4" } else { hint })
        .build()
        .context(lang.text("Ses biçimi okunamadı. Dosya bozuk veya codec desteklenmiyor olabilir.",
                           "The audio format could not be read. The file may be damaged or use an unsupported codec."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_local_wav_and_controls_playback() {
        let mut wav = Vec::new();
        let sample_rate = 8_000_u32;
        let bytes = sample_rate * 2;
        wav.extend_from_slice(b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend(1_u16.to_le_bytes()); // PCM
        wav.extend(1_u16.to_le_bytes()); // Mono
        wav.extend(sample_rate.to_le_bytes());
        wav.extend((sample_rate * 2).to_le_bytes());
        wav.extend(2_u16.to_le_bytes()); // Block alignment
        wav.extend(16_u16.to_le_bytes()); // Bits per sample
        wav.extend_from_slice(b"data");
        wav.extend(bytes.to_le_bytes());
        for _ in 0..sample_rate {
            wav.extend(8192_i16.to_le_bytes());
        }

        let total_bytes = wav.len() as u64;
        let (mixer, mut output) = rodio::mixer::mixer(1, sample_rate);
        let playback = decode(
            std::io::Cursor::new(wav),
            "wav".into(),
            total_bytes,
            mixer,
            Language::En,
        )
        .unwrap();
        assert_eq!(playback.duration, Some(Duration::from_secs(1)));
        assert!(playback.sink.is_paused());
        playback.sink.set_volume(0.5);
        playback.sink.play();
        let mut output = output.by_ref().take(400);
        assert!(output.any(|sample| (sample - 0.125).abs() < 0.001));
        playback.sink.stop();
    }
}
