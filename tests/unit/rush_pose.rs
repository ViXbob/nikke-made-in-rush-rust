use super::*;
#[test]
fn warm_face_needs_body_pixels_and_standing_height() {
    let mut image = vec![0; REFERENCE.bytes()];
    assert!(!measured(&image));
    let paint = |pixels: &mut [u8], x: usize, y: usize| {
        for i in x..x + 6 {
            for j in y..y + 5 {
                let k = 4 * (j * 960 + i);
                pixels[k..k + 4].copy_from_slice(&[248, 219, 197, 255]);
            }
        }
    };
    paint(&mut image, 310, 541);
    assert!(measured(&image));
    image.fill(225);
    paint(&mut image, 310, 541);
    assert!(!measured(&image));
    image.fill(0);
    paint(&mut image, 291, 516);
    assert!(!measured(&image));
}
