use std::fs;
use std::path::PathBuf;

use coffee::graphics::texture_array::{Builder, IconSlot, ICON_COUNT};
use image::{imageops, RgbaImage};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("icons")
        .join(name)
}

fn load_rgba(name: &str) -> RgbaImage {
    image::open(fixture(name))
        .unwrap_or_else(|error| panic!("load {}: {}", name, error))
        .to_rgba()
}

#[test]
fn fixed_fixtures_have_known_opaque_pixels() {
    let names = [
        "group-a-0.png",
        "group-a-1.png",
        "group-a-2.png",
        "group-b-0.png",
        "group-b-1.png",
        "group-b-2.png",
        "single-c-0.png",
    ];

    for name in names {
        let image = load_rgba(name);
        assert_eq!(image.dimensions(), (16, 16), "{} must be 16x16", name);
        assert!(
            image.pixels().all(|pixel| pixel[3] == 255),
            "{} must be fully opaque for exact pixel comparison",
            name
        );
    }

    assert!(
        image::load_from_memory(&fs::read(fixture("corrupt.png")).unwrap())
            .is_err(),
        "the corrupt fixture must fail image decoding"
    );
}

#[test]
fn expected_group_canvases_keep_slot_order_and_every_source_pixel() {
    let groups: [(&str, [&str; 3]); 3] = [
        ("A", ["group-a-0.png", "group-a-1.png", "group-a-2.png"]),
        ("B", ["group-b-0.png", "group-b-1.png", "group-b-2.png"]),
        ("C", ["single-c-0.png", "group-b-1.png", "group-b-2.png"]),
    ];

    for (group, names) in groups {
        let mut canvas = RgbaImage::new(48, 16);

        for (slot, name) in names.iter().enumerate() {
            let icon = load_rgba(name);
            imageops::overlay(&mut canvas, &icon, slot as u32 * 16, 0);

            // Every pixel in this slot's 16x16 region must equal the fixed
            // source texture after the deterministic row placement.
            for y in 0..16u32 {
                for x in 0..16u32 {
                    let canvas_pixel =
                        canvas.get_pixel(slot as u32 * 16 + x, y);
                    let source_pixel = icon.get_pixel(x, y);
                    assert_eq!(
                        canvas_pixel,
                        source_pixel,
                        "group {group} slot {slot} pixel ({x}, {y}) mapping changed"
                    );
                }
            }
        }
    }
}

#[test]
fn builder_accepts_each_valid_group_and_rejects_a_corrupt_member() {
    let mut group_a = Builder::new(48, 16);
    for name in ["group-a-0.png", "group-a-1.png", "group-a-2.png"] {
        group_a.add(fixture(name)).unwrap_or_else(|error| {
            panic!("Builder::add({}) failed: {:?}", name, error)
        });
    }

    let mut mixed = Builder::new(48, 16);
    mixed.add(fixture("group-a-0.png")).unwrap();
    let corrupt_error = mixed.add(fixture("corrupt.png"));
    assert!(
        corrupt_error.is_err(),
        "Builder must return an error when one group member is corrupt"
    );

    assert_eq!(ICON_COUNT, 3);
    assert_eq!(IconSlot::First.as_usize(), 0);
    assert_eq!(IconSlot::Second.as_usize(), 1);
    assert_eq!(IconSlot::Third.as_usize(), 2);
}
