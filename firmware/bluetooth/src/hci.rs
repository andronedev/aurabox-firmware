//! The words exchanged with the radio (Bluetooth Core, volume 4 part E).

/// First byte of a packet on a serial line.
pub const COMMAND: u8 = 1;
pub const ACL: u8 = 2;
#[cfg(feature = "calls")]
pub const VOICE: u8 = 3;
pub const EVENT: u8 = 4;

const fn opcode(group: u16, command: u16) -> u16 {
    group << 10 | command
}

pub const CREATE_CONNECTION: u16 = opcode(1, 0x05);
pub const DISCONNECT: u16 = opcode(1, 0x06);
pub const ACCEPT_CONNECTION: u16 = opcode(1, 0x09);
pub const REJECT_CONNECTION: u16 = opcode(1, 0x0A);
pub const LINK_KEY_REPLY: u16 = opcode(1, 0x0B);
pub const NO_LINK_KEY_REPLY: u16 = opcode(1, 0x0C);
pub const NO_PIN_REPLY: u16 = opcode(1, 0x0E);
pub const AUTHENTICATE: u16 = opcode(1, 0x11);
pub const ENCRYPT: u16 = opcode(1, 0x13);
#[cfg(feature = "calls")]
pub const ACCEPT_VOICE: u16 = opcode(1, 0x29);
pub const REJECT_VOICE: u16 = opcode(1, 0x2A);
pub const IO_CAPABILITY_REPLY: u16 = opcode(1, 0x2B);
pub const CONFIRM: u16 = opcode(1, 0x2C);
pub const DO_NOT_CONFIRM: u16 = opcode(1, 0x2D);
pub const NO_PASSKEY_REPLY: u16 = opcode(1, 0x2F);
pub const NO_IO_CAPABILITY_REPLY: u16 = opcode(1, 0x34);

pub const DEFAULT_LINK_POLICY: u16 = opcode(2, 0x0F);

pub const SET_EVENT_MASK: u16 = opcode(3, 0x01);
pub const RESET: u16 = opcode(3, 0x03);
pub const WRITE_NAME: u16 = opcode(3, 0x13);
pub const WRITE_PAGE_TIMEOUT: u16 = opcode(3, 0x18);
pub const WRITE_SCAN_ENABLE: u16 = opcode(3, 0x1A);
pub const WRITE_PAGE_SCAN: u16 = opcode(3, 0x1C);
pub const WRITE_INQUIRY_SCAN: u16 = opcode(3, 0x1E);
pub const WRITE_CLASS: u16 = opcode(3, 0x24);
pub const WRITE_INQUIRY_SCAN_TYPE: u16 = opcode(3, 0x43);
pub const WRITE_PAGE_SCAN_TYPE: u16 = opcode(3, 0x47);
pub const WRITE_INQUIRY_RESPONSE: u16 = opcode(3, 0x52);
pub const WRITE_SIMPLE_PAIRING: u16 = opcode(3, 0x56);
pub const WRITE_SECURE_CONNECTIONS: u16 = opcode(3, 0x7A);

pub const READ_VERSION: u16 = opcode(4, 0x01);
pub const READ_EXTENDED_FEATURES: u16 = opcode(4, 0x04);
pub const READ_BUFFER_SIZE: u16 = opcode(4, 0x05);
pub const READ_ADDRESS: u16 = opcode(4, 0x09);

pub const READ_KEY_SIZE: u16 = opcode(5, 0x08);

pub mod event {
    pub const CONNECTED: u8 = 0x03;
    pub const CONNECTION_REQUEST: u8 = 0x04;
    pub const DISCONNECTED: u8 = 0x05;
    pub const AUTHENTICATED: u8 = 0x06;
    pub const ENCRYPTION: u8 = 0x08;
    pub const COMMAND_COMPLETE: u8 = 0x0E;
    pub const COMMAND_STATUS: u8 = 0x0F;
    pub const HARDWARE_ERROR: u8 = 0x10;
    pub const PACKETS_COMPLETED: u8 = 0x13;
    pub const PIN_REQUEST: u8 = 0x16;
    pub const LINK_KEY_REQUEST: u8 = 0x17;
    pub const LINK_KEY: u8 = 0x18;
    #[cfg(feature = "calls")]
    pub const VOICE_CONNECTED: u8 = 0x2C;
    pub const KEY_REFRESHED: u8 = 0x30;
    pub const IO_CAPABILITY_REQUEST: u8 = 0x31;
    pub const CONFIRMATION_REQUEST: u8 = 0x33;
    pub const PASSKEY_REQUEST: u8 = 0x34;
}

pub mod error {
    pub const AUTHENTICATION_FAILURE: u8 = 0x05;
    pub const KEY_MISSING: u8 = 0x06;
    pub const LIMITED_RESOURCES: u8 = 0x0D;
    pub const UNACCEPTABLE_ADDRESS: u8 = 0x0F;
    pub const REMOTE_USER_ENDED: u8 = 0x13;
    pub const PAIRING_NOT_ALLOWED: u8 = 0x18;
}

/// Kinds of link in connection events. Everything else carries voice.
pub const DATA_LINK: u8 = 1;
