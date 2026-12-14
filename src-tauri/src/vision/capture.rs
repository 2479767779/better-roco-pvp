use image::{DynamicImage, RgbImage};
use std::path::Path;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetSystemMetrics, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetWindowDisplayAffinity,
    SM_CXSCREEN, SM_CYSCREEN, WDA_EXCLUDEFROMCAPTURE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone)]
pub struct DetectedWindow {
    pub rect: CaptureRect,
    pub title: String,
}

pub fn load_image_rgb(path: &Path) -> Result<RgbImage, String> {
    let img: DynamicImage =
        image::open(path).map_err(|e| format!("Failed to open image {}: {e}", path.display()))?;
    Ok(img.to_rgb8())
}

/// Excludes a window (by raw HWND integer value) from screen capture APIs like BitBlt,
/// preventing our transparent HUD overlay from occluding OCR reads of the game underneath.
pub fn exclude_hwnd_from_capture(hwnd_val: isize) {
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
    }
}

const EXCLUDED_WINDOW_TERMS: [&str; 24] = [
    "better roco",
    "better-roco",
    ".exe",
    "\\src-tauri\\",
    "world of luokewangguo",
    "console",
    "terminal",
    "chrome",
    "edge",
    "firefox",
    "browser",
    "wiki",
    "百科",
    "showdown",
    "bilibili",
    "哔哩哔哩",
    "antigravity",
    "visual studio",
    "code",
    "github",
    "explorer",
    "powershell",
    "cmd",
    "wegame",
];

struct EnumState {
    keywords: Vec<String>,
    self_pid: u32,
    best_score: i32,
    found: Option<DetectedWindow>,
}

fn title_match_priority(title_lower: &str, keywords: &[String]) -> i32 {
    if title_lower.contains("洛克王国：世界") || title_lower.contains("洛克王国: 世界") {
        return 100;
    }
    if title_lower.contains("洛克王国") {
        return 80;
    }
    if keywords
        .iter()
        .any(|kw| title_lower.contains(&kw.to_lowercase()))
    {
        return 40;
    }
    0
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumState);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }

    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == state.self_pid {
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
    let raw_title = String::from_utf16_lossy(&buf[..read as usize]);
    let title_lower = raw_title.to_lowercase();

    if EXCLUDED_WINDOW_TERMS
        .iter()
        .any(|term| title_lower.contains(term))
    {
        return BOOL(1);
    }

    let score = title_match_priority(&title_lower, &state.keywords);
    if score > state.best_score {
        let mut crect = RECT::default();
        let mut pt = POINT { x: 0, y: 0 };
        if GetClientRect(hwnd, &mut crect).is_ok()
            && ClientToScreen(hwnd, &mut pt).as_bool()
            && crect.right >= 640
            && crect.bottom >= 360
        {
            state.best_score = score;
            state.found = Some(DetectedWindow {
                rect: CaptureRect {
                    left: pt.x,
                    top: pt.y,
                    width: crect.right,
                    height: crect.bottom,
                },
                title: raw_title,
            });
            if score >= 100 {
                return BOOL(0);
            }
            return BOOL(1);
        }

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            if w >= 640 && h >= 360 {
                state.best_score = score;
                state.found = Some(DetectedWindow {
                    rect: CaptureRect {
                        left: rect.left,
                        top: rect.top,
                        width: w,
                        height: h,
                    },
                    title: raw_title,
                });
                if score >= 100 {
                    return BOOL(0);
                }
            }
        }
    }
    BOOL(1)
}

pub fn find_game_window(keywords: &[&str]) -> Option<DetectedWindow> {
    let mut state = EnumState {
        keywords: keywords.iter().map(|s| s.to_string()).collect(),
        self_pid: std::process::id(),
        best_score: 0,
        found: None,
    };
    unsafe {
        let ptr = &mut state as *mut EnumState as isize;
        let _ = EnumWindows(Some(enum_windows_cb), LPARAM(ptr));
    }
    state.found
}

pub fn find_game_window_rect(keywords: &[&str]) -> Option<CaptureRect> {
    find_game_window(keywords).map(|w| w.rect)
}

pub fn capture_screen_with_window(
    keywords: &[&str],
) -> Result<(RgbImage, Option<DetectedWindow>, String), String> {
    let detected = find_game_window(keywords);
    let (rect, label) = if let Some(w) = &detected {
        let r = w.rect;
        (r, format!("游戏窗口: {} ({}x{})", w.title, r.width, r.height))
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
    Ok((img, detected, label))
}

pub fn capture_screen_rgb(keywords: &[&str]) -> Result<(RgbImage, Option<CaptureRect>, String), String> {
    let (img, detected, label) = capture_screen_with_window(keywords)?;
    Ok((img, detected.map(|w| w.rect), label))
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

        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for (dst, src) in rgb.chunks_exact_mut(3).zip(bgra.chunks_exact(4)) {
            dst[0] = src[2]; // R
            dst[1] = src[1]; // G
            dst[2] = src[0]; // B
        }
        RgbImage::from_raw(w as u32, h as u32, rgb)
            .ok_or_else(|| "Failed to build RgbImage from capture".to_string())
    }
}
