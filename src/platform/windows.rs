use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;

use super::Pixels;
use crate::geometry::{Point, Rect};
use slint::Rgba8Pixel;
use slint::winit_030::winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use slint::winit_030::winit::window::Window;
use windows::Win32::Foundation::{
    COLORREF, CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, HWND, LPARAM, POINT, RECT,
};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::Dialogs::{CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
use windows::Win32::UI::Shell::{OAIF_EXEC, OPENASINFO, SHOpenWithDialog};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow};
use windows::core::{BOOL, HSTRING, PCWSTR, Result as WinResult, w};

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Rect::from_edges(r.left, r.top, r.right, r.bottom)
    }
}

pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// `None` when another instance is already running.
pub fn single_instance() -> Option<InstanceGuard> {
    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\ScreenshooterSingleInstance")).ok()?;
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let guard = InstanceGuard(handle);
        (!exists).then_some(guard)
    }
}

pub fn cursor() -> Point {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    Point { x: p.x, y: p.y }
}

/// Visible bounds of the foreground window, without its shadow.
pub fn active_window() -> Option<Rect> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut r = RECT::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .ok()?;
        Some(r.into())
    }
}

unsafe extern "system" fn add_monitor(_: HMONITOR, _: HDC, rect: *mut RECT, out: LPARAM) -> BOOL {
    unsafe { (*(out.0 as *mut Vec<Rect>)).push((*rect).into()) };
    true.into()
}

pub fn monitors() -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add_monitor), LPARAM(&mut out as *mut Vec<Rect> as isize));
    }
    out
}

/// One image per monitor, all taken with a single blit.
pub fn capture(monitors: &[Rect]) -> Result<Vec<Pixels>, String> {
    let area = monitors.iter().fold(Rect::default(), |a, m| a.union(m));
    if area.is_empty() {
        return Err("No monitor found.".into());
    }
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let result = blit(screen, dc, area, monitors);
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        result.map_err(|e| format!("The screen could not be captured: {e}"))
    }
}

unsafe fn blit(screen: HDC, dc: HDC, area: Rect, monitors: &[Rect]) -> WinResult<Vec<Pixels>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: area.w,
            biHeight: -area.h, // negative: top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let previous = SelectObject(dc, bitmap.into());
        let copied = BitBlt(dc, 0, 0, area.w, area.h, Some(screen), area.x, area.y, SRCCOPY);
        let images = copied.map(|()| {
            let _ = GdiFlush();
            let all = std::slice::from_raw_parts(bits as *const [u8; 4], area.w as usize * area.h as usize);
            monitors.iter().map(|m| cut_out(all, area, *m)).collect()
        });
        SelectObject(dc, previous);
        let _ = DeleteObject(bitmap.into());
        images
    }
}

fn cut_out(bgrx: &[[u8; 4]], area: Rect, monitor: Rect) -> Pixels {
    let (width, height) = (monitor.w as usize, monitor.h as usize);
    let mut image = Pixels::new(width as u32, height as u32);
    let left = (monitor.x - area.x) as usize;
    let top = (monitor.y - area.y) as usize;
    let source_rows = bgrx.chunks_exact(area.w as usize).skip(top);
    for (row, source) in image.make_mut_slice().chunks_exact_mut(width).zip(source_rows) {
        for (pixel, s) in row.iter_mut().zip(&source[left..left + width]) {
            *pixel = Rgba8Pixel { r: s[2], g: s[1], b: s[0], a: 255 };
        }
    }
    image
}

pub fn snipping_tool_uses_print_screen() -> bool {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Keyboard"),
            w!("PrintScreenKeyForSnippingEnabled"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager and the Settings app note which of these programs the user turned off.
const RUN_APPROVED: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const RUN_VALUE: PCWSTR = w!("Screenshooter");

/// Whether this copy of the program starts with Windows.
pub fn autostart() -> Option<bool> {
    let mut command = [0u16; 1024];
    let mut size = size_of_val(&command) as u32;
    let mut approved = [0u8; 12];
    let mut approved_size = size_of_val(&approved) as u32;
    let (found, noted) = unsafe {
        let command = Some(command.as_mut_ptr().cast());
        let approved = Some(approved.as_mut_ptr().cast());
        (
            RegGetValueW(HKEY_CURRENT_USER, RUN, RUN_VALUE, RRF_RT_REG_SZ, None, command, Some(&mut size)),
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_APPROVED,
                RUN_VALUE,
                RRF_RT_REG_BINARY,
                None,
                approved,
                Some(&mut approved_size),
            ),
        )
    };
    let ours = autostart_command().is_ok_and(|c| found.is_ok() && command.starts_with(&c));
    // An odd first byte means turned off
    Some(ours && !(noted.is_ok() && approved[0] % 2 == 1))
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let failed = |e: windows::core::Error| format!("Starting with Windows could not be changed: {e}");
    let delete = |key| match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, RUN_VALUE) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        status => status.ok().map_err(failed),
    };
    if !on {
        return delete(RUN);
    }
    let command = autostart_command()?;
    let size = size_of_val(&command[..]) as u32;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, RUN_VALUE, REG_SZ.0, Some(command.as_ptr().cast()), size) }
        .ok()
        .map_err(failed)?;
    delete(RUN_APPROVED)
}

/// The quoted path of this program, ending with a zero.
fn autostart_command() -> Result<Vec<u16>, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let quote = u16::from(b'"');
    Ok([quote].into_iter().chain(program.as_os_str().encode_wide()).chain([quote, 0]).collect())
}

/// Blocks until everything drawn so far is on its way to the screen.
pub fn wait_for_compositor() {
    unsafe {
        let _ = DwmFlush();
    }
}

/// Lets another process come to the front, as the "Open with" dialog is one on
/// Windows 10 and later. Only works while this process is in front itself.
pub fn allow_foreground() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Lets the user choose a program for the file. `false` if they cancelled.
pub fn open_with(file: &Path) -> Result<bool, String> {
    let file = HSTRING::from(file);
    let info = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
    let result = unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = SHOpenWithDialog(None, &info);
        if com.is_ok() {
            CoUninitialize();
        }
        result
    };
    match result {
        Ok(()) => Ok(true),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
        Err(e) => Err(format!("The screenshot could not be opened: {e}")),
    }
}

/// Lets the user choose any colour. The dialog stays above the owner and blocks it.
pub fn choose_color(owner: WindowId, [r, g, b]: [u8; 3]) -> Option<[u8; 3]> {
    /// The dialog's "Custom colors", kept until the program ends.
    static CUSTOM: Mutex<[COLORREF; 16]> = Mutex::new([COLORREF(0xff_ffff); 16]);

    let mut custom = CUSTOM.lock().unwrap_or_else(|e| e.into_inner());
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: HWND(owner.0 as *mut c_void),
        rgbResult: COLORREF(u32::from_le_bytes([r, g, b, 0])),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_ANYCOLOR | CC_FULLOPEN | CC_RGBINIT,
        ..Default::default()
    };
    let chosen = unsafe { ChooseColorW(&mut dialog) }.as_bool();
    let [r, g, b, _] = dialog.rgbResult.0.to_le_bytes();
    chosen.then_some([r, g, b])
}

/// A window handle that can be given to another thread.
#[derive(Clone, Copy)]
pub struct WindowId(isize);

impl WindowId {
    pub fn new(window: &Window) -> Option<Self> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(Self(h.hwnd.get())),
            _ => None,
        }
    }
}

impl HasWindowHandle for WindowId {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = Win32WindowHandle::new(NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?);
        // Windows checks window handles, so an outdated one only makes calls fail
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for WindowId {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

pub struct OverlayWindow(HWND);

impl OverlayWindow {
    pub fn new(window: &Window) -> Result<Self, String> {
        let id = WindowId::new(window).ok_or("The overlay has no native window.")?;
        let overlay = Self(HWND(id.0 as *mut c_void));
        overlay.set(DWMWA_TRANSITIONS_FORCEDISABLED, 1);
        overlay.set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0);
        Ok(overlay)
    }

    /// A cloaked window is drawn but not displayed.
    pub fn cloak(&self, on: bool) {
        self.set(DWMWA_CLOAK, on.into());
    }

    pub fn id(&self) -> WindowId {
        WindowId(self.0.0 as isize)
    }

    fn set(&self, attribute: DWMWINDOWATTRIBUTE, value: i32) {
        // Attributes unknown to older Windows versions fail, which is harmless
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.0,
                attribute,
                &value as *const i32 as *const c_void,
                size_of::<i32>() as u32,
            );
        }
    }
}
