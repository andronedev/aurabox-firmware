//! What the box does during a phone call.

use bluetooth::avrcp::Button;
use bluetooth::calls::{Call, Request};
use bluetooth::{Event, LinkId};
use display::Canvas;
use sensors::Key;

use crate::press::Press;
use crate::product::{Action, Power, Product};
use crate::scenes;

#[derive(Clone, Copy)]
pub struct Calls {
    /// The phone that calls, and since when.
    current: Option<(LinkId, Call, u32)>,
    /// The sound of the call goes through the box: only then does the microphone work.
    has_voice: bool,
    is_muted: bool,
    /// The box was in standby before.
    was_off: bool,
}

impl Calls {
    pub const fn new() -> Self {
        Self { current: None, has_voice: false, is_muted: false, was_off: false }
    }
}

impl Product {
    pub(crate) fn call_event(&mut self, link: LinkId, event: Event<'_>) {
        match event {
            Event::Call(Call::None) => {
                if self.calls.current.is_some_and(|(own, ..)| own == link) {
                    let was_off = self.calls.was_off;
                    self.calls = Calls { has_voice: self.calls.has_voice, ..Calls::new() };
                    if was_off {
                        self.set_power(Power::Standby);
                    }
                }
            }
            Event::Call(call) => {
                // One at a time.
                if self.calls.current.is_some_and(|(own, ..)| own != link) {
                    return;
                }
                if self.calls.current.is_none() {
                    self.calls.was_off = self.power() == Power::Standby;
                    self.set_power(Power::On);
                    self.quiet_others(link);
                }
                self.calls.current = Some((link, call, self.now()));
            }
            Event::VoiceStarted => {
                self.calls.has_voice = true;
                self.quiet_others(link);
            }
            Event::VoiceStopped => (self.calls.has_voice, self.calls.is_muted) = (false, false),
            _ => {}
        }
    }

    /// Music from another phone.
    fn quiet_others(&mut self, link: LinkId) {
        if let Some(other) = self.source()
            && other != link
        {
            self.act(Action::Press(other, Button::Pause));
        }
    }

    pub(crate) fn is_in_call(&self) -> bool {
        self.calls.has_voice || self.calls.current.is_some()
    }

    pub fn has_voice(&self) -> bool {
        self.calls.has_voice
    }

    pub fn is_muted(&self) -> bool {
        self.calls.is_muted
    }

    /// It rings, and the phone does not send its own ring.
    pub(crate) fn is_called(&self) -> bool {
        matches!(self.calls.current, Some((_, Call::Incoming, _))) && !self.calls.has_voice
    }

    /// Whether the button meant something for the call.
    pub(crate) fn call_button(&mut self, key: Key, press: Press) -> bool {
        let Some((link, call, _)) = self.calls.current else { return false };
        let request = match (key, press, call) {
            (Key::Play, Press::Short, Call::Incoming) => Request::Answer,
            (Key::Play | Key::Power, ..) => Request::HangUp,
            (Key::Light, ..) => {
                self.calls.is_muted ^= self.calls.has_voice;
                return true;
            }
            (Key::Minus | Key::Plus, press, _) => return press == Press::Long,
        };
        self.act(Action::Call(link, request));
        true
    }

    pub(crate) fn call_picture(&self) -> Option<Canvas> {
        let (_, call, since) = self.calls.current?;
        let age = self.now().wrapping_sub(since);
        Some(scenes::call(call, age, self.calls.has_voice && !self.calls.is_muted))
    }
}
