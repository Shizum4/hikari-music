
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Entity, Global, Subscription, Task, WindowId};
use i18n::t;
use state::{PlaybackState, Sonora};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HGDIOBJ,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Controls::{
    HIMAGELIST, ILC_COLOR32, ImageList_Create, ImageList_Destroy, ImageList_ReplaceIcon,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_BITMAP, THB_FLAGS,
    THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON, ICONINFO, RegisterWindowMessageW,
    SM_CXSMICON, WM_COMMAND,
};
use windows::core::{BOOL, w};

const PREVIOUS: u32 = 1;
const TOGGLE: u32 = 2;
const NEXT: u32 = 3;

const THBN_CLICKED: u32 = 0x1800;

const SUBCLASS: usize = 0x736f_6e6f;

const GLYPHS: [&str; 4] = ["skip-back", "play-filled", "pause-filled", "skip-forward"];
const BACK: usize = 0;
const PLAY: usize = 1;
const PAUSE: usize = 2;
const FORWARD: usize = 3;

const ON_DARK: &str = "#ffffff";
const ON_LIGHT: &str = "#1a1a1a";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Previous,
    Toggle,
    Next,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    previous: String,
    toggle: String,
    next: String,
    playing: bool,
    idle: bool,
    look: Look,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Look {
    pack: &'static str,
    light: bool,
    size: i32,
}

struct Installed {
    window: WindowId,
    _bar: Entity<ThumbBar>,
    _closed: Subscription,
}

impl Global for Installed {}

pub fn install(window: WindowId, hwnd: *mut c_void, cx: &mut App) -> bool {
    if let Some(installed) = cx.try_global::<Installed>()
        && installed.window == window
    {
        return true;
    }

    let (sender, receiver) = mpsc::unbounded_channel();
    let Some(bar) = Bar::new(HWND(hwnd), sender) else {
        return false;
    };
    let entity = cx.new(|cx| ThumbBar::new(bar, receiver, cx));
    let closed = cx.on_window_closed(move |cx, closed| {
        if closed != window {
            return;
        }
        let ours = cx
            .try_global::<Installed>()
            .is_some_and(|installed| installed.window == window);
        if ours {
            log::debug!("thumbbar: the window closed, taking the toolbar down");
            cx.remove_global::<Installed>();
        }
    });
    cx.set_global(Installed {
        window,
        _bar: entity,
        _closed: closed,
    });
    true
}

pub struct ThumbBar {
    bar: Bar,
    shown: Shown,
    _events: Task<()>,
}

impl ThumbBar {
    fn new(mut bar: Bar, mut receiver: UnboundedReceiver<Event>, cx: &mut Context<Self>) -> Self {
        let _events = cx.spawn(async move |this, cx| {
            while let Some(event) = receiver.recv().await {
                if this.upgrade().is_none() {
                    break;
                }
                cx.update(|cx| {
                    let playback = Sonora::global(cx).playback.clone();
                    playback.update(cx, |playback, cx| match event {
                        Event::Previous => playback.previous(cx),
                        Event::Toggle => playback.toggle_play(cx),
                        Event::Next => playback.next(cx),
                    });
                });
            }
        });

        let playback = Sonora::global(cx).playback.clone();
        cx.observe(&playback, |this, _, cx| this.publish(cx))
            .detach();
        let settings = Sonora::global(cx).settings.clone();
        cx.observe(&settings, |this, _, cx| this.publish(cx))
            .detach();

        let shown = shown(cx);
        bar.show(&shown);
        Self {
            bar,
            shown,
            _events,
        }
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let shown = shown(cx);
        if shown == self.shown {
            return;
        }
        self.bar.show(&shown);
        self.shown = shown;
    }
}

pub struct Bar {
    shared: Rc<RefCell<Shared>>,
    hwnd: HWND,
}

impl Bar {
    fn new(hwnd: HWND, sender: UnboundedSender<Event>) -> Option<Self> {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

        let taskbar: ITaskbarList3 =
            match unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) } {
                Ok(taskbar) => taskbar,
                Err(error) => {
                    log::warn!("thumbbar: cannot reach the taskbar: {error:#}");
                    return None;
                }
            };
        if let Err(error) = unsafe { taskbar.HrInit() } {
            log::warn!("thumbbar: cannot start the taskbar list: {error:#}");
            return None;
        }

        let created = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
        let shared = Rc::new(RefCell::new(Shared {
            taskbar,
            hwnd,
            buttons: buttons(),
            shown: None,
            images: None,
            look: None,
            created,
            added: false,
            sender,
        }));

        let refdata = Rc::into_raw(shared.clone()) as usize;
        let hooked = unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, refdata) };
        if !hooked.as_bool() {
            drop(unsafe { Rc::from_raw(refdata as *const RefCell<Shared>) });
            log::warn!("thumbbar: cannot listen for taskbar button clicks");
            return None;
        }

        log::debug!("thumbbar: watching {hwnd:?} for taskbar message {created}");
        Some(Self { shared, hwnd })
    }

    fn show(&mut self, shown: &Shown) {
        let mut shared = self.shared.borrow_mut();
        shared.dress(shown);
        shared.push();
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        let _ = unsafe { RemoveWindowSubclass(self.hwnd, Some(subclass), SUBCLASS) };
        let refdata = Rc::as_ptr(&self.shared);
        drop(unsafe { Rc::from_raw(refdata) });
        self.shared.borrow_mut().clear();
    }
}

struct Shared {
    taskbar: ITaskbarList3,
    hwnd: HWND,
    buttons: [THUMBBUTTON; 3],
    shown: Option<Shown>,
    images: Option<HIMAGELIST>,
    look: Option<Look>,
    created: u32,
    added: bool,
    sender: UnboundedSender<Event>,
}

impl Shared {
    fn dress(&mut self, shown: &Shown) {
        if self.look != Some(shown.look) {
            self.redraw(shown.look);
        }
        self.shown = Some(shown.clone());

        let toggle = match shown.playing {
            true => PAUSE,
            false => PLAY,
        };
        let glyphs = [BACK, toggle, FORWARD];
        let tips = [&shown.previous, &shown.toggle, &shown.next];
        let flags = match shown.idle {
            true => THBF_DISABLED,
            false => THBF_ENABLED,
        };

        for (at, button) in self.buttons.iter_mut().enumerate() {
            button.dwFlags = flags;
            button.iBitmap = glyphs[at] as u32;
            tip(button, tips[at]);
        }
    }

    fn push(&mut self) {
        let outcome = match self.added {
            false => unsafe { self.taskbar.ThumbBarAddButtons(self.hwnd, &self.buttons) },
            true => unsafe { self.taskbar.ThumbBarUpdateButtons(self.hwnd, &self.buttons) },
        };
        match outcome {
            Ok(()) if self.added => {}
            Ok(()) => {
                log::debug!("thumbbar: buttons are on the taskbar");
                self.added = true;
            }
            Err(error) if self.added => {
                log::warn!("thumbbar: cannot update the taskbar buttons: {error:#}");
            }
            Err(error) => {
                log::debug!("thumbbar: the taskbar button is not ready yet: {error:#}");
            }
        }
    }

    fn redraw(&mut self, look: Look) {
        let drawn: Vec<HICON> = GLYPHS.iter().filter_map(|name| glyph(name, look)).collect();
        let full = drawn.len() == GLYPHS.len();
        let images = match full {
            true => list(&drawn, look.size),
            false => None,
        };
        for icon in drawn {
            let _ = unsafe { DestroyIcon(icon) };
        }

        let Some(images) = images else {
            log::warn!("thumbbar: cannot draw the taskbar button glyphs");
            return;
        };
        if let Err(error) = unsafe { self.taskbar.ThumbBarSetImageList(self.hwnd, images) } {
            match self.added {
                true => log::warn!("thumbbar: cannot hand over the button glyphs: {error:#}"),
                false => log::debug!("thumbbar: no taskbar button for the glyphs yet: {error:#}"),
            }
            let _ = unsafe { ImageList_Destroy(Some(images)) };
            return;
        }

        log::debug!("thumbbar: drew {} glyphs at {}px", GLYPHS.len(), look.size);
        self.clear();
        self.images = Some(images);
        self.look = Some(look);
    }

    fn arrived(&mut self) {
        self.added = false;
        self.look = None;
        if let Some(shown) = self.shown.clone() {
            self.dress(&shown);
        }
        self.push();
    }

    fn clear(&mut self) {
        if let Some(images) = self.images.take() {
            let _ = unsafe { ImageList_Destroy(Some(images)) };
        }
        self.look = None;
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    refdata: usize,
) -> LRESULT {
    let shared = unsafe { &*(refdata as *const RefCell<Shared>) };

    if let Ok(mut shared) = shared.try_borrow_mut() {
        if message == shared.created {
            log::debug!("thumbbar: the shell created the taskbar button");
            shared.arrived();
        } else if message == WM_COMMAND && (wparam.0 as u32 >> 16) == THBN_CLICKED {
            let event = match wparam.0 as u32 & 0xffff {
                PREVIOUS => Some(Event::Previous),
                TOGGLE => Some(Event::Toggle),
                NEXT => Some(Event::Next),
                _ => None,
            };
            if let Some(event) = event {
                shared.sender.send(event).ok();
                return LRESULT(0);
            }
        }
    }

    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn buttons() -> [THUMBBUTTON; 3] {
    [PREVIOUS, TOGGLE, NEXT].map(|id| THUMBBUTTON {
        dwMask: THB_BITMAP | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        dwFlags: THBF_ENABLED,
        ..Default::default()
    })
}

fn tip(button: &mut THUMBBUTTON, text: &str) {
    let room = button.szTip.len() - 1;
    let mut written = text.encode_utf16().take(room);
    button.szTip.fill(0);
    for slot in button.szTip.iter_mut() {
        match written.next() {
            Some(unit) => *slot = unit,
            None => break,
        }
    }
}

fn glyph(name: &str, look: Look) -> Option<HICON> {
    let bytes = icons::asset(&icons::path(name))?;
    let colour = match look.light {
        true => ON_LIGHT,
        false => ON_DARK,
    };
    let source = std::str::from_utf8(bytes)
        .ok()?
        .replace("currentColor", colour);

    let tree = resvg::usvg::Tree::from_str(&source, &resvg::usvg::Options::default()).ok()?;
    let size = look.size.max(1) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / tree.size().width().max(1.0);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    icon(pixmap.data(), size)
}

fn list(icons: &[HICON], size: i32) -> Option<HIMAGELIST> {
    let images = unsafe { ImageList_Create(size, size, ILC_COLOR32, icons.len() as i32, 0) };
    if images.0 == 0 {
        return None;
    }
    for icon in icons {
        if unsafe { ImageList_ReplaceIcon(images, -1, *icon) } < 0 {
            let _ = unsafe { ImageList_Destroy(Some(images)) };
            return None;
        }
    }
    Some(images)
}

fn icon(rgba: &[u8], size: u32) -> Option<HICON> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits: *mut c_void = std::ptr::null_mut();
    let colour =
        unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        let _ = unsafe { DeleteObject(HGDIOBJ(colour.0)) };
        return None;
    }
    unsafe {
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), rgba.len());
        let (pixels, _) = pixels.as_chunks_mut::<4>();
        for (out, pixel) in pixels.iter_mut().zip(rgba.as_chunks::<4>().0) {
            *out = [pixel[2], pixel[1], pixel[0], pixel[3]];
        }
    }

    let mask = unsafe { CreateBitmap(size as i32, size as i32, 1, 1, None) };
    let info = ICONINFO {
        fIcon: BOOL(1),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: colour,
    };
    let drawn = unsafe { CreateIconIndirect(&info) }.ok();
    unsafe {
        let _ = DeleteObject(HGDIOBJ(colour.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
    }
    drawn
}

fn shown(cx: &App) -> Shown {
    let playback = Sonora::global(cx).playback.read(cx);
    let playing = matches!(
        playback.state(),
        PlaybackState::Playing | PlaybackState::Loading
    );
    Shown {
        previous: t!("player-previous").to_string(),
        toggle: match playing {
            true => t!("tray-pause"),
            false => t!("tray-play"),
        }
        .to_string(),
        next: t!("player-next").to_string(),
        playing,
        idle: playback.track().is_none(),
        look: look(),
    }
}

fn look() -> Look {
    Look {
        pack: icons::active().id,
        light: light_theme(),
        size: unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16),
    }
}

fn light_theme() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    read.is_ok() && value == 1
}
