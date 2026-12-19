use std::{hint::black_box, time::Instant};

fn main() {
    let prefix = std::env::args()
        .nth(1)
        .expect("pass an output file prefix for the PNG base64 files");
    for (width, height) in [(1920, 1080), (960, 540), (320, 180)] {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let level = if x % 120 < 5 || y % 32 < 6 {
                    220
                } else if y % 11 < 3 && x % 120 < 85 && x % 9 < 5 {
                    70
                } else {
                    250
                };
                pixels.extend([level, level, level, 255]);
            }
        }
        let expected = opendive::visual_model::encode(width, height, &pixels).unwrap();
        let encoded_len = expected.png_base64.len();
        let mut times = Vec::new();
        for _ in 0..12 {
            black_box(opendive::visual_model::encode(width, height, black_box(&pixels)).unwrap());
        }
        for _ in 0..100 {
            let start = Instant::now();
            let image = opendive::visual_model::encode(width, height, black_box(&pixels)).unwrap();
            times.push(start.elapsed().as_micros());
            assert!(image.png_base64 == expected.png_base64);
            black_box(image);
        }
        times.sort_unstable();
        let file = format!("{prefix}-{width}x{height}.base64");
        std::fs::write(file, expected.png_base64).unwrap();
        println!("{{\"width\":{width},\"height\":{height},\"samples\":100,\"base64_bytes\":{encoded_len},\"p50_us\":{},\"p95_us\":{}}}",times[49],times[94]);
    }
}
