//! macOS global hotkey registration via Carbon `RegisterEventHotKey`.
//!
//! Carbon hotkeys work when the host app is in the background and do not require
//! Input Monitoring permission.

use std::ffi::c_void;
use std::ptr;
use std::sync::Mutex;

type OSStatus = i32;
type OSType = u32;
type EventHotKeyRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventTargetRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: OSType,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyID {
    signature: OSType,
    id: u32,
}

const K_EVENT_CLASS_KEYBOARD: OSType = u32::from_be_bytes(*b"keyb");
const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
const HOTKEY_SIGNATURE: OSType = u32::from_be_bytes(*b"BCTX");
const HOTKEY_ID: u32 = 1;

// Carbon modifier flags
const CMD_KEY: u32 = 1 << 8;
const SHIFT_KEY: u32 = 1 << 9;
const OPTION_KEY: u32 = 1 << 11;
const CONTROL_KEY: u32 = 1 << 12;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        in_target: EventTargetRef,
        in_handler: unsafe extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OSStatus,
        in_num_types: u32,
        in_list: *const EventTypeSpec,
        in_user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> OSStatus;
    fn RegisterEventHotKey(
        in_hot_key_code: u32,
        in_hot_key_modifiers: u32,
        in_hot_key_id: EventHotKeyID,
        in_target: EventTargetRef,
        in_options: u32,
        out_ref: *mut EventHotKeyRef,
    ) -> OSStatus;
    fn UnregisterEventHotKey(in_hot_key: EventHotKeyRef) -> OSStatus;
}

static CALLBACK: Mutex<Option<Box<dyn Fn() + Send + 'static>>> = Mutex::new(None);

unsafe extern "C" fn hotkey_handler(
    _next_handler: EventHandlerCallRef,
    _event: EventRef,
    _user_data: *mut c_void,
) -> OSStatus {
    if let Ok(guard) = CALLBACK.lock()
        && let Some(cb) = guard.as_ref()
    {
        cb();
    }
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedHotkey {
    pub key_code: u32,
    pub modifiers: u32,
}

pub fn parse_accelerator(spec: &str) -> Result<ParsedHotkey, String> {
    let mut modifiers = 0u32;
    let mut key_code: Option<u32> = None;

    for raw in spec.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        match raw.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "meta" | "super" | "commandorcontrol" | "cmdorctrl" => {
                modifiers |= CMD_KEY;
            }
            "shift" => {
                modifiers |= SHIFT_KEY;
            }
            "opt" | "option" | "alt" => {
                modifiers |= OPTION_KEY;
            }
            "ctrl" | "control" => {
                modifiers |= CONTROL_KEY;
            }
            key => {
                if key_code.is_some() {
                    return Err(format!("快捷键包含多个主键: {spec}"));
                }
                key_code = Some(macos_key_code(key).ok_or_else(|| format!("不支持的按键: {raw}"))?);
            }
        }
    }

    if modifiers == 0 {
        return Err("全局快捷键至少需要一个修饰键 (Cmd/Option/Control/Shift)".into());
    }
    let key_code = key_code.ok_or_else(|| format!("快捷键缺少主键: {spec}"))?;
    Ok(ParsedHotkey {
        key_code,
        modifiers,
    })
}

fn macos_key_code(key: &str) -> Option<u32> {
    Some(match key {
        "a" => 0x00,
        "s" => 0x01,
        "d" => 0x02,
        "f" => 0x03,
        "h" => 0x04,
        "g" => 0x05,
        "z" => 0x06,
        "x" => 0x07,
        "c" => 0x08,
        "v" => 0x09,
        "b" => 0x0B,
        "q" => 0x0C,
        "w" => 0x0D,
        "e" => 0x0E,
        "r" => 0x0F,
        "y" => 0x10,
        "t" => 0x11,
        "1" => 0x12,
        "2" => 0x13,
        "3" => 0x14,
        "4" => 0x15,
        "6" => 0x16,
        "5" => 0x17,
        "=" | "equal" => 0x18,
        "9" => 0x19,
        "7" => 0x1A,
        "-" | "minus" => 0x1B,
        "8" => 0x1C,
        "0" => 0x1D,
        "]" | "bracketright" => 0x1E,
        "o" => 0x1F,
        "u" => 0x20,
        "[" | "bracketleft" => 0x21,
        "i" => 0x22,
        "p" => 0x23,
        "l" => 0x25,
        "j" => 0x26,
        "'" | "quote" => 0x27,
        "k" => 0x28,
        ";" | "semicolon" => 0x29,
        "\\" | "backslash" => 0x2A,
        "," | "comma" => 0x2B,
        "/" | "slash" => 0x2C,
        "n" => 0x2D,
        "m" => 0x2E,
        "." | "period" => 0x2F,
        "space" => 0x31,
        "`" | "backquote" => 0x32,
        "f1" => 0x7A,
        "f2" => 0x78,
        "f3" => 0x63,
        "f4" => 0x76,
        "f5" => 0x60,
        "f6" => 0x61,
        "f7" => 0x62,
        "f8" => 0x64,
        "f9" => 0x65,
        "f10" => 0x6D,
        "f11" => 0x67,
        "f12" => 0x6F,
        _ => return None,
    })
}

pub struct GlobalHotkey {
    _handler_ref: EventHandlerRef,
    hotkey_ref: Option<EventHotKeyRef>,
}

impl GlobalHotkey {
    pub fn new(on_press: impl Fn() + Send + 'static) -> Result<Self, String> {
        *CALLBACK
            .lock()
            .map_err(|_| "Hotkey callback lock poisoned")? = Some(Box::new(on_press));
        let spec = EventTypeSpec {
            event_class: K_EVENT_CLASS_KEYBOARD,
            event_kind: K_EVENT_HOT_KEY_PRESSED,
        };
        let mut handler_ref: EventHandlerRef = ptr::null_mut();
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                hotkey_handler,
                1,
                &spec,
                ptr::null_mut(),
                &mut handler_ref,
            )
        };
        if status != 0 {
            return Err(format!("安装全局快捷键处理器失败 (OSStatus {status})"));
        }
        Ok(Self {
            _handler_ref: handler_ref,
            hotkey_ref: None,
        })
    }

    pub fn register(&mut self, accelerator: &str) -> Result<(), String> {
        let parsed = parse_accelerator(accelerator)?;
        self.unregister();

        let id = EventHotKeyID {
            signature: HOTKEY_SIGNATURE,
            id: HOTKEY_ID,
        };
        let mut hotkey_ref: EventHotKeyRef = ptr::null_mut();
        let status = unsafe {
            RegisterEventHotKey(
                parsed.key_code,
                parsed.modifiers,
                id,
                GetApplicationEventTarget(),
                0,
                &mut hotkey_ref,
            )
        };
        if status != 0 || hotkey_ref.is_null() {
            return Err(format!(
                "注册全局快捷键 {accelerator} 失败 (OSStatus {status})，可能已被其他应用占用"
            ));
        }
        self.hotkey_ref = Some(hotkey_ref);
        Ok(())
    }

    pub fn unregister(&mut self) {
        if let Some(hotkey_ref) = self.hotkey_ref.take() {
            unsafe {
                let _ = UnregisterEventHotKey(hotkey_ref);
            }
        }
    }
}

impl Drop for GlobalHotkey {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_macos_accelerators() {
        let hk = parse_accelerator("Option+Shift+C").unwrap();
        assert_eq!(hk.key_code, 0x08);
        assert_eq!(hk.modifiers, OPTION_KEY | SHIFT_KEY);

        let hk = parse_accelerator("Cmd+Shift+K").unwrap();
        assert_eq!(hk.key_code, 0x28);
        assert_eq!(hk.modifiers, CMD_KEY | SHIFT_KEY);

        assert!(parse_accelerator("K").is_err());
        assert!(parse_accelerator("Cmd+Shift").is_err());
    }
}
