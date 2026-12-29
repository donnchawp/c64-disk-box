use crate::drawing::Drawing;

#[test]
fn starts_again_with_the_processor_only_once() {
    let first = Drawing::new([], false);
    assert!(!first.slow);
    let second = Drawing::new(first.next(), false);
    assert!(second.slow);
    assert_eq!(second.next(), None, "it would start over and over");
}

#[test]
fn keeps_to_the_drawing_somebody_chose() { assert_eq!(Drawing::new([], true).next(), None) }
