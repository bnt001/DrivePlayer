use crate::{
    audio::{self, Playing},
    drive::Drive,
    language::Language,
    library::{Location, PlaybackOptions, Repeat, TrackRef, move_item},
};
use anyhow::Result;
use eframe::egui;
use rand::seq::SliceRandom;
use rodio::{OutputStream, OutputStreamBuilder};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};
use tokio::{runtime::Handle, task::JoinHandle};

const FADE: Duration = Duration::from_secs(5);
const PRELOAD: Duration = Duration::from_secs(12);
const PLAYING_POLL: Duration = Duration::from_millis(50);
const FADING_POLL: Duration = Duration::from_millis(20);

#[derive(Default)]
struct Queue {
    tracks: Arc<[TrackRef]>,
    order: Vec<usize>,
    unshuffled: Option<Vec<usize>>,
    ordered: Arc<[TrackRef]>,
    current: Option<usize>,
}

impl Queue {
    fn new(tracks: Arc<[TrackRef]>, chosen: Option<usize>, shuffle: bool) -> Self {
        let mut order: Vec<_> = (0..tracks.len()).collect();
        let unshuffled = shuffle.then(|| order.clone());
        let mut current = chosen.filter(|&index| index < tracks.len()).unwrap_or(0);
        if shuffle {
            if chosen.is_some() && !order.is_empty() {
                order.swap(0, current);
                order[1..].shuffle(&mut rand::rng());
            } else {
                order.shuffle(&mut rand::rng());
            }
            current = 0;
        }
        let current = (!order.is_empty()).then_some(current);
        let mut queue = Self {
            ordered: tracks.clone(),
            tracks,
            order,
            unshuffled,
            current,
            ..Self::default()
        };
        if shuffle {
            queue.update_ordered();
        }
        queue
    }

    fn update_ordered(&mut self) {
        self.ordered = self
            .order
            .iter()
            .map(|&index| self.tracks[index].clone())
            .collect();
    }

    fn set_shuffle(&mut self, shuffle: bool) {
        let Some(current) = self.current else { return };
        if shuffle {
            self.unshuffled = Some(self.order.clone());
            self.order[current + 1..].shuffle(&mut rand::rng());
        } else if let Some(order) = self.unshuffled.take() {
            let track = self.order[current];
            self.order = order;
            self.current = self.order.iter().position(|&index| index == track);
        }
        self.update_ordered();
    }

    fn move_upcoming(&mut self, from: usize, to: usize) -> bool {
        if from == to
            || from.max(to) >= self.order.len()
            || self.current.is_some_and(|current| from.min(to) <= current)
        {
            return false;
        }
        let track = self.order[from];
        let anchor = self.order[to];
        move_item(&mut self.order, from, to);
        if let Some(unshuffled) = &mut self.unshuffled {
            let position = unshuffled.iter().position(|&item| item == track).unwrap();
            unshuffled.remove(position);
            let target = unshuffled.iter().position(|&item| item == anchor).unwrap();
            unshuffled.insert(target + usize::from(from < to), track);
        }
        self.update_ordered();
        true
    }

    fn next(&self, repeat: Repeat, automatic: bool) -> Option<usize> {
        let current = self.current?;
        if automatic && repeat == Repeat::One {
            Some(current)
        } else if current + 1 < self.order.len() {
            Some(current + 1)
        } else if repeat == Repeat::All {
            Some(0)
        } else {
            None
        }
    }

    fn previous(&self, repeat: Repeat) -> Option<usize> {
        let current = self.current?;
        Some(match (current, repeat) {
            (0, Repeat::All) => self.order.len() - 1,
            _ => current.saturating_sub(1),
        })
    }
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub queue: Arc<[TrackRef]>,
    pub current: Option<usize>,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub loading: bool,
    pub playing: bool,
    #[cfg(windows)]
    pub has_audio: bool,
    pub seeking: bool,
    pub fading: bool,
    pub can_next: bool,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn track(&self) -> Option<&TrackRef> {
        self.current.and_then(|index| self.queue.get(index))
    }
}

pub enum Command {
    Start(Arc<[TrackRef]>, Option<usize>),
    Jump(Arc<[TrackRef]>, usize),
    MoveUpcoming(Arc<[TrackRef]>, usize, usize),
    PlayPause,
    Next,
    Previous,
    Seek(Duration),
    Options(PlaybackOptions),
    Volume(f32),
    Drive(Option<Arc<Drive>>),
    Language(Language),
    #[cfg(windows)]
    MediaKey(crate::windows_media::Key),
}

enum Message {
    Command(Command),
    Loaded(u64, Result<Playing>),
    Sought(u64, Result<(), String>),
    #[cfg(windows)]
    MediaError(String),
    Quit,
}

pub struct Player {
    sender: mpsc::Sender<Message>,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl Player {
    pub fn new(
        runtime: Handle,
        context: egui::Context,
        options: PlaybackOptions,
        volume: f32,
        drive: Option<Arc<Drive>>,
        lang: Language,
        _window: Option<usize>,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let worker_snapshot = snapshot.clone();
        let worker_sender = sender.clone();
        std::thread::Builder::new()
            .name("mix-playback".into())
            .spawn(move || {
                let mut worker = Worker {
                    runtime,
                    context,
                    options,
                    volume,
                    drive,
                    lang,
                    #[cfg(windows)]
                    media_window: _window,
                    #[cfg(windows)]
                    media: None,
                    snapshot: worker_snapshot,
                    sender: worker_sender,
                    queue: Queue::default(),
                    stream: None,
                    current: None,
                    fading: None,
                    loading: None,
                    candidate: None,
                    seeking: None,
                    ticket: 0,
                };
                worker.run(receiver);
            })?;
        Ok(Self { sender, snapshot })
    }

    pub fn send(&self, command: Command) {
        let _ = self.sender.send(Message::Command(command));
    }

    #[cfg(windows)]
    pub fn command_handler(&self) -> impl Fn(Command) + use<> {
        let sender = self.sender.clone();
        move |command| {
            let _ = sender.send(Message::Command(command));
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut shared = self.snapshot.lock().unwrap();
        let error = shared.error.take();
        Snapshot {
            error,
            ..shared.clone()
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Quit);
    }
}

struct Load {
    ticket: u64,
    task: JoinHandle<()>,
}

impl Drop for Load {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Candidate {
    index: usize,
    state: CandidateState,
}

enum CandidateState {
    Loading(Load),
    Ready(Playing),
    Failed,
}

struct Fading {
    outgoing: Playing,
    duration: Duration,
}

struct Worker {
    runtime: Handle,
    context: egui::Context,
    sender: mpsc::Sender<Message>,
    snapshot: Arc<Mutex<Snapshot>>,
    queue: Queue,
    options: PlaybackOptions,
    volume: f32,
    drive: Option<Arc<Drive>>,
    lang: Language,
    #[cfg(windows)]
    media_window: Option<usize>,
    #[cfg(windows)]
    media: Option<crate::windows_media::Session>,
    stream: Option<OutputStream>,
    current: Option<Playing>,
    fading: Option<Fading>,
    loading: Option<Load>,
    candidate: Option<Candidate>,
    seeking: Option<u64>,
    ticket: u64,
}

impl Worker {
    fn run(&mut self, receiver: mpsc::Receiver<Message>) {
        loop {
            let active = self
                .current
                .as_ref()
                .is_some_and(|playing| !playing.sink.is_paused());
            let message = if active {
                let interval = if self.fading.is_some() {
                    FADING_POLL
                } else {
                    PLAYING_POLL
                };
                receiver.recv_timeout(interval)
            } else {
                receiver
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            let changed = match message {
                Ok(Message::Command(command)) => {
                    self.handle(command);
                    true
                }
                Ok(Message::Loaded(ticket, result)) => {
                    self.loaded(ticket, result);
                    true
                }
                Ok(Message::Sought(ticket, result)) => {
                    if self.seeking == Some(ticket) {
                        self.seeking = None;
                        if let Err(error) = result {
                            self.report(format!(
                                "{} {error}",
                                self.lang.text(
                                    "Bu konuma geçilemedi.",
                                    "Could not seek to that position."
                                )
                            ));
                        }
                    }
                    true
                }
                #[cfg(windows)]
                Ok(Message::MediaError(error)) => {
                    self.report_media_error(&error);
                    true
                }
                Err(mpsc::RecvTimeoutError::Timeout) => self.tick(),
                Ok(Message::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            if self.current.is_none() && self.loading.is_none() && self.candidate.is_none() {
                self.stream = None;
            }
            self.publish(changed);
        }
        self.stop();
    }

    fn next_ticket(&mut self) -> u64 {
        self.ticket = self.ticket.wrapping_add(1);
        self.ticket
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Start(tracks, chosen) => {
                self.stop();
                self.queue = Queue::new(tracks, chosen, self.options.shuffle);
                if let Some(index) = self.queue.current {
                    self.play(index);
                }
            }
            Command::Jump(queue, index) => {
                if Arc::ptr_eq(&queue, &self.queue.ordered) {
                    self.play(index);
                }
            }
            Command::MoveUpcoming(queue, from, to) => {
                if Arc::ptr_eq(&queue, &self.queue.ordered) && self.queue.move_upcoming(from, to) {
                    self.candidate = None;
                }
            }
            Command::Next => {
                if let Some(index) = self.queue.next(self.options.repeat, false) {
                    self.play(index);
                }
            }
            Command::Previous => {
                if let Some(current) = &self.current
                    && current.sink.get_pos().as_secs() >= 3
                    && current.duration.is_some()
                {
                    self.seek(Duration::ZERO);
                } else if let Some(index) = self.queue.previous(self.options.repeat) {
                    self.play(index);
                }
            }
            Command::PlayPause => {
                if self.loading.is_some() {
                    self.stop();
                } else {
                    let pause = self
                        .current
                        .as_ref()
                        .is_some_and(|playing| !playing.sink.is_paused());
                    self.pause_or_resume(pause);
                }
            }
            Command::Language(lang) => self.lang = lang,
            #[cfg(windows)]
            Command::MediaKey(key) => {
                use crate::windows_media::Key;
                match key {
                    Key::Play => self.pause_or_resume(false),
                    Key::Pause => self.pause_or_resume(true),
                    Key::Stop => self.stop(),
                    Key::Next => self.handle(Command::Next),
                    Key::Previous => {
                        if let Some(index) = self.queue.previous(self.options.repeat) {
                            self.play(index);
                        }
                    }
                }
            }
            Command::Seek(target) => self.seek(target),
            Command::Options(options) => {
                if self.options.shuffle != options.shuffle {
                    self.queue.set_shuffle(options.shuffle);
                }
                if self.options != options {
                    self.candidate = None;
                }
                self.options = options;
                if !options.crossfade {
                    self.finish_fade();
                }
            }
            Command::Volume(volume) => {
                self.volume = volume;
                self.apply_volume();
            }
            Command::Drive(drive) => {
                if self
                    .queue
                    .ordered
                    .iter()
                    .any(|track| matches!(track.location, Location::Drive { .. }))
                {
                    self.stop();
                    self.queue = Queue::default();
                }
                self.drive = drive;
            }
        }
    }

    fn pause_or_resume(&mut self, pause: bool) {
        if let Some(current) = &self.current {
            set_paused(current, pause);
            if let Some(fading) = &self.fading {
                set_paused(&fading.outgoing, pause);
            }
        } else if pause {
            self.stop();
        } else if self.loading.is_none()
            && let Some(index) = self.queue.current
        {
            self.play(index);
        }
    }

    fn load(&mut self, index: usize) -> Result<Load> {
        let track = self.queue.ordered[index].clone();
        if self.stream.is_none() {
            let mut stream = OutputStreamBuilder::open_default_stream().map_err(|error| {
                anyhow::anyhow!(
                    "{} {error}",
                    self.lang
                        .text("Ses çıkışı açılamadı.", "Audio output could not be opened.")
                )
            })?;
            stream.log_on_drop(false);
            self.stream = Some(stream);
        }
        let mixer = self.stream.as_ref().unwrap().mixer().clone();
        let ticket = self.next_ticket();
        let drive = self.drive.clone();
        let lang = self.lang;
        let sender = self.sender.clone();
        let task = self.runtime.spawn(async move {
            let result = audio::load(track, drive, mixer, lang).await;
            let _ = sender.send(Message::Loaded(ticket, result));
        });
        Ok(Load { ticket, task })
    }

    fn loaded(&mut self, ticket: u64, result: Result<Playing>) {
        if self
            .loading
            .as_ref()
            .is_some_and(|load| load.ticket == ticket)
        {
            self.loading = None;
            match result {
                Ok(playing) => self.activate(playing),
                Err(error) => self.report(format!("{error:#}")),
            }
        } else if let Some(candidate) = &mut self.candidate
            && matches!(&candidate.state, CandidateState::Loading(load) if load.ticket == ticket)
        {
            candidate.state = match result {
                Ok(playing) => CandidateState::Ready(playing),
                Err(_) => CandidateState::Failed,
            };
        }
    }

    fn activate(&mut self, playing: Playing) {
        playing.sink.set_volume(self.volume);
        playing.sink.play();
        self.current = Some(playing);
    }

    fn play(&mut self, index: usize) {
        if index >= self.queue.ordered.len() {
            return;
        }
        let candidate = self
            .candidate
            .take()
            .filter(|candidate| candidate.index == index);
        self.stop();
        self.queue.current = Some(index);
        match candidate.map(|candidate| candidate.state) {
            Some(CandidateState::Ready(playing)) => self.activate(playing),
            Some(CandidateState::Loading(load)) => self.loading = Some(load),
            _ => match self.load(index) {
                Ok(load) => self.loading = Some(load),
                Err(error) => self.report(error.to_string()),
            },
        }
    }

    fn stop(&mut self) {
        self.loading = None;
        self.candidate = None;
        self.seeking = None;
        self.finish_fade();
        if let Some(current) = self.current.take() {
            current.sink.stop();
        }
    }

    fn seek(&mut self, target: Duration) {
        if self.seeking.is_some() {
            return;
        }
        self.finish_fade();
        let Some(playing) = &self.current else { return };
        let sink = playing.sink.clone();
        let ticket = self.next_ticket();
        self.seeking = Some(ticket);
        let sender = self.sender.clone();
        self.runtime.spawn_blocking(move || {
            let result = sink.try_seek(target).map_err(|error| error.to_string());
            let _ = sender.send(Message::Sought(ticket, result));
        });
    }

    fn tick(&mut self) -> bool {
        if let Some(fading) = &self.fading {
            if self.current.as_ref().is_none_or(|playing| {
                playing.sink.get_pos() >= fading.duration || playing.sink.empty()
            }) || fading.outgoing.sink.empty()
            {
                self.finish_fade();
            } else {
                self.apply_volume();
            }
        }

        let Some(current) = &self.current else {
            return false;
        };
        if current.sink.empty() {
            if let Some(next) = self.queue.next(self.options.repeat, true) {
                self.play(next);
            } else {
                self.stop();
            }
            return true;
        }

        if !self.options.crossfade || self.fading.is_some() || self.seeking.is_some() {
            return false;
        }
        let Some(next) = self
            .queue
            .next(self.options.repeat, true)
            .filter(|next| Some(*next) != self.queue.current)
        else {
            return false;
        };
        let Some(duration) = current.duration else {
            return false;
        };
        let remaining = duration.saturating_sub(current.sink.get_pos());
        if remaining <= PRELOAD && self.candidate.is_none() {
            let state = match self.load(next) {
                Ok(load) => CandidateState::Loading(load),
                Err(_) => CandidateState::Failed,
            };
            self.candidate = Some(Candidate { index: next, state });
        }
        let Some(Candidate {
            index,
            state: CandidateState::Ready(incoming),
        }) = &self.candidate
        else {
            return false;
        };
        let window = fade_window(duration, incoming.duration);
        if remaining <= window
            && remaining > FADING_POLL
            && *index == next
            && let Some(Candidate {
                state: CandidateState::Ready(incoming),
                ..
            }) = self.candidate.take()
            && let Some(outgoing) = self.current.take()
        {
            incoming.sink.set_volume(0.0);
            incoming.sink.play();
            self.current = Some(incoming);
            self.queue.current = Some(next);
            self.fading = Some(Fading {
                outgoing,
                duration: remaining,
            });
            return true;
        }
        false
    }

    fn finish_fade(&mut self) {
        if let Some(fading) = self.fading.take() {
            fading.outgoing.sink.stop();
            if let Some(playing) = &self.current {
                playing.sink.set_volume(self.volume);
            }
        }
    }

    fn apply_volume(&self) {
        let Some(playing) = &self.current else { return };
        if let Some(fading) = &self.fading {
            let (out, incoming) = fade_levels(self.volume, playing.sink.get_pos(), fading.duration);
            fading.outgoing.sink.set_volume(out);
            playing.sink.set_volume(incoming);
        } else {
            playing.sink.set_volume(self.volume);
        }
    }

    fn report(&self, error: String) {
        self.snapshot.lock().unwrap().error = Some(error);
    }

    fn publish(&mut self, repaint: bool) {
        let mut shared = self.snapshot.lock().unwrap();
        shared.queue = self.queue.ordered.clone();
        shared.current = self.queue.current;
        shared.position = self
            .current
            .as_ref()
            .map_or(Duration::ZERO, |playing| playing.sink.get_pos());
        shared.duration = self.current.as_ref().and_then(|playing| playing.duration);
        shared.loading = self.loading.is_some();
        #[cfg(windows)]
        {
            shared.has_audio = self.current.is_some();
        }
        shared.playing = self
            .current
            .as_ref()
            .is_some_and(|playing| !playing.sink.is_paused());
        shared.seeking = self.seeking.is_some();
        shared.fading = self.fading.is_some();
        shared.can_next = self.queue.next(self.options.repeat, false).is_some();
        drop(shared);
        if repaint {
            #[cfg(windows)]
            self.update_media_session();
            self.context.request_repaint();
        }
    }

    #[cfg(windows)]
    fn report_media_error(&self, error: &str) {
        self.report(format!(
            "{} {error}",
            self.lang.text(
                "Windows medya tuşları başlatılamadı.",
                "Windows media keys could not be enabled."
            )
        ));
    }

    #[cfg(windows)]
    fn update_media_session(&mut self) {
        if self.current.is_some()
            && let Some(window) = self.media_window.take()
        {
            let actions = self.sender.clone();
            let errors = self.sender.clone();
            match crate::windows_media::Session::start(
                window,
                move |key| {
                    let _ = actions.send(Message::Command(Command::MediaKey(key)));
                },
                move |error| {
                    let _ = errors.send(Message::MediaError(error));
                },
            ) {
                Ok(session) => self.media = Some(session),
                Err(error) => self.report_media_error(&error.to_string()),
            }
        }
        if let Some(media) = &mut self.media {
            let track = self
                .queue
                .current
                .and_then(|index| self.queue.ordered.get(index));
            let playing = self
                .current
                .as_ref()
                .map(|playing| !playing.sink.is_paused());
            let can_next = self.queue.next(self.options.repeat, false).is_some();
            media.update(track, playing, self.loading.is_some(), can_next);
        }
    }
}

fn set_paused(playing: &Playing, pause: bool) {
    if pause {
        playing.sink.pause();
    } else {
        playing.sink.play();
    }
}

fn fade_window(outgoing: Duration, incoming: Option<Duration>) -> Duration {
    let short_track_limit = |time: Duration| if time <= FADE { time / 2 } else { FADE };
    short_track_limit(outgoing).min(incoming.map_or(FADE, short_track_limit))
}

fn fade_levels(volume: f32, elapsed: Duration, duration: Duration) -> (f32, f32) {
    let progress = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
    (volume * (1.0 - progress), volume * progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Folder, Track};

    fn tracks() -> Arc<[TrackRef]> {
        let folder = Arc::new(Folder::Local("Test".into()));
        ["a.mp3", "b.mp3", "c.mp3"]
            .into_iter()
            .map(|name| {
                Arc::new(Track {
                    name: name.into(),
                    folder: "Test".into(),
                    source: folder.clone(),
                    parent: folder.clone(),
                    download_folders: Arc::from([]),
                    can_download: true,
                    location: Location::Local(name.into()),
                })
            })
            .collect()
    }

    #[test]
    fn repeat_one_keeps_automatic_target_and_repeat_all_wraps() {
        let mut queue = Queue::new(tracks(), Some(1), false);
        assert_eq!(queue.next(Repeat::One, true), Some(1));
        assert_eq!(queue.next(Repeat::One, false), Some(2));
        queue.current = Some(2);
        assert_eq!(queue.next(Repeat::Off, true), None);
        assert_eq!(queue.next(Repeat::All, true), Some(0));
        queue.current = Some(0);
        assert_eq!(queue.previous(Repeat::All), Some(2));
    }

    #[test]
    fn shuffle_keeps_the_selected_track_and_restores_original_order() {
        let mut queue = Queue::new(tracks(), Some(1), true);
        assert_eq!(queue.ordered[0].name, "b.mp3");
        queue.set_shuffle(false);
        assert_eq!(queue.current, Some(1));
        assert_eq!(queue.ordered[2].name, "c.mp3");
    }

    #[test]
    fn moving_an_upcoming_track_preserves_the_current_track_and_changes_next() {
        let mut queue = Queue::new(tracks(), Some(0), false);
        assert!(!queue.move_upcoming(0, 1));
        assert!(!queue.move_upcoming(2, 3));
        assert!(queue.move_upcoming(2, 1));
        assert_eq!(queue.ordered[queue.current.unwrap()].name, "a.mp3");
        assert_eq!(
            queue.ordered[queue.next(Repeat::Off, true).unwrap()].name,
            "c.mp3"
        );
        queue.set_shuffle(true);
        queue.set_shuffle(false);
        assert_eq!(queue.ordered[1].name, "c.mp3");
    }

    #[test]
    fn crossfade_uses_five_seconds_and_keeps_master_volume() {
        assert_eq!(
            fade_window(Duration::from_secs(18), Some(Duration::from_secs(11))),
            FADE
        );
        assert_eq!(fade_levels(0.8, Duration::ZERO, FADE), (0.8, 0.0));
        assert_eq!(fade_levels(0.8, FADE / 2, FADE), (0.4, 0.4));
        assert_eq!(fade_levels(0.8, FADE, FADE), (0.0, 0.8));
    }

    #[test]
    fn crossfade_mixes_both_tracks_and_can_be_disabled_midway() {
        let handle = tokio::runtime::Runtime::new().unwrap();
        let (sender, _) = mpsc::channel();
        let rate = 8_000_u32;
        let (mixer, mut output) = rodio::mixer::mixer(1, rate);
        let tone = |amplitude| {
            let sink = Arc::new(rodio::Sink::connect_new(&mixer));
            sink.pause();
            sink.append(rodio::buffer::SamplesBuffer::new(
                1,
                rate,
                vec![amplitude; (10 * rate) as usize],
            ));
            Playing {
                sink,
                duration: Some(Duration::from_secs(10)),
            }
        };
        let outgoing = tone(0.4);
        outgoing.sink.play();
        let mut worker = Worker {
            runtime: handle.handle().clone(),
            context: egui::Context::default(),
            sender,
            snapshot: Arc::new(Mutex::new(Snapshot::default())),
            queue: Queue::new(tracks(), Some(0), false),
            options: PlaybackOptions::default(),
            volume: 1.0,
            drive: None,
            lang: Language::En,
            #[cfg(windows)]
            media_window: None,
            #[cfg(windows)]
            media: None,
            stream: None,
            current: Some(outgoing),
            fading: None,
            loading: None,
            candidate: Some(Candidate {
                index: 1,
                state: CandidateState::Ready(tone(0.8)),
            }),
            seeking: None,
            ticket: 0,
        };
        assert!(
            output
                .by_ref()
                .take((5 * rate + 100) as usize)
                .last()
                .is_some()
        );
        assert!(worker.tick());
        assert_eq!(worker.queue.current, Some(1));
        let _ = output.by_ref().nth((rate * 5 / 2) as usize);
        worker.tick();
        let intermediate = output.by_ref().nth(100).unwrap();
        assert!(
            (intermediate - 0.6).abs() < 0.03,
            "mixed audio: {intermediate}"
        );
        worker.handle(Command::Options(PlaybackOptions {
            crossfade: false,
            ..worker.options
        }));
        assert!(worker.fading.is_none());
        let incoming = output.by_ref().nth(100).unwrap();
        assert!((incoming - 0.8).abs() < 0.01);
    }
}
