use crate::note::draw;

#[test]
fn long_words_stay_inside_the_notes_border() {
    // A character set where every letter is a solid block.
    let (w, h, dots) = draw(&format!("Hello {} é", "x".repeat(90)), &[255; 4096]).unwrap();
    let at = |x: u32, y: u32| dots[(y * w + x) as usize];
    for y in 8..h - 8 { assert!(!at(8, y) && !at(w - 9, y), "touches the border at row {y}") }
    assert!((8..h - 8).flat_map(|y| (8..w - 8).map(move |x| (x, y))).filter(|(x, y)| at(*x, *y)).count() == (5 + 90 + 1) * 64);
}

#[test]
fn without_the_c64_letters_there_is_no_picture() { assert!(draw("Hi", &[]).is_none()) }
