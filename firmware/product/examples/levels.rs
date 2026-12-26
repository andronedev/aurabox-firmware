//! The columns of the music view, for sound in 16 bits, mono, 44.1 kHz on the standard input:
//! one line for each picture, 1 at its end on a beat.

use std::io::Read;

fn main() {
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes).expect("sound");
    let samples: Vec<i16> = bytes.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
    let (mut analyser, mut hearing) = (player::Analyser::new(), product::hearing::Hearing::new());
    // 25 pictures a second.
    for picture in samples.chunks(1_764) {
        analyser.run(picture);
        let (levels, has_beat) = hearing.hear(&analyser.loudness());
        println!("{} {}", levels.map(|level| level.to_string()).join(" "), u8::from(has_beat));
    }
}
