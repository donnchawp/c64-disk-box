//! Draws the disc note with the C64's own letters.

/// Letters across, with the border.
const COLS: usize = 36;

/// Width, height and which dots are lit. `letters` is VICE's copy of the C64 character ROM.
pub fn draw(text: &str, letters: &[u8]) -> Option<(u32, u32, Vec<bool>)> {
    if letters.len() < 4096 { return None }
    let mut lines: Vec<Vec<char>> = vec![vec![]];
    for word in text.split_whitespace() {
        let word: Vec<char> = word.chars().collect();
        for (n, part) in word.chunks(COLS - 4).enumerate() {
            let last = lines.last_mut().unwrap();
            if n > 0 || last.len() + part.len() + 1 > COLS - 4 { lines.push(part.into()); continue }
            if !last.is_empty() { last.push(' ') }
            last.extend(part);
        }
    }
    lines.retain(|l| !l.is_empty());
    let (w, h) = (COLS * 8, lines.len() * 11 + 29);
    let mut dots: Vec<bool> = (0..w * h).map(|i| { let (x, y) = (i % w, i / w); x < 8 || y < 8 || x >= w - 8 || y >= h - 8 }).collect();
    for (row, line) in lines.iter().enumerate() {
        for (col, c) in line.iter().enumerate() {
            let code = match c { ' ' => continue, 'a'..='z' => *c as usize - 96, '@' => 0, '[' => 27, ']' => 29, '_' => 100, '!'..='Z' => *c as usize, _ => '?' as usize };
            // The second half of the ROM has small letters.
            for y in 0..8 { for x in 0..8 {
                if letters[2048 + code * 8 + y] & (0x80 >> x) != 0 { dots[(16 + row * 11 + y) * w + (col + 2) * 8 + x] = true }
            } }
        }
    }
    Some((w as u32, h as u32, dots))
}
