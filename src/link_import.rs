use crate::{audio, download, language::Language, library::audio_extension};
use anyhow::{Context, Result, bail, ensure};
use percent_encoding::percent_decode_str;
use reqwest::{
    Client, Response, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_DISPOSITION, CONTENT_TYPE, HeaderMap},
    redirect::Policy,
};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::{Host, Url};

const MAX_AUDIO_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    YouTube,
    Spotify,
    SoundCloud,
    StreamingService,
}

pub fn parse(text: &str) -> Option<Url> {
    let mut url = Url::parse(text.trim()).ok()?;
    if !safe_url(&url) {
        return None;
    }
    url.set_fragment(None);
    Some(url)
}

pub fn provider(url: &Url) -> Option<Provider> {
    let host = url.host_str()?.trim_end_matches('.');
    let is = |domain: &str| {
        host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|left| left.ends_with('.'))
    };
    if [
        "youtube.com",
        "youtu.be",
        "youtube-nocookie.com",
        "googlevideo.com",
    ]
    .into_iter()
    .any(is)
    {
        Some(Provider::YouTube)
    } else if [
        "spotify.com",
        "spotify.link",
        "spotifycdn.com",
        "scdn.co",
        "spoti.fi",
    ]
    .into_iter()
    .any(is)
    {
        Some(Provider::Spotify)
    } else if ["soundcloud.com", "snd.sc", "sndcdn.com"]
        .into_iter()
        .any(is)
    {
        Some(Provider::SoundCloud)
    } else if [
        "music.apple.com",
        "deezer.com",
        "dzcdn.net",
        "tidal.com",
        "music.amazon.com",
    ]
    .into_iter()
    .any(is)
    {
        Some(Provider::StreamingService)
    } else {
        None
    }
}

fn safe_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && match url.host() {
            Some(Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                name.contains('.') && !name.ends_with(".local") && !name.ends_with(".localhost")
            }
            Some(Host::Ipv4(ip)) => public_ipv4(ip),
            Some(Host::Ipv6(ip)) => public_ipv6(ip),
            None => false,
        }
}

fn public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && matches!(b, 18 | 19)))
}

fn public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return public_ipv4(mapped);
    }
    let [a, b, ..] = ip.segments();
    a & 0xe000 == 0x2000 && a != 0x2002 && !(a == 0x2001 && (b <= 0x01ff || b == 0x0db8))
}

struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<_> = addresses
                .filter(|address| match address.ip() {
                    IpAddr::V4(ip) => public_ipv4(ip),
                    IpAddr::V6(ip) => public_ipv6(ip),
                })
                .collect();
            if public.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Public address required",
                )
                .into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

pub async fn from_url(url: Url, directory: PathBuf, lang: Language) -> Result<PathBuf> {
    ensure!(
        safe_url(&url) && provider(&url).is_none(),
        "{}",
        direct_link_error(lang)
    );
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .dns_resolver(Arc::new(PublicDns))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() >= 6
                || !safe_url(attempt.url())
                || provider(attempt.url()).is_some()
            {
                attempt.error(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Unsupported redirect",
                ))
            } else {
                attempt.follow()
            }
        }))
        .build()?;
    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(reqwest::Error::without_url)
        .context(lang.text(
            "Dosya bağlantısı açılamadı.",
            "Could not open the file link.",
        ))?;
    ensure!(
        response.status() == StatusCode::OK,
        "{} · HTTP {}",
        direct_link_error(lang),
        response.status().as_u16()
    );
    let (name, extension) = response_file(&response, &url).context(direct_link_error(lang))?;
    let expected_length = response.content_length();
    if expected_length.is_some_and(|length| length > MAX_AUDIO_BYTES) {
        bail!("{}", size_error(lang));
    }
    let temp = tempfile::Builder::new()
        .prefix(".audio-")
        .suffix(".part")
        .tempfile_in(&directory)?;
    let mut output = tokio::fs::File::from_std(temp.reopen()?);
    let length = write_body(response, &mut output, lang).await?;
    output.sync_all().await?;
    drop(output);
    ensure!(
        expected_length.is_none_or(|expected| expected == length),
        "{}",
        lang.text(
            "Dosya aktarımı yarıda kesildi.",
            "The file transfer ended early."
        )
    );
    tokio::task::spawn_blocking(move || {
        validate_and_save(temp, directory, &name, extension, length, lang)
    })
    .await?
}

pub async fn from_file(path: PathBuf, directory: PathBuf, lang: Language) -> Result<PathBuf> {
    let extension = audio_extension(&path).context(direct_link_error(lang))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Audio")
        .to_owned();
    let input = tokio::fs::File::open(&path).await?;
    let metadata = input.metadata().await?;
    ensure!(metadata.is_file(), "{}", direct_link_error(lang));
    ensure!(metadata.len() <= MAX_AUDIO_BYTES, "{}", size_error(lang));
    if let Some(parent) = path.parent()
        && let Ok(parent) = tokio::fs::canonicalize(parent).await
        && tokio::fs::canonicalize(&directory)
            .await
            .is_ok_and(|directory| directory == parent)
    {
        return Ok(path);
    }
    let temp = tempfile::Builder::new()
        .prefix(".audio-")
        .suffix(".part")
        .tempfile_in(&directory)?;
    let mut output = tokio::fs::File::from_std(temp.reopen()?);
    let length = tokio::io::copy(&mut input.take(MAX_AUDIO_BYTES + 1), &mut output).await?;
    ensure!(length <= MAX_AUDIO_BYTES, "{}", size_error(lang));
    ensure!(
        length == metadata.len(),
        "{}",
        lang.text(
            "Ses dosyası kopyalama sırasında değişti.",
            "The audio file changed while copying."
        )
    );
    output.sync_all().await?;
    drop(output);
    tokio::task::spawn_blocking(move || {
        validate_and_save(temp, directory, &name, extension, length, lang)
    })
    .await?
}

async fn write_body(
    mut response: Response,
    output: &mut tokio::fs::File,
    lang: Language,
) -> Result<u64> {
    let mut total = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        total += chunk.len() as u64;
        ensure!(total <= MAX_AUDIO_BYTES, "{}", size_error(lang));
        output.write_all(&chunk).await?;
    }
    Ok(total)
}

fn validate_and_save(
    temp: tempfile::NamedTempFile,
    directory: PathBuf,
    name: &str,
    extension: &str,
    length: u64,
    lang: Language,
) -> Result<PathBuf> {
    let mut decoder = audio::decoder(temp.reopen()?, extension, length, lang)?;
    ensure!(
        decoder.next().is_some(),
        "{}",
        lang.text(
            "Dosyada oynatılabilir ses bulunamadı.",
            "The file contains no playable audio."
        )
    );
    drop(decoder);
    let stem = name
        .rsplit_once('.')
        .filter(|_| audio_extension(Path::new(name)).is_some())
        .map_or(name, |(stem, _)| stem);
    let name = format!("{}.{extension}", download::safe_component(stem));
    let relative = download::persist_unique(temp, &directory, Path::new(&name))?;
    Ok(directory.join(relative))
}

fn response_file(response: &Response, original: &Url) -> Option<(String, &'static str)> {
    let headers = response.headers();
    let mime = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let file_name = disposition_name(headers)
        .or_else(|| url_name(response.url()))
        .or_else(|| url_name(original))
        .unwrap_or_else(|| "Audio".to_owned());
    let name = file_name.rsplit(['/', '\\']).next()?;
    let extension = match mime.as_str() {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/wave" | "audio/x-wav" | "audio/vnd.wave" => "wav",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/aac" | "audio/aacp" => "aac",
        "" | "application/octet-stream" | "application/force-download" => {
            audio_extension(Path::new(name))
                .or_else(|| url_name(original).and_then(|name| audio_extension(Path::new(&name))))?
        }
        _ => return None,
    };
    Some((name.to_owned(), extension))
}

fn url_name(url: &Url) -> Option<String> {
    let name = url
        .path_segments()?
        .next_back()
        .filter(|name| !name.is_empty())?;
    percent_decode_str(name)
        .decode_utf8()
        .ok()
        .map(|name| name.into_owned())
}

fn disposition_name(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(CONTENT_DISPOSITION)?.to_str().ok()?;
    let mut ordinary = None;
    for item in value.split(';').skip(1) {
        let Some((key, value)) = item.trim().split_once('=') else {
            continue;
        };
        if key.eq_ignore_ascii_case("filename*")
            && let Some((charset, encoded)) = value.split_once("''")
            && charset.eq_ignore_ascii_case("utf-8")
            && let Ok(name) = percent_decode_str(encoded).decode_utf8()
            && !name.is_empty()
        {
            return Some(name.into_owned());
        }
        if key.eq_ignore_ascii_case("filename") {
            ordinary = Some(value.trim_matches('"').to_owned()).filter(|name| !name.is_empty());
        }
    }
    ordinary
}

fn direct_link_error(lang: Language) -> &'static str {
    lang.text(
        "Bağlantı desteklenen bir ses dosyasına doğrudan erişim vermiyor.",
        "The link does not give direct access to a supported audio file.",
    )
}

fn size_error(lang: Language) -> &'static str {
    lang.text(
        "Dosya 4 GB sınırını aşıyor.",
        "The file exceeds the 4 GB limit.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_provider_pages_from_direct_audio_links() {
        for (input, expected) in [
            ("https://youtu.be/song", Some(Provider::YouTube)),
            (
                "https://music.youtube.com/watch?v=song",
                Some(Provider::YouTube),
            ),
            (
                "https://open.spotify.com/track/song",
                Some(Provider::Spotify),
            ),
            ("https://on.soundcloud.com/song", Some(Provider::SoundCloud)),
            ("https://example.org/SoundCloud%20live.flac", None),
            ("https://soundcloud.com.example.org/song.flac", None),
        ] {
            assert_eq!(provider(&parse(input).unwrap()), expected);
        }
        for input in [
            "file:///tmp/song.mp3",
            "http://example.org/song.mp3",
            "https://127.0.0.1/song.mp3",
            "https://[::ffff:10.0.0.1]/song.mp3",
            "https://router.local/song.mp3",
            "https://user:password@example.org/song.mp3",
        ] {
            assert!(parse(input).is_none(), "{input}");
        }
    }

    #[test]
    fn downloaded_bytes_and_an_existing_track_are_preserved() {
        use tokio::{
            io::{AsyncBufReadExt, BufReader},
            net::TcpListener,
        };

        let samples = [0x20_u8, 0, 0x40, 0, 0x20, 0, 0, 0];
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + samples.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(8_000_u32.to_le_bytes());
        wav.extend(16_000_u32.to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend((samples.len() as u32).to_le_bytes());
        wav.extend(samples);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = Url::parse(&format!("http://{}/download", listener.local_addr().unwrap())).unwrap();
            let expected = wav.clone();
            let fixture = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let mut connection = BufReader::new(socket);
                loop {
                    let mut line = String::new();
                    assert!(connection.read_line(&mut line).await.unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                }
                let socket = connection.get_mut();
                let header = format!("HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"fallback.wav\"; filename*=UTF-8''%C5%9Eark%C4%B1.wav\r\nConnection: close\r\n\r\n", wav.len());
                socket.write_all(header.as_bytes()).await.unwrap();
                socket.write_all(&wav).await.unwrap();
            });
            let client = Client::builder().no_proxy().timeout(Duration::from_secs(5)).build().unwrap();
            let response = client.get(endpoint.clone()).send().await.unwrap();
            let (name, extension) = response_file(&response, &endpoint).unwrap();
            let directory = tempfile::tempdir().unwrap();
            let first = directory.path().join("Şarkı.wav");
            std::fs::write(&first, b"existing file").unwrap();
            let temp = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
            let mut file = tokio::fs::File::from_std(temp.reopen().unwrap());
            let size = write_body(response, &mut file, Language::En).await.unwrap();
            file.flush().await.unwrap();
            drop(file);
            let saved = validate_and_save(temp, directory.path().into(), &name, extension, size, Language::En).unwrap();
            assert_eq!(saved, directory.path().join("Şarkı (2).wav"));
            assert_eq!(std::fs::read(saved).unwrap(), expected);
            assert_eq!(std::fs::read(first).unwrap(), b"existing file");
            fixture.await.unwrap();
        });
    }
}
