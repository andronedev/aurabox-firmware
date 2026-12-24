//! The stack of the box on a computer, for `tests/bluetooth.py`: it talks to a radio
//! over TCP (H4), prints what happens and obeys the words it reads.

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use bluetooth::avrcp::Button;
use bluetooth::host::Notice;
use bluetooth::{Address, App, Event, Host, LinkId, LinkKey, Settings, avdtp, hci};

enum Input {
    Packet(u8, Vec<u8>),
    Words(Vec<String>),
}

#[derive(Default)]
struct Speaker {
    keys: HashMap<[u8; 6], LinkKey>,
    media: usize,
    echo: Vec<(LinkId, bool, Vec<u8>)>,
}

impl App for Speaker {
    fn key(&mut self, address: Address) -> Option<LinkKey> {
        self.keys.get(&address.0).copied()
    }

    fn event(&mut self, link: LinkId, event: Event<'_>) {
        match event {
            Event::Media(media) => {
                self.media += media.payload.len();
                if media.sequence % 50 == 0 {
                    println!("media {} {}", media.sequence, self.media);
                }
                return;
            }
            Event::Paired { address, key } => {
                self.keys.insert(address.0, key);
                println!("paired");
                return;
            }
            Event::Serial(bytes) => self.echo.push((link, false, bytes.to_vec())),
            Event::Home(bytes) => self.echo.push((link, true, bytes.to_vec())),
            _ => {}
        }
        println!("{event:?}");
    }

    fn notice(&mut self, notice: Notice) {
        println!("{notice:?}");
    }
}

fn read_packets(mut stream: TcpStream, inputs: mpsc::Sender<Input>) -> std::io::Result<()> {
    loop {
        let mut kind = [0];
        stream.read_exact(&mut kind)?;
        let mut header = vec![0; if kind[0] == hci::EVENT { 2 } else { 4 }];
        stream.read_exact(&mut header)?;
        let length = match header[..] {
            [_, length] => length.into(),
            [_, _, low, high] => usize::from(u16::from_le_bytes([low, high])),
            _ => unreachable!(),
        };
        let start = header.len();
        header.resize(start + length, 0);
        stream.read_exact(&mut header[start..])?;
        if inputs.send(Input::Packet(kind[0], header)).is_err() {
            return Ok(());
        }
    }
}

fn address(text: &str) -> Address {
    let mut bytes = [0; 6];
    for (byte, digits) in bytes.iter_mut().rev().zip(text.split(':')) {
        *byte = u8::from_str_radix(digits, 16).expect("an address");
    }
    Address(bytes)
}

fn main() {
    let radio = std::env::args().nth(1).expect("the address of a radio, host:port");
    let mut stream = TcpStream::connect(radio).expect("the radio answers");
    stream.set_nodelay(true).expect("the stream is open");
    let (inputs, received) = mpsc::channel();
    let (reader, packets) = (stream.try_clone().expect("the stream is open"), inputs.clone());
    std::thread::spawn(move || read_packets(reader, packets));
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if inputs.send(Input::Words(line.split(' ').map(str::to_owned).collect())).is_err() {
                return;
            }
        }
    });

    let start = Instant::now();
    let mut host = Box::new(Host::new(Settings {
        name: "AuraBox-audio",
        endpoints: &[avdtp::AAC, avdtp::SBC],
        delay: 1_500,
    }));
    let mut speaker = Speaker::default();
    host.start(0);
    loop {
        match received.recv_timeout(Duration::from_millis(10)) {
            Ok(Input::Packet(kind, packet)) => host.receive(kind, &packet, &mut speaker),
            Ok(Input::Words(words)) => {
                let words: Vec<&str> = words.iter().map(String::as_str).collect();
                match words[..] {
                    ["open", known, new] => host.open_to(known == "1", new == "1"),
                    ["connect", who] => _ = host.connect(address(who)),
                    ["forget"] => speaker.keys.clear(),
                    ["volume", value] => host.set_volume(LinkId(0), value.parse().expect("a volume")),
                    ["pause"] => host.press(LinkId(0), Button::Pause),
                    ["disconnect"] => host.disconnect(LinkId(0)),
                    _ => panic!("unknown words {words:?}"),
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        host.tick(start.elapsed().as_millis() as u32, &mut speaker);
        for (link, home, bytes) in speaker.echo.drain(..) {
            let sent = if home { host.send_home(link, &bytes) } else { host.send_serial(link, &bytes) };
            assert!(sent, "the echo leaves");
        }
        let mut packet = [0; 1100];
        while let Some((kind, length)) = host.transmit(&mut packet[1..]) {
            packet[0] = kind;
            if stream.write_all(&packet[..=length]).is_err() {
                return;
            }
        }
    }
}
