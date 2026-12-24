use display::{Brightness, CHIPS, Canvas, GRIDS, Lines, Rgb, SHADES, SIZE, Sm1640};

/// Decodes the lines the way the chips do.
#[derive(Default)]
struct Chips {
    clock: bool,
    data: [bool; CHIPS],
    shift: [(u8, u8); CHIPS],
    message: [Vec<u8>; CHIPS],
    memory: [[u8; GRIDS]; CHIPS],
    control: [u8; CHIPS],
}

impl Lines for &mut Chips {
    fn clock(&mut self, high: bool) {
        if high && !self.clock {
            for chip in 0..CHIPS {
                let (byte, count) = self.shift[chip];
                let (byte, count) = (byte | u8::from(self.data[chip]) << count, count + 1);
                self.shift[chip] = if count == 8 {
                    self.message[chip].push(byte);
                    (0, 0)
                } else {
                    (byte, count)
                };
            }
        }
        self.clock = high;
    }

    fn data(&mut self, high: [bool; CHIPS]) {
        for chip in 0..CHIPS {
            if self.clock && self.data[chip] != high[chip] {
                let message = std::mem::take(&mut self.message[chip]);
                self.shift[chip] = (0, 0);
                if high[chip] {
                    match message[0] {
                        0x40 => assert_eq!(message.len(), 1),
                        0xC0 => self.memory[chip].copy_from_slice(&message[1..]),
                        control => self.control[chip] = control,
                    }
                }
            }
        }
        self.data = high;
    }

    fn settle(&mut self) {}
}

/// The original firmware's layout (stage 1, 0x802D3C and 0x802EA4), written independently.
fn lit(memory: &[[u8; GRIDS]; CHIPS], x: usize, y: usize) -> [bool; 3] {
    let index = 10 * y + 9 - x;
    [0, 1, 2].map(|color| memory[index / 40][index % 40 / 8 * 3 + color] >> (index % 8) & 1 == 1)
}

#[test]
fn every_pixel_reaches_its_led_and_no_other() {
    for target in 0..SIZE * SIZE {
        let (tx, ty) = (target % SIZE, target / SIZE);
        let canvas = Canvas::from_fn(|x, y| if (x, y) == (tx, ty) { Rgb::new(SHADES, 0, SHADES) } else { Rgb::BLACK });
        let mut chips = Chips::default();
        Sm1640::new(&mut chips).show(&canvas.frames()[0]);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let on = (x, y) == (tx, ty);
                assert_eq!(lit(&chips.memory, x, y), [on, false, on], "pixel {x},{y} for {tx},{ty}");
            }
        }
    }
}

#[test]
fn power_and_brightness_reach_every_chip() {
    let mut lines = Chips::default();
    Sm1640::new(&mut lines).on(Brightness::new(5));
    assert_eq!(lines.control, [0x8D; CHIPS]);
    Sm1640::new(&mut lines).off();
    assert_eq!(lines.control, [0x80; CHIPS]);
}

#[test]
fn a_shade_is_lit_for_that_share_of_the_frames() {
    for level in 0..=SHADES {
        let frames = Canvas::from_fn(|_, _| Rgb::new(level, SHADES - level, 0)).frames();
        let count = [0, 1, 2].map(|channel| frames.iter().filter(|frame| lit(frame, 4, 7)[channel]).count());
        assert_eq!(count, [usize::from(level), usize::from(SHADES - level), 0]);
    }
}

#[test]
fn pure_colours_need_a_single_frame() {
    let frames = Canvas::from_fn(|x, _| if x % 2 == 0 { Rgb::WHITE } else { Rgb::RED }).frames();
    assert!(frames.iter().all(|frame| *frame == frames[0]));
}
