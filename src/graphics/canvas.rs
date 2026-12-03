use crate::graphics::gpu::{self, texture, Gpu};
use crate::graphics::{IntoQuad, Target, Transformation};
use crate::load::Task;
use crate::{Error, Result};

/// An off-screen rendering target.
///
/// It can be used both as a [`Target`] and as a resource.
///
/// [`Target`]: struct.Target.html
#[derive(Clone)]
pub struct Canvas {
    drawable: texture::Drawable,
}

impl Canvas {
    /// Creates a new [`Canvas`] with the given size.
    ///
    /// The size of a [`Canvas`] cannot be zero in any dimension. Providing
    /// a zero width or height will make this method fail with a
    /// [`Error::CanvasCreation`] error, leaving the [`Gpu`] usable for
    /// further operations.
    ///
    /// [`Canvas`]: struct.Canvas.html
    /// [`Error::CanvasCreation`]: ../enum.Error.html#variant.CanvasCreation
    /// [`Gpu`]: struct.Gpu.html
    pub fn new(gpu: &mut Gpu, width: u16, height: u16) -> Result<Canvas> {
        if width == 0 || height == 0 {
            return Err(Error::CanvasCreation(format!(
                "Canvas dimensions cannot be zero ({}x{})",
                width, height
            )));
        }

        Ok(Canvas {
            drawable: gpu.create_drawable_texture(width, height),
        })
    }

    /// Creates a [`Task`] that produces a new [`Canvas`] with the given size.
    ///
    /// [`Task`]: ../load/struct.Task.html
    /// [`Canvas`]: struct.Canvas.html
    pub fn load(width: u16, height: u16) -> Task<Canvas> {
        Task::using_gpu(move |gpu| Canvas::new(gpu, width, height))
    }

    /// Returns the width of the [`Canvas`].
    ///
    /// [`Canvas`]: struct.Canvas.html
    pub fn width(&self) -> u16 {
        self.drawable.texture().width()
    }

    /// Returns the height of the [`Canvas`].
    ///
    /// [`Canvas`]: struct.Canvas.html
    pub fn height(&self) -> u16 {
        self.drawable.texture().height()
    }

    /// Views the [`Canvas`] as a [`Target`].
    ///
    /// [`Canvas`]: struct.Canvas.html
    /// [`Target`]: struct.Target.html
    pub fn as_target<'a>(&'a mut self, gpu: &'a mut Gpu) -> Target<'a> {
        Target::with_transformation(
            gpu,
            self.target_view(),
            f32::from(self.width()),
            f32::from(self.height()),
            texture::Drawable::render_transformation(),
        )
    }

    pub(crate) fn target_view(&self) -> &gpu::TargetView {
        self.drawable.target()
    }

    pub(crate) fn target_transformation(&self) -> Transformation {
        texture::Drawable::render_transformation()
            * Transformation::orthographic(
                f32::from(self.width()),
                f32::from(self.height()),
            )
    }

    /// Renders the [`Canvas`] on the given [`Target`].
    ///
    /// [`Canvas`]: struct.Canvas.html
    /// [`Target`]: struct.Target.html
    pub fn draw<Q: IntoQuad>(&self, quad: Q, target: &mut Target<'_>) {
        target.draw_texture_quads(
            &self.drawable.texture(),
            &[gpu::Quad::from(quad.into_quad(
                1.0 / self.width() as f32,
                1.0 / self.height() as f32,
            ))],
        );
    }

    /// Reads the pixels of the [`Canvas`].
    ///
    /// _Note:_ This is a very slow operation.
    ///
    /// [`Canvas`]: struct.Canvas.html
    pub fn read_pixels(&self, gpu: &mut Gpu) -> image::DynamicImage {
        gpu.read_drawable_texture_pixels(&self.drawable)
    }
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Canvas {{ width: {}, height: {} }}",
            self.width(),
            self.height()
        )
    }
}

#[cfg(all(
    test,
    any(
        feature = "vulkan",
        feature = "metal",
        feature = "dx11",
        feature = "dx12"
    )
))]
mod tests {
    use super::Canvas;
    use crate::graphics::{
        Color, Gpu, Mesh, Point, Quad, Rectangle, Shape, Transformation, Vector,
    };

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    fn assert_pixel(
        image: &image::RgbaImage,
        x: u32,
        y: u32,
        expected: [u8; 4],
    ) {
        let rgba = image.get_pixel(x, y);
        let pixel = [rgba[0], rgba[1], rgba[2], rgba[3]];

        for channel in 0..4 {
            assert!(
                (i32::from(pixel[channel]) - i32::from(expected[channel]))
                    .abs()
                    <= 2,
                "Pixel ({}, {}) is {:?}, expected {:?}",
                x,
                y,
                pixel,
                expected
            );
        }
    }

    // Renders two nested layers (canvas in canvas) with fixed colors and a
    // camera displacement, then checks that the host target, the
    // transformations, and the clear scope are all restored after each
    // off-screen stage.
    //
    // The expected result on the host canvas (100x100) is:
    //
    //   - x in [0, 25):   RED   (inner layer, shifted by the camera)
    //   - x in [25, 100): BLUE  (inner layer right half + host clear color)
    //
    // The red/blue boundary sits at x = 25, exactly where the camera
    // displacement placed it.
    #[test]
    fn nested_canvas_rendering() -> crate::Result<()> {
        let mut gpu = match Gpu::headless() {
            Ok(gpu) => gpu,
            Err(error) => {
                // There is no graphics adapter available. Skip the test.
                eprintln!("Skipping nested canvas test: {}", error);
                return Ok(());
            }
        };

        let mut host = Canvas::new(&mut gpu, 100, 100)?;
        let mut layer = Canvas::new(&mut gpu, 50, 100)?;
        let mut inner = Canvas::new(&mut gpu, 50, 100)?;

        // A canvas with a zero dimension cannot be created, and the failed
        // creation does not break the `Gpu`.
        assert!(Canvas::new(&mut gpu, 0, 0).is_err());
        assert!(Canvas::new(&mut gpu, 0, 100).is_err());
        assert!(Canvas::new(&mut gpu, 100, 0).is_err());

        {
            let mut host_target = host.as_target(&mut gpu);

            assert_eq!(host_target.width(), 100.0);
            assert_eq!(host_target.height(), 100.0);

            host_target.clear(Color::BLUE);

            {
                // First off-screen stage
                let mut layer_target = host_target.canvas(&mut layer);

                assert_eq!(layer_target.width(), 50.0);
                assert_eq!(layer_target.height(), 100.0);

                layer_target.clear(Color::RED);

                {
                    // Second (nested) off-screen stage
                    let mut inner_target = layer_target.canvas(&mut inner);

                    assert_eq!(inner_target.width(), 50.0);
                    assert_eq!(inner_target.height(), 100.0);

                    inner_target.clear(Color::RED);

                    // Camera displacement
                    let mut camera = inner_target.transform(
                        Transformation::translate(Vector::new(25.0, 0.0)),
                    );

                    let mut mesh = Mesh::new();

                    mesh.fill(
                        Shape::Rectangle(Rectangle {
                            x: 0.0,
                            y: 0.0,
                            width: 25.0,
                            height: 100.0,
                        }),
                        Color::BLUE,
                    );

                    mesh.draw(&mut camera);
                }

                // The layer target is restored after the nested stage: its
                // transformation is intact and the inner clear did not
                // leak into it.
                inner.draw(
                    Quad {
                        position: Point::new(0.0, 0.0),
                        size: (50.0, 100.0),
                        ..Quad::default()
                    },
                    &mut layer_target,
                );
            }

            // The host target is restored after the off-screen stage. The
            // layer is composited on its left half; the right half keeps
            // the host clear color.
            layer.draw(
                Quad {
                    position: Point::new(0.0, 0.0),
                    size: (50.0, 100.0),
                    ..Quad::default()
                },
                &mut host_target,
            );
        }

        // Canvas sizes keep their original semantics
        assert_eq!(host.width(), 100);
        assert_eq!(host.height(), 100);
        assert_eq!(layer.width(), 50);
        assert_eq!(layer.height(), 100);
        assert_eq!(inner.width(), 50);
        assert_eq!(inner.height(), 100);

        let pixels = host.read_pixels(&mut gpu).to_rgba();

        // The four corners of the host
        assert_pixel(&pixels, 0, 0, RED);
        assert_pixel(&pixels, 99, 0, BLUE);
        assert_pixel(&pixels, 0, 99, RED);
        assert_pixel(&pixels, 99, 99, BLUE);

        // The red/blue boundary sits at x = 25 (camera displacement)
        assert_pixel(&pixels, 10, 50, RED);
        assert_pixel(&pixels, 37, 50, BLUE);
        assert_pixel(&pixels, 75, 50, BLUE);

        // Drawing still works after the failed creation and the nested
        // stages.
        {
            let mut host_target = host.as_target(&mut gpu);
            host_target.clear(Color::GREEN);

            let mut layer_target = host_target.canvas(&mut layer);
            layer_target.clear(Color::RED);
        }

        let pixels = host.read_pixels(&mut gpu).to_rgba();

        assert_pixel(&pixels, 0, 0, GREEN);
        assert_pixel(&pixels, 99, 0, GREEN);
        assert_pixel(&pixels, 0, 99, GREEN);
        assert_pixel(&pixels, 99, 99, GREEN);

        let layer_pixels = layer.read_pixels(&mut gpu).to_rgba();

        assert_pixel(&layer_pixels, 0, 0, RED);
        assert_pixel(&layer_pixels, 49, 99, RED);

        Ok(())
    }
}
