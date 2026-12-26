//! Letters seven dots high, for the names that go by.

use crate::{Canvas, Color, SIZE};

const HEIGHT: usize = 7;
const FIRST: u8 = b'!';
/// Columns from the left, the top dot in the lowest bit; what is empty at the end is not a part
/// of the letter. From `!` to `Z`; those that are missing are skipped.
const LETTERS: [[u8; 5]; 58] = [
    [0x5F, 0x00, 0x00, 0x00, 0x00], // !
    [0x00, 0x00, 0x00, 0x00, 0x00], // "
    [0x14, 0x7F, 0x14, 0x7F, 0x14], // #
    [0x00, 0x00, 0x00, 0x00, 0x00], // $
    [0x00, 0x00, 0x00, 0x00, 0x00], // %
    [0x36, 0x49, 0x36, 0x50, 0x00], // &
    [0x03, 0x00, 0x00, 0x00, 0x00], // '
    [0x3E, 0x41, 0x00, 0x00, 0x00], // (
    [0x41, 0x3E, 0x00, 0x00, 0x00], // )
    [0x00, 0x00, 0x00, 0x00, 0x00], // *
    [0x08, 0x1C, 0x08, 0x00, 0x00], // +
    [0x40, 0x20, 0x00, 0x00, 0x00], // ,
    [0x08, 0x08, 0x08, 0x00, 0x00], // -
    [0x40, 0x00, 0x00, 0x00, 0x00], // .
    [0x70, 0x08, 0x07, 0x00, 0x00], // /
    [0x3E, 0x41, 0x41, 0x3E, 0x00], // 0
    [0x42, 0x7F, 0x40, 0x00, 0x00], // 1
    [0x62, 0x51, 0x49, 0x46, 0x00], // 2
    [0x41, 0x49, 0x49, 0x36, 0x00], // 3
    [0x0F, 0x08, 0x08, 0x7F, 0x00], // 4
    [0x4F, 0x49, 0x49, 0x31, 0x00], // 5
    [0x3E, 0x49, 0x49, 0x30, 0x00], // 6
    [0x01, 0x61, 0x19, 0x07, 0x00], // 7
    [0x36, 0x49, 0x49, 0x36, 0x00], // 8
    [0x06, 0x49, 0x49, 0x3E, 0x00], // 9
    [0x24, 0x00, 0x00, 0x00, 0x00], // :
    [0x00, 0x00, 0x00, 0x00, 0x00], // ;
    [0x00, 0x00, 0x00, 0x00, 0x00], // <
    [0x00, 0x00, 0x00, 0x00, 0x00], // =
    [0x00, 0x00, 0x00, 0x00, 0x00], // >
    [0x02, 0x51, 0x09, 0x06, 0x00], // ?
    [0x00, 0x00, 0x00, 0x00, 0x00], // @
    [0x7E, 0x09, 0x09, 0x7E, 0x00], // A
    [0x7F, 0x49, 0x49, 0x36, 0x00], // B
    [0x3E, 0x41, 0x41, 0x41, 0x00], // C
    [0x7F, 0x41, 0x41, 0x3E, 0x00], // D
    [0x7F, 0x49, 0x49, 0x41, 0x00], // E
    [0x7F, 0x09, 0x09, 0x01, 0x00], // F
    [0x3E, 0x41, 0x49, 0x79, 0x00], // G
    [0x7F, 0x08, 0x08, 0x7F, 0x00], // H
    [0x41, 0x7F, 0x41, 0x00, 0x00], // I
    [0x20, 0x40, 0x41, 0x3F, 0x00], // J
    [0x7F, 0x08, 0x14, 0x63, 0x00], // K
    [0x7F, 0x40, 0x40, 0x40, 0x00], // L
    [0x7F, 0x02, 0x0C, 0x02, 0x7F], // M
    [0x7F, 0x06, 0x18, 0x7F, 0x00], // N
    [0x3E, 0x41, 0x41, 0x3E, 0x00], // O
    [0x7F, 0x09, 0x09, 0x06, 0x00], // P
    [0x3E, 0x41, 0x21, 0x5E, 0x00], // Q
    [0x7F, 0x09, 0x19, 0x66, 0x00], // R
    [0x46, 0x49, 0x49, 0x31, 0x00], // S
    [0x01, 0x01, 0x7F, 0x01, 0x01], // T
    [0x3F, 0x40, 0x40, 0x3F, 0x00], // U
    [0x0F, 0x30, 0x40, 0x30, 0x0F], // V
    [0x7F, 0x20, 0x18, 0x20, 0x7F], // W
    [0x77, 0x08, 0x08, 0x77, 0x00], // X
    [0x03, 0x04, 0x78, 0x04, 0x03], // Y
    [0x71, 0x49, 0x45, 0x43, 0x00], // Z
];
const SPACE: usize = 3;

fn columns(letter: u8) -> &'static [u8] {
    let Some(columns) = letter.checked_sub(FIRST).and_then(|i| LETTERS.get(usize::from(i))) else { return &[] };
    let width = columns.iter().rposition(|column| *column != 0).map_or(0, |last| last + 1);
    &columns[..width]
}

/// The letter of the box closest to a character, if there is one.
fn letter(character: char) -> Option<u8> {
    /// From `À` to `ÿ`.
    const LATIN: &[u8; 64] = b"AAAAAAACEEEEIIIIDNOOOOOXOUUUUYTSAAAAAAACEEEEIIIIDNOOOOO/OUUUUYTY";
    let letter = match character {
        '\u{C0}'..='\u{FF}' => LATIN[character as usize - 0xC0],
        'Œ' | 'œ' => b'O',
        '’' | '‘' | '`' => b'\'',
        '–' | '—' | '_' => b'-',
        '[' | '{' => b'(',
        ']' | '}' => b')',
        ' '..='~' => character.to_ascii_uppercase() as u8,
        _ => return None,
    };
    (letter == b' ' || !columns(letter).is_empty()).then_some(letter)
}

/// Takes the next character of a text in UTF-8. The standard library does it too, checks and
/// all, in a kilobyte that the box does not have.
fn next_character(text: &mut &[u8]) -> Option<char> {
    let (first, rest) = text.split_first()?;
    let (length, bits) = match first {
        0..0x80 => (0, *first),
        0xC0..0xE0 => (1, first & 0x1F),
        0xE0..0xF0 => (2, first & 0x0F),
        0xF0.. => (3, first & 0x07),
        // The middle of a character: skipped.
        _ => (0, 0),
    };
    let (more, rest) = rest.split_at_checked(length)?;
    *text = rest;
    let code = more.iter().fold(u32::from(bits), |code, byte| code << 6 | u32::from(byte & 0x3F));
    Some(char::from_u32(code).unwrap_or('\0'))
}

const LONGEST: usize = 64;

/// A line of text, cut when it is too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    letters: [u8; LONGEST],
    length: usize,
}

impl Line {
    pub const EMPTY: Self = Self { letters: [0; LONGEST], length: 0 };

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    /// The letters so far: where the next ones will begin.
    pub fn len(&self) -> usize {
        self.length
    }

    /// Adds a text in UTF-8, which may be cut anywhere, up to `most` letters in all. Accents are
    /// dropped, other alphabets too.
    #[inline(never)]
    pub fn add(&mut self, mut text: &[u8], most: usize) {
        let start = self.length;
        while self.length < most.min(LONGEST)
            && let Some(character) = next_character(&mut text)
        {
            // No space at the start: a name in another alphabet leaves only some.
            if let Some(letter) = letter(character)
                && (letter != b' ' || self.length > start)
            {
                self.letters[self.length] = letter;
                self.length += 1;
            }
        }
    }

    /// Draws what is on the screen of the line, which begins at the column `left`. The letters
    /// from `turn` on are in the second colour. Returns the column after the last one.
    #[inline(never)]
    pub fn draw(&self, canvas: &mut Canvas, left: i32, top: usize, turn: usize, colors: [Color; 2]) -> i32 {
        let mut x = left;
        for (i, letter) in self.letters[..self.length].iter().enumerate() {
            if i == turn {
                x += 2 * SPACE as i32;
            }
            for column in columns(*letter) {
                for y in 0..HEIGHT {
                    if (0..SIZE as i32).contains(&x) && column >> y & 1 == 1 {
                        canvas.set(x as usize, top + y, colors[usize::from(i >= turn)]);
                    }
                }
                x += 1;
            }
            x += if *letter == b' ' { SPACE as i32 } else { 1 };
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &[u8]) -> String {
        let mut line = Line::EMPTY;
        line.add(text, 40);
        String::from_utf8(line.letters[..line.length].to_vec()).expect("letters")
    }

    #[test]
    fn names_lose_their_accents_and_what_cannot_be_drawn() {
        assert_eq!(read("Été d’août".as_bytes()), "ETE D'AOUT");
        assert_eq!(read("愛 love 🎵".as_bytes()), "LOVE ");
        assert_eq!(read("愛 の 歌".as_bytes()), "");
        assert_eq!(read(&[b'a'; 300]).len(), 40);
        // Cut in the middle of a letter, and what is not UTF-8.
        assert_eq!(read(&"né".as_bytes()[..2]), "N");
        for byte in 0..=255 {
            read(&[byte, b'a', byte, 0x80, byte]);
        }
    }

    #[test]
    fn a_line_goes_by_from_one_side_to_the_other() {
        let mut line = Line::EMPTY;
        line.add(b"I I", 64);
        let lit = |left: i32| {
            let mut canvas = Canvas::from_fn(|_, _| Color::Black);
            let end = line.draw(&mut canvas, left, 1, 9, [Color::White; 2]);
            assert_eq!(end - left, 2 * 4 + SPACE as i32);
            (0..100).filter(|i| canvas.get(i % 10, i / 10) != Color::Black).count()
        };
        assert_eq!([10, 0, -7, -10].map(lit), [0, 22, 11, 0]);
    }
}
