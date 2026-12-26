use display::{Brightness, CHIPS, Canvas, Color, GRIDS, Lines, SIZE, Sm1640};

/// Receives messages the way the chips do.
#[derive(Default)]
struct Chips {
    message: Vec<[u8; CHIPS]>,
    memory: [[u8; GRIDS]; CHIPS],
    control: [u8; CHIPS],
}

impl Lines for &mut Chips {
    fn start(&mut self) {
        assert!(self.message.is_empty());
    }

    fn send(&mut self, bytes: [u8; CHIPS]) {
        self.message.push(bytes);
    }

    fn stop(&mut self) {
        let message = std::mem::take(&mut self.message);
        match message[0] {
            [0x40, 0x40, 0x40] => assert_eq!(message.len(), 1),
            [0xC0, 0xC0, 0xC0] => {
                assert_eq!(message.len(), 1 + GRIDS);
                for (grid, bytes) in message[1..].iter().enumerate() {
                    for (memory, byte) in self.memory.iter_mut().zip(bytes) {
                        memory[grid] = *byte;
                    }
                }
            }
            control => self.control = control,
        }
    }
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
        let canvas = Canvas::from_fn(|x, y| if (x, y) == (tx, ty) { Color::Magenta } else { Color::Black });
        let mut chips = Chips::default();
        Sm1640::new(&mut chips).show(&canvas.frame());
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
fn each_colour_lights_its_own_leds() {
    let expected = [
        (Color::Black, [false, false, false]),
        (Color::Red, [true, false, false]),
        (Color::Green, [false, true, false]),
        (Color::Yellow, [true, true, false]),
        (Color::Blue, [false, false, true]),
        (Color::Magenta, [true, false, true]),
        (Color::Cyan, [false, true, true]),
        (Color::White, [true, true, true]),
    ];
    for (color, leds) in expected {
        assert_eq!(lit(&Canvas::from_fn(|_, _| color).frame(), 4, 7), leds, "{color:?}");
    }
}

#[test]
fn a_digit_stays_in_its_place_and_inside_the_screen() {
    let drawn = |x, y, digit| {
        let mut canvas = Canvas::from_fn(|_, _| Color::Black);
        canvas.draw_digit(x, y, digit, Color::White);
        canvas
    };
    let seven = Canvas::from_drawing(
        [
            b"..........", b".###......", b"...#......", b"...#......", b"...#......",
            b"...#......", b"..........", b"..........", b"..........", b"..........",
        ],
        Color::White,
    );
    assert_eq!(drawn(1, 1, 7), seven);
    drawn(9, 9, 8);
}
