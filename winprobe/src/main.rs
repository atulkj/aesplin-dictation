// Scratch: does Ctrl + Windows stay pressed on Windows while Aesplin pastes, and
// does the text go in then? The same libraries, versions and keys as the app.
#[cfg(windows)]
fn main() {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    use handy_keys::HotkeyManager;
    use std::{thread::sleep, time::Duration, time::Instant};
    use windows::core::w;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    fn send(vk: VIRTUAL_KEY, up: bool, extended: bool) {
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if up { flags |= KEYEVENTF_KEYUP; }
        if extended { flags |= KEYEVENTF_EXTENDEDKEY; }
        let scan = unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16;
        let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } };
        unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
        sleep(Duration::from_millis(30));
    }
    fn down(vk: VIRTUAL_KEY) -> bool { unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 } }

    let (sender, made) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let style = WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 | WS_VISIBLE.0 | ES_MULTILINE as u32);
        let window = CreateWindowExW(WS_EX_TOPMOST, w!("EDIT"), w!(""), style, 100, 100, 600, 300, None, None, None, None).unwrap();
        sender.send(window.0 as isize).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    });
    let window = windows::Win32::Foundation::HWND(made.recv().unwrap() as *mut _);
    sleep(Duration::from_secs(1));
    // Windows lets a program come to the front that has just had a key press.
    send(VK_MENU, false, false); send(VK_MENU, true, false);
    unsafe { let _ = SetForegroundWindow(window); }
    sleep(Duration::from_millis(500));
    let text = || { let mut room = [0u16; 200]; let n = unsafe { GetWindowTextW(window, &mut room) }; String::from_utf16_lossy(&room[..n as usize]) };
    let clear = || unsafe { let _ = SetWindowTextW(window, w!("")); };
    let front = || { let mut room = [0u16; 200]; let w = unsafe { GetForegroundWindow() }; let n = unsafe { GetClassNameW(w, &mut room) }; String::from_utf16_lossy(&room[..n as usize]) };
    println!("in front: {}", front());

    let manager = HotkeyManager::new_with_blocking().unwrap();
    manager.register("ctrl+win".parse().unwrap()).unwrap();
    let mut enigo = Enigo::new(&Settings::default()).unwrap();
    let start = Instant::now();
    let events = |what: &str| {
        let mut seen = Vec::new();
        while let Some(event) = manager.try_recv() { seen.push(format!("{:?}", event.state)); }
        println!("{:>5} ms {what}: shortcut {:?}, text {:?}, Ctrl {} Win {}, in front {}", start.elapsed().as_millis(), seen, text(), down(VK_LCONTROL), down(VK_LWIN), front());
    };
    let mut paste = || {
        enigo.key(Key::Control, Direction::Press).unwrap();
        enigo.key(Key::Other(0x56), Direction::Click).unwrap();
        sleep(Duration::from_millis(100));
        enigo.key(Key::Control, Direction::Release).unwrap();
    };
    let press = || { send(VK_LCONTROL, false, false); send(VK_LWIN, false, true); };
    let let_go = || { send(VK_LWIN, true, true); send(VK_LCONTROL, true, false); };

    paste(); sleep(Duration::from_millis(500)); events("pasted with nothing held"); clear();
    press(); sleep(Duration::from_millis(400)); events("the doctor holds Ctrl + Windows");
    paste(); sleep(Duration::from_millis(700)); events("Aesplin pasted meanwhile");
    let_go(); sleep(Duration::from_millis(500)); events("the doctor let go");
    clear();
    unsafe { let _ = SetForegroundWindow(window); }
    sleep(Duration::from_millis(500));
    events("the box again");
    paste(); sleep(Duration::from_millis(500)); events("pasted once more with nothing held");
}
#[cfg(not(windows))]
fn main() {}
