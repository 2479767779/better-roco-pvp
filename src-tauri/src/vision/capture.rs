use image::{DynamicImage, RgbImage};
use std::path::Path;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsIconic,
    IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
};

#[derive(Debug, Clone, Copy)]
pub struct CaptureRect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

pub fn load_image_rgb(path: &Path) -> Result<RgbImage, String> {
    let img: DynamicImage =
        image::open(path).map_err(|e| format!("Failed to open image {}: {e}", path.display()))?;
    Ok(img.to_rgb8())
}

struct EnumState {
    keywords: Vec<String>,
    found: Option<CaptureRect>,
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumState);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return BOOL(1);
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let read = GetWindowTextW(hwnd, &mut buf);
    if read <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buf[..read as usize]).to_lowercase();
    if state
        .keywords
        .iter()
        .any(|kw| title.contains(&kw.to_lowercase()))
    {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            if w >= 640 && h >= 360 {
                state.found = Some(CaptureRect {
                    left: rect.left,
                    top: rect.top,
                    width: w,
                    height: h,
                });
                return BOOL(0);
            }
        }
    }
    BOOL(1)
}

pub fn find_game_window_rect(keywords: &[&str]) -> Option<CaptureRect> {
    let mut state = EnumState {
        keywords: keywords.iter().map(|s| s.to_string()).collect(),
        found: None,
    };
    unsafe {
        let ptr = &mut state as *mut EnumState as isize;
        let _ = EnumWindows(Some(enum_windows_cb), LPARAM(ptr));
    }
    state.found
}

pub fn capture_screen_rgb(keywords: &[&str]) -> Result<(RgbImage, Option<CaptureRect>, String), String> {
    let game_rect = find_game_window_rect(keywords);
    let (rect, label) = if let Some(r) = game_rect {
        (r, format!("游戏窗口 ({}x{})", r.width, r.height))
    } else {
        let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        let r = CaptureRect {
            left: 0,
            top: 0,
            width: w.max(640),
            height: h.max(360),
        };
        (r, format!("主屏幕 ({}x{})", r.width, r.height))
    };

    let img = capture_rect_bitblt(rect)?;
    Ok((img, game_rect, label))
}

fn capture_rect_bitblt(rect: CaptureRect) -> Result<RgbImage, String> {
    let w = rect.width;
    let h = rect.height;
    if w <= 0 || h <= 0 {
        return Err("Invalid capture dimensions".to_string());
    }

    unsafe {
        let hdc_screen = GetDC(HWND::default());
        if hdc_screen.is_invalid() {
            return Err("GetDC failed".to_string());
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_invalid() {
            ReleaseDC(HWND::default(), hdc_screen);
            return Err("CreateCompatibleDC failed".to_string());
        }
        let hbitmap = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbitmap.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(HWND::default(), hdc_screen);
            return Err("CreateCompatibleBitmap failed".to_string());
        }

        let old = SelectObject(hdc_mem, hbitmap);
        let blt_ok = BitBlt(
            hdc_mem,
            0,
            0,
            w,
            h,
            hdc_screen,
            rect.left,
            rect.top,
            SRCCOPY,
        )
        .is_ok();

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let lines = if blt_ok {
            GetDIBits(
                hdc_mem,
                hbitmap,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbitmap);
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(HWND::default(), hdc_screen);

        if !blt_ok || lines == 0 {
            return Err("BitBlt / GetDIBits capture failed".to_string());
        }

        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for chunk in bgra.chunks_exact(4) {
            rgb.push(chunk[2]); // R
            rgb.push(chunk[1]); // G
            rgb.push(chunk[0]); // B
        }
        RgbImage::from_raw(w as u32, h as u32, rgb)
            .ok_or_else(|| "Failed to build RgbImage from capture".to_string())
    }
}
