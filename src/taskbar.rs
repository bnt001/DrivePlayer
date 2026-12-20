use crate::{
    language::Language,
    player::{Command, Snapshot},
    windows_media::Key,
};
use eframe::egui::Context;
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Shell::{
                DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS,
                THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON,
                TaskbarList,
            },
            WindowsAndMessaging::{
                GetSystemMetrics, HICON, IMAGE_ICON, LR_SHARED, LoadImageW, RegisterWindowMessageW,
                SM_CXSMICON, SM_CYSMICON, WM_COMMAND, WM_NCDESTROY,
            },
        },
    },
    core::{Error, PCWSTR, Result, w},
};

const SUBCLASS_ID: usize = 1;
const PREVIOUS: u16 = 0xD101;
const PLAY_PAUSE: u16 = 0xD102;
const NEXT: u16 = 0xD103;
const RETRY_DELAY: Duration = Duration::from_millis(250);
const MAX_ATTEMPTS: u8 = 4;

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Preview is used on the window thread that initialized COM.
        unsafe { CoUninitialize() };
    }
}

struct Hooks {
    context: Context,
    taskbar_created: u32,
    recreate: Cell<bool>,
    attached: Cell<bool>,
    dispatch: Box<dyn Fn(Command)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ButtonState {
    has_track: bool,
    pause: bool,
    can_next: bool,
    language: Language,
}

impl ButtonState {
    fn buttons(self, [previous, play, pause, next]: [HICON; 4]) -> [THUMBBUTTON; 3] {
        let lang = self.language;
        let (play_pause_icon, play_pause_tip) = if self.pause {
            (pause, lang.text("Duraklat", "Pause"))
        } else {
            (play, lang.text("Oynat", "Play"))
        };
        [
            button(
                PREVIOUS,
                previous,
                lang.text("Önceki parça", "Previous track"),
                self.has_track,
            ),
            button(PLAY_PAUSE, play_pause_icon, play_pause_tip, self.has_track),
            button(
                NEXT,
                next,
                lang.text("Sonraki parça", "Next track"),
                self.can_next,
            ),
        ]
    }
}

fn button(id: u16, icon: HICON, tooltip: &str, enabled: bool) -> THUMBBUTTON {
    let mut tip = [0; 260];
    for (slot, unit) in tip.iter_mut().take(259).zip(tooltip.encode_utf16()) {
        *slot = unit;
    }
    THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id.into(),
        iBitmap: 0,
        hIcon: icon,
        szTip: tip,
        dwFlags: if enabled { THBF_ENABLED } else { THBF_DISABLED },
    }
}

pub struct Preview {
    window: HWND,
    hooks: Rc<Hooks>,
    icons: [HICON; 4],
    shell: Option<ITaskbarList3>,
    applied: Option<ButtonState>,
    attempts: u8,
    retry_after: Option<Instant>,
    _apartment: Apartment,
}

impl Preview {
    pub fn attach(
        window: usize,
        context: Context,
        dispatch: impl Fn(Command) + 'static,
    ) -> Result<Self> {
        // SAFETY: The handle comes from this app's window, on its owning thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let apartment = Apartment;
            let module = HINSTANCE(GetModuleHandleW(None)?.0);
            let width = GetSystemMetrics(SM_CXSMICON);
            let height = GetSystemMetrics(SM_CYSMICON);
            let icon = |id: usize| {
                LoadImageW(
                    module,
                    PCWSTR(id as *const u16),
                    IMAGE_ICON,
                    width,
                    height,
                    LR_SHARED,
                )
                .map(|handle| HICON(handle.0))
            };
            let icons = [icon(10)?, icon(11)?, icon(12)?, icon(13)?];
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
            if taskbar_created == 0 {
                return Err(Error::from_win32());
            }
            let hooks = Rc::new(Hooks {
                context,
                taskbar_created,
                recreate: Cell::new(false),
                attached: Cell::new(true),
                dispatch: Box::new(dispatch),
            });
            let window = HWND(window as isize);
            if !SetWindowSubclass(
                window,
                Some(window_proc),
                SUBCLASS_ID,
                Rc::as_ptr(&hooks) as usize,
            )
            .as_bool()
            {
                return Err(Error::from_win32());
            }
            Ok(Self {
                window,
                hooks,
                icons,
                shell: None,
                applied: None,
                attempts: 0,
                retry_after: None,
                _apartment: apartment,
            })
        }
    }

    pub fn sync(&mut self, playback: &Snapshot, language: Language) {
        if !self.hooks.attached.get() {
            return;
        }
        if self.hooks.recreate.replace(false) {
            self.shell = None;
            self.applied = None;
            self.attempts = 0;
            self.retry_after = None;
        }
        let state = ButtonState {
            has_track: playback.current.is_some(),
            pause: playback.playing || playback.loading,
            can_next: playback.can_next,
            language,
        };
        if self.applied == Some(state) || self.attempts == MAX_ATTEMPTS {
            return;
        }
        let now = Instant::now();
        if let Some(deadline) = self.retry_after
            && deadline > now
        {
            self.hooks.context.request_repaint_after(deadline - now);
            return;
        }
        if self.publish_buttons(state).is_ok() {
            self.applied = Some(state);
            self.attempts = 0;
            self.retry_after = None;
        } else {
            self.shell = None;
            self.applied = None;
            self.attempts += 1;
            if self.attempts < MAX_ATTEMPTS {
                self.retry_after = Some(now + RETRY_DELAY);
                self.hooks.context.request_repaint_after(RETRY_DELAY);
            }
        }
    }

    fn publish_buttons(&mut self, state: ButtonState) -> Result<()> {
        let buttons = state.buttons(self.icons);
        // SAFETY: The window, COM interface and icon handles belong to the current GUI thread.
        unsafe {
            if self.shell.is_none() {
                let shell: ITaskbarList3 =
                    CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
                shell.HrInit()?;
                self.shell = Some(shell);
            }
            let shell = self.shell.as_ref().unwrap();
            if self.applied.is_some() {
                shell.ThumbBarUpdateButtons(self.window, &buttons)
            } else {
                shell
                    .ThumbBarAddButtons(self.window, &buttons)
                    .or_else(|_| shell.ThumbBarUpdateButtons(self.window, &buttons))
            }
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        if self.hooks.attached.replace(false) {
            // SAFETY: The callback is detached before its Rc is dropped.
            unsafe { RemoveWindowSubclass(self.window, Some(window_proc), SUBCLASS_ID) };
        }
    }
}

fn command_for_click(wparam: usize) -> Option<Command> {
    if ((wparam >> 16) & 0xffff) != THBN_CLICKED as usize {
        return None;
    }
    match wparam as u16 {
        PREVIOUS => Some(Command::MediaKey(Key::Previous)),
        PLAY_PAUSE => Some(Command::PlayPause),
        NEXT => Some(Command::Next),
        _ => None,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: attach keeps this Rc alive for the lifetime of the window subclass.
    let hooks = unsafe { &*(data as *const Hooks) };
    if message == WM_NCDESTROY {
        hooks.attached.set(false);
        unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), subclass_id) };
    } else if message == hooks.taskbar_created {
        hooks.recreate.set(true);
        hooks.context.request_repaint();
    } else if message == WM_COMMAND
        && let Some(command) = command_for_click(wparam.0)
    {
        (hooks.dispatch)(command);
        return LRESULT(0);
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_only_thumbnail_commands() {
        let click = |id| (THBN_CLICKED as usize) << 16 | id as usize;
        assert!(matches!(
            command_for_click(click(PREVIOUS)),
            Some(Command::MediaKey(Key::Previous))
        ));
        assert!(matches!(
            command_for_click(click(PLAY_PAUSE)),
            Some(Command::PlayPause)
        ));
        assert!(matches!(
            command_for_click(click(NEXT)),
            Some(Command::Next)
        ));
        assert!(command_for_click(PREVIOUS.into()).is_none());
        assert!(command_for_click(click(0)).is_none());
    }
}
