use crate::language::Language;
use std::{
    io,
    mem::size_of,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
            NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::*,
    },
};

const TRAY_MESSAGE: u32 = WM_APP + 1;
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const SHOW: i32 = 1;
const EXIT: i32 = 2;

pub struct Tray {
    receiver_window: usize,
    state: Arc<State>,
}

struct State {
    lang: Language,
    main: usize,
    taskbar_created: u32,
    registered: AtomicBool,
    exiting: AtomicBool,
}

impl Tray {
    pub fn start(main: usize, lang: Language) -> io::Result<Self> {
        let state = Arc::new(State {
            lang,
            main,
            taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
            registered: AtomicBool::new(false),
            exiting: AtomicBool::new(false),
        });
        let thread_state = state.clone();
        let (ready, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("drive-player-tray".into())
            .spawn(move || run(thread_state, ready))?;
        let receiver_window = receiver
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| {
                io::Error::other(lang.text(
                    "Sistem tepsisi başlatılamadı.",
                    "The system tray could not be started.",
                ))
            })??;
        Ok(Self {
            receiver_window,
            state,
        })
    }

    pub fn can_hide(&self) -> bool {
        self.state.registered.load(Ordering::Acquire)
    }

    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.state.main as HWND, SW_HIDE);
        }
    }

    pub fn hidden(&self) -> bool {
        unsafe { IsWindowVisible(self.state.main as HWND) == 0 }
    }

    pub fn exiting(&self) -> bool {
        self.state.exiting.load(Ordering::Acquire)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.receiver_window as HWND, WM_CLOSE, 0, 0);
        }
    }
}

fn run(state: Arc<State>, ready: mpsc::SyncSender<io::Result<usize>>) {
    let name = wide(&format!("DrivePlayer.Tray.{:p}", Arc::as_ptr(&state)));
    // SAFETY: The window's State allocation lives until the message loop exits.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            let _ = ready.send(Err(io::Error::last_os_error()));
            return;
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            Arc::as_ptr(&state).cast(),
        );
        if window.is_null() {
            let _ = ready.send(Err(io::Error::last_os_error()));
        } else if !register_icon(window) {
            DestroyWindow(window);
            let _ = ready.send(Err(io::Error::other(state.lang.text(
                "Windows sistem tepsisi simgeyi kabul etmedi.",
                "Windows did not accept the system tray icon.",
            ))));
        } else {
            state.registered.store(true, Ordering::Release);
            if ready.send(Ok(window as usize)).is_ok() {
                let mut message = MSG::default();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if IsWindow(window) != 0 {
                DestroyWindow(window);
            }
            state.registered.store(false, Ordering::Release);
        }
        UnregisterClassW(name.as_ptr(), instance);
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: WM_NCCREATE provides the State pointer passed by this process.
    unsafe {
        if msg == WM_NCCREATE {
            let info = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, info.lpCreateParams as isize);
        }
        let Some(state) = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref()
        else {
            return DefWindowProcW(window, msg, wparam, lparam);
        };
        match msg {
            TRAY_MESSAGE => {
                match lparam as u32 & 0xffff {
                    NIN_SELECT | NIN_KEYSELECT | WM_LBUTTONUP | WM_LBUTTONDBLCLK => show(state),
                    WM_CONTEXTMENU | WM_RBUTTONUP => match menu(window, state.lang) {
                        SHOW => show(state),
                        EXIT => {
                            state.exiting.store(true, Ordering::Release);
                            show(state);
                            PostMessageW(state.main as HWND, WM_CLOSE, 0, 0);
                        }
                        _ => {}
                    },
                    _ => {}
                }
                0
            }
            WM_CLOSE => {
                DestroyWindow(window);
                0
            }
            WM_DESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &icon_data(window));
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                PostQuitMessage(0);
                0
            }
            restart if restart != 0 && restart == state.taskbar_created => {
                let registered = register_icon(window);
                state.registered.store(registered, Ordering::Release);
                if !registered {
                    show(state);
                }
                0
            }
            _ => DefWindowProcW(window, msg, wparam, lparam),
        }
    }
}

fn show(state: &State) {
    unsafe {
        ShowWindowAsync(state.main as HWND, SW_RESTORE);
        SetForegroundWindow(state.main as HWND);
    }
}

fn menu(window: HWND, lang: Language) -> i32 {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        AppendMenuW(
            menu,
            MF_STRING,
            SHOW as usize,
            wide(lang.text("Drive Player’ı aç", "Open Drive Player")).as_ptr(),
        );
        AppendMenuW(
            menu,
            MF_STRING,
            EXIT as usize,
            wide(lang.text("Çıkış", "Quit")).as_ptr(),
        );
        let mut point = POINT::default();
        let result = if GetCursorPos(&mut point) != 0 {
            SetForegroundWindow(window);
            let command = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                0,
                window,
                std::ptr::null(),
            );
            PostMessageW(window, WM_NULL, 0, 0);
            command
        } else {
            0
        };
        DestroyMenu(menu);
        result
    }
}

fn register_icon(window: HWND) -> bool {
    let mut icon = icon_data(window);
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &icon) == 0 {
            return false;
        }
        icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &icon);
    }
    true
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    let mut icon = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: TRAY_MESSAGE,
        hIcon: unsafe {
            let icon = LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance(1),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            );
            if icon.is_null() {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                icon
            }
        },
        ..Default::default()
    };
    let title = wide(crate::APP_NAME);
    icon.szTip[..title.len()].copy_from_slice(&title);
    icon
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
