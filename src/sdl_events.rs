//! Preserve SDL-webOS extension keys before rust-sdl2 converts its closed
//! Scancode enum. The TV keymap can leave their keycode at SDLK_UNKNOWN (zero).
use sdl2::{EventPump, event::Event, keyboard::Keycode, sys};
use std::mem::MaybeUninit;

pub const WEBOS_EXIT_KEYCODE: i32 = (1 << 30) | 505;
pub const WEBOS_HOME_KEYCODE: i32 = (1 << 30) | 384;
/// The remote's red button, which opens recent apps. The TV delivers it as keycode 486 (confirmed
/// in the Luma log on 2026-12-08); green is 487, yellow 488 and blue 489.
pub const WEBOS_RED_KEYCODE: i32 = 486;
/// The yellow button, which starts a random Live TV favourite from the LG-IPTV app.
pub const WEBOS_YELLOW_KEYCODE: i32 = 488;
/// The blue button, which lists the IPTV movies and episodes Luma opened.
pub const WEBOS_BLUE_KEYCODE: i32 = 489;
pub const WEBOS_GREEN_KEYCODE: i32 = 487;

/// The LG 43TU801C0SA (webOS 10, quarto) delivers its four colour keys as keysyms 2097169 to
/// 2097172 instead of 486 to 489. In the Luma log they arrive cycling 1, 2, 3, 4 in remote order
/// (red, green, yellow, blue), so they map to the codes the other TVs use.
pub fn tv_colour_keycode(sym: i32) -> Option<i32> {
    match sym {
        2_097_169 => Some(WEBOS_RED_KEYCODE),
        2_097_170 => Some(WEBOS_GREEN_KEYCODE),
        2_097_171 => Some(WEBOS_YELLOW_KEYCODE),
        2_097_172 => Some(WEBOS_BLUE_KEYCODE),
        _ => None,
    }
}

pub fn decode(mut raw: sys::SDL_Event, webos: bool) -> Event {
    // SAFETY: SDL always initializes the type tag; only keyboard variants have
    // a keysym. Read the scancode as its ABI integer, since native webOS values
    // are not valid discriminants of the host-generated sys::SDL_Scancode enum.
    unsafe {
        if raw.type_ == sys::SDL_EventType::SDL_KEYDOWN as u32
            || raw.type_ == sys::SDL_EventType::SDL_KEYUP as u32
        {
            let scancode = std::ptr::addr_of!(raw.key.keysym.scancode)
                .cast::<u32>()
                .read();
            if let Some(colour) = tv_colour_keycode(raw.key.keysym.sym).filter(|_| webos) {
                raw.key.keysym.sym = colour;
            }
            if webos && scancode == 384 {
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_AC_HOME;
                raw.key.keysym.sym = WEBOS_HOME_KEYCODE;
            } else if webos && scancode == 482 {
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_AC_BACK;
                raw.key.keysym.sym = i32::from(Keycode::AcBack);
            } else if webos && scancode == 505 {
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_ESCAPE;
                raw.key.keysym.sym = WEBOS_EXIT_KEYCODE;
            } else if webos && matches!(scancode, 484 | 485) {
                // Cursor show/hide are notifications, not another physical key
                // cancelling an in-progress Back hold.
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_UNKNOWN;
                raw.key.keysym.sym = 0;
            } else if !matches!(scancode, 0 | 4..=129 | 133..=164 | 176..=221 | 224..=231 | 257..=290 | 512)
            {
                // Do not probe Scancode::from_i32 here: rust-sdl2 transmutes
                // into the host enum before checking it and can abort on a TV
                // extension. These are SDL2's standard ABI discriminants.
                raw.key.keysym.scancode = sys::SDL_Scancode::SDL_SCANCODE_UNKNOWN;
            }
            if webos {
                // The TV keymap reports the arrows and OK as HID usage codes (79-82 and 40), not
                // SDL keycodes, so Luma's Keycode::Up and Keycode::Return arms never matched.
                // Map them to the SDL keycodes they stand for: (1 << 30) | scancode, and '\r'.
                raw.key.keysym.sym = match raw.key.keysym.sym {
                    79..=82 => (1 << 30) | raw.key.keysym.sym,
                    40 => 13,
                    other => other,
                };
            }
        }
    }
    Event::from_ll(raw)
}

pub fn poll(_pump: &mut EventPump, webos: bool) -> Option<Event> {
    let mut raw = MaybeUninit::uninit();
    // SAFETY: EventPump keeps SDL events initialized on this SDL thread. SDL
    // writes a complete event only when the call succeeds, just as poll_iter.
    unsafe { (sys::SDL_PollEvent(raw.as_mut_ptr()) == 1).then(|| decode(raw.assume_init(), webos)) }
}

pub fn wait(_pump: &mut EventPump, timeout: u32, webos: bool) -> Option<Event> {
    let mut raw = MaybeUninit::uninit();
    // SAFETY: same ownership/initialization contract as poll; preserve webOS
    // keys on the timed-wait path as well as already-queued events.
    unsafe {
        (sys::SDL_WaitEventTimeout(raw.as_mut_ptr(), timeout.min(i32::MAX as u32) as i32) == 1)
            .then(|| decode(raw.assume_init(), webos))
    }
}
