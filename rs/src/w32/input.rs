//! 按键注入与组合键。对应 Python 版 WinBackend 的按键部分。

use std::ffi::c_void;

use super::ffi::*;

/// 按键名 -> 虚拟键码
pub fn vk_of(name: &str) -> Result<u16, String> {
    let n = name.trim().to_lowercase();
    let vk = match n.as_str() {
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "space" => 0x20,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pgup" => 0x21,
        "pgdn" => 0x22,
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" => 0x5B,
        "apps" => 0x5D,
        "f1" => 0x70,
        "f2" => 0x71,
        "f3" => 0x72,
        "f4" => 0x73,
        "f5" => 0x74,
        "f6" => 0x75,
        "f7" => 0x76,
        "f8" => 0x77,
        "f9" => 0x78,
        "f10" => 0x79,
        "f11" => 0x7A,
        "f12" => 0x7B,
        _ => {
            let mut it = n.chars();
            let (first, rest) = (it.next(), it.next());
            match (first, rest) {
                (Some(c), None) => c.to_uppercase().next().unwrap() as u16,
                _ => return Err(format!("不认识的按键名：{name:?}")),
            }
        }
    };
    Ok(vk)
}

/// 'ctrl+enter' -> ["ctrl", "enter"]；空 -> ["enter"]
pub fn parse_chord(spec: &str) -> Vec<String> {
    let raw = spec.trim().to_lowercase();
    if raw.is_empty() {
        return vec!["enter".to_string()];
    }
    let parts: Vec<String> = raw
        .split('+')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        vec!["enter".to_string()]
    } else {
        parts
    }
}

pub fn describe_chord(keys: &[String]) -> String {
    keys.iter()
        .map(|k| {
            if k.chars().count() > 1 {
                k.to_uppercase()
            } else {
                k.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn key_event(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        u: INPUT_U {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(events: &[INPUT]) -> Result<(), String> {
    if events.is_empty() {
        return Ok(());
    }
    let sent = unsafe {
        SendInput(
            events.len() as u32,
            events.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != events.len() {
        return Err(format!(
            "SendInput 注入 {sent}/{} 个事件，错误码 {}",
            events.len(),
            unsafe { GetLastError() }
        ));
    }
    Ok(())
}

pub fn press(key: &str) -> Result<(), String> {
    let vk = vk_of(key)?;
    send(&[key_event(vk, false)])?;
    std::thread::sleep(std::time::Duration::from_millis(8));
    send(&[key_event(vk, true)])
}

/// 修饰键先按下，主键按一下，再逆序松开。中途出错也要把修饰键松开。
pub fn chord(keys: &[String]) -> Result<(), String> {
    let vks: Vec<u16> = keys.iter().map(|k| vk_of(k)).collect::<Result<_, _>>()?;
    if vks.is_empty() {
        return Ok(());
    }
    let mut result = Ok(());
    for vk in &vks[..vks.len() - 1] {
        result = send(&[key_event(*vk, false)]);
        if result.is_err() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    if result.is_ok() {
        let last = vks[vks.len() - 1];
        result = send(&[key_event(last, false)])
            .and_then(|_| {
                std::thread::sleep(std::time::Duration::from_millis(12));
                send(&[key_event(last, true)])
            })
            .and_then(|_| {
                std::thread::sleep(std::time::Duration::from_millis(12));
                Ok(())
            });
    }
    // finally：无条件松开修饰键
    for vk in vks[..vks.len() - 1].iter().rev() {
        let _ = send(&[key_event(*vk, true)]);
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    result
}

/// 兜底松开 Ctrl/Shift/Alt，防止中断时修饰键卡住。
pub fn release_modifiers() {
    let events = [
        key_event(VK_CONTROL, true),
        key_event(VK_SHIFT, true),
        key_event(VK_MENU, true),
    ];
    let _ = send(&events);
}

pub fn paste() -> Result<(), String> {
    chord(&["ctrl".to_string(), "v".to_string()])
}

/// 逐字符 Unicode 注入（剪贴板不可用时的兜底）。
pub fn type_text(text: &str) -> Result<(), String> {
    let mut events: Vec<INPUT> = Vec::new();
    for unit in text.encode_utf16() {
        let down = INPUT {
            r#type: INPUT_KEYBOARD,
            u: INPUT_U {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let up = INPUT {
            r#type: INPUT_KEYBOARD,
            u: INPUT_U {
                ki: KEYBDINPUT {
                    wVk: 0,
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        events.push(down);
        events.push(up);
    }
    for chunk in events.chunks(200) {
        send(chunk)?;
    }
    Ok(())
}

/// 鼠标是否被甩到屏幕左上角（FailSafe）
pub fn failsafe() -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        return false;
    }
    pt.x == 0 && pt.y == 0
}

#[allow(dead_code)]
fn _unused(_p: *mut c_void) {}
