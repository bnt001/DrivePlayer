use crate::library::TrackRef;
use std::{
    io,
    sync::{Arc, mpsc},
};
use windows::{
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsButtonPressedEventArgs,
    },
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize,
            RoUninitialize,
        },
    },
    core::{HSTRING, Result, factory},
};

pub enum Key {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The media-controls thread initializes and releases WinRT on the same thread.
        unsafe { RoUninitialize() };
    }
}

struct MediaState {
    track: Option<TrackRef>,
    playing: Option<bool>,
    loading: bool,
    can_next: bool,
}

pub struct Session {
    send: mpsc::Sender<MediaState>,
}

impl Session {
    pub fn start(
        hwnd: usize,
        dispatch: impl Fn(Key) + Send + 'static,
        report: impl FnOnce(String) + Send + 'static,
    ) -> io::Result<Self> {
        let (send, receive) = mpsc::channel::<MediaState>();
        std::thread::Builder::new()
            .name("mix-windows-media".into())
            .spawn(move || {
                match Registration::new(hwnd, dispatch) {
                    Ok(mut registered) => {
                        while let Ok(state) = receive.recv() {
                            registered.update(
                                state.track.as_ref(),
                                state.playing,
                                state.loading,
                                state.can_next,
                            );
                        }
                    }
                    Err(error) => report(error.to_string()),
                }
            })?;
        Ok(Self { send })
    }

    pub fn update(
        &self,
        track: Option<&TrackRef>,
        playing: Option<bool>,
        loading: bool,
        can_next: bool,
    ) {
        let _ = self.send.send(MediaState {
            track: track.cloned(),
            playing,
            loading,
            can_next,
        });
    }
}

struct Registration {
    controls: SystemMediaTransportControls,
    handler: EventRegistrationToken,
    track: Option<TrackRef>,
    status: MediaPlaybackStatus,
    can_next: bool,
    enabled: bool,
    _apartment: Apartment,
}

impl Registration {
    fn new(hwnd: usize, dispatch: impl Fn(Key) + Send + 'static) -> Result<Self> {
        // SAFETY: The window belongs to this process and is managed on this thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let apartment = Apartment;
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as isize))? };
        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsNextEnabled(false)?;
        let handler = controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args {
                let command = match args.Button()? {
                    Button::Play => Some(Key::Play),
                    Button::Pause => Some(Key::Pause),
                    Button::Stop => Some(Key::Stop),
                    Button::Next => Some(Key::Next),
                    Button::Previous => Some(Key::Previous),
                    _ => None,
                };
                if let Some(command) = command {
                    dispatch(command);
                }
            }
            Ok(())
        }))?;
        Ok(Self {
            controls,
            handler,
            track: None,
            status: MediaPlaybackStatus::Closed,
            can_next: false,
            enabled: false,
            _apartment: apartment,
        })
    }

    pub fn update(
        &mut self,
        track: Option<&TrackRef>,
        playing: Option<bool>,
        loading: bool,
        can_next: bool,
    ) {
        let enabled = track.is_some();
        if enabled != self.enabled && self.controls.SetIsEnabled(enabled).is_ok() {
            self.enabled = enabled;
        }
        let same_track = match (&self.track, track) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        if !same_track && let Ok(display) = self.controls.DisplayUpdater() {
            let result = (|| -> Result<()> {
                display.ClearAll()?;
                if let Some(track) = track {
                    display.SetType(MediaPlaybackType::Music)?;
                    let properties = display.MusicProperties()?;
                    properties.SetTitle(&HSTRING::from(track.title()))?;
                    properties.SetAlbumTitle(&HSTRING::from(track.folder.as_ref()))?;
                }
                display.Update()
            })();
            if result.is_ok() {
                self.track = track.cloned();
            }
        }
        let status = match (playing, loading, track.is_some()) {
            (Some(true), _, _) => MediaPlaybackStatus::Playing,
            (Some(false), _, _) => MediaPlaybackStatus::Paused,
            (None, true, _) => MediaPlaybackStatus::Changing,
            (None, false, true) => MediaPlaybackStatus::Stopped,
            _ => MediaPlaybackStatus::Closed,
        };
        if status != self.status && self.controls.SetPlaybackStatus(status).is_ok() {
            self.status = status;
        }
        if can_next != self.can_next && self.controls.SetIsNextEnabled(can_next).is_ok() {
            self.can_next = can_next;
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.controls.SetIsEnabled(false);
        let _ = self.controls.RemoveButtonPressed(self.handler);
    }
}
