//! The keys to the right on the keyboard. The window library gives them the same names as the row over the letters,
//! but in Retopo they are for the camera, as in Blender. So they are written down here before they come to it.

use egui::{Event, Key, Modifiers, RawInput};
use std::sync::Mutex;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, StartCause, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::WindowId;

static PRESSED: Mutex<Vec<Key>> = Mutex::new(Vec::new());

fn key_of(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::Numpad0 => Key::Num0,
        KeyCode::Numpad1 => Key::Num1,
        KeyCode::Numpad2 => Key::Num2,
        KeyCode::Numpad3 => Key::Num3,
        KeyCode::Numpad4 => Key::Num4,
        KeyCode::Numpad5 => Key::Num5,
        KeyCode::Numpad6 => Key::Num6,
        KeyCode::Numpad7 => Key::Num7,
        KeyCode::Numpad8 => Key::Num8,
        KeyCode::Numpad9 => Key::Num9,
        KeyCode::NumpadDecimal => Key::Period,
        _ => return None,
    })
}

/// Stands between the system and the window, and lets everything through.
pub struct Listens<A>(pub A);

impl<U: 'static, A: ApplicationHandler<U>> ApplicationHandler<U> for Listens<A> {
    fn window_event(&mut self, on: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let WindowEvent::KeyboardInput { event: key, is_synthetic: false, .. } = &event
            && key.state == ElementState::Pressed
            && let PhysicalKey::Code(code) = key.physical_key
            && let Some(key) = key_of(code)
            && let Ok(mut all) = PRESSED.lock()
        {
            all.push(key);
        }
        self.0.window_event(on, id, event);
    }

    fn new_events(&mut self, on: &ActiveEventLoop, cause: StartCause) {
        self.0.new_events(on, cause);
    }

    fn resumed(&mut self, on: &ActiveEventLoop) {
        self.0.resumed(on);
    }

    fn user_event(&mut self, on: &ActiveEventLoop, event: U) {
        self.0.user_event(on, event);
    }

    fn device_event(&mut self, on: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
        self.0.device_event(on, id, event);
    }

    fn about_to_wait(&mut self, on: &ActiveEventLoop) {
        self.0.about_to_wait(on);
    }

    fn suspended(&mut self, on: &ActiveEventLoop) {
        self.0.suspended(on);
    }

    fn exiting(&mut self, on: &ActiveEventLoop) {
        self.0.exiting(on);
    }

    fn memory_warning(&mut self, on: &ActiveEventLoop) {
        self.0.memory_warning(on);
    }
}

/// Takes those keys out of what the window hears. `is_wanted`: they mean something of their own now.
pub fn take(input: &mut RawInput, is_wanted: bool) -> Vec<(Key, Modifiers)> {
    let pressed = PRESSED.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default();
    if !is_wanted {
        return Vec::new();
    }
    let mut out = Vec::new();
    for key in pressed {
        let is_it =
            |e: &Event| matches!(e, Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && !modifiers.alt);
        if let Some(i) = input.events.iter().position(is_it)
            && let Event::Key { modifiers, .. } = input.events.remove(i)
        {
            out.push((key, modifiers));
        }
    }
    out
}
