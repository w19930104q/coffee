//! End-to-end verification for atomic three-icon hot updates.
//!
//! Run with an OpenGL backend and a display (Xvfb is enough):
//!
//! ```sh
//! cargo run --features opengl --example icon_hot_update
//! ```
//!
//! The scenario uses the public `Key`/`Index` and `texture_array::Batch`
//! interfaces only. It checks every canvas pixel, every stable slot mapping,
//! and the old atlas/batch after corrupt-update failures.

use std::fs;
use std::path::{Path, PathBuf};

use coffee::graphics::texture_array::{
    Batch as TextureBatch, IconGroup, IconSlot,
};
use coffee::graphics::{
    Canvas, Color, Frame, Gpu, Point, Rectangle, Sprite, WindowSettings,
};
use coffee::load::Task;
use coffee::{Game, Result as CoffeeResult, Timer};
use image::{imageops, RgbaImage};

const ICON_SIZE: u32 = 16;
const ATLAS_WIDTH: u16 = (ICON_SIZE * 3) as u16;
const ATLAS_HEIGHT: u16 = ICON_SIZE as u16;
const PIXEL_COUNT: usize = ATLAS_WIDTH as usize * ATLAS_HEIGHT as usize;
const ARTIFACT_DIR: &str = "target/icon-hot-update";

struct VerificationGame {
    completed: bool,
}

impl Game for VerificationGame {
    type Input = ();
    type LoadingScreen = ();

    fn load(_window: &coffee::graphics::Window) -> Task<Self> {
        let fixture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("icons");

        Task::using_gpu(move |gpu| {
            verify_scenario(gpu, &fixture_dir)?;
            Ok(VerificationGame { completed: true })
        })
    }

    fn draw(&mut self, frame: &mut Frame<'_>, _timer: &Timer) {
        frame.clear(Color::BLACK);
    }

    fn is_finished(&self) -> bool {
        self.completed
    }
}

fn main() -> CoffeeResult<()> {
    VerificationGame::run(WindowSettings {
        title: "Three-icon atomic hot update verification".to_string(),
        size: (192, 96),
        resizable: false,
        fullscreen: false,
        maximized: false,
    })
}

fn verify_scenario(gpu: &mut Gpu, dir: &Path) -> CoffeeResult<()> {
    fs::create_dir_all(ARTIFACT_DIR).map_err(coffee::Error::IO)?;

    let a = [
        dir.join("group-a-0.png"),
        dir.join("group-a-1.png"),
        dir.join("group-a-2.png"),
    ];
    let b = [
        dir.join("group-b-0.png"),
        dir.join("group-b-1.png"),
        dir.join("group-b-2.png"),
    ];
    let c_first = dir.join("single-c-0.png");
    let corrupt = dir.join("corrupt.png");

    let expected_a =
        compose_icons(dir, ["group-a-0.png", "group-a-1.png", "group-a-2.png"]);
    let expected_b =
        compose_icons(dir, ["group-b-0.png", "group-b-1.png", "group-b-2.png"]);
    let expected_c = compose_icons(
        dir,
        ["single-c-0.png", "group-b-1.png", "group-b-2.png"],
    );

    let mut group =
        IconGroup::load(gpu, (ATLAS_WIDTH, ATLAS_HEIGHT), a.clone())?;
    check_key_mapping(&group);

    let actual_a = render_current_group(gpu, &group);
    assert_pixels("01-initial-group-a", &actual_a, &expected_a);

    // Keep the old atlas and a fully populated existing Batch before a failure.
    let old_a_atlas = group.atlas().clone();
    let old_a_indices = group.slot_indices();
    let mut old_a_batch = TextureBatch::new(old_a_atlas);
    add_three_icons(&mut old_a_batch, &old_a_indices);

    let corrupt_middle = [a[0].clone(), corrupt.clone(), a[2].clone()];
    let first_failure = group.update(gpu, corrupt_middle);
    assert!(
        first_failure.is_err(),
        "a corrupt middle icon must prevent the whole group from switching"
    );
    assert_eq!(
        group.generation(),
        0,
        "failed update must not advance generation"
    );
    assert_eq!(group.slot_indices(), old_a_indices);
    check_key_mapping(&group);

    let old_a_pixels_after_failure = render_batch(gpu, &old_a_batch);
    assert_pixels(
        "02-retained-old-a-batch-after-corrupt-middle",
        &old_a_pixels_after_failure,
        &expected_a,
    );

    let current_a_after_failure = render_current_group(gpu, &group);
    assert_pixels(
        "03-current-group-a-after-corrupt-middle",
        &current_a_after_failure,
        &expected_a,
    );

    let report_b = group.update(gpu, b.clone())?;
    assert_eq!(report_b.generation(), 1);
    assert_eq!(report_b.indices(), group.slot_indices());
    check_key_mapping(&group);
    let actual_b = render_current_group(gpu, &group);
    assert_pixels("04-committed-full-group-b", &actual_b, &expected_b);

    let c_paths = [c_first.clone(), b[1].clone(), b[2].clone()];
    let report_c = group.update(gpu, c_paths)?;
    assert_eq!(report_c.generation(), 2);
    assert_eq!(report_c.indices(), group.slot_indices());
    check_key_mapping(&group);
    let actual_c = render_current_group(gpu, &group);
    assert_pixels(
        "05-committed-single-slot-replacement-c",
        &actual_c,
        &expected_c,
    );

    // Retain the committed C atlas/batch, then corrupt each slot in turn.
    let c_atlas = group.atlas().clone();
    let c_indices = group.slot_indices();
    let mut retained_c_batch = TextureBatch::new(c_atlas);
    add_three_icons(&mut retained_c_batch, &c_indices);

    for slot in IconSlot::ALL.iter().copied() {
        let mut candidate = [c_first.clone(), b[1].clone(), b[2].clone()];
        candidate[slot.as_usize()] = corrupt.clone();

        let result = group.update(gpu, candidate);
        assert!(
            result.is_err(),
            "corrupt icon at slot {:?} must reject the update",
            slot
        );
        assert_eq!(
            group.generation(),
            2,
            "failed slot {:?} must not commit",
            slot
        );
        assert_eq!(group.slot_indices(), c_indices);
        check_key_mapping(&group);

        let actual = render_current_group(gpu, &group);
        assert_pixels(
            &format!("06-corrupt-slot-{}-fallback-c", slot.as_usize()),
            &actual,
            &expected_c,
        );
    }

    let retained_c_after_all_failures = render_batch(gpu, &retained_c_batch);
    assert_pixels(
        "07-retained-c-batch-after-each-corrupt-slot",
        &retained_c_after_all_failures,
        &expected_c,
    );

    // A valid group after failures must still be able to commit.
    let report_b_again = group.update(gpu, b)?;
    assert_eq!(report_b_again.generation(), 3);
    check_key_mapping(&group);
    let actual_b_again = render_current_group(gpu, &group);
    assert_pixels("08-recovery-to-group-b", &actual_b_again, &expected_b);

    println!(
        "PASS: {} visible pixels checked per stage; Key/Index mapping and all failure fallbacks verified.",
        PIXEL_COUNT
    );
    Ok(())
}

fn check_key_mapping(group: &IconGroup) {
    for slot in IconSlot::ALL.iter().copied() {
        let key = group.key(slot);
        let from_indices = group
            .indices()
            .get(key)
            .expect("existing Indices::get must resolve the stable Key");
        let from_group = group.index(slot);
        let from_array = group.slot_indices()[slot.as_usize()];
        assert_eq!(
            from_indices, from_group,
            "Key/Index mapping changed for {:?}",
            slot
        );
        assert_eq!(
            from_group, from_array,
            "slot array mapping changed for {:?}",
            slot
        );
    }
}

fn render_current_group(gpu: &mut Gpu, group: &IconGroup) -> RgbaImage {
    let mut batch = TextureBatch::new(group.atlas().clone());
    add_three_icons(&mut batch, &group.slot_indices());
    render_batch(gpu, &batch)
}

fn add_three_icons(
    batch: &mut TextureBatch,
    indices: &[coffee::graphics::texture_array::Index; 3],
) {
    for (slot, index) in indices.iter().enumerate() {
        batch.add(
            index,
            Sprite {
                source: Rectangle {
                    x: 0,
                    y: 0,
                    width: ICON_SIZE as u16,
                    height: ICON_SIZE as u16,
                },
                position: Point::new((slot as f32) * ICON_SIZE as f32, 0.0),
                scale: (1.0, 1.0),
            },
        );
    }
}

fn render_batch(gpu: &mut Gpu, batch: &TextureBatch) -> RgbaImage {
    let mut canvas = Canvas::new(gpu, ATLAS_WIDTH, ATLAS_HEIGHT)
        .expect("create verification canvas");
    {
        let mut target = canvas.as_target(gpu);
        target.clear(Color::BLACK);
        batch.draw(&mut target);
    }
    canvas.read_pixels(gpu).to_rgba()
}

fn compose_icons(dir: &Path, names: [&str; 3]) -> RgbaImage {
    let mut expected = RgbaImage::new(ATLAS_WIDTH as u32, ATLAS_HEIGHT as u32);
    for (slot, name) in names.iter().enumerate() {
        let image = image::open(dir.join(name))
            .unwrap_or_else(|error| {
                panic!("load fixed fixture {}: {}", name, error)
            })
            .to_rgba();
        assert_eq!(
            image.dimensions(),
            (ICON_SIZE, ICON_SIZE),
            "{} has wrong size",
            name
        );
        imageops::overlay(&mut expected, &image, slot as u32 * ICON_SIZE, 0);
    }
    expected
}

fn assert_pixels(stage: &str, actual: &RgbaImage, expected: &RgbaImage) {
    let same_pixels = actual.dimensions() == expected.dimensions()
        && actual
            .pixels()
            .zip(expected.pixels())
            .all(|(actual_pixel, expected_pixel)| actual_pixel == expected_pixel);
    if same_pixels {
        println!("PASS {}: all {} pixels match", stage, PIXEL_COUNT);
        return;
    }

    let mut diff = RgbaImage::new(ATLAS_WIDTH as u32, ATLAS_HEIGHT as u32);
    let mut first_mismatch = None;
    let mut mismatch_count = 0usize;
    for (x, y, actual_pixel) in actual.enumerate_pixels() {
        let expected_pixel = expected.get_pixel(x, y);
        if actual_pixel == expected_pixel {
            diff.put_pixel(x, y, *actual_pixel);
        } else {
            mismatch_count += 1;
            if first_mismatch.is_none() {
                first_mismatch = Some((x, y, *actual_pixel, *expected_pixel));
            }
            diff.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        }
    }

    let actual_path =
        Path::new(ARTIFACT_DIR).join(format!("{stage}-actual.png"));
    let expected_path =
        Path::new(ARTIFACT_DIR).join(format!("{stage}-expected.png"));
    let diff_path = Path::new(ARTIFACT_DIR).join(format!("{stage}-diff.png"));
    actual.save(&actual_path).expect("save actual pixels");
    expected.save(&expected_path).expect("save expected pixels");
    diff.save(&diff_path).expect("save diff pixels");

    panic!(
        "{stage}: {mismatch_count}/{PIXEL_COUNT} pixels differ; first at ({x},{y}) actual={actual:?} expected={expected:?}; artifacts: {actual_path:?}, {expected_path:?}, {diff_path:?}",
        x = first_mismatch.unwrap().0,
        y = first_mismatch.unwrap().1,
        actual = first_mismatch.unwrap().2,
        expected = first_mismatch.unwrap().3,
        actual_path = actual_path,
        expected_path = expected_path,
        diff_path = diff_path,
    );
}
